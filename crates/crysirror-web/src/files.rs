// SPDX-License-Identifier: MPL-2.0
//! Immutable, explicitly imported browser files; no ambient filesystem access.
use crysirror_core::{
    Error, Result,
    path::{Mount, VfsPath},
    service::{AssetReader, ClientStorage, MemoryAssetReader, StorageMetadata},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub const MAX_IMPORT_BYTES: usize = 256 * 1024 * 1024;
pub const MAX_IMPORT_FILE_BYTES: usize = 64 * 1024 * 1024;
/// Files are admitted once before the Runtime starts. Asset reads never start
/// a hidden network request, block on a browser promise, or expose disk paths.
#[derive(Default)]
pub struct ImportedFiles {
    files: BTreeMap<String, Arc<dyn AssetReader>>,
    #[cfg(feature = "shinki-installed")]
    spellings: BTreeMap<String, String>,
    bytes: usize,
}
impl ImportedFiles {
    pub fn insert(&mut self, relative: &str, bytes: Vec<u8>) -> Result<()> {
        let len = bytes.len();
        self.insert_reader(relative, Arc::new(MemoryAssetReader(bytes.into())), len)
    }
    fn insert_reader(
        &mut self,
        relative: &str,
        reader: Arc<dyn AssetReader>,
        resident: usize,
    ) -> Result<()> {
        let name = VfsPath::new(Mount::Asset, relative)?.relative().to_owned();
        if self.files.contains_key(&name) {
            return Err(Error::Invalid("duplicate imported file"));
        }
        if resident > MAX_IMPORT_FILE_BYTES
            || self.files.len() >= 65536
            || self
                .bytes
                .checked_add(resident)
                .is_none_or(|n| n > MAX_IMPORT_BYTES)
        {
            return Err(Error::Limit("browser imported files"));
        }
        let child_prefix = format!("{name}/");
        let shadows_child = self
            .files
            .range(child_prefix.clone()..)
            .next()
            .is_some_and(|(old, _)| old.starts_with(&child_prefix));
        let shadows_parent = name
            .match_indices('/')
            .any(|(at, _)| self.files.contains_key(&name[..at]));
        if shadows_child || shadows_parent {
            return Err(Error::Invalid("imported file shadows a directory"));
        }
        #[cfg(feature = "shinki-installed")]
        {
            // Preserve the original spelling for directory enumeration. A
            // second spelling must never redirect an existing file grant.
            let parts: Vec<_> = name
                .match_indices('/')
                .map(|(at, _)| &name[..at])
                .chain(std::iter::once(name.as_str()))
                .collect();
            for part in &parts {
                if self
                    .spellings
                    .get(&part.to_ascii_lowercase())
                    .is_some_and(|old| old.as_str() != *part)
                {
                    return Err(Error::Invalid("ambiguous browser path"));
                }
            }
            for part in parts {
                self.spellings
                    .entry(part.to_ascii_lowercase())
                    .or_insert_with(|| part.to_owned());
            }
        }
        self.bytes += resident;
        self.files.insert(name, reader);
        Ok(())
    }
    fn spelling(&self, name: String) -> String {
        #[cfg(feature = "shinki-installed")]
        if let Some(original) = self.spellings.get(&name.to_ascii_lowercase()) {
            return original.clone();
        }
        name
    }
    /// Bytes of one imported file (project-relative name), e.g. a script.
    pub fn read_file(&self, relative: &str) -> Result<Vec<u8>> {
        let name = VfsPath::new(Mount::Asset, relative)?.relative().to_owned();
        let name = self.spelling(name);
        read_bounded(self.files.get(&name).ok_or(Error::NotFound)?.as_ref())
    }
    pub fn scoped(self: &Arc<Self>, prefix: &str) -> Result<Arc<dyn ClientStorage>> {
        let prefix = if prefix.is_empty() {
            String::new()
        } else {
            VfsPath::new(Mount::Asset, prefix)?.relative().into()
        };
        let prefix = self.spelling(prefix);
        if !prefix.is_empty()
            && !self
                .files
                .keys()
                .any(|name| name.starts_with(&format!("{prefix}/")))
        {
            return Err(Error::NotFound);
        }
        Ok(Arc::new(ScopedFiles {
            files: self.clone(),
            prefix,
        }))
    }
}
// Whole-file callers retain the import limit. Large packs must use open_asset.
fn read_bounded(reader: &dyn AssetReader) -> Result<Vec<u8>> {
    let len = reader.len()?;
    if len > MAX_IMPORT_FILE_BYTES as u64 {
        return Err(Error::Limit("browser whole file"));
    }
    let mut bytes = vec![0; len as usize];
    if reader.read_at(0, &mut bytes)? != bytes.len() {
        return Err(Error::Io("short browser read".into()));
    }
    Ok(bytes)
}

#[cfg(all(target_arch = "wasm32", feature = "shinki-worker"))]
mod granted {
    use super::*;
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(catch, js_name=crysirrorReadAt)]
        fn read_at(id: u32, offset: f64, bytes: &mut [u8]) -> std::result::Result<usize, JsValue>;
    }
    struct Grant {
        id: u32,
        size: u64,
    }
    impl AssetReader for Grant {
        fn len(&self) -> Result<u64> {
            Ok(self.size)
        }
        fn is_immutable(&self) -> bool {
            true
        }
        fn read_at(&self, offset: u64, output: &mut [u8]) -> Result<usize> {
            let len = self.size.saturating_sub(offset).min(output.len() as u64) as usize;
            if len == 0 {
                return Ok(0);
            }
            let n = read_at(self.id, offset as f64, &mut output[..len])
                .map_err(|e| Error::Io(format!("Manager asset read: {e:?}")))?;
            if n != len {
                return Err(Error::Io("short Manager read".into()));
            }
            Ok(n)
        }
    }
    impl ImportedFiles {
        pub(crate) fn grant(&mut self, name: &str, id: u32, length: f64) -> Result<()> {
            if !(0.0..=9007199254740991.0).contains(&length) || length.fract() != 0. {
                return Err(Error::Invalid("invalid Manager file length"));
            }
            self.insert_reader(
                name,
                Arc::new(Grant {
                    id,
                    size: length as u64,
                }),
                0,
            )
        }
    }
}
struct ScopedFiles {
    files: Arc<ImportedFiles>,
    prefix: String,
}
impl ScopedFiles {
    fn name(&self, mount: Mount, relative: &str) -> Result<String> {
        if mount != Mount::Asset {
            return Err(Error::ReadOnly);
        }
        let relative = if relative.is_empty() {
            ""
        } else {
            if VfsPath::new(mount, relative)?.relative() != relative {
                return Err(Error::Invalid("noncanonical browser path"));
            }
            relative
        };
        Ok(self
            .files
            .spelling(match (self.prefix.is_empty(), relative.is_empty()) {
                (true, _) => relative.into(),
                (_, true) => self.prefix.clone(),
                _ => format!("{}/{}", self.prefix, relative),
            }))
    }
}
impl ClientStorage for ScopedFiles {
    fn read(&self, path: &VfsPath) -> Result<Vec<u8>> {
        read_bounded(self.open_asset(path)?.as_ref())
    }
    fn open_asset(&self, path: &VfsPath) -> Result<Arc<dyn AssetReader>> {
        let name = self.name(path.mount(), path.relative())?;
        self.files.files.get(&name).cloned().ok_or(Error::NotFound)
    }
    fn open_read(&self, path: &VfsPath) -> Result<Arc<dyn AssetReader>> {
        self.open_asset(path)
    }
    fn write_atomic(&self, _: &VfsPath, _: &[u8]) -> Result<()> {
        Err(Error::ReadOnly)
    }
    fn remove(&self, _: &VfsPath) -> Result<()> {
        Err(Error::ReadOnly)
    }
    fn metadata(&self, mount: Mount, relative: &str) -> Result<Option<StorageMetadata>> {
        let name = self.name(mount, relative)?;
        let file = self.files.files.get(&name);
        let directory = name.is_empty()
            || self
                .files
                .files
                .keys()
                .any(|n| n.starts_with(&format!("{name}/")));
        Ok(if file.is_some() || directory {
            Some(StorageMetadata {
                is_directory: directory,
                size: file.map(|b| b.len()).transpose()?,
                created_ms: None,
                modified_ms: None,
                accessed_ms: None,
            })
        } else {
            None
        })
    }
    fn read_only(&self, mount: Mount, relative: &str) -> Result<bool> {
        self.name(mount, relative)?;
        Ok(true)
    }
    fn list(&self, mount: Mount, dir: &str) -> Result<Vec<String>> {
        let name = self.name(mount, dir)?;
        let prefix = if name.is_empty() {
            String::new()
        } else {
            format!("{name}/")
        };
        let names: BTreeSet<_> = self
            .files
            .files
            .keys()
            .filter_map(|n| n.strip_prefix(&prefix)?.split('/').next().map(String::from))
            .collect();
        Ok(names.into_iter().collect())
    }
}
#[cfg(all(target_arch = "wasm32", feature = "shinki-installed"))]
mod installed {
    use super::*;
    use crysirror_core::vfs::VfsProvider;
    use crysirror_network::{Metadata, RemoteStorage};

