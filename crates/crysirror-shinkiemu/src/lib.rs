// SPDX-License-Identifier: MPL-2.0

//! ShinkiEMU ABI entry for CrySirror.
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "android")]
mod android;
#[cfg(target_env = "ohos")]
mod ohos_audio;
mod interaction;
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
    family: &'static str,
    plugin: &'static str,
}

static ENGINES: [Engine; 33] = [
    Engine {
        upstream: "QLIE",
        family: "qlie",
        plugin: "crysirror-qlie",
    },
    Engine {
        upstream: "AVG32",
        family: "avg32",
        plugin: "crysirror-avg32",
    },
    Engine {
        upstream: "RealLive",
        family: "reallive",
        plugin: "crysirror-reallive",
    },
    Engine {
        upstream: "KiriKiri",
        family: "krkr",
        plugin: "crysirror-krkr",
    },
    Engine {
        upstream: "Siglus",
        family: "siglus",
        plugin: "crysirror-siglus",
    },
    Engine {
        upstream: "BGI",
        family: "ethornell",
        plugin: "crysirror-ethornell",
    },
    Engine {
        upstream: "SoftPAL",
        family: "softpal",
        plugin: "crysirror-softpal",
    },
    Engine {
        upstream: "RFVP",
        family: "fvp",
        plugin: "crysirror-fvp",
    },
    Engine {
        upstream: "NScripter",
        family: "onscripter",
        plugin: "crysirror-onscripter",
    },
    Engine {
        upstream: "circus",
        family: "adv32",
        plugin: "crysirror-adv32",
    },
    Engine {
        upstream: "CatSystem2",
        family: "catsystem2",
        plugin: "crysirror-catsystem2",
    },
    Engine {
        upstream: "Majiro",
        family: "majiro",
        plugin: "crysirror-majiro",
    },
    Engine {
        upstream: "System4",
        family: "system4",
        plugin: "crysirror-system4",
    },
    Engine {
        upstream: "System-NNN",
        family: "system-nnn",
        plugin: "crysirror-system-nnn",
    },
    Engine {
        upstream: "SugarPot",
        family: "sugarpot",
        plugin: "crysirror-sugarpot",
    },
    Engine {
        upstream: "codeX RScript",
        family: "rscript",
        plugin: "crysirror-rscript",
    },
    Engine {
        upstream: "N-System",
        family: "n-system",
        plugin: "crysirror-n-system",
    },
    Engine {
        upstream: "N2System",
        family: "n2system",
        plugin: "crysirror-n2system",
    },
    Engine {
        upstream: "Malie",
        family: "malie",
        plugin: "crysirror-malie",
    },
    Engine {
        upstream: "WillPlus",
        family: "willplus",
        plugin: "crysirror-willplus",
    },
    Engine {
        upstream: "CMVS",
        family: "cmvs",
        plugin: "crysirror-cmvs",
    },
    Engine {
        upstream: "CVNS",
        family: "cvns",
        plugin: "crysirror-cvns",
    },
    Engine {
        upstream: "ExHibit",
        family: "exhibit",
        plugin: "crysirror-exhibit",
    },
    Engine {
        upstream: "minori",
        family: "musica",
        plugin: "crysirror-musica",
    },
    Engine {
        upstream: "CM3D2",
        family: "cm3d2",
        plugin: "crysirror-cm3d2",
    },
    Engine {
        upstream: "COM3D2",
        family: "com3d2",
        plugin: "crysirror-com3d2",
    },
    Engine {
        upstream: "AmanatsuLocation",
        family: "amanatsu",
        plugin: "crysirror-amanatsu",
    },
    Engine {
        upstream: "Ren'Py",
        family: "renpy",
        plugin: "crysirror-renpy",
    },
    Engine {
        upstream: "cocos2d-x",
        family: "cocos2d-x",
        plugin: "crysirror-cocos2d-x",
    },
    Engine {
        upstream: "tyranoscript",
        family: "tyranoscript",
        plugin: "crysirror-tyranoscript",
    },
    Engine {
        upstream: "Unity",
        family: "unity",
        plugin: "crysirror-unity",
    },
    Engine {
        upstream: "Flash",
        family: "flash",
        plugin: "crysirror-flash",
    },
    Engine {
        upstream: "Naughty Dog (Uncharted 2)",
        family: "naughty-dog",
        plugin: "crysirror-naughty-dog",
    },
];

const PACKAGE_INDEX: usize = ENGINES.len();
const PACKAGE_ID: abi::Bytes = abi::Bytes::from_static(b"CrySirror");
const PACKAGE_FAMILY: abi::Bytes = abi::Bytes::from_static(b"crysirror");
const PACKAGE_FORMATS: &[abi::Bytes] = &{
    let mut formats = [abi::Bytes::EMPTY; ENGINES.len()];
    let mut index = 0;
    while index < ENGINES.len() {
        formats[index] = abi::Bytes::from_static(ENGINES[index].family.as_bytes());
        index += 1;
    }
    formats
};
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

