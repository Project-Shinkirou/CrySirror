// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::interaction::{TextInputError, WindowInput};
use crate::native::{Failure, ServiceContext, lease_cpu};
use crysirror_core::service::{InputFrame, buttons};
use crysirror_launch::{core, virtual_window::VirtualWindow};
use crysirror_wgpu::{Gpu, Renderer, RenderingPath, geometry::Viewport};
use roukaku_media_core::FramePacer;
use shinki_emu_abi as abi;
use shinki_emu_sdk::presentation::PresentationRequests;
use std::path::PathBuf;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(super) const INITIAL_CONTEXT: u64 = 1;
pub(super) const INITIAL_OUTPUT_EPOCH: u64 = 1;
const QUEUE_CAPACITY: usize = 32;

// Join on normal close, runtime failure and unwinding. A dlopened core must
// not leave a device thread executing in the library after session teardown.
struct Audio(crysirror_audio::pcm_output::PcmOutput);

impl Drop for Audio {
    fn drop(&mut self) {
        self.0.close();
    }
}

pub(super) struct Options {
    pub(super) screen_text: bool,
    pub(super) captions: Option<crate::captions::Capture>,
    pub(super) font_path: Option<PathBuf>,
    pub(super) nls: Option<String>,
    pub(super) font_face_index: u32,
    pub(super) hidpi_text: bool,
    pub(super) siglus_chs: bool,
    pub(super) softpal_language: Option<String>,
    pub(super) kirikiri_locale: Option<String>,
    pub(super) rendering_path: RenderingPath,
    pub(super) launch_arguments: std::collections::BTreeMap<String, String>,
    pub(super) state_base: Option<PathBuf>,
    pub(super) skip_disc_check: bool,
    pub(super) mixed_resource_names: bool,
    pub(super) simplified_chinese: bool,
    pub(super) null_audio: bool,
    pub(super) steps_per_frame: usize,
    pub(super) raster: Option<[u32; 2]>,
    pub(super) window_input: Option<WindowInput>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            screen_text: false,
            captions: None,
            font_path: None,
            nls: None,
            font_face_index: 0,
            hidpi_text: false,
            siglus_chs: false,
            softpal_language: None,
            kirikiri_locale: None,
            rendering_path: RenderingPath::Raster,
            launch_arguments: Default::default(),
            state_base: None,
            skip_disc_check: false,
            mixed_resource_names: false,
            simplified_chinese: false,
            null_audio: false,
            steps_per_frame: 1,
            raster: None,
            window_input: None,
        }
    }
}

impl Options {
    pub(super) fn configure(&self, plan: &mut crysirror_launch::detect::Plan) {
        // boot_headless_game selects the installed save directory before this callback.
        for client in plan.project["clients"].as_array_mut().into_iter().flatten() {
            if self.font_face_index != 0 && matches!(client["adapter"].as_str(), Some("cmvs" | "siglus" | "bgi")) {
                client["config"]["font_face_index"] = self.font_face_index.into();
            }
            if self.siglus_chs && client["adapter"] == "siglus" {
                client["config"]["scene"] = "Scene.chs".into();
                client["config"]["gameexe"] = "Gameexe.chs".into();
            }
            if self.hidpi_text && client["adapter"] == "bgi" {
                client["config"]["hidpi_text"] = true.into();
            }
            if client["adapter"] == "krkr" {
                let config = &mut client["config"];
                for (name, value) in &self.launch_arguments {
                    config["arguments"][name.as_str()] = value.as_str().into();
                }
                if let Some(locale) = &self.kirikiri_locale {
                    config["locale"] = locale.as_str().into();
                }
            }
            if client["adapter"] == "softpal" {
                if let Some(language) = &self.softpal_language {
                    client["config"]["lang"] = language.as_str().into();
                }
            }
        }
        if self.skip_disc_check {
            plan.project["clients"][0]["config"]["skip_disc_check"] = true.into();
        }
        if self.mixed_resource_names {
            plan.project["clients"][0]["config"]["mixed_resource_names"] = true.into();
        }
    }
}