    // SourcePath accepts a read-only provider for detection. All paths are
    // resolved against the same Worker grant used for VM resource access.
    impl VfsProvider for ScopedFiles {
        fn kind(&self) -> &'static str {
            "manager-worker"
        }
        fn read(&self, path: &str) -> Result<Vec<u8>> {
            ClientStorage::read(self, &VfsPath::new(Mount::Asset, path)?)
        }
        fn open(&self, path: &str) -> Result<Arc<dyn AssetReader>> {
            self.open_asset(&VfsPath::new(Mount::Asset, path)?)
        }
        fn exists(&self, path: &str) -> bool {
            RemoteStorage::metadata(self, path).is_ok()
        }
        fn list_dir(&self, path: &str) -> Result<Vec<String>> {
            ClientStorage::list(self, Mount::Asset, path)
        }
    }
    impl RemoteStorage for ScopedFiles {
        fn origin(&self) -> &str {
            "manager-worker:/"
        }
        fn metadata(&self, path: &str) -> Result<Metadata> {
            let meta = ClientStorage::metadata(self, Mount::Asset, path)?.ok_or(Error::NotFound)?;
            Ok(Metadata {
                directory: meta.is_directory,
                len: meta.size.unwrap_or(0),
            })
        }
    }
    impl ImportedFiles {
        pub(crate) fn installed_plan(
            self: &Arc<Self>,
        ) -> anyhow::Result<crysirror_launch::detect::Plan> {
            let provider = Arc::new(ScopedFiles {
                files: self.clone(),
                prefix: String::new(),
            });
            let source = crysirror_launch::source_path::SourcePath::from_provider(provider);
            crysirror_launch::detect::detect_source(&source)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_arch = "wasm32")]
    #[test]
    fn imported_clients_keep_provider_order_and_existing_streams() {
        use crysirror_core::{state::ClientId, vfs::MemoryProvider};
        use crysirror_runtime::storage::RuntimeStorage;
        let mut files = ImportedFiles::default();
        files.insert("game/test", vec![1]).unwrap();
        let files = Arc::new(files);
        let id = ClientId(1);
        let mut fs = RuntimeStorage::from_capabilities(BTreeMap::from([
            (id, files.scoped("game").unwrap()),
            (ClientId(2), files.scoped("game").unwrap()),
        ]));
        let asset = VfsPath::new(Mount::Asset, "test").unwrap();
        let client = fs.storage(id).unwrap();
        let original = client.open_read(&asset).unwrap();
        let mut fallback = MemoryProvider::new();
        fallback.insert("test", vec![2]).unwrap();
        fallback.insert("extra", vec![3]).unwrap();
        fs.mount_fallback_provider(id, "", Arc::new(fallback))
            .unwrap();
        assert_eq!(client.read(&asset).unwrap(), vec![1]);
        assert_eq!(
            client
                .read(&VfsPath::new(Mount::Asset, "extra").unwrap())
                .unwrap(),
            vec![3]
        );
        let mut patch = MemoryProvider::new();
        patch.insert("test", vec![4]).unwrap();
        fs.mount_provider(id, "", Arc::new(patch)).unwrap();
        assert_eq!(client.read(&asset).unwrap(), vec![4]);
        assert_eq!(
            fs.storage(ClientId(2)).unwrap().read(&asset).unwrap(),
            vec![1]
        );
        let mut bytes = [0];
        original.read_at(0, &mut bytes).unwrap();
        assert_eq!(bytes, [1]);
        fs.mount_loose_files(id, ["test".to_owned()]).unwrap();
        assert_eq!(client.read(&asset).unwrap(), vec![1]);
    }
    #[cfg(feature = "shinki-installed")]
    #[test]
    fn spelling_folds_only_inside_the_scoped_grant() {
        let mut files = ImportedFiles::default();
        files.insert("Root/DAT/SEEN.TXT", vec![1]).unwrap();
        assert!(files.insert("root/DAT/SEEN.TXT", vec![2]).is_err());
        files.insert("private/file", vec![3]).unwrap();
        let root = Arc::new(files).scoped("root").unwrap();
        assert_eq!(
            root.read(&VfsPath::new(Mount::Asset, "dat/seen.txt").unwrap())
                .unwrap(),
            vec![1]
        );
        assert_eq!(root.list(Mount::Asset, "dat").unwrap(), vec!["SEEN.TXT"]);
        assert!(
            root.read(&VfsPath::new(Mount::Asset, "private/file").unwrap())
                .is_err()
        );
    }
    #[test]
    fn a_large_grant_is_random_access_only() {
        struct Large;
        impl AssetReader for Large {
            fn len(&self) -> Result<u64> {
                Ok(5_000_000_000)
            }
            fn read_at(&self, offset: u64, output: &mut [u8]) -> Result<usize> {
                assert_eq!(offset, 4_500_000_000);
                output.fill(42);
                Ok(output.len())
            }
        }
        let mut files = ImportedFiles::default();
        files
            .insert_reader("game/pack.bin", Arc::new(Large), 0)
            .unwrap();
        assert_eq!(files.bytes, 0);
        assert!(files.read_file("game/pack.bin").is_err());
        let root = Arc::new(files).scoped("game").unwrap();
        let path = VfsPath::new(Mount::Asset, "pack.bin").unwrap();
        assert!(root.read(&path).is_err());
        let mut bytes = [0; 2];
        assert_eq!(
            root.open_asset(&path)
                .unwrap()
                .read_at(4_500_000_000, &mut bytes)
                .unwrap(),
            2
        );
        assert_eq!(bytes, [42; 2]);
    }
    #[test]
    fn a_failed_budget_admission_does_not_install_the_file() {
        let mut files = ImportedFiles::default();
        files.bytes = MAX_IMPORT_BYTES;
        assert!(files.insert("over.bin", vec![1]).is_err());
        assert!(!files.files.contains_key("over.bin"));
    }
    #[test]
    fn portable_runtime_uses_scoped_roots_and_existing_snapshot_semantics() {
        use crysirror_core::{
            service::{FileSystem, InputFrame},
            state::ClientId,
        };
        use crysirror_runtime::{AdapterRegistry, Project, Runtime};
        let mut files = ImportedFiles::default();
        files
            .insert("assets/one/item.bin", b"one".to_vec())
            .unwrap();
        files
            .insert("assets/two/item.bin", b"two".to_vec())
            .unwrap();
        let files = Arc::new(files);
        let project: Project = serde_json::from_value(serde_json::json!({
            "schema":2,"name":"portable","content_revision":"1","canvas":[64,64],"assets":"assets",
            "clients":[{"name":"one","adapter":"crysirror-script-v1","game":"one","asset_prefix":"one","program":[{"op":"wait_input"}]},
                       {"name":"two","adapter":"crysirror-script-v1","game":"two","asset_prefix":"two","program":[{"op":"wait_input"}]}]
        })).unwrap();
        let clients = BTreeMap::from([
            (ClientId(1), files.scoped("assets/one").unwrap()),
            (ClientId(2), files.scoped("assets/two").unwrap()),
        ]);
        let mut runtime = Runtime::with_storage(
            project.clone(),
            files.scoped("assets").unwrap(),
            clients,
            AdapterRegistry::default(),
        )
        .unwrap();
        let path = VfsPath::new(Mount::Asset, "item.bin").unwrap();
        assert_eq!(runtime.host.fs.read(ClientId(1), &path).unwrap(), b"one");
        assert_eq!(
            runtime
                .assets
                .read_for(ClientId(2), "item.bin")
                .unwrap()
                .as_ref(),
            b"two"
        );
        assert_eq!(
            runtime
                .assets
                .read_async(ClientId(1), "item.bin")
                .unwrap()
                .wait()
                .unwrap()
                .as_ref(),
            b"one"
        );
        assert!(runtime.host.fs.read(ClientId(3), &path).is_err());
        assert!(
            runtime
                .assets
                .read_for(ClientId(1), "two/item.bin")
                .is_err()
        );
        runtime.tick(10, InputFrame::default()).unwrap();
        let bytes = runtime.snapshot().unwrap();
        runtime.tick(20, InputFrame::default()).unwrap();
        runtime.restore(&bytes).unwrap();
        assert_eq!(runtime.now_ms(), 10);
        assert!(
            Runtime::with_storage(
                project,
                files.scoped("assets").unwrap(),
                BTreeMap::new(),
                AdapterRegistry::default()
            )
            .is_err()
        );
    }
    #[test]
    fn imports_are_bounded_and_capabilities_cannot_escape_their_prefix() {
        let mut files = ImportedFiles::default();
        files.insert("one/a.bin", b"abcd".to_vec()).unwrap();
        files.insert("two/private.bin", b"secret".to_vec()).unwrap();
        assert!(files.insert("one/./a.bin", vec![]).is_err());
        assert!(files.insert("../outside", vec![]).is_err());
        assert!(files.insert("one", vec![]).is_err());
        let files = Arc::new(files);
        let one = files.scoped("one").unwrap();
        let path = VfsPath::new(Mount::Asset, "a.bin").unwrap();
        let reader = one.open_asset(&path).unwrap();
        let mut out = [0; 3];
        assert_eq!(reader.read_at(2, &mut out).unwrap(), 2);
        assert_eq!(&out[..2], b"cd");
        assert!(
            one.read(&VfsPath::new(Mount::Asset, "two/private.bin").unwrap())
                .is_err()
        );
        assert!(
            one.read(&VfsPath::new(Mount::Save, "a.bin").unwrap())
                .is_err()
        );
        assert_eq!(one.list(Mount::Asset, "").unwrap(), vec!["a.bin"]);
        assert!(one.write_atomic(&path, b"overwrite").is_err());
    }
}
