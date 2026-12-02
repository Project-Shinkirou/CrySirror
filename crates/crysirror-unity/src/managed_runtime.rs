// SPDX-License-Identifier: MPL-2.0
//! Prepare a Unity Mono assembly and its exact references on the asset worker.
//! The caller owns execution, Unity native bindings, and frame scheduling.
use anyhow::{Context, Result, ensure};
use crysirror_core::{
    path::{Mount, VfsPath},
    service::AssetReader,
};
use crysirror_dotnet::{
    MAX_ASSEMBLY_BYTES,
    clr::{ResourceLimits, Runtime, RuntimeConfig, metadata::AssemblyIdentity},
};
use std::{collections::VecDeque, sync::Arc};

/// Mono remaps desktop framework assemblies to its installed profile. Use the
/// version supplied by the game's Managed folder for these known identities.
/// See Mono's framework_assemblies and mono_assembly_remap_version.
fn mono_framework_identity(requested: &AssemblyIdentity) -> Option<AssemblyIdentity> {
    const V4: [u16; 4] = [4, 0, 0, 0];
    const ECMA: [u8; 8] = [0xb7, 0x7a, 0x5c, 0x56, 0x19, 0x34, 0xe0, 0x89];
    const MSFINAL: [u8; 8] = [0xb0, 0x3f, 0x5f, 0x7f, 0x11, 0xd5, 0x0a, 0x3a];
    const MONO: [u8; 8] = [0x07, 0x38, 0xeb, 0x9f, 0x13, 0x2e, 0xd7, 0x56];
    let matches_framework = match requested.name.as_str() {
        // Unity's desktop Mono profile ships v4 framework companions.
        "mono.posix" | "mono.webbrowser" => requested.public_key_token == Some(MONO),
        "accessibility"
        | "system"
        | "system.configuration"
        | "system.core"
        | "system.data"
        | "system.data.datasetextensions"
        | "system.design"
        | "system.directoryservices"
        | "system.drawing"
        | "system.drawing.design"
        | "system.enterpriseservices"
        | "system.numerics"
        | "system.runtime.serialization"
        | "system.security"
        | "system.transactions"
        | "system.web"
        | "system.web.services"
        | "system.windows.forms"
        | "system.xml"
        | "system.xml.linq" => matches!(requested.public_key_token, Some(ECMA | MSFINAL)),
        _ => false,
    };
    if !requested.culture.is_empty() || requested.content_type != 0 || !matches_framework {
        return None;
    }
    let mut target = requested.clone();
    target.version = if requested.name == "system.windows.forms"
        && requested.version == V4
        && requested.public_key_token == Some(ECMA)
    {
        // Some Unity desktop distributions retain the v2 Windows Forms
        // companion even though other shipped framework DLLs request v4.
        [2, 0, 0, 0]
    } else if requested.version != [0; 4] && requested.version < V4 {
        V4
    } else {
        return None;
    };
    Some(target)
}

/// Open the selected script DLL and its dependencies under one Managed directory.
/// The opener comes from the installed game's asset capability (loose or remote).
/// No managed method is invoked, and a failure drops the entire new domain.
pub fn load_script_domain(
    directory: &VfsPath,
    script: &str,
    config: RuntimeConfig,
    limits: ResourceLimits,
    open: impl FnMut(&VfsPath) -> Result<Arc<dyn AssetReader>>,
) -> Result<(Runtime, usize)> {
    load_player_domain(directory, script, &[], config, limits, open)
}

