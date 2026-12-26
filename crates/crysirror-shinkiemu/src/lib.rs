// SPDX-License-Identifier: MPL-2.0

//! ShinkiEMU ABI entry for CrySirror.
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "android")]
mod android;
mod interaction;
mod native;
#[cfg(target_env = "ohos")]
mod ohos_audio;
mod session;
mod captions;

use crate::native::Failure;
use session::{Command, Session};
use shinki_emu_abi as abi;
use std::{
    cell::RefCell,
    ffi::c_void,
    io::Read,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    ptr,
};

struct Engine {
    upstream: &'static str,
    family: &'static str,
    plugin: &'static str,
    configuration: &'static [abi::ConfigField],
}

const ENGINES: [Engine; 34] = [
    Engine {
        upstream: "QLIE",
        family: "qlie",
        plugin: "crysirror-qlie",
        configuration: QLIE_CONFIGURATION,
    },
    Engine {
        upstream: "AVG32",
        family: "avg32",
        plugin: "crysirror-avg32",
        configuration: AVG32_CONFIGURATION,
    },
    Engine {
        upstream: "RealLive",
        family: "reallive",
        plugin: "crysirror-reallive",
        configuration: REALLIVE_CONFIGURATION,
    },
    Engine {
        upstream: "KiriKiri",
        family: "krkr",
        plugin: "crysirror-krkr",
        configuration: KIRIKIRI_CONFIGURATION,
    },
    Engine {
        upstream: "Siglus",
        family: "siglus",
        plugin: "crysirror-siglus",
        configuration: SIGLUS_CONFIGURATION,
    },
    Engine {
        upstream: "BGI",
        family: "ethornell",
        plugin: "crysirror-ethornell",
        configuration: BGI_CONFIGURATION,
    },
    Engine {
        upstream: "SoftPAL",
        family: "softpal",
        plugin: "crysirror-softpal",
        configuration: SOFTPAL_CONFIGURATION,
    },
    Engine {
        upstream: "RFVP",
        family: "fvp",
        plugin: "crysirror-fvp",
        configuration: SJIS_GBK_UTF8_CONFIGURATION,
    },
    Engine {
        upstream: "NScripter",
        family: "onscripter",
        plugin: "crysirror-onscripter",
        configuration: NSCRIPTER_CONFIGURATION,
    },
    Engine {
        upstream: "circus",
        family: "adv32",
        plugin: "crysirror-adv32",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "CatSystem2",
        family: "catsystem2",
        plugin: "crysirror-catsystem2",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "Majiro",
        family: "majiro",
        plugin: "crysirror-majiro",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "System4",
        family: "system4",
        plugin: "crysirror-system4",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "System-NNN",
        family: "system-nnn",
        plugin: "crysirror-system-nnn",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "SugarPot",
        family: "sugarpot",
        plugin: "crysirror-sugarpot",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "codeX RScript",
        family: "rscript",
        plugin: "crysirror-rscript",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "N-System",
        family: "n-system",
        plugin: "crysirror-n-system",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "N2System",
        family: "n2system",
        plugin: "crysirror-n2system",
        configuration: N2SYSTEM_CONFIGURATION,
    },
    Engine {
        upstream: "Malie",
        family: "malie",
        plugin: "crysirror-malie",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "WillPlus",
        family: "willplus",
        plugin: "crysirror-willplus",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "CMVS",
        family: "cmvs",
        plugin: "crysirror-cmvs",
        configuration: CMVS_CONFIGURATION,
    },
    Engine {
        upstream: "CVNS",
        family: "cvns",
        plugin: "crysirror-cvns",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "ExHibit",
        family: "exhibit",
        plugin: "crysirror-exhibit",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "minori",
        family: "musica",
        plugin: "crysirror-musica",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "CM3D2",
        family: "cm3d2",
        plugin: "crysirror-cm3d2",
        configuration: THREE_D_CONFIGURATION,
    },
    Engine {
        upstream: "COM3D2",
        family: "com3d2",
        plugin: "crysirror-com3d2",
        configuration: THREE_D_CONFIGURATION,
    },
    Engine {
        upstream: "AmanatsuLocation",
        family: "amanatsu",
        plugin: "crysirror-amanatsu",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "Ren'Py",
        family: "renpy",
        plugin: "crysirror-renpy",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "cocos2d-x",
        family: "cocos2d-x",
        plugin: "crysirror-cocos2d-x",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "tyranoscript",
        family: "tyranoscript",
        plugin: "crysirror-tyranoscript",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "Unity",
        family: "unity",
        plugin: "crysirror-unity",
        configuration: THREE_D_CONFIGURATION,
    },
    Engine {
        upstream: "Flash",
        family: "flash",
        plugin: "crysirror-flash",
        configuration: COMMON_CONFIGURATION,
    },
    Engine {
        upstream: "Naughty Dog (Uncharted 2)",
        family: "naughty-dog",
        plugin: "crysirror-naughty-dog",
        configuration: THREE_D_CONFIGURATION,
    },
    Engine {
        upstream: "YU-RIS",
        family: "yu-ris",
        plugin: "crysirror-yu-ris",
        configuration: COMMON_CONFIGURATION,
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

const RENDER_CAPS: abi::BehaviorQuery = abi::behaviors!(
    abi::CAP_CPU_SURFACE => 1,
    abi::CAP_RENDER_EXTENT => 1,
    b"shinki.emu.caption_output" => 1,
);
const RENDER_EXTENT: abi::RenderExtentSupport = abi::RenderExtentSupport {
    min: abi::Extent {
        width: 1,
        height: 1,
    },
    // The largest request must fit the 64 MiB packed RGBA8 image budget.
    max: abi::Extent {
        width: 4096,
        height: 4096,
    },
    default: abi::Extent {
        width: 0,
        height: 0,
    },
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
const FONT_PATH: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(b"font_path"),
    label: abi::Bytes::from_static(b"Custom font file"),
    group: abi::Bytes::from_static(b"Display"),
    default_value: abi::ConfigValue {
        kind: abi::VALUE_STRING,
        ..QLIE_DISC_CHECK.default_value
    },
    max_bytes: 1024,
    flags: abi::CONFIG_FLAG_FILE_PATH,
    description: abi::Bytes::from_static(
        b"Override the game font with a local TTF, OTF, or TTC file.",
    ),
    ..QLIE_DISC_CHECK
};

const LAUNCH_ARGUMENTS: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(b"launch_arguments"),
    label: abi::Bytes::from_static(b"Launch arguments"),
    max_bytes: 512,
    flags: abi::CONFIG_FLAG_ADVANCED,
    description: abi::Bytes::from_static(
        b"Optional KiriKiri command-line arguments (space-separated).",
    ),
    group: abi::Bytes::from_static(b"Compatibility"),
    ..FONT_PATH
};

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
const RENDERING_PATH: abi::ConfigField = abi::ConfigField {
    description: abi::Bytes::from_static(b"Select the renderer used for 3D scenes."),
    flags: abi::CONFIG_FLAG_ADVANCED,
    ..enum_field(
        b"rendering_path",
        b"Rendering path",
        b"Display",
        &[
            abi::Bytes::from_static(b"raster"),
            abi::Bytes::from_static(b"compute_raytrace"),
            abi::Bytes::from_static(b"hardware_raytrace"),
        ],
        &[
            abi::Bytes::from_static(b"Raster"),
            abi::Bytes::from_static(b"Compute ray tracing"),
            abi::Bytes::from_static(b"Hardware ray tracing"),
        ],
    )
};

const fn enum_field(
    id: &'static [u8],
    label: &'static [u8],
    group: &'static [u8],
    choices: &'static [abi::Bytes],
    labels: &'static [abi::Bytes],
) -> abi::ConfigField {
    abi::ConfigField {
        id: abi::Bytes::from_static(id),
        label: abi::Bytes::from_static(label),
        group: abi::Bytes::from_static(group),
        default_value: abi::ConfigValue {
            kind: abi::VALUE_ENUM,
            text: choices[0],
            ..QLIE_DISC_CHECK.default_value
        },
        flags: 0,
        choices: choices.as_ptr(),
        choice_count: choices.len(),
        choice_labels: labels.as_ptr(),
        description: abi::Bytes::EMPTY,
        ..QLIE_DISC_CHECK
    }
}

const SCREEN_TEXT: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(b"screen_text"),
    label: abi::Bytes::from_static(b"Share scene text with Manager"),
    description: abi::Bytes::from_static(b"Includes UI text. Manager may send it to the selected translation service. Only applies to semantic text layers."),
    ..QLIE_DISC_CHECK
};

