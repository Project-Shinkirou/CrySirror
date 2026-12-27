// SPDX-License-Identifier: MPL-2.0
//! Full runtime session ownership and immutable host products.
mod editbox;

use crate::native_vm::{
    host::{SiglusHost, SiglusHostConfig},
    render::Renderer,
    runtime::{
        input::{VmKey, VmMouseButton},
        native_ui::{NativeMessageBoxRequest, NativeUiBackend},
    },
};
use anyhow::{Context, Result, bail, ensure};
use crysirror_core::{
    Error,
    path::{Mount, VfsPath},
    service::{
        DesktopRequest, DesktopRequestJob, DesktopRequestState, DesktopResponse, EngineQuery,
        HostServices, InputFrame, buttons, extended_keys,
    },
    state::{ClientId, Color, Command, Rect, Sprite, Visual, VisualNode},
    vm::{VmAdapter, VmYield},
};
use crysirror_runtime::{AdapterRegistry, model::ClientSpec, runtime::VmFactory};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
};
// Desktop virtual keys are unambiguous. The mobile character bridge also
// accepts lowercase ASCII, which overlaps Windows F1 through F11.
const KEY_CODES: &[(u64, VmKey)] = &[
    (buttons::ENTER, VmKey::Enter),
    (buttons::SPACE, VmKey::Space),
    (buttons::LEFT, VmKey::ArrowLeft),
    (buttons::RIGHT, VmKey::ArrowRight),
    (buttons::UP, VmKey::ArrowUp),
    (buttons::DOWN, VmKey::ArrowDown),
    (buttons::TAB, VmKey::Tab),
    (buttons::SHIFT, VmKey::Shift),
    (buttons::CTRL, VmKey::Control),
    (buttons::ALT, VmKey::Alt),
    (buttons::ESCAPE, VmKey::Escape),
    (buttons::BACKSPACE, VmKey::Backspace),
    (buttons::HOME, VmKey::Home),
    (buttons::END, VmKey::End),
    (buttons::PAGE_UP, VmKey::PageUp),
    (buttons::PAGE_DOWN, VmKey::PageDown),
    (buttons::INSERT, VmKey::Insert),
    (buttons::DELETE, VmKey::Delete),
    (buttons::KEY_A, VmKey::Letter('A')),
    (buttons::KEY_B, VmKey::Letter('B')),
    (buttons::KEY_C, VmKey::Letter('C')),
    (buttons::KEY_D, VmKey::Letter('D')),
    (buttons::KEY_E, VmKey::Letter('E')),
    (buttons::KEY_F, VmKey::Letter('F')),
    (buttons::KEY_H, VmKey::Letter('H')),
    (buttons::KEY_I, VmKey::Letter('I')),
    (buttons::KEY_J, VmKey::Letter('J')),
    (buttons::KEY_L, VmKey::Letter('L')),
    (buttons::KEY_M, VmKey::Letter('M')),
    (buttons::KEY_N, VmKey::Letter('N')),
    (buttons::KEY_Q, VmKey::Letter('Q')),
    (buttons::KEY_R, VmKey::Letter('R')),
    (buttons::KEY_S, VmKey::Letter('S')),
    (buttons::KEY_T, VmKey::Letter('T')),
    (buttons::KEY_V, VmKey::Letter('V')),
    (buttons::KEY_W, VmKey::Letter('W')),
    (buttons::KEY_Z, VmKey::Letter('Z')),
    (buttons::KEY_0, VmKey::Digit(0)),
    (buttons::KEY_1, VmKey::Digit(1)),
    (buttons::KEY_2, VmKey::Digit(2)),
    (buttons::KEY_3, VmKey::Digit(3)),
    (buttons::KEY_4, VmKey::Digit(4)),
    (buttons::KEY_5, VmKey::Digit(5)),
    (buttons::KEY_6, VmKey::Digit(6)),
    (buttons::KEY_7, VmKey::Digit(7)),
    (buttons::KEY_8, VmKey::Digit(8)),
    (buttons::KEY_9, VmKey::Digit(9)),
    (buttons::F1, VmKey::F(1)),
    (buttons::F2, VmKey::F(2)),
    (buttons::F3, VmKey::F(3)),
    (buttons::F4, VmKey::F(4)),
    (buttons::F5, VmKey::F(5)),
    (buttons::F6, VmKey::F(6)),
    (buttons::F7, VmKey::F(7)),
    (buttons::F8, VmKey::F(8)),
    (buttons::F9, VmKey::F(9)),
    (buttons::F10, VmKey::F(10)),
    (buttons::F11, VmKey::F(11)),
    (buttons::F12, VmKey::F(12)),
];
const EXTRA_KEYS: &[(u64, VmKey)] = &[
    (extended_keys::KEY_G, VmKey::Letter('G')),
    (extended_keys::KEY_K, VmKey::Letter('K')),
    (extended_keys::KEY_O, VmKey::Letter('O')),
    (extended_keys::KEY_P, VmKey::Letter('P')),
    (extended_keys::KEY_U, VmKey::Letter('U')),
    (extended_keys::KEY_X, VmKey::Letter('X')),
    (extended_keys::KEY_Y, VmKey::Letter('Y')),
    (extended_keys::PLUS, VmKey::Plus),
    (extended_keys::MINUS, VmKey::Minus),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sample {
    frame: InputFrame,
    extended: u64,
}

const FRAME: u32 = 0x5100_0000;
const DIALOG: u32 = FRAME + 1;
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
/// Host-injected configuration for the integrated Siglus runtime.
pub struct Config {
    #[serde(default)]
    pub remote_root: Option<String>,
    pub resource_root: PathBuf,
    pub user_root: PathBuf,
    #[serde(default = "scene_default")]
    pub scene: String,
    #[serde(default = "game_default")]
    pub gameexe: String,
    #[serde(default)]
    pub key_file: Option<String>,
    #[serde(default)]
    pub font_file: Option<PathBuf>,
    #[serde(default)]
    pub font_face_index: u32,
    #[serde(default)]
    pub font: Option<String>,
}
fn scene_default() -> String {
    "Scene.pck".into()
}
fn game_default() -> String {
    "Gameexe.dat".into()
}
struct Factory;
impl VmFactory for Factory {
    fn create(&self, client: ClientId, spec: &ClientSpec) -> Result<Box<dyn VmAdapter>> {
        ensure!(
            spec.program.is_empty(),
            "Siglus integrated runtime executes native scenes"
        );
        let config: Config = serde_json::from_value(spec.config.clone())?;
        ensure!(
            config.resource_root.is_absolute() && config.user_root.is_absolute(),
            "Siglus requires host-owned resource/save roots"
        );
        for name in [&config.scene, &config.gameexe] {
            VfsPath::new(Mount::Asset, name)?;
        }
        Ok(Box::new(IntegratedVm::new(client, config)?))
    }
}
/// Install the host-owned resource/save/font scope on this thread. Localized
/// pairs use the supplied configuration. Shared by desktop and console hosts.
pub(crate) fn install_scope_with(
    config: &Config,
    root: &std::path::Path,
    system_font: Option<&'static [u8]>,
    save_storage: Option<Arc<dyn crysirror_core::service::ClientStorage>>,
) -> Result<()> {
    ensure!(crate::native_vm::resource::fs::metadata(root)?.is_dir(), "Siglus resource root");
    // Compare canonical forms on both sides: the platform's canonical spelling
    // can differ from the host-supplied root (Vita `ux0:data` vs `ux0:/data`).
    let canonical = |p: &std::path::Path| crate::native_vm::resource::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let root = canonical(root);
    let user_root = canonical(&config.user_root);
    let read = |name: &str, limit: u64| -> Result<Vec<u8>> {
        let path = crate::native_vm::resource::fs::canonicalize(root.join(name))?;
        ensure!(path.starts_with(&root), "Siglus bootstrap path escapes root");
        ensure!(
            crate::native_vm::resource::fs::metadata(&path)?.len() <= limit,
            "Siglus bootstrap size budget"
        );
        Ok(crate::native_vm::resource::fs::read(path)?)
    };
    let material = if let Some(key) = &config.key_file {
        crate::key_toml::parse_key_toml(std::str::from_utf8(&read(key, 65536)?)?)?
    } else {
        Default::default()
    };
    let localized = crysirror_translation::siglus::LOCALIZED_PAIRS.into_iter()
        .find(|(scene, game)| config.scene.eq_ignore_ascii_case(scene)
            || config.gameexe.eq_ignore_ascii_case(game));
    if let Some((scene, game)) = localized {
        ensure!(config.scene.eq_ignore_ascii_case(scene) && config.gameexe.eq_ignore_ascii_case(game),
            "Siglus scene and Gameexe languages differ");
    }
    let game_bytes = read(&config.gameexe, 16 * 1024 * 1024)?;
    // Translation applies to playback only. Bootstrap still reads the original pack.
    let packs = crate::native_vm::resource::scene_packs(&root, &root.join(&config.scene))?;
    let base = packs.base.strip_prefix(&root)?.to_str().context("Siglus scene name")?;
    let material = if localized.is_some() {
        let scene = crate::native_vm::resource::fs::canonicalize(&packs.base)?;
        ensure!(scene.starts_with(&root), "Siglus scene pack escapes root");
        crysirror_translation::siglus::validate_localized(
            crate::native_vm::resource::fs::File::open(scene)?,
            &game_bytes,
            material.exe_key16.is_some(),
        )?;
        let mut material = material;
        crate::decode_material::apply_defaults(&mut material);
        material
    } else {
        let scene_bytes = read(base, crysirror_translation::siglus::MAX_BYTES as u64)?;
        crate::decode_material::resolve(&game_bytes, &scene_bytes, material)?
    };
    crate::host_scope::install(crate::host_scope::Scope {
        chinese_resources: config.scene.eq_ignore_ascii_case("Scene.chs")
            && config.gameexe.eq_ignore_ascii_case("Gameexe.chs"),
        resource_root: root.clone(),
        localized: localized.map(|_| (packs.base, root.join(&config.gameexe))),
        user_root,
        save_storage,
        font: config.font_file.as_deref().map(canonical),
        font_face_index: config.font_face_index,
        material,
        system_font,
    });
    Ok(())
}
pub fn register(registry: &mut AdapterRegistry) -> Result<()> {
    registry.register("siglus", Arc::new(Factory))
}
enum Control {
    Tick {
        now: u64,
        inputs: Vec<Sample>,
        text: Option<editbox::Update>,
        focused: bool,
        cancel_input: bool,
    },
    Dialog {
        request: u64,
        value: i64,
    },
    Stop,
}
struct Product {
    copy: Option<String>,
    editbox: Option<editbox::Target>,
    frame: Option<crate::native_vm::assets::RgbaImage>,
    pcm: Vec<[f32; 2]>,
    requests: Vec<NativeMessageBoxRequest>,
    halted: bool,
    diagnostic: String,
}
enum Output {
    Ready([u32; 2]),
    Frame(Product),
    Failed(String),
}
struct Ui(Arc<Mutex<VecDeque<NativeMessageBoxRequest>>>);
impl NativeUiBackend for Ui {
    fn show_system_messagebox(&self, request: NativeMessageBoxRequest) {
        let mut queue = self.0.lock().expect("Siglus host UI queue poisoned");
        assert!(queue.len() < 16, "Siglus host UI queue budget");
        queue.push_back(request);
    }
}
struct Worker {
    storage: Option<mpsc::SyncSender<Arc<dyn crysirror_core::service::ClientStorage>>>,
    commands: mpsc::SyncSender<Control>,
    output: mpsc::Receiver<Output>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Worker {
    fn new(config: Config) -> Result<Self> {
        let (storage, storage_rx) = mpsc::sync_channel::<Arc<dyn crysirror_core::service::ClientStorage>>(1);
        let (commands, incoming) = mpsc::sync_channel(2);
        let (outgoing, output) = mpsc::sync_channel(2);
        let thread = std::thread::Builder::new()
            .name("crysirror-siglus-session".into())
            .spawn(move || {
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {
                        let storage=storage_rx.recv().context("resource capability disconnected")?;
                        #[cfg(any(feature="nfs",feature="smb"))]
                        let _mount=if let Some(prefix)=&config.remote_root {
                            Some(game_network::fs::Mount::from_directory(game_network::Directory::from_client_storage(storage.clone(),prefix)?,&config.user_root)?)
                        } else {None};
                        #[cfg(not(any(feature="nfs",feature="smb")))]
                        ensure!(config.remote_root.is_none(),"enable this adapter's nfs or smb feature for remote resources");
                        #[cfg(any(feature="nfs",feature="smb"))]
                        let root=if let Some(mount)=&_mount {mount.path().to_path_buf()}else{config.resource_root.canonicalize()?};
                        #[cfg(not(any(feature="nfs",feature="smb")))]
                        let root=config.resource_root.canonicalize()?;
                        install_scope_with(&config, &root, None, Some(storage))?;
                        let native = SiglusHostConfig::new(root);
                        let (w, h) = SiglusHost::resolve_initial_size(&native);
                        // Console hosts drive this runtime through its native
                        // GXM/deko3d presenter (switch_host / Vita player),
                        // not through a CPU readback of an offscreen frame.
                        #[cfg(any(target_os = "horizon", target_os = "vita"))]
                        let renderer: Renderer = bail!("console hosts present integrated Siglus natively; the offscreen session is desktop-only");
                        #[cfg(not(any(target_os = "horizon", target_os = "vita")))]
                        let renderer = pollster::block_on(Renderer::new_offscreen(w, h))?;
                        let mut session = SiglusHost::new_with_renderer_sync(native, renderer)?;
                        let ui = Arc::new(Mutex::new(VecDeque::new()));
                        session.install_host_ui(Arc::new(Ui(ui.clone())));
                        outgoing
                            .send(Output::Ready([w, h]))
                            .map_err(|_| anyhow::anyhow!("Siglus owner disconnected"))?;
                        let mut previous_extended = 0;
                        let (mut previous, mut pointer, mut last_time) = (0u64, None, None);
                        let mut global = Some(session.persist_global_if_changed(None));
                        while let Ok(control) = incoming.recv() {
                            match control {
                                Control::Stop => break,
                                Control::Dialog { request, value } => {
                                    session.submit_native_messagebox_result(request, value)
                                }
                                Control::Tick {
                                    now,
                                    inputs,
                                    text,
                                    focused,
                                    cancel_input,
                                } => {
                                    if cancel_input {
                                        previous = 0;
                                        previous_extended = 0;
                                        pointer = None;
                                        session.cancel_host_input();
                                    }
                                    session.host_focus(focused);
                                    if let Some(update) = text {
                                        update.apply(&mut session);
                                    }
                                    let mut copy = None;
                                    for Sample { frame: input, extended } in inputs {
                                        let down = input.buttons_down as u64;
                                        let pressed =
                                            input.buttons_pressed as u64 | (down & !previous);
                                        let released = previous & !down;
                                        for &(bit, key) in KEY_CODES {
                                            if pressed & bit != 0 {
                                                session.key_down(key);
                                            }
                                            if released & bit != 0 {
                                                session.key_up(key);
                                            }
                                        }
                                        let changed = extended ^ previous_extended;
                                        for &(bit, key) in EXTRA_KEYS {
                                            if changed & bit != 0 {
                                                if extended & bit != 0 {
                                                    session.key_down(key);
                                                } else {
                                                    session.key_up(key);
                                                }
                                            }
                                        }
                                        previous_extended = extended;
                                        if pointer != Some([input.pointer_x, input.pointer_y]) {
                                            session.mouse_move(
                                                input.pointer_x as f64,
                                                input.pointer_y as f64,
                                            );
                                            pointer = Some([input.pointer_x, input.pointer_y]);
                                        }
                                        if focused && changed & extended & extended_keys::KEY_P != 0 {
                                            if let Some(text) = session.host_message_copy() {
                                                copy = Some(text);
                                            }
                                        }
                                        for (bit, button) in [
                                            (buttons::MOUSE_LEFT, VmMouseButton::Left),
                                            (buttons::MOUSE_RIGHT, VmMouseButton::Right),
                                            (buttons::MOUSE_MIDDLE, VmMouseButton::Middle),
                                        ] {
                                            if pressed & bit != 0 {
                                                session.mouse_down(button);
                                            }
                                            if released & bit != 0 {
                                                session.mouse_up(button);
                                            }
                                        }
                                        if pressed & buttons::WHEEL_UP != 0 {
                                            session.mouse_wheel(120);
                                        }
                                        if pressed & buttons::WHEEL_DOWN != 0 {
                                            session.mouse_wheel(-120);
                                        }
                                        // A press/release within one host sample still needs
                                        // a native release on the next sample.
                                        previous = down | pressed;
                                    }
                                    let dt = last_time
                                        .map(|last: u64| now.saturating_sub(last))
                                        .unwrap_or(0)
                                        .min(1000);
                                    last_time = Some(now);
                                    let halted = session.step(dt as u32)?;
                                    global = Some(session.persist_global_if_changed(global));
                                    #[cfg(not(any(target_os = "horizon", target_os = "vita")))]
                                    let frame = session.renderer_mut().take_host_frame();
                                    #[cfg(any(target_os = "horizon", target_os = "vita"))]
                                    let frame = None;
                                    let pcm = session.render_host_pcm(dt as usize * 48)?;
                                    let requests = ui
                                        .lock()
                                        .map_err(|_| anyhow::anyhow!("Siglus UI queue poisoned"))?
                                        .drain(..)
                                        .collect();
                                    outgoing
                                        .send(Output::Frame(Product {
                                            copy,
                                            editbox: editbox::Target::current(&session),
                                            frame,
                                            pcm,
                                            requests,
                                            halted,
                                            diagnostic: session.host_diagnostics(),
                                        }))
                                        .map_err(|_| {
                                            anyhow::anyhow!("Siglus owner disconnected")
                                        })?;
                                }
                            }
                        }
                        Ok(())
                    }));
                let error = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(format!("{e:#}")),
                    Err(_) => Some("Siglus session panicked".into()),
                };
                if let Some(error) = error {
                    let _ = outgoing.send(Output::Failed(error));
                }
            })?;
        Ok(Self {
            storage: Some(storage),
            commands,
            output,
            thread: Some(thread),
        })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.commands.try_send(Control::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = std::thread::Builder::new().name("siglus-retire".into()).spawn(move || { let _ = thread.join(); });
        }
    }
}
#[derive(Default)]
struct PendingInput {
    frames: Vec<Sample>,
    last: Option<(u64, Sample)>,
    cancel_input: bool,
    held: u64,
    held_extended: u64,
}

