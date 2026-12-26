// Keep local edition bindings separate from generated upstream records.
// Both Chinese releases ship the same CMVS 3.24 x64 runtime. The 2013
// profile predates the gesture commands used by this revision of main.ps3.
use super::{GameData, file};

pub(super) static GAMES: &[GameData] = &[
    // Chinese distribution with the same original scenario bank and a distinct startup script.
    GameData {
        game: "hapymaher-cn",
        profile: "cmvs-20140217",
        start_scripts: &[
            file("data/pack/start.ps3", "afea766208410ea1903ea803487372cebf79ea343bccfcc8bf86cb1184475168"),
        ],
        script_archive: file("data/pack/script.cpz", "ae25d8e3bd2a2f7539c81dafe0b6cba445c5c346c6c26f7702337e10a86ed103"),
        game_id: 0x17500003,
        executables: &[
            file("cmvs64.exe", "3f3ff8e74027166b16f4e279ce63d3cbee71abf4a5629e3fded33141b3e3b44d"),
            file("cmvs32.exe", "d5d329cb73dd80510259c0f6318feeef5b3224ccffd73f1e13e3fc93dfcc33aa"),
        ],
        skip_auto_resume: None,
    },
    // Chinese distribution with the same original scenario bank and a distinct startup script.
    GameData {
        game: "hapymaherfd-cn",
        profile: "cmvs-20140217",
        start_scripts: &[
            file("data/pack/start.ps3", "9e4deb1b1c526d1abdee18fedbf7da622fc09a0e23550bc32e928146b6ba72f0"),
        ],
        script_archive: file("data/pack/script.cpz", "13f8699c9ca44cd43731526aaf0abb5166026c2248d028aadcdd0d80ebcd1ea6"),
        game_id: 0x17500003,
        executables: &[
            file("cmvs64.exe", "3f3ff8e74027166b16f4e279ce63d3cbee71abf4a5629e3fded33141b3e3b44d"),
            file("cmvs32.exe", "9bc51d7f3f9170cb953b20d2b7cb7c2a1e7e7c6e0dd1e0dcb48969298dcf3646"),
        ],
        skip_auto_resume: None,
    },
];
