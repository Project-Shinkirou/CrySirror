// SPDX-License-Identifier: MIT OR Apache-2.0

//! ShinkiEMU ABI entry for CrySirror.
#![deny(unsafe_op_in_unsafe_fn)]

mod native;
mod session;

use crate::native::Failure;
use session::{Command, Session};
use shinki_emu_abi as abi;
use std::{
    cell::RefCell,
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    ptr,
};

struct Engine {
    upstream: &'static str,
    family: abi::Bytes,
    plugin: abi::Bytes,
}

const ENGINES: [Engine; 28] = [
    Engine {
        upstream: "QLIE",
        family: abi::Bytes::from_static(b"qlie"),
        plugin: abi::Bytes::from_static(b"crysirror-qlie"),
    },
    Engine {
        upstream: "AVG32",
        family: abi::Bytes::from_static(b"avg32"),
        plugin: abi::Bytes::from_static(b"crysirror-avg32"),
    },
    Engine {
        upstream: "RealLive",
        family: abi::Bytes::from_static(b"reallive"),
        plugin: abi::Bytes::from_static(b"crysirror-reallive"),
    },
    Engine {
        upstream: "KiriKiri",
        family: abi::Bytes::from_static(b"krkr"),
        plugin: abi::Bytes::from_static(b"crysirror-krkr"),
    },
    Engine {
        upstream: "Siglus",
        family: abi::Bytes::from_static(b"siglus"),
        plugin: abi::Bytes::from_static(b"crysirror-siglus"),
    },
    Engine {
        upstream: "BGI",
        family: abi::Bytes::from_static(b"ethornell"),
        plugin: abi::Bytes::from_static(b"crysirror-ethornell"),
    },
    Engine {
        upstream: "SoftPAL",
        family: abi::Bytes::from_static(b"softpal"),
        plugin: abi::Bytes::from_static(b"crysirror-softpal"),
    },
    Engine {
        upstream: "RFVP",
        family: abi::Bytes::from_static(b"fvp"),
        plugin: abi::Bytes::from_static(b"crysirror-fvp"),
    },
    Engine {
        upstream: "NScripter",
        family: abi::Bytes::from_static(b"onscripter"),
        plugin: abi::Bytes::from_static(b"crysirror-onscripter"),
    },
    Engine {
        upstream: "circus",
        family: abi::Bytes::from_static(b"adv32"),
        plugin: abi::Bytes::from_static(b"crysirror-adv32"),
    },
    Engine {
        upstream: "CatSystem2",
        family: abi::Bytes::from_static(b"catsystem2"),
        plugin: abi::Bytes::from_static(b"crysirror-catsystem2"),
    },
    Engine {
        upstream: "Majiro",
        family: abi::Bytes::from_static(b"majiro"),
        plugin: abi::Bytes::from_static(b"crysirror-majiro"),
    },
    Engine {
        upstream: "System4",
        family: abi::Bytes::from_static(b"system4"),
        plugin: abi::Bytes::from_static(b"crysirror-system4"),
    },
    Engine {
        upstream: "System-NNN",
        family: abi::Bytes::from_static(b"system-nnn"),
        plugin: abi::Bytes::from_static(b"crysirror-system-nnn"),
    },
    Engine {
        upstream: "SugarPot",
        family: abi::Bytes::from_static(b"sugarpot"),
        plugin: abi::Bytes::from_static(b"crysirror-sugarpot"),
    },
    Engine {
        upstream: "codeX RScript",
        family: abi::Bytes::from_static(b"rscript"),
        plugin: abi::Bytes::from_static(b"crysirror-rscript"),
    },
    Engine {
        upstream: "N-System",
        family: abi::Bytes::from_static(b"n-system"),
        plugin: abi::Bytes::from_static(b"crysirror-n-system"),
    },
    Engine {
        upstream: "N2System",
        family: abi::Bytes::from_static(b"n2system"),
        plugin: abi::Bytes::from_static(b"crysirror-n2system"),
    },
    Engine {
        upstream: "Malie",
        family: abi::Bytes::from_static(b"malie"),
        plugin: abi::Bytes::from_static(b"crysirror-malie"),
    },
    Engine {
        upstream: "WillPlus",
        family: abi::Bytes::from_static(b"willplus"),
        plugin: abi::Bytes::from_static(b"crysirror-willplus"),
    },
    Engine {
        upstream: "CMVS",
        family: abi::Bytes::from_static(b"cmvs"),
        plugin: abi::Bytes::from_static(b"crysirror-cmvs"),
    },
    Engine {
        upstream: "CVNS",
        family: abi::Bytes::from_static(b"cvns"),
        plugin: abi::Bytes::from_static(b"crysirror-cvns"),
    },
    Engine {
        upstream: "ExHibit",
        family: abi::Bytes::from_static(b"exhibit"),
        plugin: abi::Bytes::from_static(b"crysirror-exhibit"),
    },
    Engine {
        upstream: "minori",
        family: abi::Bytes::from_static(b"musica"),
        plugin: abi::Bytes::from_static(b"crysirror-musica"),
    },
    Engine {
        upstream: "CM3D2",
        family: abi::Bytes::from_static(b"cm3d2"),
        plugin: abi::Bytes::from_static(b"crysirror-cm3d2"),
    },
    Engine {
        upstream: "COM3D2",
        family: abi::Bytes::from_static(b"com3d2"),
        plugin: abi::Bytes::from_static(b"crysirror-com3d2"),
    },
    Engine {
        upstream: "AmanatsuLocation",
        family: abi::Bytes::from_static(b"amanatsu"),
        plugin: abi::Bytes::from_static(b"crysirror-amanatsu"),
    },
    Engine {
        upstream: "Ren'Py",
        family: abi::Bytes::from_static(b"renpy"),
        plugin: abi::Bytes::from_static(b"crysirror-renpy"),
    },
];
const QLIE_DISC_CHECK: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(b"skip_disc_check"),
    label: abi::Bytes::from_static(b"Skip DVD verification"),
    group: abi::Bytes::from_static(b"Compatibility"),
    default_value: abi::ConfigValue {
        kind: abi::VALUE_BOOL,
        reserved: 0,
        integer: 0,
        number: 0.0,
        text: abi::Bytes::EMPTY,
    },
    integer_min: 0,
    integer_max: 0,
    number_min: 0.0,
    number_max: 0.0,
    max_bytes: 0,
    flags: abi::CONFIG_FLAG_ADVANCED,
    choices: ptr::null(),
    choice_count: 0,
    description: abi::Bytes::from_static(b"Skip the installed QLIE DVD verification routine."),
    choice_labels: ptr::null(),
    step: 0.0,
    unit: abi::Bytes::EMPTY,
};