impl PendingInput {
    fn take_tick(&mut self, now: u64, focused: bool, text: Option<editbox::Update>) -> Control {
        Control::Tick {
            now,
            inputs: std::mem::take(&mut self.frames),
            text,
            focused,
            cancel_input: std::mem::take(&mut self.cancel_input),
        }
    }

    fn sample(
        &mut self,
        now: u64,
        mut input: InputFrame,
        extended: u64,
        focused: bool,
        modal: bool,
    ) -> Result<()> {
        if !focused || modal {
            // An entire deactivate/reactivate pair may occur while a render
            // is outstanding. Keep cancellation until the next worker tick.
            if let Some((_, previous)) = self.last.take() {
                self.cancel_input = true;
                self.held |= previous.frame.buttons_down;
            }
            self.held |= input.buttons_down;
            // The shared UI may have masked all supplemental keys. Their
            // source only supplies held bits, so re-arm each after release.
            self.held_extended = u64::MAX;
            self.frames.clear();
            return Ok(());
        }
        // A held dialog key or an old press across focus loss must not
        // become a new decision. A fresh explicit press is independent.
        self.held &= input.buttons_down & !input.buttons_pressed;
        input.buttons_down &= !self.held;
        self.held_extended &= extended;
        let input = Sample {
            frame: input,
            extended: extended & !self.held_extended,
        };
        let sample = (now, input);
        if self.last != Some(sample) {
            self.last = Some(sample);
            if input.frame.buttons_pressed != 0 || self.frames.last() != Some(&input) {
                ensure!(self.frames.len() < 4096, "Siglus pending input budget");
                self.frames.push(input);
            }
        }
        Ok(())
    }
}