/// Millisecond representation of consecutive 60 Hz simulation steps.
#[derive(Default)]
struct ReplayClock(usize);

impl ReplayClock {
    fn advance(&mut self) -> u64 {
        let milliseconds = [16, 17, 17][self.0];
        self.0 = (self.0 + 1) % 3;
        milliseconds
    }
}

pub(super) enum Command {
    Input(Vec<InputChange>),
    TextInput,
    Wake,
}

struct Published {
    generation: u64,
    timestamp_ns: u64,
    pixels: Arc<Vec<u8>>,
}

struct Output {
    info: abi::SurfaceInfo,
    epoch: u64,
    frame: Option<Published>,
}

impl Output {
    fn new(info: abi::SurfaceInfo) -> Self {
        Self {
            info,
            epoch: INITIAL_OUTPUT_EPOCH,
            frame: None,
        }
    }

    fn accepts_geometry(&self, identity: abi::FrameIdentity) -> bool {
        identity.output_epoch == 0 || identity.output_epoch == self.epoch
    }

    fn pointer(&self, event: &abi::InputEvent) -> Option<InputChange> {
        if !self.accepts_geometry(event.displayed) {
            return None;
        }
        let [x, y] = self.logical_point(event);
        Some(InputChange::Pointer(x, y))
    }

    fn logical_point(&self, event: &abi::InputEvent) -> [i32; 2] {
        if !event.x.is_finite() || !event.y.is_finite() {
            return [-1, -1];
        }
        let logical = [self.info.logical.width, self.info.logical.height];
        let raster = [self.info.raster.width, self.info.raster.height];
        Viewport::fit(logical, raster).pointer(event.x, event.y, logical)
    }

    fn publish(&mut self, info: abi::SurfaceInfo, frame: Published) -> anyhow::Result<()> {
        if (
            self.info.logical.width,
            self.info.logical.height,
            self.info.raster.width,
            self.info.raster.height,
        ) != (
            info.logical.width,
            info.logical.height,
            info.raster.width,
            info.raster.height,
        ) {
            self.epoch = self
                .epoch
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("output epoch exhausted"))?;
        }
        self.info = info;
        self.frame = Some(frame);
        Ok(())
    }
}

fn surface_info(logical: [u32; 2], raster: [u32; 2]) -> abi::SurfaceInfo {
    let [width, height] = logical;
    let logical = abi::Extent { width, height };
    let [width, height] = raster;
    abi::SurfaceInfo {
        kind: abi::SURFACE_CPU,
        pixel_format: abi::PIXEL_RGBA8,
        color: abi::COLOR_SRGB,
        alpha: abi::ALPHA_OPAQUE,
        rows: abi::ROWS_TOP_DOWN,
        logical,
        raster: abi::Extent { width, height },
        stride: u64::from(width) * 4,
    }
}

struct Shared {
    services: ServiceContext,
    presentation: PresentationRequests,
    output: Mutex<Option<Output>>,
    leases: Arc<AtomicUsize>,
    text_target: AtomicBool,
    state: AtomicU32,
    failure: Mutex<Option<Failure>>,
}

impl Shared {
    fn new(services: ServiceContext) -> Self {
        Self {
            services,
            presentation: PresentationRequests::default(),
            output: Mutex::new(None),
            leases: Arc::new(AtomicUsize::new(0)),
            text_target: AtomicBool::new(false),
            state: AtomicU32::new(abi::SESSION_RUNNING),
            failure: Mutex::new(None),
        }
    }

    fn failure(&self) -> Failure {
        self.failure
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(worker_failure)
    }