const PATH_LIMIT: usize = 32_768;
const INPUT_LIMIT: usize = 256;

const AUDIO_DEVICES: [abi::Bytes; 2] = [
    abi::Bytes::from_static(b"native"),
    abi::Bytes::from_static(b"nullaudiodevice"),
];
const AUDIO_DEVICE_LABELS: [abi::Bytes; 2] = [
    abi::Bytes::from_static(b"Native output"),
    abi::Bytes::from_static(b"Null output"),
];
const AUDIO_DEVICE: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(b"headless_audio_device"),
    label: abi::Bytes::from_static(b"Audio device"),
    group: abi::Bytes::from_static(b"Headless"),
    default_value: abi::ConfigValue {
        kind: abi::VALUE_ENUM,
        text: AUDIO_DEVICES[0],
        ..QLIE_DISC_CHECK.default_value
    },
    choices: AUDIO_DEVICES.as_ptr(),
    choice_count: AUDIO_DEVICES.len(),
    choice_labels: AUDIO_DEVICE_LABELS.as_ptr(),
    description: abi::Bytes::from_static(b"Use a null output for scripted tests."),
    ..QLIE_DISC_CHECK
};
const SIMULATION_STEPS: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(b"headless_steps_per_frame"),
    label: abi::Bytes::from_static(b"Simulation steps per frame"),
    group: abi::Bytes::from_static(b"Headless"),
    default_value: abi::ConfigValue {
        kind: abi::VALUE_INTEGER,
        integer: 1,
        ..QLIE_DISC_CHECK.default_value
    },
    integer_min: 1,
    integer_max: 8,
    description: abi::Bytes::from_static(
        b"With null audio, execute several 60 Hz simulation steps between frame readbacks.",
    ),
    ..QLIE_DISC_CHECK
};
const COMMON_CONFIGURATION: &[abi::ConfigField] = &[AUDIO_DEVICE, SIMULATION_STEPS];
const QLIE_CONFIGURATION: &[abi::ConfigField] = &[AUDIO_DEVICE, SIMULATION_STEPS, QLIE_DISC_CHECK];