/// Serialize OS writes so a slow request cannot overwrite a later copy.
/// Repeated presses while a job runs keep only the most recent message.
#[derive(Default)]
struct MessageCopy {
    job: Option<Box<dyn DesktopRequestJob>>,
    queued: Option<String>,
}

impl MessageCopy {
    fn poll(&mut self, host: &mut dyn HostServices, client: ClientId) {
        if let Some(job) = self.job.as_mut() {
            match job.poll() {
                Ok(DesktopRequestState::Pending) => return,
                Ok(DesktopRequestState::Ready(DesktopResponse::ClipboardWritten)) => {}
                Ok(_) => log::warn!("Unexpected Siglus clipboard response"),
                Err(error) => log::warn!("Siglus message copy failed: {error}"),
            }
            self.job = None;
        }
        if let Some(text) = self.queued.take() {
            match host.begin_desktop_request(client, DesktopRequest::ClipboardWrite { text }) {
                Ok(job) => self.job = Some(job),
                Err(error) => log::warn!("Siglus message copy unavailable: {error}"),
            }
        }
    }
}

struct IntegratedVm {
    copy: MessageCopy,
    client: ClientId,
    worker: Worker,
    ready: bool,
    pending: bool,
    halted: bool,
    size: [u32; 2],
    input: PendingInput,
    editbox: Option<editbox::Target>,
    text_session: Option<editbox::Session>,
    diagnostic: String,
    dialog: Option<NativeMessageBoxRequest>,
    requests: VecDeque<NativeMessageBoxRequest>,
    font: String,
}
impl IntegratedVm {
    fn new(client: ClientId, config: Config) -> Result<Self> {
        let font = config.font.clone().unwrap_or_else(|| "default".into());
        Ok(Self {
            client,
            worker: Worker::new(config)?,
            copy: MessageCopy::default(),
            ready: false,
            pending: false,
            halted: false,
            size: [1, 1],
            input: PendingInput::default(),
            editbox: None,
            text_session: None,
            diagnostic: String::new(),
            dialog: None,
            requests: VecDeque::new(),
            font,
        })
    }
    fn submit(&self, host: &mut dyn HostServices, value: Value) -> Result<()> {
        host.submit_engine(self.client, 1, &serde_json::to_vec(&value)?)?;
        Ok(())
    }
    fn poll(&mut self, host: &mut dyn HostServices) -> Result<()> {
        loop {
            match self.worker.output.try_recv() {
                Ok(Output::Ready(size)) => {
                    self.ready = true;
                    self.size = size;
                }
                Ok(Output::Failed(error)) => bail!("{error}"),
                Ok(Output::Frame(product)) => {
                    self.pending = false;
                    if product.copy.is_some() {
                        self.copy.queued = product.copy;
                    }
                    self.halted = product.halted;
                    self.editbox = product.editbox;
                    self.diagnostic = product.diagnostic;
                    self.requests.extend(product.requests);
                    if let Some(frame) = product.frame {
                        self.size = [frame.width, frame.height];
                        let asset = host.present_surface(
                            self.client,
                            FRAME,
                            frame.width,
                            frame.height,
                            &frame.rgba,
                        )?;
                        host.submit(
                            self.client,
                            &[Command::PutVisual {
                                id: FRAME,
                                node: VisualNode {
                                    z: 0,
                                    visual: Visual::Sprite(Sprite {
                                        asset,
                                        bounds: Rect {
                                            x: 0,
                                            y: 0,
                                            width: frame.width,
                                            height: frame.height,
                                        },
                                        tint: Color([255; 4]),
                                    }),
                                },
                            }],
                        )?;
                    }
                    if !product.pcm.is_empty() {
                        host.submit_pcm(self.client, 48000, &product.pcm)?;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) if self.halted => break,
                Err(_) => bail!("Siglus session disconnected"),
            }
        }
        Ok(())
    }
    fn ui(&mut self, host: &mut dyn HostServices) -> Result<()> {
        if let Some(dialog) = self.dialog.as_ref() {
            // Modal widgets own the raw InputFrame. Consume only this
            // dialog's retained edges, including a press and a release
            // delivered between two script worker completions.
            let events: Vec<Value> = serde_json::from_slice(&host.query_engine(
                self.client,
                EngineQuery::UiSubtreeEvents(DIALOG),
            )?)?;
            let mut choice = None;
            let mut cancel = false;
            for event in events {
                match event["kind"].as_str() {
                    Some("activate") => {
                        choice = event["widget"]["id"].as_u64()
                            .and_then(|id| id.checked_sub(u64::from(DIALOG + 10)))
                            .and_then(|index| dialog.buttons.get(index as usize));
                    }
                    Some("escape") => {
                        self.input.held |= buttons::ESCAPE;
                        cancel = true;
                    }
                    Some("right_click") => {
                        self.input.held |= buttons::MOUSE_RIGHT;
                        cancel = true;
                    }
                    Some("enter") => self.input.held |= buttons::ENTER,
                    Some("space") => self.input.held |= buttons::SPACE,
                    _ => {}
                }
            }
            // As in SystemMessageBoxModalState::cancel_value, cancellation
            // selects the last button, including a single-button notice.
            if let Some(button) = if cancel { dialog.buttons.last() } else { choice } {
                self.worker.commands.try_send(Control::Dialog {
                    request: dialog.request_id,
                    value: button.value,
                }).context("Siglus dialog reply")?;
                self.submit(host, json!({"ui":[{"op":"remove","id":DIALOG}]}))?;
                self.dialog = None;
            }
        }
        if self.dialog.is_none() {
            if let Some(request) = self.requests.pop_front() {
                ensure!((1..=16).contains(&request.buttons.len()), "Siglus dialog button count");
                // Use original canvas coordinates for both paint and input.
                // Shrink the panel and button row on low-resolution canvases.
                let [width, height] = self.size;
                let w = (width - 2 * (width / 32).min(24)).min(800);
                let h = (height - 2 * (height / 12).min(32)).min(320);
                let x = (width - w) / 2;
                let y = ((height - h) / 2).min(32);
                let inset = (w / 24).min(16);
                let inner = w - 2 * inset;
                let count = request.buttons.len() as u32;
                let gap = (inner / (3 * count)).min(8);
                let button_width = ((inner - gap * (count - 1)) / count).min(112);
                let button_height = (h / 5).min(40);
                let button_y = h - button_height - (h / 12).min(20);
                let title_y = (h / 16).min(12);
                let body_y = (h / 5).min(64);
                let body_height = (button_y - body_y).saturating_sub(title_y).min(160);
                let text_size = (button_width / 5).clamp(8, 18);
                let mut ui = vec![
                    json!({"op":"put","widget":{"id":DIALOG,"rect":[0,0,self.size[0],self.size[1]],"modal":true,"color":[0,0,0,160],"z":2147479000,
                        "keyboard_focusable":false,"key_event_scope":true,"key_events":[
                            {"buttons":buttons::ESCAPE,"event":"escape"},
                            {"buttons":buttons::MOUSE_RIGHT,"event":"right_click"},
                            {"buttons":buttons::ENTER,"event":"enter"},
                            {"buttons":buttons::SPACE,"event":"space"}
                        ]}}),
                    json!({"op":"put","widget":{"id":DIALOG+1,"parent":DIALOG,"rect":[x,y,w,h],"color":[36,36,44,255],"keyboard_focusable":false}}),
                    json!({"op":"put","widget":{"id":DIALOG+2,"parent":DIALOG+1,"kind":"label","rect":[inset,title_y,inner,(body_y-title_y).min(48)],"font":self.font,"text":request.title}}),
                    json!({"op":"put","widget":{"id":DIALOG+3,"parent":DIALOG+1,"kind":"label","rect":[inset,body_y,inner,body_height],"font":self.font,"text":request.message}}),
                ];
                for (i, button) in request.buttons.iter().enumerate() {
                    let button_x = inset + i as u32 * (button_width + gap);
                    ui.push(json!({"op":"put","widget":{
                        "id":DIALOG+10+i as u32,"parent":DIALOG+1,"kind":"button",
                        "rect":[button_x,button_y,button_width,button_height],
                        "font":self.font,"text":button.label,"text_size":text_size
                    }}));
                }
                self.submit(host, json!({"ui":ui}))?;
                self.dialog = Some(request);
            }
        }
        Ok(())
    }
}
impl VmAdapter for IntegratedVm {
    fn engine_id(&self) -> &'static str {
        "siglus"
    }
    fn snapshot_schema(&self) -> u32 {
        1
    }
    fn preparation_pending(&self) -> bool {
        !self.ready
    }
    fn step(
        &mut self,
        host: &mut dyn HostServices,
        input: InputFrame,
        _budget: u32,
    ) -> crysirror_core::Result<VmYield> {
        let mut run = || -> Result<VmYield> {
            if let Some(sender)=self.worker.storage.take(){sender.try_send(host.storage(self.client)?).map_err(|_|anyhow::anyhow!("resource capability delivery failed"))?;}
            let was_ready = self.ready;
            self.poll(host)?;
            self.copy.poll(host, self.client);
            let was_modal = self.dialog.is_some();
            self.ui(host)?;
            let focused = host.window_focused(self.client)?.unwrap_or(true);
            let modal = was_modal || self.dialog.is_some() || match host.ui_input_owned(self.client) {
                Ok(owned) => owned,
                Err(Error::Unsupported(_)) => false,
                Err(error) => return Err(error.into()),
            };
            let extended = match host.input_sources(self.client) {
                Ok(observation) => observation.sources.extended_keys,
                Err(Error::Unsupported(_)) => 0,
                Err(error) => return Err(error.into()),
            };
            self.input.sample(host.now_ms(), input, extended, focused, modal)?;
            let admit = self.ready && was_ready && !self.pending;
            // Retire capture immediately on blur, even with a frame in flight.
            // Only drain text when the worker can consume it on this tick.
            let text = if self.halted || !focused || modal || self.input.cancel_input {
                editbox::Session::sync(&mut self.text_session, host, self.client, None)?
            } else if admit {
                editbox::Session::sync(&mut self.text_session, host, self.client, self.editbox)?
            } else {
                None
            };
            if self.halted {
                return Ok(VmYield::Halted);
            }
            if admit {
                self.worker
                    .commands
                    .try_send(self.input.take_tick(host.now_ms(), focused, text))
                    .context("Siglus frame admission")?;
                self.pending = true;
            }
            Ok(VmYield::WaitUntil(host.now_ms().saturating_add(1)))
        };
        run().map_err(|e| Error::Io(format!("Siglus integrated: {e:#}")))
    }
    fn snapshot(&self) -> crysirror_core::Result<Vec<u8>> {
        Err(Error::Unsupported(
            "Siglus integrated snapshots; use native saves",
        ))
    }
    fn restore(&mut self, _: &[u8]) -> crysirror_core::Result<()> {
        Err(Error::Unsupported(
            "Siglus integrated snapshots; use native saves",
        ))
    }
    fn diagnostics(&self) -> Vec<u8> {
        serde_json::to_vec(&json!({"runtime":"siglus-integrated","ready":self.ready,"worker_pending":self.pending,"native":self.diagnostic})).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_keyboard_bits_round_trip_without_colliding_with_function_keys() {
        use crate::native_vm::runtime::input::vmkey_to_vk_code;
        let mut seen = 0u64;
        let mut keys = std::collections::BTreeSet::new();
        for &(bit, key) in KEY_CODES {
            let code = vmkey_to_vk_code(key).unwrap();
            assert_eq!(buttons::windows_virtual_key(code.into()), Some(bit));
            assert!(keys.insert(code));
            seen |= bit;
        }
        for &(bit, key) in EXTRA_KEYS {
            assert!(bit.is_power_of_two());
            assert!(keys.insert(vmkey_to_vk_code(key).unwrap()));
        }
        assert!((b'A'..=b'Z').all(|code| keys.contains(&code)));
        let pointer = buttons::MOUSE_LEFT
            | buttons::MOUSE_MIDDLE
            | buttons::MOUSE_RIGHT
            | buttons::WHEEL_UP
            | buttons::WHEEL_DOWN;
        assert_eq!(seen, !pointer);
    }

    #[test]
    fn supplemental_keys_keep_short_presses_and_cancel_held_decisions() -> Result<()> {
        let mut queue = PendingInput::default();
        let x = extended_keys::KEY_X;
        for (i, (extra, focused)) in [
            (x, true),
            (0, false),
            (x, true),
            (0, true),
            (x, true),
            (0, true),
        ]
        .into_iter()
        .enumerate()
        {
            queue.sample(i as u64, InputFrame::default(), extra, focused, false)?;
        }
        let Control::Tick {
            inputs,
            cancel_input,
            ..
        } = queue.take_tick(6, true, None)
        else {
            unreachable!()
        };
        assert!(cancel_input);
        assert_eq!(
            inputs.iter().map(|f| f.extended).collect::<Vec<_>>(),
            [0, x, 0]
        );
        Ok(())
    }

    #[test]
    fn intervening_focus_loss_or_modal_discards_pending_edges_once() -> Result<()> {
        for (focused, modal) in [(false, false), (true, true)] {
            let mut queue = PendingInput::default();
            let press = InputFrame {
                buttons_pressed: buttons::ENTER,
                buttons_down: buttons::ENTER,
                pointer_x: 74,
                ..InputFrame::default()
            };
            let held = InputFrame {
                buttons_pressed: 0,
                ..press
            };
            let idle = InputFrame {
                buttons_down: 0,
                ..held
            };
            queue.sample(1, press, 0, true, false)?;
            queue.sample(2, idle, 0, focused, modal)?;
            queue.sample(3, held, 0, true, false)?;
            let Control::Tick {
                inputs,
                cancel_input,
                ..
            } = queue.take_tick(3, true, None)
            else {
                unreachable!()
            };
            assert!(cancel_input);
            assert_eq!(
                inputs,
                [Sample {
                    frame: idle,
                    extended: 0
                }]
            );
            queue.sample(4, held, 0, true, false)?;
            queue.sample(5, press, 0, true, false)?;
            queue.sample(5, press, 0, true, false)?;
            queue.sample(6, idle, 0, true, false)?;
            let Control::Tick {
                inputs,
                cancel_input,
                ..
            } = queue.take_tick(6, true, None)
            else {
                unreachable!()
            };
            assert!(!cancel_input);
            assert_eq!(
                inputs,
                [idle, press, idle].map(|frame| Sample { frame, extended: 0 })
            );
        }
        Ok(())
    }
}