macro_rules! configuration_fields {
    ($($field:expr),* $(,)?) => {
        &[FONT_PATH, AUDIO_DEVICE, SIMULATION_STEPS, SCREEN_TEXT, $($field),*]
    };
}

macro_rules! nls_configuration {
    ($($value:literal => $label:literal),+ $(,)? $(; $field:expr)*) => {
        configuration_fields!(enum_field(
            b"nls", b"Text encoding", b"Language",
            &[abi::Bytes::from_static(b"auto"), $(abi::Bytes::from_static($value)),+],
            &[abi::Bytes::from_static(b"Auto (engine default)"), $(abi::Bytes::from_static($label)),+],
        ) $(, $field)*)
    };
}

const COMMON_CONFIGURATION: &[abi::ConfigField] = configuration_fields!();
const QLIE_CONFIGURATION: &[abi::ConfigField] =
    configuration_fields!(QLIE_DISC_CHECK, FONT_LOCALE, MIXED_RESOURCE_NAMES);
const KIRIKIRI_CONFIGURATION: &[abi::ConfigField] = configuration_fields!(
    LAUNCH_ARGUMENTS,
    enum_field(
        b"locale",
        b"Game locale",
        b"Language",
        &[
            abi::Bytes::from_static(b"auto"),
            abi::Bytes::from_static(b"ja-JP"),
            abi::Bytes::from_static(b"zh-CN"),
            abi::Bytes::from_static(b"zh-TW"),
            abi::Bytes::from_static(b"en-US"),
        ],
        &[
            abi::Bytes::from_static(b"System default"),
            abi::Bytes::from_static(b"Japanese"),
            abi::Bytes::from_static(b"Simplified Chinese"),
            abi::Bytes::from_static(b"Traditional Chinese"),
            abi::Bytes::from_static(b"English (US)"),
        ],
    ),
);
const THREE_D_CONFIGURATION: &[abi::ConfigField] = configuration_fields!(RENDERING_PATH);
const REALLIVE_CONFIGURATION: &[abi::ConfigField] = nls_configuration!(
    b"sjis" => b"Shift-JIS", b"gbk" => b"GBK", b"big5" => b"Big5",
    b"utf8" => b"UTF-8", b"western" => b"Western", b"korean" => b"Korean",
);
const AVG32_CONFIGURATION: &[abi::ConfigField] = nls_configuration!(
    b"sjis" => b"Shift-JIS", b"gbk" => b"GBK", b"big5" => b"Big5", b"utf8" => b"UTF-8",
);
const SJIS_GBK_UTF8_CONFIGURATION: &[abi::ConfigField] =
    nls_configuration!(b"sjis" => b"Shift-JIS", b"gbk" => b"GBK", b"utf8" => b"UTF-8");
const NSCRIPTER_CONFIGURATION: &[abi::ConfigField] =
    nls_configuration!(b"sjis" => b"Shift-JIS", b"utf8" => b"UTF-8");
const FONT_FACE_INDEX: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(b"font_face_index"),
    label: abi::Bytes::from_static(b"Font face index"),
    group: abi::Bytes::from_static(b"Display"),
    default_value: abi::ConfigValue {
        kind: abi::VALUE_INTEGER,
        ..QLIE_DISC_CHECK.default_value
    },
    integer_max: 65535,
    description: abi::Bytes::from_static(b"Zero-based face in the selected font collection."),
    ..QLIE_DISC_CHECK
};
const HIDPI_TEXT: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(b"hidpi_text"),
    label: abi::Bytes::from_static(b"High DPI text"),
    group: abi::Bytes::from_static(b"Display"),
    description: abi::Bytes::from_static(b"Use high-resolution BGI text rasterization when supported."),
    ..QLIE_DISC_CHECK
};
const SIGLUS_CONFIGURATION: &[abi::ConfigField] = configuration_fields!(
    FONT_FACE_INDEX,
    enum_field(
        b"resource_language", b"Resource language", b"Language",
        &[abi::Bytes::from_static(b"original"), abi::Bytes::from_static(b"chs")],
        &[abi::Bytes::from_static(b"Original"), abi::Bytes::from_static(b"Simplified Chinese")],
    ),
);
const CMVS_CONFIGURATION: &[abi::ConfigField] = nls_configuration!(
    b"sjis" => b"Shift-JIS", b"gbk" => b"GBK", b"utf8" => b"UTF-8"; FONT_FACE_INDEX
);
const BGI_CONFIGURATION: &[abi::ConfigField] = nls_configuration!(b"sjis" => b"Japanese (CP932 / Shift-JIS)", b"gbk" => b"Simplified Chinese (GBK)", b"big5" => b"Traditional Chinese (Big5)", b"utf8" => b"UTF-8"; FONT_FACE_INDEX; HIDPI_TEXT);
const N2SYSTEM_CONFIGURATION: &[abi::ConfigField] =
    nls_configuration!(b"sjis" => b"Japanese (CP932 / Shift-JIS)", b"utf8" => b"UTF-8");