fn configuration<const INDEX: usize>() -> &'static [abi::ConfigField] {
    if INDEX == 0 {
        QLIE_CONFIGURATION
    } else {
        COMMON_CONFIGURATION
    }
}

unsafe fn session_options<const INDEX: usize>(
    entries: &[abi::ConfigEntry],
) -> Result<session::Options, Failure> {
    let mut options = session::Options::default();
    let mut seen = std::collections::BTreeSet::new();
    for entry in entries {
        let id = unsafe { entry.id.text(128) }.map_err(invalid)?;
        let field = configuration::<INDEX>()
            .iter()
            .find(|field| (unsafe { field.id.text(128) }).ok() == Some(id))
            .ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        if !seen.insert(id) || !unsafe { field.accepts(&entry.value) }.map_err(invalid)? {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        match id {
            "skip_disc_check" => options.skip_disc_check = entry.value.integer == 1,
            "headless_audio_device" => {
                options.null_audio =
                    unsafe { entry.value.text.text(128) }.map_err(invalid)? == "nullaudiodevice";
            }
            "headless_steps_per_frame" => options.steps_per_frame = entry.value.integer as usize,
            _ => return Err(invalid(abi::INVALID_ARGUMENT)),
        }
    }
    if options.steps_per_frame > 1 && !options.null_audio {
        return Err(Failure::new(
            abi::INVALID_ARGUMENT,
            "CRYSIRROR_REPLAY_AUDIO",
            "multiple simulation steps per frame require null audio output",
        ));
    }
    Ok(options)
}

const fn api<const INDEX: usize>() -> abi::CoreApi {
    abi::CoreApi {
        header: abi::Header::of::<abi::CoreApi>(),
        initialize: Some(initialize),
        describe: Some(describe::<INDEX>),
        probe: Some(probe::<INDEX>),
        open: Some(open::<INDEX>),
        input: Some(input),
        control: Some(control),
        state: Some(state),
        frame: Some(frame),
        cancel: Some(cancel),
        close: Some(close),
        extension: Some(extension),
    }
}

static APIS: [abi::CoreApi; ENGINES.len()] = [
    api::<0>(),
    api::<1>(),
    api::<2>(),
    api::<3>(),
    api::<4>(),
    api::<5>(),
    api::<6>(),
    api::<7>(),
    api::<8>(),
    api::<9>(),
    api::<10>(),
    api::<11>(),
    api::<12>(),
    api::<13>(),
    api::<14>(),
    api::<15>(),
    api::<16>(),
    api::<17>(),
    api::<18>(),
    api::<19>(),
    api::<20>(),
    api::<21>(),
    api::<22>(),
    api::<23>(),
    api::<24>(),
    api::<25>(),
    api::<26>(),
    api::<27>(),
];

/// Query entry for a statically linked host.
///
/// # Safety
/// A non-null `output` must be writable for one table pointer.
pub unsafe extern "C" fn crysirror_query(
    version: u32,
    output: *mut *const abi::CoreApi,
) -> abi::Status {
    if output.is_null() {
        return abi::INVALID_ARGUMENT;
    }
    unsafe { output.write(ptr::null()) };
    if version != abi::ABI_VERSION {
        return abi::UNSUPPORTED;
    }
    unsafe { output.write(&APIS[0]) };
    abi::OK
}

/// Query entry for a dynamically loaded core package.
///
/// # Safety
/// A non-null `output` must be writable for one table pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn shinki_emu_query(
    version: u32,
    output: *mut *const abi::CoreApi,
) -> abi::Status {
    unsafe { crysirror_query(version, output) }
}

