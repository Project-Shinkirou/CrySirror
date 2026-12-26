// SPDX-License-Identifier: MPL-2.0
//! Runtime mounts over an injected browser capability. Readers snapshot the
//! provider order before I/O, so adding a patch never changes an open stream.
use super::*;
use crysirror_core::{
    service::{AssetReader, StorageMetadata, StorageWrite},
    vfs::strip_mount,
};
use std::{collections::BTreeSet, sync::RwLock};

#[derive(Clone)]
struct MountEntry {
    point: String,
    provider: Arc<dyn VfsProvider>,
    fallback: bool,
}
#[derive(Clone, Default)]
struct Layers {
    entries: Vec<MountEntry>,
    loose: BTreeSet<String>,
}
pub(super) struct Mounted {
    source: Arc<dyn ClientStorage>,
    layers: RwLock<Arc<Layers>>,
}
impl Mounted {
    pub(super) fn new(source: Arc<dyn ClientStorage>) -> Self {
        Self {
            source,
            layers: Default::default(),
        }
    }
    fn snapshot(&self) -> Result<Arc<Layers>> {
        self.layers
            .read()
            .map(|v| v.clone())
            .map_err(|_| Error::Io("browser mounts".into()))
    }
    pub(super) fn mount(
        &self,
        point: &str,
        provider: Arc<dyn VfsProvider>,
        fallback: bool,
    ) -> Result<()> {
        let point = if point.is_empty() {
            String::new()
        } else {
            VfsPath::new(Mount::Asset, point)?.relative().to_owned()
        };
        let mut layers = self
            .layers
            .write()
            .map_err(|_| Error::Io("browser mounts".into()))?;
        if layers.entries.len() >= MAX_PROVIDER_MOUNTS {
            return Err(Error::Limit("provider mounts"));
        }
        let entries = &mut Arc::make_mut(&mut *layers).entries;
        let item = MountEntry {
            point,
            provider,
            fallback,
        };
        if fallback {
            entries.push(item)
        } else {
            entries.insert(0, item)
        }
        Ok(())
    }
    pub(super) fn loose_files(&self, paths: impl IntoIterator<Item = String>) -> Result<()> {
        let mut names = BTreeSet::new();
        for name in paths {
            if VfsPath::new(Mount::Asset, &name)?.relative() != name {
                return Err(Error::Invalid("noncanonical loose file"));
            }
            names.insert(name);
        }
        let mut layers = self
            .layers
            .write()
            .map_err(|_| Error::Io("browser mounts".into()))?;
        Arc::make_mut(&mut *layers).loose.extend(names);
        Ok(())
    }
    pub(super) fn mounts(&self) -> Vec<(String, &'static str)> {
        self.snapshot()
            .map(|layers| {
                layers
                    .entries
                    .iter()
                    .map(|e| (e.point.clone(), e.provider.kind()))
                    .collect()
            })
            .unwrap_or_default()
    }
    fn lookup(&self, path: &VfsPath) -> Result<Option<(MountEntry, String)>> {
        if path.mount() != Mount::Asset {
            return Ok(None);
        }
        let layers = self.snapshot()?;
        let name = path.relative();
        if layers.entries.is_empty() {
            return Ok(None);
        }
        if layers.loose.contains(name) && self.source.metadata(Mount::Asset, name)?.is_some() {
            return Ok(None);
        }
        for entry in &layers.entries {
            let Some(member) = strip_mount(&entry.point, name) else {
                continue;
            };
            if entry.fallback && self.source.metadata(Mount::Asset, name)?.is_some() {
                return Ok(None);
            }
            if entry.provider.exists(member) {
                return Ok(Some((entry.clone(), member.to_owned())));
            }
        }
        Ok(None)
    }
}
impl ClientStorage for Mounted {
    fn read(&self, path: &VfsPath) -> Result<Vec<u8>> {
        match self.lookup(path)? {
            Some((e, name)) => e.provider.read(&name),
            None => self.source.read(path),
        }
    }
    fn open_asset(&self, path: &VfsPath) -> Result<Arc<dyn AssetReader>> {
        match self.lookup(path)? {
            Some((e, name)) => e.provider.open(&name),
            None => self.source.open_asset(path),
        }
    }
    fn open_read(&self, path: &VfsPath) -> Result<Arc<dyn AssetReader>> {
        if path.mount() == Mount::Asset {
            self.open_asset(path)
        } else {
            self.source.open_read(path)
        }
    }
    fn exists(&self, path: &VfsPath) -> bool {
        match self.lookup(path) {
            Ok(Some(_)) => true,
            Ok(None) => self
                .source
                .metadata(path.mount(), path.relative())
                .map(|meta| meta.is_some())
                .unwrap_or_else(|_| self.source.exists(path)),
            Err(_) => false,
        }
    }
    fn metadata(&self, mount: Mount, relative: &str) -> Result<Option<StorageMetadata>> {
        if mount == Mount::Asset && !relative.is_empty() {
            let path = VfsPath::new(mount, relative)?;
            if let Some((entry, name)) = self.lookup(&path)? {
                return Ok(Some(StorageMetadata {
                    is_directory: false,
                    size: Some(entry.provider.open(&name)?.len()?),
                    created_ms: None,
                    modified_ms: None,
                    accessed_ms: None,
                }));
            }
        }
        self.source.metadata(mount, relative)
    }
    fn list(&self, mount: Mount, dir: &str) -> Result<Vec<String>> {
        if mount != Mount::Asset {
            return self.source.list(mount, dir);
        }
        let mut names: BTreeSet<String> = match self.source.list(mount, dir) {
            Ok(v) => v.into_iter().collect(),
            Err(Error::NotFound) => BTreeSet::new(),
            Err(e) => return Err(e),
        };
        for e in &self.snapshot()?.entries {
            if let Some(relative) = strip_mount(dir, &e.point).filter(|s| !s.is_empty()) {
                names.insert(relative.split('/').next().unwrap().to_string());
                continue;
            }
            let Some(relative) = (if dir == e.point {
                Some("")
            } else {
                strip_mount(&e.point, dir)
            }) else {
                continue;
            };
            match e.provider.list_dir(relative) {
                Ok(children) => names.extend(children),
                Err(Error::NotFound | Error::Unsupported(_)) => (),
                Err(err) => return Err(err),
            }
        }
        Ok(names.into_iter().collect())
    }
    fn begin_write_atomic(
        &self,
        path: &VfsPath,
        bytes: Arc<[u8]>,
    ) -> Result<Box<dyn StorageWrite>> {
        self.source.begin_write_atomic(path, bytes)
    }
    fn write_atomic(&self, path: &VfsPath, bytes: &[u8]) -> Result<()> {
        self.source.write_atomic(path, bytes)
    }
    fn remove(&self, path: &VfsPath) -> Result<()> {
        self.source.remove(path)
    }
    fn read_only(&self, mount: Mount, path: &str) -> Result<bool> {
        self.source.read_only(mount, path)
    }
    fn container_mount(&self, source: &str) -> Result<Option<String>> {
        Ok(self
            .snapshot()?
            .entries
            .iter()
            .find(|e| e.provider.container_source() == Some(source))
            .map(|e| e.point.clone()))
    }
    fn served_by_container(&self, path: &VfsPath) -> bool {
        self.lookup(path).is_ok_and(|p| p.is_some())
    }
    fn serving_container(&self, path: &VfsPath) -> Option<(String, String)> {
        let (entry, name) = self.lookup(path).ok()??;
        Some((
            entry.provider.container_source_for(&name)?.to_owned(),
            entry.point,
        ))
    }
}