const SOFTPAL_CONFIGURATION: &[abi::ConfigField] = nls_configuration!(
    b"sjis" => b"Shift-JIS", b"gbk" => b"GBK", b"utf8" => b"UTF-8";
    enum_field(
        b"lang", b"Game language", b"Language",
        &[
            abi::Bytes::from_static(b"auto"), abi::Bytes::from_static(b"jp"),
            abi::Bytes::from_static(b"cn"), abi::Bytes::from_static(b"tc"),
        ],
        &[
            abi::Bytes::from_static(b"Default"), abi::Bytes::from_static(b"Japanese"),
            abi::Bytes::from_static(b"Simplified Chinese"), abi::Bytes::from_static(b"Traditional Chinese"),
        ],
    )
);

fn configuration<const INDEX: usize>() -> &'static [abi::ConfigField] {
    if INDEX == PACKAGE_INDEX {
        COMMON_CONFIGURATION
    } else {
        ENGINES[INDEX].configuration
    }
}

const FONT_EXTENSIONS: &[abi::Bytes] = &[
    abi::Bytes::from_static(b"ttf"),
    abi::Bytes::from_static(b"otf"),
    abi::Bytes::from_static(b"ttc"),
];
static CONFIG_PATH_FIELDS: [abi::ConfigPathFieldV1; 1] = [abi::ConfigPathFieldV1 {
    field_id: FONT_PATH.id,
    filter_label: abi::Bytes::from_static(b"Font files"),
    extensions: FONT_EXTENSIONS.as_ptr(),
    extension_count: FONT_EXTENSIONS.len(),
    validate: Some(validate_font_path),
}];
static CONFIG_PATHS: abi::ConfigPathsV1 = abi::ConfigPathsV1 {
    header: abi::ConfigPathsV1::HEADER,
    fields: CONFIG_PATH_FIELDS.as_ptr(),
    count: CONFIG_PATH_FIELDS.len(),
};

// Patch profiles use game-relative fonts. Resolve only beneath the game,
// leaving absolute files selected through the host picker unchanged.
fn resolve_font(game: &Path, font: &Path) -> Result<std::path::PathBuf, Failure> {
    if font.is_absolute() {
        check_font_file(font)?;
        return Ok(font.to_owned());
    }
    let invalid = || Failure::new(abi::INVALID_ARGUMENT, "CRYSIRROR_FONT_PATH", "Invalid game-relative font");
    if !font.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return Err(invalid());
    }
    let root = game.canonicalize().map_err(|_| invalid())?;
    let file = root.join(font).canonicalize().map_err(|_| invalid())?;
    if !file.starts_with(root) { return Err(invalid()); }
    check_font_file(&file)?;
    Ok(file)
}

fn check_font_file(path: &Path) -> Result<(), Failure> {
    const MAX_FONT_BYTES: u64 = 32 * 1024 * 1024;
    let invalid_font = || {
        Failure::new(
            abi::INVALID_ARGUMENT,
            "CRYSIRROR_FONT_PATH",
            "Select a readable TrueType, OpenType, or TTC file between 4 bytes and 32 MiB.",
        )
    };
    let acceptable = |metadata: std::fs::Metadata| {
        metadata.is_file() && (4..=MAX_FONT_BYTES).contains(&metadata.len())
    };
    if !path.is_absolute() || !std::fs::metadata(path).is_ok_and(acceptable) {
        return Err(invalid_font());
    }
    let mut file = std::fs::File::open(path).map_err(|_| invalid_font())?;
    if !file.metadata().is_ok_and(acceptable) {
        return Err(invalid_font());
    }
    let mut signature = [0; 4];
    file.read_exact(&mut signature)
        .map_err(|_| invalid_font())?;
    match &signature {
        b"\0\x01\0\0" | b"OTTO" | b"ttcf" | b"true" => Ok(()),
        _ => Err(invalid_font()),
    }
}

unsafe extern "C" fn validate_font_path(path: abi::Bytes, error: *mut abi::Error) -> abi::Status {
    boundary(error, || {
        check_font_file(Path::new(
            unsafe { path.text(FONT_PATH.max_bytes as usize) }.map_err(invalid)?,
        ))
    })
}