const RENDER_CAPS: u64 = abi::CAP_CPU_SURFACE | abi::CAP_RENDER_EXTENT;
const RENDER_EXTENT: abi::RenderExtentSupport = abi::RenderExtentSupport {
    min: abi::Extent { width: 1, height: 1 },
    // The largest request must fit the 64 MiB packed RGBA8 image budget.
    max: abi::Extent { width: 4096, height: 4096 },
    default: abi::Extent { width: 0, height: 0 },
    flags: abi::RENDER_PRESERVE_ASPECT,
    reserved: 0,
};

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
const FONT_LOCALES: [abi::Bytes; 2] = [
    abi::Bytes::from_static(b"default"),
    abi::Bytes::from_static(b"zh-Hans"),
];
const FONT_LOCALE_LABELS: [abi::Bytes; 2] = [
    abi::Bytes::from_static(b"Default"),
    abi::Bytes::from_static(b"Simplified Chinese"),
];
const FONT_LOCALE: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(b"font_locale"),
    label: abi::Bytes::from_static(b"Font language"),
    group: abi::Bytes::from_static(b"Display"),
    default_value: abi::ConfigValue {
        kind: abi::VALUE_ENUM,
        text: FONT_LOCALES[0],
        ..QLIE_DISC_CHECK.default_value
    },
    choices: FONT_LOCALES.as_ptr(),
    choice_count: FONT_LOCALES.len(),
    choice_labels: FONT_LOCALE_LABELS.as_ptr(),
    description: abi::Bytes::from_static(b"Select the system font for localized QLIE text."),
    ..QLIE_DISC_CHECK
};
const MIXED_RESOURCE_NAMES: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(b"mixed_resource_names"),
    label: abi::Bytes::from_static(b"Mixed GBK and CP932 resource names"),
    description: abi::Bytes::from_static(b"Resolve CP932 resource paths retained in GBK scripts."),
    ..QLIE_DISC_CHECK
};
const QLIE_CONFIGURATION: &[abi::ConfigField] = &[
    AUDIO_DEVICE, SIMULATION_STEPS, QLIE_DISC_CHECK, FONT_LOCALE, MIXED_RESOURCE_NAMES,
];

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
            "mixed_resource_names" => options.mixed_resource_names = entry.value.integer == 1,
            "font_locale" => {
                options.simplified_chinese =
                    unsafe { entry.value.text.text(128) }.map_err(invalid)? == "zh-Hans";
            }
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
    api::<28>(),
    api::<29>(),
    api::<30>(),
    api::<31>(),
    api::<32>(),
];
static PACKAGE_API: abi::CoreApi = api::<PACKAGE_INDEX>();