/// Scene scripts and build-time initialization methods can belong to DLLs
/// outside the transitive references of Assembly-CSharp.
pub(crate) fn load_player_domain(
    directory: &VfsPath,
    script: &str,
    other_scripts: &[String],
    config: RuntimeConfig,
    limits: ResourceLimits,
    mut open: impl FnMut(&VfsPath) -> Result<Arc<dyn AssetReader>>,
) -> Result<(Runtime, usize)> {
    ensure!(
        directory.mount() == Mount::Asset,
        "Managed directory must be on the asset mount"
    );
    let mut vm = Runtime::with_game_config(config);
    vm.set_resource_limits(limits.clone())?;
    let mut remaining = limits.max_metadata_bytes.unwrap_or(usize::MAX);
    let mut load = |vm: &mut Runtime, filename: &str| -> Result<usize> {
        ensure!(
            !filename.is_empty()
                && filename != "."
                && filename != ".."
                && !filename.contains(['/', '\\', ':'])
                && !filename.chars().any(char::is_control),
            "invalid managed assembly filename"
        );
        let path = VfsPath::new(
            Mount::Asset,
            &format!("{}/{filename}", directory.relative()),
        )?;
        let reader = open(&path).with_context(|| format!("open {}", path.relative()))?;
        let limit = remaining
            .min(MAX_ASSEMBLY_BYTES)
            .min(limits.max_metadata_image_bytes.unwrap_or(usize::MAX));
        let bytes = crysirror_resource::read_all(reader.as_ref(), limit as u64)
            .with_context(|| format!("read {}", path.relative()))?;
        let id = vm
            .load_assembly(&bytes)
            .with_context(|| format!("load {}", path.relative()))?;
        remaining -= bytes.len();
        Ok(id)
    };

    let root = load(&mut vm, script)?;
    let mut pending = VecDeque::from([root]);
    for filename in other_scripts {
        let name = filename
            .strip_suffix(".dll")
            .context("Unity script assembly extension")?;
        if !vm
            .assemblies()
            .any(|(_, a)| a.name.eq_ignore_ascii_case(name))
        {
            let id = load(&mut vm, filename)?;
            ensure!(
                vm.assembly(id)?.name.eq_ignore_ascii_case(name),
                "Unity script assembly name mismatch for {filename}"
            );
            pending.push_back(id);
        }
    }
    while let Some(id) = pending.pop_front() {
        let assembly = vm.assembly(id)?;
        let parent = assembly.name.clone();
        for reference in assembly.references.clone() {
            if vm.resolve_assembly_reference(id, reference.token).is_ok() {
                continue;
            }
            let identity = reference.identity()?;
            let framework = mono_framework_identity(&identity);
            if let Some(target) = &framework
                && vm
                    .assemblies()
                    .any(|(_, assembly)| assembly.identity().ok().as_ref() == Some(target))
            {
                vm.add_assembly_redirect(identity, target.clone())?;
                continue;
            }
            let dep = load(&mut vm, &format!("{}.dll", reference.name))
                .with_context(|| format!("{parent} requires {identity}"))?;
            let actual = vm.assembly(dep)?.identity()?;
            if actual != identity {
                ensure!(
                    framework.as_ref() == Some(&actual),
                    "requested [{identity}], found [{actual}]"
                );
                vm.add_assembly_redirect(identity, actual)?;
            }
            pending.push_back(dep);
        }
    }
    Ok((vm, root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crysirror_core::service::MemoryAssetReader;
    use crysirror_dotnet::clr::Value;

    const SCRIPT: &[u8] =
        include_bytes!("../../crysirror-dotnet/tests/fixtures/UnityScript.dll.bytes");
    const SHIM: &[u8] =
        include_bytes!("../../crysirror-dotnet/tests/fixtures/UnityEngine.TestShim.dll.bytes");

    #[test]
    fn mono_unifies_framework_versions_with_an_unchanged_identity() {
        let mut requested = AssemblyIdentity {
            name: "system.drawing".into(),
            version: [2, 0, 0, 0],
            culture: String::new(),
            public_key_token: Some([0xb0, 0x3f, 0x5f, 0x7f, 0x11, 0xd5, 0x0a, 0x3a]),
            content_type: 0,
        };
        let mut target = requested.clone();
        target.version = [4, 0, 0, 0];
        assert_eq!(mono_framework_identity(&requested), Some(target));
        requested.name = "mono.webbrowser".into();
        requested.version = [0, 5, 0, 0];
        requested.public_key_token = Some([0x07, 0x38, 0xeb, 0x9f, 0x13, 0x2e, 0xd7, 0x56]);
        assert_eq!(
            mono_framework_identity(&requested).unwrap().version,
            [4, 0, 0, 0]
        );
        requested.name = "system.windows.forms".into();
        requested.version = [4, 0, 0, 0];
        requested.public_key_token = Some([0xb7, 0x7a, 0x5c, 0x56, 0x19, 0x34, 0xe0, 0x89]);
        assert_eq!(
            mono_framework_identity(&requested).unwrap().version,
            [2, 0, 0, 0]
        );
        requested.public_key_token = Some([0x33; 8]);
        assert_eq!(mono_framework_identity(&requested), None);
        requested.name = "game.script".into();
        assert_eq!(mono_framework_identity(&requested), None);
    }

    #[test]
    fn resolves_game_dependencies_through_one_asset_root() {
        let directory = VfsPath::new(Mount::Asset, "Game_Data/Managed").unwrap();
        let mut opened = Vec::new();
        let (mut vm, root) = load_script_domain(
            &directory,
            "UnityScript.dll",
            RuntimeConfig::default(),
            ResourceLimits::default(),
            |path| {
                opened.push(path.relative().to_owned());
                let bytes = match path.relative() {
                    "Game_Data/Managed/UnityScript.dll" => SCRIPT,
                    "Game_Data/Managed/UnityEngine.TestShim.dll" => SHIM,
                    other => anyhow::bail!("unexpected read {other}"),
                };
                Ok(Arc::new(MemoryAssetReader(Arc::from(bytes))))
            },
        )
        .unwrap();
        assert_eq!(opened.len(), 2);
        assert_eq!(
            vm.invoke_static(root, "Fixtures.UnityCases", "RunManagedOnly", &[])
                .unwrap(),
            Some(Value::I32(579))
        );
    }

    #[test]
    fn rejects_wrong_identity_and_traversal() {
        let dir = VfsPath::new(Mount::Asset, "Managed").unwrap();
        let result = load_script_domain(
            &dir,
            "../bad.dll",
            RuntimeConfig::default(),
            ResourceLimits::default(),
            |_| panic!("escaped asset root"),
        );
        assert!(result.is_err());
        let result = load_script_domain(
            &dir,
            "UnityScript.dll",
            RuntimeConfig::default(),
            ResourceLimits::default(),
            |path| {
                let bytes = if path.relative() == "Managed/UnityScript.dll" {
                    SCRIPT
                } else {
                    include_bytes!("../../crysirror-dotnet/tests/fixtures/Fixture.dll.bytes")
                };
                Ok(Arc::new(MemoryAssetReader(Arc::from(bytes))))
            },
        );
        assert!(result.err().unwrap().to_string().contains("requested ["));
    }
}
