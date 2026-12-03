// SPDX-License-Identifier: MPL-2.0
use shinki_emu_build::{BuildAsset, CoreBuildManifest, write_core_build_manifest};
use std::{env, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).canonicalize()?;
    let workspace = here.join("../..").canonicalize()?;
    let mut manifest = CoreBuildManifest::new("CrySirror", "rust-cdylib")?;
    for (source, target) in [
        (workspace.join("LICENSE"), "LICENSE"),
        (here.join("MODIFICATIONS.md"), "MODIFICATIONS.md"),
        (
            workspace.join("crates/crysirror-formats-arc/LICENSE.md"),
            "archive-formats-LICENSE.md",
        ),
    ] {
        println!("cargo:rerun-if-changed={}", source.display());
        manifest.licenses.push(BuildAsset {
            source,
            dest: format!("licenses/CrySirror/{target}"),
        });
    }
    write_core_build_manifest(&manifest)?;
    Ok(())
}