fn invalid(status: abi::Status) -> Failure {
    Failure::new(status, "CRYSIRROR_REQUEST", "invalid CrySirror ABI request")
}

fn boundary(error: *mut abi::Error, run: impl FnOnce() -> Result<(), Failure>) -> abi::Status {
    let result = catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| {
        Err(Failure::new(
            abi::PANICKED,
            "CRYSIRROR_PANICKED",
            "Tilefix callback panicked",
        ))
    });
    let (status, diagnostic) = match result {
        Ok(()) => (abi::OK, abi::Error::default()),
        Err(cause) if cause.status == abi::NO_MATCH => (abi::NO_MATCH, abi::Error::default()),
        Err(cause) => (cause.status, cause.diagnostic()),
    };
    if !error.is_null() {
        unsafe { error.write(diagnostic) };
    }
    status
}

unsafe extern "C" fn initialize(
    diagnostics: *const abi::Diagnostics,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let sink = unsafe { diagnostics.as_ref() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        if !sink.header.accepts::<abi::Diagnostics>() || sink.emit.is_none() || sink.flush.is_none()
        {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        // Tilefix emits no logs; errors are returned directly to the caller.
        Ok(())
    })
}

unsafe extern "C" fn describe<const INDEX: usize>(
    output: *mut abi::Descriptor,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        if output.is_null() {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        unsafe {
            output.write(abi::Descriptor {
                header: abi::Header::of::<abi::Descriptor>(),
                family_id: ENGINES[INDEX].family,
                plugin_id: ENGINES[INDEX].plugin,
                version: abi::Bytes::from_static(env!("CARGO_PKG_VERSION").as_bytes()),
                capabilities: abi::CAP_CPU_SURFACE,
                formats: &ENGINES[INDEX].family,
                format_count: 1,
                configuration: configuration::<INDEX>().as_ptr(),
                configuration_count: configuration::<INDEX>().len(),
                display_name: ENGINES[INDEX].plugin,
                family_name: abi::Bytes::from_static(ENGINES[INDEX].upstream.as_bytes()),
                render: abi::RenderExtentSupport::default(),
            });
        }
        Ok(())
    })
}

fn detect_plan(path: &Path) -> Result<crysirror_launch::detect::Plan, Failure> {
    crysirror_launch::detect::detect(path).map_err(|error| {
        let message = format!("{error:#}");
        if message.starts_with("no supported game engine recognized") {
            Failure::new(abi::NO_MATCH, "", "")
        } else {
            Failure::new(
                abi::CORE_ERROR,
                "CRYSIRROR_GAME_RECOGNITION",
                message.replace(path.to_string_lossy().as_ref(), "<game>"),
            )
        }
    })
}

fn detect<const INDEX: usize>(path: &Path) -> Result<crysirror_launch::detect::Plan, Failure> {
    let plan = detect_plan(path)?;
    if plan.engine != ENGINES[INDEX].upstream {
        return Err(Failure::new(abi::NO_MATCH, "", ""));
    }
    Ok(plan)
}

thread_local! {
    static GAME_ID: RefCell<String> = const { RefCell::new(String::new()) };
}

