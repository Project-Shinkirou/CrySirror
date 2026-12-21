// SPDX-License-Identifier: MPL-2.0
use shinki_emu_build::{BuildAsset, CoreBuildManifest, write_core_build_manifest};
use std::{env, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).canonicalize()?;
    let workspace = here.join("../..").canonicalize()?;
    match env::var("CARGO_CFG_TARGET_OS")?.as_str() {
        "ios" => println!(
            "cargo:rustc-link-arg-cdylib=-Wl,-install_name,@rpath/CrySirror.framework/CrySirror"
        ),
        "linux" if env::var("CARGO_CFG_TARGET_ENV")?.as_str() == "ohos" => println!(
            "cargo:rustc-link-arg-cdylib=-Wl,--no-undefined,-z,max-page-size=4096,-soname,libshinki_emu_crysirror.so"
        ),
        "android" | "linux" => println!("cargo:rustc-link-arg-cdylib=-Wl,-rpath,$ORIGIN"),
        _ => {}
    }
    if env::var("CARGO_CFG_TARGET_ENV")?.as_str() == "ohos" {
        println!("cargo:rerun-if-changed=src/ohos_audio.c");
        cc::Build::new()
            .file("src/ohos_audio.c")
            .warnings_into_errors(true)
            .compile("crysirror_ohos_audio");
        println!("cargo:rustc-link-lib=dylib=ohaudio");
    }
    let mut manifest = CoreBuildManifest::new("crysirror-nightly", "rust-cdylib")?;
    for (source, target) in [
        (workspace.join("LICENSE"), "LICENSE"),
        (here.join("MODIFICATIONS.md"), "MODIFICATIONS.md"),
        (
            workspace.join("crates/crysirror-formats-arc/LICENSE.md"),
            "archive-formats-LICENSE.md",
        ),
        (
            workspace.join("crates/crysirror-minori/LICENSE-GPL-3.0"),
            "GPL-3.0.txt",
        ),
        (
            workspace.join("crates/crysirror-codec-wmv/COPYING.LGPLv2.1"),
            "LGPL-2.1.txt",
        ),
        (
            workspace.join("crates/crysirror-codec-wmv/NOTICE.md"),
            "WMV-WMA-NOTICE.md",
        ),
    ] {
        println!("cargo:rerun-if-changed={}", source.display());
        manifest.licenses.push(BuildAsset {
            source,
            dest: format!("licenses/crysirror-nightly/{target}"),
        });
    }
    write_core_build_manifest(&manifest)?;
    Ok(())
}