/// Query the package's primary ABI table.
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
    unsafe { output.write(&PACKAGE_API) };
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
        native::bind_diagnostics(*sink);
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
        let (family, plugin, display_name, family_name, formats) = if INDEX == PACKAGE_INDEX {
            (
                PACKAGE_FAMILY,
                PACKAGE_ID,
                PACKAGE_ID,
                PACKAGE_ID,
                PACKAGE_FORMATS,
            )
        } else {
            let engine = &ENGINES[INDEX];
            (
                abi::Bytes::from_static(engine.family.as_bytes()),
                abi::Bytes::from_static(engine.plugin.as_bytes()),
                abi::Bytes::from_static(engine.upstream.as_bytes()),
                abi::Bytes::from_static(engine.upstream.as_bytes()),
                &PACKAGE_FORMATS[INDEX..INDEX + 1],
            )
        };
        unsafe {
            output.write(abi::Descriptor {
                header: abi::Header::of::<abi::Descriptor>(),
                family_id: family,
                plugin_id: plugin,
                version: abi::Bytes::from_static(env!("CARGO_PKG_VERSION").as_bytes()),
                capabilities: RENDER_CAPS,
                formats: formats.as_ptr(),
                format_count: formats.len(),
                configuration: configuration::<INDEX>().as_ptr(),
                configuration_count: configuration::<INDEX>().len(),
                display_name,
                family_name,
                render: RENDER_EXTENT,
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

fn detect<const INDEX: usize>(path: &Path) -> Result<usize, Failure> {
    let engine = detect_plan(path)?.engine;
    let detected = ENGINES
        .iter()
        .position(|entry| entry.upstream == engine)
        .ok_or_else(|| {
            Failure::new(
                abi::UNSUPPORTED,
                "CRYSIRROR_ENGINE",
                "no session for this format",
            )
        })?;
    if INDEX != PACKAGE_INDEX && detected != INDEX {
        return Err(Failure::new(abi::NO_MATCH, "", ""));
    }
    Ok(detected)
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
        let detected = detect::<INDEX>(path)?;
        // The host copies this borrowed ID before calling the module again.
        let game_id = GAME_ID.with(|storage| {
            let mut id = storage.borrow_mut();
            *id = path.file_name().map_or_else(
                || ENGINES[detected].upstream.into(),
                |name| name.to_string_lossy().into_owned(),
            );
            abi::Bytes::new(id.as_bytes())
        });
        unsafe {
            output.write(abi::ProbeResult {
                game_id,
                format: PACKAGE_FORMATS[detected],
                confidence_permyriad: 10_000,
                reserved: 0,
            });
        }
        Ok(())
    })
}

unsafe extern "C" fn open<const INDEX: usize>(
    raw_request: *const abi::OpenRequest,
    output: *mut abi::OpenResult,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        if output.is_null() {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        // Leave no owned handle on any failed open, even without a successful result.
        unsafe { (&raw mut (*output).session).write(ptr::null_mut()) };
        if !raw_request.is_aligned() {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        let request = unsafe { raw_request.as_ref() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        if !request.header.accepts::<abi::OpenRequest>()
            || !request.host.header.accepts::<abi::HostServices>()
            || request.host.cancellation.is_cancelled.is_none()
            || request.session_epoch == 0
        {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        RENDER_EXTENT
            .validate_request(RENDER_CAPS, request.render_extent)
            .map_err(invalid)?;
        let entries = unsafe {
            abi::borrowed_array(
                request.configuration,
                request.configuration_count,
                configuration::<INDEX>().len(),
            )
        }
        .map_err(invalid)?;
        let mut options = unsafe { session_options::<INDEX>(entries) }?;
        options.raster = (request.render_extent != abi::Extent::default())
            .then_some([request.render_extent.width, request.render_extent.height]);
        options.window_input = interaction::WindowInput::new(request.host.window);
        #[cfg(target_os = "android")]
        android::require_context()?;
        #[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
        let options = session::Options {
            state_base: Some(unsafe { mobile_state_base(raw_request)? }),
            ..options
        };
        let path = Path::new(unsafe { request.game_path.text(PATH_LIMIT) }.map_err(invalid)?);
        let services = Session::services(
            request.session_epoch,
            request.host.cancellation,
            options.window_input.as_ref().map(|_| request.host.window),
        );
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

#[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
unsafe fn mobile_state_base(request: *const abi::OpenRequest) -> Result<std::path::PathBuf, Failure> {
    let directories = unsafe { abi::OpenRequestDirectoriesV1::from_request(request) }.map_err(invalid)?;
    if let Some(directories) = directories {
        let data = unsafe { directories.data_directory.text(abi::MAX_HOST_DIRECTORY_BYTES) }
            .map_err(invalid)?;
        if !data.is_empty() {
            let data = Path::new(data);
            if !data.is_absolute() || data.as_os_str().as_encoded_bytes().contains(&0) {
                return Err(invalid(abi::INVALID_ARGUMENT));
            }
            return Ok(data.to_owned());
        }
    }
    #[cfg(target_os = "ios")]
    if let Some(home) = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Ok(home.join("Library/Application Support"));
    }
    Err(Failure::new(
        abi::INVALID_STATE,
        "CRYSIRROR_DATA_DIRECTORY",
        "CrySirror needs an absolute app data directory",
    ))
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
            interaction::CONTROL_TEXT_INPUT => session.request_text_input(),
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
        let index = detect::<PACKAGE_INDEX>(path)?;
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
        if unsafe { PACKAGE_ID.text(128) }.ok() == Some(plugin) {
            unsafe { output.write(&PACKAGE_API) };
            return Ok(());
        }
        let index = ENGINES
            .iter()
            .position(|engine| engine.plugin == plugin)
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
    #[cfg(target_os = "android")]
    if version == abi::ANDROID_CONTEXT_VERSION
        && unsafe { name.text(64) }.ok().map(str::as_bytes) == Some(abi::ANDROID_CONTEXT_EXTENSION)
    {
        unsafe { output.write((&raw const android::CONTEXT).cast()) };
        return abi::OK;
    }
    if version == abi::SESSION_MENU_VERSION
        && unsafe { name.text(64) }.ok().map(str::as_bytes) == Some(abi::SESSION_MENU_EXTENSION)
    {
        unsafe { output.write((&raw const interaction::MENU).cast()) };
        return abi::OK;
    }
    if version != 1 || unsafe { name.text(64) }.ok() != Some("shinki.emu.multi_core") {
        return abi::UNSUPPORTED;
    }
    unsafe { output.write((&raw const MULTI_CORE).cast()) };
    abi::OK
}

#[cfg(test)]
mod tests {
    use super::*;

    fn describe_test_core(table: *const abi::CoreApi) -> abi::Descriptor {
        let api = unsafe { table.as_ref() }.expect("non-null core");
        api.validate().unwrap();
        let mut descriptor = std::mem::MaybeUninit::uninit();
        let mut error = abi::Error::default();
        assert_eq!(
            unsafe { api.describe.unwrap()(descriptor.as_mut_ptr(), &mut error) },
            abi::OK
        );
        unsafe { descriptor.assume_init() }
    }

    #[test]
    fn package_selects_cocos2d_and_tyrano_installations() {
        let mut table = ptr::null();
        assert_eq!(
            unsafe { crysirror_query(abi::ABI_VERSION, &mut table) },
            abi::OK
        );
        let package = describe_test_core(table);
        assert_eq!(unsafe { package.plugin_id.text(128) }.unwrap(), "CrySirror");
        assert_eq!(package.format_count, ENGINES.len());

        let root = tempfile::tempdir().unwrap();
        let cocos = root.path().join("cocos");
        std::fs::create_dir_all(cocos.join("src")).unwrap();
        std::fs::write(
            cocos.join("config.json"),
            br#"{"init_cfg":{"name":"Fixture","width":320,"height":240,"entry":"src/main.lua"}}"#,
        )
        .unwrap();
        std::fs::write(
            cocos.join("src/main.lua"),
            b"local d = cc.Director:getInstance()\n",
        )
        .unwrap();
        let tyrano = root.path().join("tyrano");
        std::fs::create_dir_all(tyrano.join("data/scenario")).unwrap();
        std::fs::create_dir_all(tyrano.join("tyrano/plugins/kag")).unwrap();
        std::fs::write(tyrano.join("data/scenario/first.ks"), b"[s]\n").unwrap();
        std::fs::write(tyrano.join("readme.txt"), b"TyranoScript Ver5.00\n").unwrap();
        std::fs::write(
            tyrano.join("tyrano/plugins/kag/kag.tag.js"),
            b"tyrano.plugin.kag.tag.s = {};\n",
        )
        .unwrap();
        for (folder, plugin) in [
            (cocos, "crysirror-cocos2d-x"),
            (tyrano, "crysirror-tyranoscript"),
        ] {
            let path = folder.to_str().unwrap();
            let mut error = abi::Error::default();
            let status =
                unsafe { select_game(abi::Bytes::new(path.as_bytes()), &mut table, &mut error) };
            assert_eq!(status, abi::OK, "failed to select {plugin}");
            let descriptor = describe_test_core(table);
            assert_eq!(unsafe { descriptor.plugin_id.text(128) }.unwrap(), plugin);
        }
    }

    #[test]
    fn runtime_manifest_matches_all_logical_selection_tables() {
        let runtime: serde_json::Value =
            serde_json::from_str(include_str!("../../../.shinki/runtime.json")).unwrap();
        let mut package_api = ptr::null();
        assert_eq!(
            unsafe { shinki_emu_query(abi::ABI_VERSION, &mut package_api) },
            abi::OK
        );
        let package = describe_test_core(package_api);
        assert_eq!(
            runtime["display_name"],
            unsafe { package.display_name.text(128) }.unwrap()
        );
        let package_api = unsafe { &*package_api };
        let mut multi_core = ptr::null();
        assert_eq!(
            unsafe {
                package_api.extension.unwrap()(
                    abi::Bytes::from_static(b"shinki.emu.multi_core"),
                    1,
                    &mut multi_core,
                )
            },
            abi::OK
        );
        assert!(!multi_core.is_null());
        let select = unsafe { &*multi_core.cast::<MultiCoreV1>() }
            .select_plugin
            .unwrap();

        // The package ID is a query alias for the router, not a logical engine.
        let mut engines: Vec<_> = ENGINES.iter().collect();
        engines.sort_unstable_by_key(|engine| engine.plugin);
        assert!(engines.windows(2).all(|pair| pair[0].plugin < pair[1].plugin));
        let rows = runtime["implementations"].as_array().unwrap();
        assert_eq!(rows.len(), engines.len());
        for (row, engine) in rows.iter().zip(engines) {
            assert_eq!(row["plugin_id"], engine.plugin);
            let mut selected = ptr::null();
            assert_eq!(
                unsafe {
                    select(
                        abi::Bytes::from_static(engine.plugin.as_bytes()),
                        &mut selected,
                        ptr::null_mut(),
                    )
                },
                abi::OK
            );
            assert!(!ptr::eq(selected, package_api));
            let descriptor = describe_test_core(selected);
            assert_eq!(
                row["plugin_id"],
                unsafe { descriptor.plugin_id.text(128) }.unwrap()
            );
            assert_eq!(
                row["family_id"],
                unsafe { descriptor.family_id.text(128) }.unwrap()
            );
        }
    }
}