unsafe extern "C" fn probe<const INDEX: usize>(
    path: abi::Bytes,
    output: *mut abi::ProbeResult,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        if output.is_null() {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        let path = Path::new(unsafe { path.text(PATH_LIMIT) }.map_err(invalid)?);
        detect::<INDEX>(path)?;
        // The host copies this borrowed ID before calling the module again.
        let game_id = GAME_ID.with(|storage| {
            let mut id = storage.borrow_mut();
            *id = path
                .file_name()
                .map_or("qlie".into(), |name| name.to_string_lossy().into_owned());
            abi::Bytes::new(id.as_bytes())
        });
        unsafe {
            output.write(abi::ProbeResult {
                game_id,
                format: ENGINES[INDEX].family,
                confidence_permyriad: 10_000,
                reserved: 0,
            });
        }
        Ok(())
    })
}

unsafe extern "C" fn open<const INDEX: usize>(
    request: *const abi::OpenRequest,
    output: *mut abi::OpenResult,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        if output.is_null() {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        // Leave no owned handle on any failed open, even without a successful result.
        unsafe { (&raw mut (*output).session).write(ptr::null_mut()) };
        let request = unsafe { request.as_ref() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        if !request.header.accepts::<abi::OpenRequest>()
            || !request.host.header.accepts::<abi::HostServices>()
            || request.host.cancellation.is_cancelled.is_none()
            || request.session_epoch == 0
            || request.render_extent != abi::Extent::default()
        {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        let entries = unsafe {
            abi::borrowed_array(
                request.configuration,
                request.configuration_count,
                configuration::<INDEX>().len(),
            )
        }
        .map_err(invalid)?;
        let options = unsafe { session_options::<INDEX>(entries) }?;
        let path = Path::new(unsafe { request.game_path.text(PATH_LIMIT) }.map_err(invalid)?);
        let services = Session::services(request.session_epoch, request.host.cancellation);
        session::check_cancelled(&services)?;
        detect::<INDEX>(path)?;
        session::check_cancelled(&services)?;
        let (session, surface) = Session::start(services, path.to_owned(), options)?;
        if let Err(cause) = session.check_cancelled() {
            session.stop()?;
            return Err(cause);
        }
        unsafe {
            output.write(abi::OpenResult {
                session: Box::into_raw(Box::new(session)).cast(),
                context_epoch: session::INITIAL_CONTEXT,
                output_epoch: session::INITIAL_OUTPUT_EPOCH,
                surface,
            });
        }
        Ok(())
    })
}

/// The host serializes ordinary callbacks, and close waits for cancel to finish.
unsafe fn session_ref<'a>(handle: abi::Session) -> Result<&'a Session, Failure> {
    unsafe { handle.cast::<Session>().as_ref() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))
}

unsafe extern "C" fn input(
    handle: abi::Session,
    events: *const abi::InputEvent,
    count: usize,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let session = unsafe { session_ref(handle) }?;
        let events = unsafe { abi::borrowed_array(events, count, INPUT_LIMIT) }.map_err(invalid)?;
        let changes = events
            .iter()
            .filter_map(|event| session.input_change(event))
            .collect::<Vec<_>>();
        if !changes.is_empty() {
            session.enqueue(Command::Input(changes))?;
        }
        Ok(())
    })
}

unsafe extern "C" fn control(
    handle: abi::Session,
    code: u32,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let session = unsafe { session_ref(handle) }?;
        match code {
            abi::CONTROL_PAUSE => session.enqueue(Command::SetPaused(true)),
            abi::CONTROL_RESUME => session.enqueue(Command::SetPaused(false)),
            _ => Err(invalid(abi::UNSUPPORTED)),
        }
    })
}

unsafe extern "C" fn state(
    handle: abi::Session,
    output: *mut abi::SessionState,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let session = unsafe { session_ref(handle) }?;
        if output.is_null() {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        unsafe { output.write(session.state()) };
        Ok(())
    })
}

unsafe extern "C" fn frame(
    handle: abi::Session,
    previous: abi::FrameIdentity,
    output: *mut abi::FrameSurface,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let session = unsafe { session_ref(handle) }?;
        if output.is_null() {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        unsafe { output.write(session.frame(previous)?) };
        Ok(())
    })
}