    fn frame(&self, previous: abi::FrameIdentity) -> Result<abi::FrameSurface, Failure> {
        if self.state.load(Ordering::Acquire) == abi::SESSION_FAILED {
            return Err(self.failure());
        }
        if self.services.cancelled.load(Ordering::Acquire) {
            return Err(cancelled());
        }
        let published = self.output.lock().unwrap();
        let published = published.as_ref().ok_or_else(worker_failure)?;
        let mut output = abi::FrameSurface {
            state: abi::FRAME_PENDING,
            reserved: 0,
            identity: abi::FrameIdentity {
                session_epoch: self.services.session,
                output_epoch: published.epoch,
                generation: 0,
            },
            timestamp_ns: 0,
            info: published.info,
            cpu: abi::CpuLease {
                pixels: abi::Bytes::EMPTY,
                owner: ptr::null_mut(),
                release: None,
            },
        };
        if let Some(published) = &published.frame {
            output.identity.generation = published.generation;
            output.timestamp_ns = published.timestamp_ns;
            if output.identity == previous {
                output.state = abi::FRAME_UNCHANGED;
            } else if let Some(lease) =
                lease_cpu(&published.pixels, &self.leases, |pixels| pixels.as_slice())
            {
                output.cpu = lease;
                output.state = abi::FRAME_READY;
            }
        }
        Ok(output)
    }
}

pub(super) struct Session {
    shared: Arc<Shared>,
    commands: SyncSender<Command>,
    worker: JoinHandle<bool>,
}

impl Session {
    pub(super) fn services(
        session: u64,
        cancellation: abi::CancellationService,
        window: Option<abi::WindowService>,
    ) -> ServiceContext {
        ServiceContext {
            session,
            epoch: AtomicU64::new(INITIAL_CONTEXT),
            cancelled: AtomicBool::new(false),
            host_cancel: Some(cancellation),
            host_window: window,
        }
    }