fn parse_launch_arguments(
    text: &str,
) -> Result<std::collections::BTreeMap<String, String>, Failure> {
    let mut arguments = std::collections::BTreeMap::new();
    for argument in text.split_whitespace() {
        let (name, value) = argument.split_once('=').unwrap_or((argument, "yes"));
        if !name.starts_with('-')
            || !(2..=128).contains(&name.len())
            || name.chars().any(char::is_control)
            || value.contains('\0')
        {
            return Err(Failure::new(
                abi::INVALID_ARGUMENT,
                "CRYSIRROR_LAUNCH_ARGUMENTS",
                "Use space-separated KiriKiri options in -name or -name=value form.",
            ));
        }
        // Native command-line lookup uses the first matching option.
        arguments
            .entry(name.to_owned())
            .or_insert_with(|| value.to_owned());
    }
    if arguments.len() > 64 {
        return Err(invalid(abi::INVALID_ARGUMENT));
    }
    Ok(arguments)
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
        let mut value = entry.value;
        if id == "nls" && value.text.len == 0 {
            value.text = field.default_value.text;
        }
        if !seen.insert(id) || !unsafe { field.accepts(&value) }.map_err(invalid)? {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        let text_value =
            || unsafe { entry.value.text.text(field.max_bytes.max(128) as usize) }.map_err(invalid);
        match id {
            "font_path" => {
                let path = text_value()?;
                if !path.is_empty() {
                    options.font_path = Some(path.into());
                }
            }
            "nls" => {
                let nls = text_value()?;
                options.nls = (!matches!(nls, "" | "auto")).then(|| nls.to_owned());
            }
            "rendering_path" => {
                use crysirror_wgpu::RenderingPath;
                options.rendering_path = match text_value()? {
                    "raster" => RenderingPath::Raster,
                    "compute_raytrace" => RenderingPath::ComputeRaytrace,
                    "hardware_raytrace" => RenderingPath::HardwareRaytrace,
                    _ => return Err(invalid(abi::INVALID_ARGUMENT)),
                };
            }
            "lang" => {
                options.softpal_language = Some(text_value()?)
                    .filter(|value| *value != "auto")
                    .map(str::to_owned)
            }
            "locale" => {
                options.kirikiri_locale = Some(text_value()?)
                    .filter(|value| *value != "auto")
                    .map(str::to_owned)
            }
            "launch_arguments" => options.launch_arguments = parse_launch_arguments(text_value()?)?,
            "resource_language" => options.siglus_chs = text_value()? == "chs",
            "font_face_index" => options.font_face_index = entry.value.integer as u32,
            "hidpi_text" => options.hidpi_text = entry.value.integer == 1,
            "skip_disc_check" => options.skip_disc_check = entry.value.integer == 1,
            "screen_text" => options.screen_text = entry.value.integer == 1,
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
        layout: abi::CORE_LAYOUT,
        describe: Some(describe::<INDEX>),
        open: Some(open::<INDEX>),
        input: Some(input),
        state: Some(state),
        cancel: Some(cancel),
        close: Some(close),
        extension: Some(extension::<INDEX>),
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
    api::<33>(),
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
                behavior: Some(RENDER_CAPS),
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

fn detect_plan(
    path: &Path,
    nls: Option<&str>,
    probe: bool,
) -> Result<crysirror_launch::detect::Plan, Failure> {
    use crysirror_launch::{detect::detect_source_with_nls, source_path::SourcePath};

    let source = SourcePath::local(path);
    let plan = detect_source_with_nls(&source, nls).or_else(|error| {
        // Probe has no configuration. Discover UTF-8 releases so the user
        // can select UTF-8, while open still honors the configured default.
        if probe && error.to_string().starts_with("N2System startup NSS ") {
            detect_source_with_nls(&source, Some("utf8")).or(Err(error))
        } else {
            Err(error)
        }
    });
    plan.map_err(|error| {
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

// Launch plans preserve the specific script dialect or disc title. Keep
// those details for the runtime and share one ABI entry per engine family.
fn engine_family_name(engine: &str) -> &str {
    match engine {
        "YU-RIS (compiled ysbin)"
        | "YU-RIS (2003 ysbin, script version 119)"
        | "YU-RIS / ERIS (loose source)"
        | "YU-RIS (standalone loose YST)" => "YU-RIS",
        "Naughty Dog (Uncharted)" | "Naughty Dog (Uncharted 3)" => "Naughty Dog (Uncharted 2)",
        _ => engine,
    }
}

fn detect<const INDEX: usize>(
    path: &Path,
    nls: Option<&str>,
    probe: bool,
) -> Result<usize, Failure> {
    let engine = detect_plan(path, nls, probe)?.engine;
    let detected = ENGINES
        .iter()
        .position(|entry| entry.upstream == engine_family_name(engine))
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
        let detected = detect::<INDEX>(path, None, true)?;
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
        let request =
            unsafe { raw_request.as_ref() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        if !request.header.accepts::<abi::OpenRequest>()
            || !request.host.header.accepts::<abi::HostServices>()
            || request.host.cancellation.is_cancelled.is_none()
            || request.session_epoch == 0
        {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        RENDER_EXTENT
            .validate_request(true, request.render_extent)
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
        if options.screen_text {
            options.captions = unsafe { captions::Capture::from_request(request) }.map_err(invalid)?;
        }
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
        let mut options = options;
        if let Some(font) = &options.font_path {
            options.font_path = Some(resolve_font(path, font)?);
        }
        detect::<INDEX>(path, options.nls.as_deref(), false)?;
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
unsafe fn mobile_state_base(
    request: *const abi::OpenRequest,
) -> Result<std::path::PathBuf, Failure> {
    let directories =
        unsafe { (*request).service::<abi::HostDirectoriesV1>(abi::DIRECTORIES_SERVICE, 1) }
            .map_err(invalid)?;
    if let Some(directories) = directories {
        let data = unsafe {
            (*directories)
                .data_directory
                .text(abi::MAX_HOST_DIRECTORY_BYTES)
        }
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
        let index = detect::<PACKAGE_INDEX>(path, None, true)?;
        unsafe { output.write(&APIS[index]) };
        Ok(())
    })
}

const IMPLEMENTATIONS: &[abi::ImplementationV1] = &{
    let mut items = [abi::ImplementationV1 {
        plugin_id: abi::Bytes::EMPTY,
        family_id: abi::Bytes::EMPTY,
        api: ptr::null(),
    }; ENGINES.len()];
    let mut i = 0;
    while i < ENGINES.len() {
        let engine = &ENGINES[i];
        items[i] = abi::ImplementationV1 {
            plugin_id: abi::Bytes::from_static(engine.plugin.as_bytes()),
            family_id: abi::Bytes::from_static(engine.family.as_bytes()),
            api: &APIS[i],
        };
        i += 1;
    }
    items
};
const MULTI_CORE: &abi::MultiCoreV1 = &abi::MultiCoreV1 {
    header: abi::MultiCoreV1::HEADER,
    package_id: PACKAGE_ID,
    entries: IMPLEMENTATIONS.as_ptr(),
    count: IMPLEMENTATIONS.len(),
    select_game: Some(select_game),
};

unsafe extern "C" fn update_frame_pacing(
    handle: abi::Session,
    hint: abi::FramePacingHint,
) -> abi::Status {
    boundary(ptr::null_mut(), || {
        let session = unsafe { session_ref(handle) }?;
        let status = session.update_frame_pacing(hint);
        if status == abi::OK {
            Ok(())
        } else {
            Err(invalid(status))
        }
    })
}

unsafe extern "C" fn request_render_extent(
    handle: abi::Session,
    extent: abi::Extent,
) -> abi::Status {
    boundary(ptr::null_mut(), || {
        if extent.width == 0 || extent.height == 0 {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        RENDER_EXTENT
            .validate_request(true, extent)
            .map_err(invalid)?;
        let session = unsafe { session_ref(handle) }?;
        let status = session.request_render_extent(extent);
        if status == abi::OK {
            Ok(())
        } else {
            Err(invalid(status))
        }
    })
}

static FRAME_PACING: abi::FramePacingV1 = abi::FramePacingV1 {
    header: abi::FramePacingV1::HEADER,
    update: Some(update_frame_pacing),
};

static DYNAMIC_RENDER_EXTENT: abi::DynamicRenderExtentV1 = abi::DynamicRenderExtentV1 {
    header: abi::DynamicRenderExtentV1::HEADER,
    request: Some(request_render_extent),
};

struct Extensions<const INDEX: usize>;
impl<const INDEX: usize> Extensions<INDEX> {
    const TABLE: abi::StandardExtensions = abi::standard_extensions!(
        Some(initialize),
        Some(probe::<INDEX>),
        Some(control),
        Some(frame)
    );
}

unsafe extern "C" fn extension<const INDEX: usize>(
    name: abi::Bytes,
    version: u32,
    output: *mut *const std::ffi::c_void,
) -> abi::Status {
    unsafe { abi::extensions_v1(resolve_v1::<INDEX>, name, version, output) }
}

unsafe extern "C" fn resolve_v1<const INDEX: usize>(
    name: abi::Bytes,
    version: u32,
    output: *mut *const c_void,
) -> abi::Status {
    if output.is_null() {
        return abi::INVALID_ARGUMENT;
    }
    unsafe { output.write(ptr::null()) };
    let Ok(key) = (unsafe { name.as_slice(128) }) else {
        return abi::INVALID_ARGUMENT;
    };
    if let Some(table) = Extensions::<INDEX>::TABLE.resolve(key, version) {
        unsafe { output.write(table) };
        return abi::OK;
    }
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
    if version == abi::CONFIG_PATHS_VERSION
        && unsafe { name.text(64) }.ok().map(str::as_bytes) == Some(abi::CONFIG_PATHS_EXTENSION)
    {
        unsafe { output.write((&raw const CONFIG_PATHS).cast()) };
        return abi::OK;
    }
    if version == 1 {
        let name = unsafe { name.as_slice(64) }.ok();
        if name == Some(abi::FRAME_PACING_EXTENSION) {
            unsafe { output.write((&raw const FRAME_PACING).cast()) };
            return abi::OK;
        }
        if name == Some(abi::DYNAMIC_RENDER_EXTENT_EXTENSION) {
            unsafe { output.write((&raw const DYNAMIC_RENDER_EXTENT).cast()) };
            return abi::OK;
        }
    }
    if version != 1 || unsafe { name.text(64) }.ok() != Some("shinki.emu.multi_core") {
        return abi::UNSUPPORTED;
    }
    unsafe { output.write(ptr::from_ref(MULTI_CORE).cast()) };
    abi::OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuris_dialects_share_a_single_session_entry() {
        for name in [
            "YU-RIS (compiled ysbin)",
            "YU-RIS (2003 ysbin, script version 119)",
            "YU-RIS / ERIS (loose source)",
            "YU-RIS (standalone loose YST)",
        ] {
            let entry = ENGINES.iter().find(|e| e.upstream == engine_family_name(name)).unwrap();
            assert_eq!(entry.plugin, "crysirror-yu-ris");
        }
        assert_eq!(engine_family_name("YU-RIS (unknown)"), "YU-RIS (unknown)");
    }

    fn describe_test_core(table: *const abi::CoreApi) -> abi::Descriptor {
        let api = unsafe { table.as_ref() }.expect("non-null core");
        api.validate().unwrap();
        let mut descriptor = std::mem::MaybeUninit::uninit();
        let mut error = abi::Error::default();
        assert_eq!(
            unsafe { api.describe.unwrap()(descriptor.as_mut_ptr(), &mut error) },
            abi::OK
        );
        let descriptor = unsafe { descriptor.assume_init() };
        unsafe { descriptor.validate() }.unwrap();
        let fields = fields(&descriptor);
        let defaults: Vec<_> = fields
            .iter()
            .map(|field| abi::ConfigEntry {
                id: field.id,
                value: field.default_value,
            })
            .collect();
        unsafe { abi::validate_config(fields, &defaults) }.unwrap();
        descriptor
    }

    fn fields(descriptor: &abi::Descriptor) -> &[abi::ConfigField] {
        unsafe {
            abi::borrowed_array(
                descriptor.configuration,
                descriptor.configuration_count,
                128,
            )
        }
        .unwrap()
    }

    fn field_id(field: &abi::ConfigField) -> &str {
        unsafe { field.id.text(128) }.unwrap()
    }

    fn entry(id: &'static [u8], kind: u32, text: &[u8], integer: i64) -> abi::ConfigEntry {
        abi::ConfigEntry {
            id: abi::Bytes::from_static(id),
            value: abi::ConfigValue {
                kind,
                integer,
                text: abi::Bytes::new(text),
                ..QLIE_DISC_CHECK.default_value
            },
        }
    }

    #[test]
    fn patch_font_is_bounded_by_the_game_root() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("game");
        std::fs::create_dir_all(game.join("font")).unwrap();
        std::fs::write(game.join("font/test.ttf"), b"OTTO").unwrap();
        std::fs::write(root.path().join("outside.ttf"), b"OTTO").unwrap();
        assert_eq!(resolve_font(&game,Path::new("font/test.ttf")).unwrap(),game.join("font/test.ttf").canonicalize().unwrap());
        assert!(resolve_font(&game,Path::new("../outside.ttf")).is_err());
    }

    #[test]
    fn config_paths_describes_and_checks_fonts() {
        for api in APIS.iter().chain([&PACKAGE_API]) {
            let mut output = ptr::null();
            let extension = api.extension.unwrap();
            let name = abi::Bytes::from_static(abi::CONFIG_PATHS_EXTENSION);
            assert_eq!(unsafe { extension(name, 1, &mut output) }, abi::OK);
            assert_eq!(output, (&raw const CONFIG_PATHS).cast());
            assert_eq!(unsafe { extension(name, 2, &mut output) }, abi::INCOMPATIBLE);
            assert!(output.is_null());
        }
        assert_eq!(CONFIG_PATHS.header.version, 1);
        assert_eq!(CONFIG_PATHS.header.size, abi::ConfigPathsV1::HEADER.size);
        let fields =
            unsafe { abi::borrowed_array(CONFIG_PATHS.fields, CONFIG_PATHS.count, 1) }.unwrap();
        let [font] = fields else {
            panic!("expected one font picker")
        };
        assert_eq!(unsafe { font.field_id.text(128) }.unwrap(), "font_path");
        assert_eq!(unsafe { font.filter_label.text(64) }.unwrap(), "Font files");
        let suffixes =
            unsafe { abi::borrowed_array(font.extensions, font.extension_count, 3) }.unwrap();
        assert_eq!(
            suffixes
                .iter()
                .map(|v| unsafe { v.text(16) }.unwrap())
                .collect::<Vec<_>>(),
            ["ttf", "otf", "ttc"]
        );
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("private-font-fixture.ttf");
        let validate = |path: &Path| unsafe {
            font.validate.unwrap()(
                abi::Bytes::new(path.to_str().unwrap().as_bytes()),
                ptr::null_mut(),
            )
        };
        assert_eq!(validate(folder.path()), abi::INVALID_ARGUMENT);
        let mut error = abi::Error::default();
        assert_eq!(
            unsafe {
                font.validate.unwrap()(
                    abi::Bytes::new(path.to_str().unwrap().as_bytes()),
                    &mut error,
                )
            },
            abi::INVALID_ARGUMENT,
        );
        let message = std::str::from_utf8(&error.message[..error.message_len as usize]).unwrap();
        assert!(!message.is_empty());
        assert!(!message.contains("private-font-fixture.ttf"));
        for signature in [b"\0\x01\0\0", b"OTTO", b"ttcf", b"true"] {
            std::fs::write(&path, signature).unwrap();
            assert_eq!(validate(&path), abi::OK);
        }
        for invalid in [b"".as_slice(), b"OTT", b"bad!"] {
            std::fs::write(&path, invalid).unwrap();
            assert_eq!(validate(&path), abi::INVALID_ARGUMENT);
        }
        std::fs::write(&path, b"OTTO").unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(32 * 1024 * 1024 + 1)
            .unwrap();
        assert_eq!(validate(&path), abi::INVALID_ARGUMENT);
    }

    #[test]
    fn session_options_enforce_engine_schemas() {
        fn nls<const INDEX: usize>(adapter: &str, unsupported: &[u8]) {
            let options = unsafe { session_options::<INDEX>(&[]) }.unwrap();
            assert!(options.nls.is_none());
            let empty = entry(b"nls", abi::VALUE_ENUM, b"", 0);
            assert!(
                unsafe { session_options::<INDEX>(&[empty]) }
                    .unwrap()
                    .nls
                    .is_none()
            );
            for value in std::iter::once("auto")
                .chain(crysirror_launch::nls::options(adapter).iter().copied())
            {
                let entry = entry(b"nls", abi::VALUE_ENUM, value.as_bytes(), 0);
                let options = unsafe { session_options::<INDEX>(&[entry]) }.unwrap();
                assert_eq!(options.nls.as_deref(), (value != "auto").then_some(value));
            }
            assert!(
                unsafe {
                    session_options::<INDEX>(&[entry(b"nls", abi::VALUE_ENUM, unsupported, 0)])
                }
                .is_err()
            );
        }
        nls::<1>("avg32", b"western");
        nls::<2>("reallive", b"utf16");
        nls::<5>("bgi", b"western");
        nls::<6>("softpal", b"big5");
        nls::<7>("rfvp", b"big5");
        nls::<20>("cmvs", b"big5");
        nls::<8>("nscripter", b"gbk");
        nls::<17>("n2system", b"gbk");

        let font = |value| entry(b"font_path", abi::VALUE_STRING, value, 0);
        let steps = |value| entry(b"headless_steps_per_frame", abi::VALUE_INTEGER, b"", value);
        let flag = |id, value| entry(id, abi::VALUE_BOOL, b"", value);
        let locale = |value| entry(b"font_locale", abi::VALUE_ENUM, value, 0);
        let options = unsafe {
            session_options::<0>(&[
                font(b"example.ttf"),
                flag(b"skip_disc_check", 1),
                flag(b"mixed_resource_names", 1),
                locale(b"zh-Hans"),
                steps(8),
                entry(
                    b"headless_audio_device",
                    abi::VALUE_ENUM,
                    b"nullaudiodevice",
                    0,
                ),
            ])
        }
        .unwrap();
        assert_eq!(options.font_path.as_deref(), Some(Path::new("example.ttf")));
        assert!(
            options.skip_disc_check && options.mixed_resource_names && options.simplified_chinese
        );
        assert!(options.null_audio);
        assert_eq!(options.steps_per_frame, 8);
        for invalid in [
            steps(2),
            steps(9),
            flag(b"skip_disc_check", 2),
            flag(b"mixed_resource_names", 2),
            locale(b"en"),
            font(&[b'x'; 1025]),
        ] {
            assert!(unsafe { session_options::<0>(&[invalid]) }.is_err());
        }
        assert!(unsafe { session_options::<1>(&[flag(b"skip_disc_check", 1)]) }.is_err());
        assert!(unsafe { session_options::<0>(&[font(b""), font(b"")]) }.is_err());
        assert!(
            unsafe { session_options::<PACKAGE_INDEX>(&[font(b"")]) }
                .unwrap()
                .font_path
                .is_none()
        );

        use crysirror_wgpu::RenderingPath;
        const RENDER_INDEX: usize = 24;
        assert_eq!(ENGINES[RENDER_INDEX].plugin, "crysirror-cm3d2");
        let rendering = |value| entry(b"rendering_path", abi::VALUE_ENUM, value, 0);
        for (value, expected) in [
            (b"raster".as_slice(), RenderingPath::Raster),
            (b"compute_raytrace", RenderingPath::ComputeRaytrace),
            (b"hardware_raytrace", RenderingPath::HardwareRaytrace),
        ] {
            let options = unsafe { session_options::<RENDER_INDEX>(&[rendering(value)]) }.unwrap();
            assert!(options.rendering_path == expected);
        }
        assert!(unsafe { session_options::<RENDER_INDEX>(&[rendering(b"hybrid")]) }.is_err());
        assert!(unsafe { session_options::<3>(&[rendering(b"raster")]) }.is_err());

        let arguments = |value| entry(b"launch_arguments", abi::VALUE_STRING, value, 0);
        let options = unsafe {
            session_options::<3>(&[arguments(b"-debugwin=no -flag -label=a=b -debugwin=yes")])
        }
        .unwrap();
        assert_eq!(options.launch_arguments["-debugwin"], "no");
        assert_eq!(options.launch_arguments["-flag"], "yes");
        assert_eq!(options.launch_arguments["-label"], "a=b");
        assert!(unsafe { session_options::<3>(&[arguments(b"debugwin=no")]) }.is_err());
        assert!(unsafe { session_options::<3>(&[arguments(&[b'x'; 513])]) }.is_err());
        assert!(unsafe { session_options::<2>(&[arguments(b"-debugwin=no")]) }.is_err());
    }

    #[test]
    fn launch_options_keep_the_original_installed_save_directory() {
        use crysirror_launch::{core, detect};

        let game = tempfile::tempdir().unwrap();
        std::fs::write(
            game.path().join("0.txt"),
            b";fixture\n*define\ngame\n*start\nend\n",
        )
        .unwrap();
        let source = game.path().canonicalize().unwrap();
        let plan = detect::detect(&source).unwrap();
        assert_eq!(plan.project["clients"][0]["adapter"], "nscripter");
        let original = serde_json::from_value(plan.project).unwrap();
        let source_identity = crysirror_launch::source_path::SourcePath::local(&source).to_string();
        let expected = core::installed_state_dir(&original, &source_identity).unwrap();
        let fingerprint = expected.file_name().unwrap();

        // Header fixtures bypass host font discovery and exercise everything up to font loading.
        for (nls, signature) in [(None, b"OTTO"), (Some("utf8"), b"ttcf")] {
            let font = game.path().join(if nls.is_some() {
                "override.ttc"
            } else {
                "override.otf"
            });
            std::fs::write(&font, signature).unwrap();
            let state = tempfile::tempdir().unwrap();
            let expected = state.path().join("CrySirror").join(fingerprint);
            let _ = core::boot_headless_game(
                game.path(),
                None,
                Some(font),
                nls,
                Some(state.path()),
                |_| {},
                || false,
            );
            assert!(expected.is_dir());
            assert_eq!(
                std::fs::read_dir(expected.parent().unwrap())
                    .unwrap()
                    .count(),
                1
            );
        }

        let mut plan = detect::Plan {
            engine: "KiriKiri",
            project: serde_json::json!({
                "schema": 2, "name": "Fixture", "content_revision": "1", "canvas": [640, 480],
                "assets": "unused", "clients": [
                    {"name": "native", "adapter": "krkr", "game": "fixture",
                     "config": {"arguments": {"-debugwin": "no", "-keep": "yes"}}},
                ]
            }),
            profiles: Default::default(),
            mounts: Vec::new(),
            evidence: Vec::new(),
        };
        let before = serde_json::from_value(plan.project.clone()).unwrap();
        let args = entry(
            b"launch_arguments",
            abi::VALUE_STRING,
            b"-debugwin=yes -new=value",
            0,
        );
        unsafe { session_options::<3>(&[args]) }
            .unwrap()
            .configure(&mut plan);
        assert_eq!(
            plan.project["clients"][0]["config"]["arguments"],
            serde_json::json!({"-debugwin": "yes", "-keep": "yes", "-new": "value"})
        );
        let after = serde_json::from_value(plan.project).unwrap();
        assert_eq!(
            core::installed_state_dir(&before, "fixture").unwrap(),
            core::installed_state_dir(&after, "fixture").unwrap(),
        );
    }

    #[test]
    fn patch_languages_are_scoped_to_the_selected_engine() {
        let mut plan = crysirror_launch::detect::Plan {
            engine: "Siglus",
            project: serde_json::json!({"clients":[
                {"adapter":"siglus","config":{"scene":"Scene.pck","gameexe":"Gameexe.dat"}},
                {"adapter":"bgi","config":{}}
            ]}),
            profiles: Default::default(), mounts: Vec::new(), evidence: Vec::new(),
        };
        let language = entry(b"resource_language", abi::VALUE_ENUM, b"chs", 0);
        assert!(unsafe { session_options::<5>(&[language]) }.is_err());
        unsafe { session_options::<4>(&[language]) }.unwrap().configure(&mut plan);
        assert_eq!(plan.project["clients"][0]["config"]["scene"], "Scene.chs");
        assert_eq!(plan.project["clients"][0]["config"]["gameexe"], "Gameexe.chs");
        assert_eq!(plan.project["clients"][1]["config"], serde_json::json!({}));
        for label in ["sjis", "gbk", "big5", "utf8"] {
            let mut p = serde_json::json!({"clients":[{"adapter":"bgi","config":{}}]});
            crysirror_launch::nls::apply(&mut p, Some(label)).unwrap();
            assert_eq!(p["clients"][0]["config"]["scenario_encoding"], label);
        }
    }

    #[test]
    fn integrated_display_options_follow_their_adapter() {
        let face = entry(b"font_face_index", abi::VALUE_INTEGER, b"", 2);
        let hidpi = entry(b"hidpi_text", abi::VALUE_BOOL, b"", 1);
        assert!(unsafe { session_options::<7>(&[face]) }.is_err());
        assert!(unsafe { session_options::<4>(&[hidpi]) }.is_err());
        let options = unsafe { session_options::<5>(&[face, hidpi]) }.unwrap();
        let mut plan = crysirror_launch::detect::Plan {
            engine: "BGI",
            project: serde_json::json!({"clients": [
                {"adapter": "bgi", "config": {}},
                {"adapter": "rfvp", "config": {}},
            ]}),
            profiles: Default::default(),
            mounts: Vec::new(),
            evidence: Vec::new(),
        };
        options.configure(&mut plan);
        assert_eq!(plan.project["clients"][0]["config"], serde_json::json!({"font_face_index":2,"hidpi_text":true}));
        assert_eq!(plan.project["clients"][1]["config"], serde_json::json!({}));
    }

    #[test]
    fn engine_dropdowns_preserve_defaults_and_override_only_their_adapter() {
        let original = serde_json::json!({"clients": [
            {"adapter": "softpal", "config": {"lang": "jp", "nls": "gbk"}},
            {"adapter": "krkr", "config": {"locale": "ja-JP", "arguments": {"-debugwin": "no"}}},
        ]});
        let mut plan = crysirror_launch::detect::Plan {
            engine: "SoftPAL",
            project: original.clone(),
            profiles: Default::default(),
            mounts: Vec::new(),
            evidence: Vec::new(),
        };
        for (language, locale) in [(b"auto".as_slice(), b"auto".as_slice()), (b"tc", b"zh-TW")] {
            let language = entry(b"lang", abi::VALUE_ENUM, language, 0);
            let locale = entry(b"locale", abi::VALUE_ENUM, locale, 0);
            assert!(unsafe { session_options::<3>(&[language]) }.is_err());
            assert!(unsafe { session_options::<6>(&[locale]) }.is_err());
            unsafe { session_options::<6>(&[language]) }
                .unwrap()
                .configure(&mut plan);
            unsafe { session_options::<3>(&[locale]) }
                .unwrap()
                .configure(&mut plan);
            if unsafe { language.value.text.text(16) }.unwrap() == "auto" {
                assert_eq!(plan.project, original);
            }
        }
        assert_eq!(
            plan.project["clients"][0]["config"],
            serde_json::json!({"lang": "tc", "nls": "gbk"})
        );
        assert_eq!(
            plan.project["clients"][1]["config"],
            serde_json::json!({"locale": "zh-TW", "arguments": {"-debugwin": "no"}})
        );
    }

    fn yst_fixture(root: &Path) -> std::path::PathBuf {
        let yst = root.join("yst");
        std::fs::create_dir_all(yst.join("config")).unwrap();
        std::fs::create_dir_all(yst.join("script")).unwrap();
        std::fs::write(
            yst.join("config/projectconfig.txt"),
            b"SYSTEMMODE[RX=640 RY=480]\nSYSTEMMODE[SOUND=1]",
        )
        .unwrap();
        std::fs::write(yst.join("script/system.yst"), b"#SYSTEM_START\nEND[]").unwrap();
        yst
    }

    #[test]
    #[ignore = "requires a desktop graphics adapter"]
    fn standalone_yst_opens_a_null_audio_session() {
        unsafe extern "C" fn active(_: *mut std::ffi::c_void, _: u64) -> u32 {
            0
        }
        let root = tempfile::tempdir().unwrap();
        let game = yst_fixture(root.path());
        let index = detect::<PACKAGE_INDEX>(&game, None, false).unwrap();
        assert_eq!(ENGINES[index].plugin, "crysirror-yu-ris");
        let services = Session::services(
            1,
            abi::CancellationService {
                context: ptr::null_mut(),
                is_cancelled: Some(active),
            },
            None,
        );
        let options = session::Options {
            null_audio: true,
            state_base: Some(root.path().join("state")),
            ..Default::default()
        };
        let (session, surface) = Session::start(services, game, options).unwrap();
        session.stop().unwrap();
        surface.validate().unwrap();
    }

    #[test]
    fn package_selects_cocos2d_tyrano_and_yst_installations() {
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
        let yst = yst_fixture(root.path());
        for (folder, plugin) in [
            (yst, "crysirror-yu-ris"),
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
        assert_eq!(
            fields(&package).iter().map(field_id).collect::<Vec<_>>(),
            [
                "font_path",
                "headless_audio_device",
                "headless_steps_per_frame",
                "screen_text"
            ]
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
        let directory = unsafe { &*multi_core.cast::<abi::MultiCoreV1>() };
        assert_eq!(
            unsafe { directory.implementations() }.unwrap().len(),
            ENGINES.len()
        );
        assert_eq!(unsafe { directory.find("missing") }, Err(abi::NO_MATCH));

        // The package ID is a query alias for the router, not a logical engine.
        let mut engines: Vec<_> = ENGINES.iter().collect();
        engines.sort_unstable_by_key(|engine| engine.plugin);
        assert!(
            engines
                .windows(2)
                .all(|pair| pair[0].plugin < pair[1].plugin)
        );
        let rows = runtime["implementations"].as_array().unwrap();
        assert_eq!(rows.len(), engines.len());
        for (row, engine) in rows.iter().zip(engines) {
            assert_eq!(row["plugin_id"], engine.plugin);
            let selected = unsafe { directory.find(engine.plugin) }.unwrap();
            assert!(!ptr::eq(selected, package_api));
            let descriptor = describe_test_core(selected);
            // Semantic scene captions do not replace the text rendered by the VM.
            assert!(unsafe { descriptor.supports(b"shinki.emu.caption_output", 1) }.unwrap());
            assert!(!unsafe { descriptor.supports(abi::CAP_TEXT_HOOK, 1) }.unwrap());
            assert_eq!(
                row["plugin_id"],
                unsafe { descriptor.plugin_id.text(128) }.unwrap()
            );
            assert_eq!(
                row["family_id"],
                unsafe { descriptor.family_id.text(128) }.unwrap()
            );
            let fields = fields(&descriptor);
            let mut expected = vec![
                "font_path",
                "headless_audio_device",
                "headless_steps_per_frame",
                "screen_text",
            ];
            let adapter = match engine.plugin {
                "crysirror-reallive" => "reallive",
                "crysirror-avg32" => "avg32",
                "crysirror-fvp" => "rfvp",
                "crysirror-cmvs" => "cmvs",
                "crysirror-softpal" => "softpal",
                "crysirror-onscripter" => "nscripter",
                "crysirror-ethornell" => "bgi",
                "crysirror-n2system" => "n2system",
                _ => "",
            };
            if !adapter.is_empty() {
                expected.push("nls");
                let nls = fields
                    .iter()
                    .find(|field| field_id(field) == "nls")
                    .unwrap();
                let choices =
                    unsafe { abi::borrowed_array(nls.choices, nls.choice_count, 7) }.unwrap();
                let expected_choices: Vec<_> = std::iter::once("auto")
                    .chain(crysirror_launch::nls::options(adapter).iter().copied())
                    .collect();
                assert_eq!(
                    choices
                        .iter()
                        .map(|value| unsafe { value.text(64) }.unwrap())
                        .collect::<Vec<_>>(),
                    expected_choices
                );
                assert_eq!(unsafe { nls.default_value.text.text(64) }.unwrap(), "auto");
            }
            match engine.plugin {
                "crysirror-qlie" => {
                    expected.extend(["skip_disc_check", "font_locale", "mixed_resource_names"])
                }
                "crysirror-cm3d2"
                | "crysirror-com3d2"
                | "crysirror-unity"
                | "crysirror-naughty-dog" => expected.push("rendering_path"),
                "crysirror-krkr" => expected.extend(["launch_arguments", "locale"]),
                "crysirror-softpal" => expected.push("lang"),
                "crysirror-cmvs" => expected.push("font_face_index"),
                "crysirror-siglus" => expected.extend(["font_face_index", "resource_language"]),
                "crysirror-ethornell" => expected.extend(["font_face_index", "hidpi_text"]),
                _ => {}
            }
            assert_eq!(
                fields.iter().map(field_id).collect::<Vec<_>>(),
                expected,
                "{}",
                engine.plugin
            );
        }
    }
}
