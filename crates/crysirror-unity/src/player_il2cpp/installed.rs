// SPDX-License-Identifier: MPL-2.0
//! Shared opt-in tests against the installed Win64 player's metadata and ABI.
//! The harness does not load a scene or open a save.
use super::{GuestBridge, Machine, Rc, Runtime, RuntimeConfig, engine_calls::Coverage, metadata};
use crysirror_guest_x64::{Files, Res, Stat, il2cpp::Il2Cpp};
use std::{path::PathBuf, sync::Arc};

struct Data(PathBuf);
impl Data {
    fn path(&self, path: &str) -> Option<PathBuf> {
        let p = self.0.join(path).canonicalize().ok()?;
        p.starts_with(&self.0).then_some(p)
    }
}
impl Files for Data {
    fn read(&self, path: &str) -> Option<Arc<Vec<u8>>> {
        std::fs::read(self.path(path)?).ok().map(Arc::new)
    }
    fn stat(&self, path: &str) -> Option<Stat> {
        let meta = std::fs::metadata(self.path(path)?).ok()?;
        Some(if meta.is_dir() {
            Stat::Directory
        } else {
            Stat::File(meta.len())
        })
    }
}

pub(super) fn boot() -> Res<(Runtime, Rc<GuestBridge>, Coverage)> {
    let root = PathBuf::from(std::env::var_os("CRYSIRROR_IL2CPP_GAME").unwrap())
        .canonicalize()
        .unwrap();
    let version = std::env::var("UNITY_FRAMEWORK_VERSION").unwrap();
    let data = std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .find(|s| s.ends_with("_Data"))
        .unwrap();
    let image = std::fs::read(root.join("GameAssembly.dll")).unwrap();
    let mut m = Machine::new(Box::new(Data(root)), true)?;
    m.load(&image, "GameAssembly.dll")?;
    let g = Arc::new(Il2Cpp::start(&mut m, &data)?);
    let mut vm = Runtime::with_game_config(RuntimeConfig::default());
    let mut limits = crysirror_dotnet::clr::ResourceLimits::default();
    limits.max_loaded_assemblies = Some(1024);
    limits.max_metadata_bytes = Some(512 << 20);
    vm.set_resource_limits(limits).unwrap();
    let metadata = metadata::populate(&mut m, &g, &mut vm)?;
    let e = crate::native::session::empty_engine_for_target(&version, [640, 360], Some(19));
    crate::native::bind::install(&mut vm, &e);
    let (bridge, coverage) = GuestBridge::new(m, g.clone(), e, metadata, &mut vm, &image)?;
    Ok((vm, bridge, coverage))
}