unsafe extern "C" fn cancel(handle: abi::Session) {
    if let Some(session) = unsafe { handle.cast::<Session>().as_ref() } {
        session.cancel();
    }
}

unsafe extern "C" fn close(handle: abi::Session, error: *mut abi::Error) -> abi::Status {
    boundary(error, || {
        if handle.is_null() {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        unsafe { Box::from_raw(handle.cast::<Session>()) }.stop()
    })
}

type SelectCore =
    unsafe extern "C" fn(abi::Bytes, *mut *const abi::CoreApi, *mut abi::Error) -> abi::Status;

#[repr(C)]
struct MultiCoreV1 {
    size: u32,
    select_game: Option<SelectCore>,
    select_plugin: Option<SelectCore>,
}

unsafe extern "C" fn select_game(
    path: abi::Bytes,
    output: *mut *const abi::CoreApi,
    error: *mut abi::Error,
) -> abi::Status {
    if output.is_null() {
        return abi::INVALID_ARGUMENT;
    }
    unsafe { output.write(ptr::null()) };
    boundary(error, || {
        let path = Path::new(unsafe { path.text(PATH_LIMIT) }.map_err(invalid)?);
        let plan = detect_plan(path)?;
        let index = ENGINES
            .iter()
            .position(|engine| engine.upstream == plan.engine)
            .ok_or_else(|| {
                Failure::new(
                    abi::UNSUPPORTED,
                    "CRYSIRROR_ENGINE",
                    "no game session for the detected format",
                )
            })?;
        unsafe { output.write(&APIS[index]) };
        Ok(())
    })
}

unsafe extern "C" fn select_plugin(
    plugin: abi::Bytes,
    output: *mut *const abi::CoreApi,
    error: *mut abi::Error,
) -> abi::Status {
    if output.is_null() {
        return abi::INVALID_ARGUMENT;
    }
    unsafe { output.write(ptr::null()) };
    boundary(error, || {
        let plugin = unsafe { plugin.text(128) }.map_err(invalid)?;
        let index = ENGINES
            .iter()
            .position(|engine| unsafe { engine.plugin.text(128) }.ok() == Some(plugin))
            .ok_or_else(|| Failure::new(abi::NO_MATCH, "", ""))?;
        unsafe { output.write(&APIS[index]) };
        Ok(())
    })
}

static MULTI_CORE: MultiCoreV1 = MultiCoreV1 {
    size: std::mem::size_of::<MultiCoreV1>() as u32,
    select_game: Some(select_game),
    select_plugin: Some(select_plugin),
};

unsafe extern "C" fn extension(
    name: abi::Bytes,
    version: u32,
    output: *mut *const c_void,
) -> abi::Status {
    if output.is_null() {
        return abi::INVALID_ARGUMENT;
    }
    unsafe { output.write(ptr::null()) };
    if version != 1 || unsafe { name.text(64) }.ok() != Some("shinki.emu.multi_core") {
        return abi::UNSUPPORTED;
    }
    unsafe { output.write((&raw const MULTI_CORE).cast()) };
    abi::OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_logical_entries_can_be_selected_without_game_data() {
        let mut ids = std::collections::BTreeSet::new();
        for engine in ENGINES {
            let mut table = ptr::null();
            assert_eq!(
                unsafe { select_plugin(engine.plugin, &mut table, ptr::null_mut()) },
                abi::OK
            );
            let api = unsafe { &*table };
            api.validate().unwrap();
            let mut descriptor = std::mem::MaybeUninit::uninit();
            let mut error = abi::Error::default();
            assert_eq!(
                unsafe { api.describe.unwrap()(descriptor.as_mut_ptr(), &mut error) },
                abi::OK
            );
            let descriptor = unsafe { descriptor.assume_init() };
            let id = unsafe { descriptor.plugin_id.text(128) }.unwrap();
            assert!(ids.insert(id));
            assert_eq!(id, unsafe { engine.plugin.text(128) }.unwrap());
        }
    }
}