    pub(super) fn start(
        services: ServiceContext,
        game: PathBuf,
        options: Options,
        #[cfg(windows)] interop: Option<gpu_interop::Output>,
    ) -> Result<(Self, abi::SurfaceInfo), Failure> {
        let shared = Arc::new(Shared::new(services));
        let (ready, startup) = sync_channel(1);
        let (commands, receiver) = sync_channel(QUEUE_CAPACITY);
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("crysirror".into())
            .spawn(move || {
                let font_path = options.font_path.clone();
                let result = catch_unwind(AssertUnwindSafe(|| {
                    run(&worker_shared, receiver, &game, &ready, options, #[cfg(windows)] interop)
                }))
                .map_err(|_| worker_failure())
                .and_then(|result| {
                    result.map_err(|error| {
                        let message =
                            format!("{error:#}").replace(game.to_string_lossy().as_ref(), "<game>");
                        let message = match font_path {
                            Some(path) => {
                                message.replace(path.to_string_lossy().as_ref(), "<font>")
                            }
                            None => message,
                        };
                        Failure::new(abi::CORE_ERROR, "CRYSIRROR_RUNTIME", message)
                    })
                });
                let completed = result.is_ok();
                if let Err(error) = result {
                    *worker_shared.failure.lock().unwrap() = Some(error);
                }
                drop(ready);
                worker_shared.services.invalidate();
                worker_shared.state.store(
                    if completed {
                        abi::SESSION_FINISHED
                    } else {
                        abi::SESSION_FAILED
                    },
                    Ordering::Release,
                );
                completed
            })
            .map_err(|_| {
                Failure::new(
                    abi::CORE_ERROR,
                    "CRYSIRROR_WORKER_START",
                    "could not start the CrySirror worker",
                )
            })?;
        let session = Self {
            shared,
            commands,
            worker,
        };
        match startup.recv() {
            Ok(surface) => Ok((session, surface)),
            Err(_) => {
                let failure = session.shared.failure();
                let _ = session.stop();
                Err(failure)
            }
        }
    }

    pub(super) fn update_frame_pacing(&self, hint: abi::FramePacingHint) -> abi::Status {
        let status = self.shared.presentation.update_pacing(hint);
        let _ = self.enqueue(Command::Wake);
        status
    }

    pub(super) fn request_render_extent(&self, extent: abi::Extent) -> abi::Status {
        let status = self.shared.presentation.request_extent(extent);
        let _ = self.enqueue(Command::Wake);
        status
    }

    pub(super) fn check_cancelled(&self) -> Result<(), Failure> {
        check_cancelled(&self.shared.services)
    }

    pub(super) fn input_change(&self, event: &abi::InputEvent) -> Option<InputChange> {
        if event.kind == abi::INPUT_POINTER_MOVE {
            return self.shared.output.lock().unwrap().as_ref()?.pointer(event);
        }
        // Releases clear a held button even when the output changes. A new
        // press must refer to the current frame and hit its drawable canvas.
        if event.kind == abi::INPUT_POINTER_BUTTON && event.pressed != 0 {
            let output = self.shared.output.lock().unwrap();
            let output = output.as_ref()?;
            if !output.accepts_geometry(event.displayed) || output.logical_point(event)[0] < 0 {
                return None;
            }
        }
        input_change(event)
    }

    pub(super) fn enqueue(&self, command: Command) -> Result<(), Failure> {
        self.check_cancelled()?;
        self.commands
            .try_send(command)
            .map_err(|error| match error {
                TrySendError::Full(_) => Failure::new(
                    abi::CAPACITY,
                    "CRYSIRROR_QUEUE_FULL",
                    "CrySirror input queue is full",
                ),
                TrySendError::Disconnected(_) => self.shared.failure(),
            })
    }

    pub(super) fn request_text_input(&self) -> Result<(), Failure> {
        if !self.shared.text_target.load(Ordering::Acquire) {
            return Err(Failure::new(
                abi::INVALID_STATE,
                "CRYSIRROR_TEXT_INPUT_INACTIVE",
                "The game has no active text input field",
            ));
        }
        self.enqueue(Command::TextInput)
    }

    pub(super) fn state(&self) -> abi::SessionState {
        let shared = &self.shared;
        let mut state = shared.state.load(Ordering::Acquire);
        let error = if state == abi::SESSION_FAILED {
            shared.failure().diagnostic()
        } else {
            if shared.services.cancelled.load(Ordering::Acquire) {
                state = abi::SESSION_FINISHED;
            }
            abi::Error::default()
        };
        abi::SessionState {
            state,
            flags: 0,
            context_epoch: shared.services.epoch.load(Ordering::Acquire),
            output_epoch: shared
                .output
                .lock()
                .unwrap()
                .as_ref()
                .map_or(INITIAL_OUTPUT_EPOCH, |output| output.epoch),
            error,
        }
    }

    pub(super) fn frame(&self, previous: abi::FrameIdentity) -> Result<abi::FrameSurface, Failure> {
        self.shared.frame(previous)
    }

    pub(super) fn cancel(&self) {
        self.shared.services.cancel();
        // A full queue already wakes the worker; a disconnected queue needs no wakeup.
        let _ = self.commands.try_send(Command::Wake);
    }

    pub(super) fn stop(self) -> Result<(), Failure> {
        self.cancel();
        match self.worker.join() {
            Ok(true) => Ok(()),
            Ok(false) | Err(_) => Err(self.shared.failure()),
        }
    }
}

pub(super) enum InputChange {
    Pointer(i32, i32),
    Button(u64, bool),
    ExtendedKey(u64, bool),
    Pulse(u64),
    Text(String),
}

fn input_change(event: &abi::InputEvent) -> Option<InputChange> {
    if event.kind == abi::INPUT_WHEEL {
        return (event.y.is_finite() && event.y != 0.0).then(|| {
            InputChange::Pulse(if event.y > 0.0 {
                buttons::WHEEL_UP
            } else {
                buttons::WHEEL_DOWN
            })
        });
    }
    let bit = match event.kind {
        abi::INPUT_POINTER_BUTTON => match event.button {
            abi::BUTTON_PRIMARY => buttons::MOUSE_LEFT,
            abi::BUTTON_SECONDARY => buttons::MOUSE_RIGHT,
            abi::BUTTON_MIDDLE => buttons::MOUSE_MIDDLE,
            _ => return None,
        },
        abi::INPUT_KEY => {
            let key = unsafe { event.physical_key.text(64) }.ok()?;
            if key.is_empty() && event.pressed == 1 && event.repeat == 0 {
                let text = unsafe { event.logical_key.text(32 * 1024) }.ok()?;
                return (!text.is_empty()).then(|| InputChange::Text(text.to_owned()));
            }
            let key = key.to_ascii_lowercase();
            let key = key
                .strip_prefix("arrow")
                .or_else(|| key.strip_prefix("key"))
                .or_else(|| key.strip_prefix("digit"))
                .or_else(|| key.strip_prefix("numpad"))
                .unwrap_or(&key);
            let key = match key {
                "shiftleft" | "shiftright" => "shift",
                "controlleft" | "controlright" => "ctrl",
                "altleft" | "altright" => "alt",
                _ => key,
            };
            use crysirror_core::service::extended_keys as extended;
            let extended = match key {
                "g" => extended::KEY_G,
                "k" => extended::KEY_K,
                "o" => extended::KEY_O,
                "p" => extended::KEY_P,
                "u" => extended::KEY_U,
                "x" => extended::KEY_X,
                "y" => extended::KEY_Y,
                "minus" | "subtract" => extended::MINUS,
                "equal" | "equals" | "add" => extended::PLUS,
                _ => 0,
            };
            if extended != 0 {
                return Some(InputChange::ExtendedKey(extended, event.pressed != 0));
            }
            buttons::NAMES.iter().find(|(name, _)| *name == key)?.1
        }
        _ => return None,
    };
    Some(InputChange::Button(bit, event.pressed != 0))
}

fn run(
    shared: &Shared,
    commands: Receiver<Command>,
    game: &std::path::Path,
    ready: &SyncSender<abi::SurfaceInfo>,
    options: Options,
    #[cfg(windows)] mut interop: Option<gpu_interop::Output>,
) -> anyhow::Result<()> {
    let font = if options.font_path.is_none() && options.simplified_chinese {
        Some(
            crysirror_launch::detect::simplified_chinese_system_font()
                .ok_or_else(|| anyhow::anyhow!("No installed Simplified Chinese system font"))?,
        )
    } else if options.font_path.is_none()
        && (options.nls.as_deref() == Some("gbk") || options.siglus_chs)
    {
        // GBK glyphs may be absent from a Japanese system face. Keep an
        // explicit game font authoritative and allow the normal fallback.
        crysirror_launch::detect::simplified_chinese_system_font()
    } else {
        options.font_path.clone()
    };
    let (mut player, _) = core::boot_headless_game(
        game,
        None,
        font,
        options.nls.as_deref(),
        options.state_base.as_deref(),
        |plan| options.configure(plan),
        || shared.services.is_cancelled(),
    )?;
    let gpu = Arc::new(pollster::block_on(async {
        #[cfg(windows)]
        if let Some(output) = interop.as_ref() {
            if let Some((_instance, adapter)) = output.host_adapter().await {
                match Gpu::request_adapter_for(adapter, options.rendering_path).await {
                    Ok(gpu) => return Ok(gpu),
                    Err(error) => eprintln!("CrySirror interop device unavailable: {error:#}"),
                }
            } else {
                eprintln!("CrySirror interop adapter unavailable");
            }
            interop = None;
        } else if std::env::var_os("SHINKI_INTEROP_TRACE").is_some() {
            eprintln!("CrySirror interop was not negotiated");
        }
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        Gpu::request_for(&instance, None, options.rendering_path).await
    })?);
    let mut renderer = Renderer::new(gpu, wgpu::TextureFormat::Rgba8UnormSrgb);
    renderer.set_rendering_path(options.rendering_path)?;
    player.rt().set_canvas_image_presenter(true);
    let mut realtime = core::RealtimeOutput::default();
    let result = catch_unwind(AssertUnwindSafe(|| {
        drive(
            shared,
            commands,
            ready,
            options,
            &mut player,
            &mut renderer,
            &mut realtime,
            #[cfg(windows)] &mut interop,
        )
    }));
    let drained = realtime.quiesce(&renderer);
    match result {
        Ok(result) => result.and(drained),
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

fn raster_extent(player: &mut core::Core, override_extent: Option<[u32; 2]>) -> [u32; 2] {
    override_extent.unwrap_or_else(|| {
        let rt = player.rt();
        let scale = rt.host.engine.ui.capture_scale.map_or(1, |(_, scale)| scale);
        rt.project.canvas.map(|dimension| dimension.saturating_mul(scale))
    })
}

fn drive(
    shared: &Shared,
    commands: Receiver<Command>,
    ready: &SyncSender<abi::SurfaceInfo>,
    mut options: Options,
    player: &mut core::Core,
    renderer: &mut Renderer,
    realtime: &mut core::RealtimeOutput,
    #[cfg(windows)] interop: &mut Option<gpu_interop::Output>,
) -> anyhow::Result<()> {
    player.rt().host.text_input.set_presenter_available(true);
    player.rt().host.text_input.focus(true);
    core::settle_vm_preparations(player.rt())?;
    let mut canvas = player.rt().project.canvas;
    let mut raster = raster_extent(player, options.raster);
    let surface = surface_info(canvas, raster);
    surface
        .validate()
        .map_err(|status| anyhow::anyhow!("invalid initial surface ({status})"))?;
    *shared.output.lock().unwrap() = Some(Output::new(surface));
    shared.text_target.store(
        options.window_input.is_some() && WindowInput::has_target(player),
        Ordering::Release,
    );
    ready.send(surface)?;

    let mut virtual_window = VirtualWindow::new(canvas);
    let mut input = InputFrame::default();
    let mut extended_keys = 0;
    let mut generation = 0u64;
    #[cfg(not(target_env = "ohos"))]
    let make_audio = crysirror_audio::pcm_output::PcmOutput::default;
    #[cfg(target_env = "ohos")]
    let make_audio = || crysirror_audio::pcm_output::PcmOutput::with_backend(crate::ohos_audio::Backend);
    let mut audio = (!options.null_audio).then(|| Audio(make_audio()));
    let mut audio_epoch = player.rt().restored;
    let start = Instant::now();
    let interval = Duration::from_nanos(16_666_667);
    let mut deadline = start;
    let mut last_tick = None;
    let mut replay_clock = ReplayClock::default();
    let mut pacer = FramePacer::default();
    let mut needs_frame = false;
    'session: while !shared.services.is_cancelled() {
        let now = Instant::now();
        if let Some(update) = shared.presentation.take_pacing() {
            update.apply(&mut pacer);
        }
        if let Some(extent) = shared.presentation.take_extent() {
            options.raster = Some([extent.width, extent.height]);
            raster = raster_extent(player, options.raster);
            needs_frame = true;
        }
        if now >= deadline {
            let elapsed_ms = last_tick.replace(now).map_or(0, |previous| {
                now.duration_since(previous).as_millis().min(100) as u64
            });
            deadline = now + interval;
            for _ in 0..options.steps_per_frame {
                if shared.services.is_cancelled() {
                    break 'session;
                }
                let runtime = player.rt();
                virtual_window.begin_tick(runtime);
                let position = [input.pointer_x, input.pointer_y];
                if runtime.host.pointer_activity.is_none()
                    || runtime.host.pointer_observation.position != Some(position)
                {
                    runtime.host.note_pointer_activity()?;
                }
                runtime.host.pointer_observation = crysirror_core::service::PointerObservation {
                    position: Some(position),
                    inside: Some(
                        input.pointer_x >= 0
                            && input.pointer_y >= 0
                            && input.pointer_x < canvas[0] as i32
                            && input.pointer_y < canvas[1] as i32,
                    ),
                };
                runtime
                    .host
                    .publish_input_sources(crysirror_core::service::InputSourcesFrame {
                        keyboard_pointer: input,
                        controller_backend: false,
                        controllers: Vec::new(),
                        extended_keys,
                    })?;
                let delta = if options.steps_per_frame == 1 {
                    elapsed_ms
                } else {
                    replay_clock.advance()
                };
                player.tick(delta, input)?;
                input.buttons_pressed = 0;
                let epoch = player.rt().restored;
                if let Some(captions) = options.captions.as_mut() {
                    captions.observe(epoch, &player.rt().host.scene);
                }
                let pcm = player.take_pcm_output()?;
                if let Some(Audio(audio)) = &mut audio {
                    if epoch != audio_epoch {
                        audio.reset();
                        audio_epoch = epoch;
                    }
                    audio.submit(&pcm)?;
                }
                core::materialize_canvases(renderer, player.rt())?;
                let logical = player.rt().project.canvas;
                if canvas != logical {
                    virtual_window.canvas_changed(logical);
                    canvas = logical;
                }
            }
            raster = raster_extent(player, options.raster);
            needs_frame = true;
            shared.text_target.store(
                options.window_input.is_some() && WindowInput::has_target(player),
                Ordering::Release,
            );
        }
        #[cfg(windows)]
        if needs_frame && pacer.delay(Instant::now()).is_zero()
            && let Some(out)=interop.as_mut().filter(|o|o.active()) {
            let info=surface_info(canvas,raster);
            info.validate().map_err(|e|anyhow::anyhow!("invalid interop extent ({e})"))?;
            let epoch={
                let output=shared.output.lock().unwrap();
                let old=output.as_ref().expect("output initialized");
                let changed=old.info.logical!=info.logical||old.info.raster!=info.raster;
                old.epoch.checked_add(u64::from(changed)).ok_or_else(||anyhow::anyhow!("output epoch exhausted"))?
            };
            let next=generation.checked_add(1).ok_or_else(||anyhow::anyhow!("frame generation exhausted"))?;
            if let Some(target)=out.acquire(&renderer.gpu.device,&renderer.gpu.queue,canvas.into(),raster.into(),epoch,next){
                realtime.render_to_target(renderer,player.rt(),crysirror_wgpu::RenderTarget{view:&target.view,size:raster})?;
                let mut output=shared.output.lock().unwrap();
                if out.present(target){
                    let state=output.as_mut().expect("output initialized");
                    state.epoch=epoch;
                    state.info=info;
                    state.frame=None;
                    generation=next;
                }
                pacer.rendered(Instant::now());
                needs_frame=false;
            }
        }
        if needs_frame && pacer.delay(Instant::now()).is_zero()
            && realtime.try_render(renderer, player.rt(), raster)?
        {
            pacer.rendered(Instant::now());
            needs_frame = false;
        }
        // An older raster can finish after a resize or script canvas change.
        // Leave the prior visible frame intact until the new geometry arrives.
        if let Some(frame) = realtime.poll(renderer)?
            && frame.logical == canvas
            && frame.raster == raster
        {
            let info = surface_info(frame.logical, frame.raster);
            info.validate()
                .map_err(|status| anyhow::anyhow!("invalid rendered surface ({status})"))?;
            generation += 1;
            shared
                .output
                .lock()
                .unwrap()
                .as_mut()
                .expect("output initialized")
                .publish(
                    info,
                    Published {
                        generation,
                        timestamp_ns: u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX),
                        pixels: Arc::new(frame.pixels),
                    },
                )?;
        }

        let wait = deadline.saturating_duration_since(Instant::now());
        let render_delay = pacer.delay(Instant::now());
        let wait = if needs_frame && !render_delay.is_zero() {
            wait.min(render_delay)
        } else {
            wait
        };
        let wait = if realtime.has_pending() {
            wait.min(Duration::from_millis(2))
        } else {
            wait
        };
        match commands.recv_timeout(wait) {
            Ok(Command::Input(changes)) => {
                for change in changes {
                    match change {
                        InputChange::Pointer(x, y) => {
                            input.pointer_x = x;
                            input.pointer_y = y;
                        }
                        InputChange::Button(bit, true) => {
                            input.buttons_pressed |= bit & !input.buttons_down;
                            input.buttons_down |= bit;
                        }
                        InputChange::Button(bit, false) => input.buttons_down &= !bit,
                        InputChange::ExtendedKey(bit, true) => extended_keys |= bit,
                        InputChange::ExtendedKey(bit, false) => extended_keys &= !bit,
                        InputChange::Pulse(bit) => input.buttons_pressed |= bit,
                        InputChange::Text(text) => core::commit_text(player.rt(), &text)?,
                    }
                }
            }
            Ok(Command::TextInput) => {
                let window = options.window_input.as_mut().expect("checked by control");
                let response = window.request(player, &shared.services);
                if let Err(error) = response {
                    match error.downcast_ref::<TextInputError>() {
                        Some(cause) => crate::native::report_text_input_failure(cause),
                        None => return Err(error),
                    }
                }
                let now = Instant::now();
                last_tick = Some(now);
                deadline = now;
                shared.text_target.store(WindowInput::has_target(player), Ordering::Release);
            }
            Ok(Command::Wake) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    Ok(())
}

pub(super) fn check_cancelled(services: &ServiceContext) -> Result<(), Failure> {
    if services.is_cancelled() {
        return Err(cancelled());
    }
    Ok(())
}

fn cancelled() -> Failure {
    Failure::new(
        abi::CANCELLED,
        "CRYSIRROR_CANCELLED",
        "CrySirror session cancelled",
    )
}

fn worker_failure() -> Failure {
    Failure::new(abi::PANICKED, "CRYSIRROR_WORKER", "CrySirror worker failed")
}

#[cfg(test)]
#[test]
fn resized_output_keeps_prior_cpu_lease_valid() {
    let services = Session::services(
        3,
        abi::CancellationService {
            context: ptr::null_mut(),
            is_cancelled: None,
        },
        None,
    );
    let shared = Shared::new(services);
    let first_info = surface_info([2, 2], [2, 2]);
    let mut output = Output::new(first_info);
    let frame = |generation, bytes| Published {
        generation,
        timestamp_ns: generation,
        pixels: Arc::new(vec![0; bytes]),
    };
    output.publish(first_info, frame(1, 16)).unwrap();
    *shared.output.lock().unwrap() = Some(output);
    let first = shared.frame(abi::FrameIdentity::default()).unwrap();
    first.validate_cpu(3).unwrap();
    shared
        .output
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .publish(surface_info([2, 2], [4, 4]), frame(2, 64))
        .unwrap();
    let second = shared.frame(first.identity).unwrap();
    second.validate_cpu(3).unwrap();
    assert_ne!(first.identity.output_epoch, second.identity.output_epoch);
    assert_eq!(
        (second.info.logical.width, second.info.raster.width),
        (2, 4)
    );
    assert_eq!((first.cpu.pixels.len, second.cpu.pixels.len), (16, 64));
    unsafe {
        first.cpu.release.unwrap()(first.cpu.owner);
        second.cpu.release.unwrap()(second.cpu.owner);
    }
}

#[cfg(test)]
#[test]
fn pointer_uses_the_rendered_content_of_a_letterboxed_surface() {
    let output = Output::new(surface_info([640, 360], [640, 480]));
    let mut event = abi::InputEvent {
        kind: abi::INPUT_POINTER_MOVE,
        pressed: 0,
        repeat: 0,
        button: 0,
        physical_key: abi::Bytes::EMPTY,
        logical_key: abi::Bytes::EMPTY,
        x: 320.0,
        y: 240.0,
        displayed: abi::FrameIdentity { output_epoch: output.epoch, ..Default::default() },
        window: abi::WindowState {
            drawable_width: 640,
            drawable_height: 480,
            scale_factor: 1.0,
            focused: 1,
            suspended: 0,
        },
    };
    assert!(matches!(output.pointer(&event), Some(InputChange::Pointer(320, 180))));
    event.y = 30.0;
    assert!(matches!(output.pointer(&event), Some(InputChange::Pointer(-1, -1))));
    event.displayed.output_epoch += 1;
    assert!(output.pointer(&event).is_none());
}

#[cfg(test)]
#[test]
fn replay_clock_can_batch_without_dropping_simulated_time() {
    let mut clock = ReplayClock::default();
    let total: u64 = (0..600).map(|_| clock.advance()).sum();
    assert_eq!(total, 10_000);
}
