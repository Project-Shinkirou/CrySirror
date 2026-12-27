// SPDX-License-Identifier: MPL-2.0
//! Host-only incremental cache for the x64 guest. Cranelift keys the IR,
//! ISA and compiler settings. Store relocatable stencils, never executable
//! mappings or a snapshot of the guest address space.
use cranelift_jit::CacheKvStore;
use ring::{digest, hmac};
use std::{
    borrow::Cow,
    collections::HashMap,
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, BufWriter, Write},
    os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

// One append-only pack per GameAssembly image, not a file per guest block.
// Bound both the disk use and the untrusted lengths used to build the index.
const RECORD_MAX: usize = 1 << 20;
const PACK_MAX: u64 = 256 << 20;
const ENTRY_MAX: usize = 512 * 1024;
const HEADER: usize = 4 + 32 + 32; // payload size, tag, Cranelift SHA-256

fn root() -> Option<PathBuf> {
    let path = match std::env::var_os("CRYSIRROR_GUEST_CACHE") {
        Some(v) if v == "0" => return None,
        Some(v) if v != "1" => PathBuf::from(v),
        _ => {
            #[cfg(target_os = "macos")]
            let base = std::env::home_dir()?.join("Library/Caches");
            #[cfg(target_os = "linux")]
            let base = std::env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .or_else(|| Some(std::env::home_dir()?.join(".cache")))?;
            base.join("CrySirror/guest-x64-v3")
        }
    };
    path.is_absolute().then_some(path)
}

fn private(m: &fs::Metadata) -> io::Result<()> {
    // SAFETY: geteuid has no preconditions.
    if m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o077 != 0
        || !(m.is_dir() || m.is_file() && m.nlink() == 1)
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn options() -> OpenOptions {
    let mut opts = OpenOptions::new();
    opts.read(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    opts
}

fn secret(root: &Path) -> io::Result<[u8; 32]> {
    let path = root.join("local.key");
    let mut bytes = [0; 32];
    match options().write(true).create_new(true).open(&path) {
        Ok(mut f) => {
            getrandom::fill(&mut bytes).map_err(|_| io::Error::other("guest cache key"))?;
            f.write_all(&bytes)?;
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let f = options().open(path)?;
            let m = f.metadata()?;
            private(&m)?;
            if m.len() != 32 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            f.read_exact_at(&mut bytes, 0)?;
        }
        Err(e) => return Err(e),
    }
    Ok(bytes)
}

pub(super) struct Store {
    file: BufWriter<File>,
    index: HashMap<[u8; 32], (u64, usize)>,
    mac: hmac::Key,
    size: u64,
    hits: AtomicUsize,
    misses: AtomicUsize,
    rejected: AtomicUsize,
    written: usize,
    writable: bool,
}

impl Store {
    fn open(root: &Path, image: &[u8]) -> io::Result<Self> {
        DirBuilder::new().mode(0o700).recursive(true).create(root)?;
        private(&fs::symlink_metadata(root)?)?;
        let digest = digest::digest(&digest::SHA256, image);
        let name: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let master = hmac::Key::new(hmac::HMAC_SHA256, &secret(root)?);
        let key = hmac::sign(&master, digest.as_ref());
        let mac = hmac::Key::new(hmac::HMAC_SHA256, key.as_ref());
        let file = options()
            .append(true)
            .create(true)
            .open(root.join(format!("{name}.pack")))?;
        file.try_lock().map_err(|_| io::ErrorKind::WouldBlock)?;
        let meta = file.metadata()?;
        private(&meta)?;
        let size = meta.len();
        if size > PACK_MAX {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut index = HashMap::new();
        let mut pos = 0;
        let mut header = [0u8; HEADER];
        while pos + HEADER as u64 <= size && index.len() < ENTRY_MAX {
            file.read_exact_at(&mut header, pos)?;
            let len = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
            if !(1..=RECORD_MAX).contains(&len) || pos + (HEADER + len) as u64 > size {
                break;
            }
            let key: [u8; 32] = header[36..].try_into().unwrap();
            index.insert(key, (pos + 4, len));
            pos += (HEADER + len) as u64;
        }
        // Keep an interrupted write from invalidating earlier records.
        // Do not truncate an existing file or append past a broken record.
        Ok(Self {
            file: BufWriter::with_capacity(128 << 10, file),
            index,
            mac,
            size,
            hits: 0.into(),
            misses: 0.into(),
            rejected: 0.into(),
            written: 0,
            writable: pos == size,
        })
    }
}

impl CacheKvStore for Store {
    fn get(&self, key: &[u8]) -> Option<Cow<'_, [u8]>> {
        let Some(&(pos, len)) = self.index.get(key) else {
            self.misses.fetch_add(1, Relaxed);
            return None;
        };
        let mut data = vec![0; 64 + len];
        if self.file.get_ref().read_exact_at(&mut data, pos).is_err()
            || &data[32..64] != key
            || hmac::verify(&self.mac, &data[32..], &data[..32]).is_err()
        {
            self.rejected.fetch_add(1, Relaxed);
            return None;
        }
        self.hits.fetch_add(1, Relaxed);
        data.copy_within(64.., 0);
        data.truncate(len);
        Some(Cow::Owned(data))
    }

    fn insert(&mut self, key: &[u8], val: Vec<u8>) {
        let n = (HEADER + val.len()) as u64;
        if !self.writable
            || key.len() != 32
            || !(1..=RECORD_MAX).contains(&val.len())
            || self.size + n > PACK_MAX
            || self.index.len() + self.written >= ENTRY_MAX
        {
            return;
        }
        let mut ctx = hmac::Context::with_key(&self.mac);
        ctx.update(key);
        ctx.update(&val);
        let tag = ctx.sign();
        for part in [
            &(val.len() as u32).to_le_bytes()[..],
            tag.as_ref(),
            key,
            &val,
        ] {
            if self.file.write_all(part).is_err() {
                self.writable = false;
                return;
            }
        }
        self.size += n;
        self.written += 1;
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let flushed = self.file.flush().is_ok();
        if std::env::var_os("CRYSIRROR_GUEST_CACHE_REPORT").is_some() {
            eprintln!(
                "guest stencils: hits={} misses={} rejected={} written={} bytes={} flushed={flushed}",
                self.hits.load(Relaxed),
                self.misses.load(Relaxed),
                self.rejected.load(Relaxed),
                self.written,
                self.size
            );
        }
    }
}

pub(super) fn with_image<T>(image: &[u8], build: impl FnOnce() -> T) -> T {
    match root().and_then(|path| Store::open(&path, image).ok()) {
        Some(cache) => cranelift_jit::build_cached_module(Box::new(cache), build),
        None => build(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Files, Machine, Stat};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::sync::Arc;

    const KEY: [u8; 32] = [9; 32];

    fn pack(root: &Path) -> PathBuf {
        fs::read_dir(root)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|e| e == "pack"))
            .unwrap()
    }

    #[test]
    fn cache_excludes_concurrent_writers_and_other_images() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("private");
        let mut first = Store::open(&root, b"first").unwrap();
        first.insert(&KEY, vec![3; 5]);
        assert!(Store::open(&root, b"first").is_err());
        drop(first);
        let a = pack(&root);
        assert_eq!(
            Store::open(&root, b"first").unwrap().get(&KEY).as_deref(),
            Some(&[3; 5][..])
        );
        let other = tmp.path().join("other");
        fs::rename(&a, &other).unwrap();
        assert!(Store::open(&root, b"other").unwrap().get(&KEY).is_none());
        fs::rename(&other, pack(&root)).unwrap();
        let second = Store::open(&root, b"other").unwrap();
        assert!(second.get(&KEY).is_none());
        assert_eq!(second.rejected.load(Relaxed), 1);
    }

    #[test]
    fn corrupt_records_rebuild_and_interrupted_tails_keep_valid_prefix() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("private");
        let open = || Store::open(&root, b"guest").unwrap();
        open().insert(&KEY, vec![42; 3]);
        let path = pack(&root);
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .write_all_at(&[0], HEADER as u64)
            .unwrap();
        let mut cache = open();
        assert!(cache.get(&KEY).is_none());
        assert_eq!(cache.rejected.load(Relaxed), 1);
        cache.insert(&KEY, vec![8; 7]);
        drop(cache);
        OpenOptions::new()
            .append(true)
            .open(path)
            .unwrap()
            .write_all(&[255; HEADER])
            .unwrap();
        let mut cache = open();
        assert_eq!(cache.get(&KEY).as_deref(), Some(&[8; 7][..]));
        cache.insert(&[8; 32], vec![1; 4]);
        assert_eq!(cache.written, 0);
    }

    #[test]
    fn no_shared_directory_links_or_insecure_secret() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("private");
        let open = || Store::open(&root, b"guest");
        drop(open().unwrap());
        let link = tmp.path().join("link");
        symlink(&root, &link).unwrap();
        assert!(Store::open(&link, b"guest").is_err());
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(open().is_err());
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let path = root.join("local.key");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(open().is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let key = tmp.path().join("moved");
        fs::rename(&path, &key).unwrap();
        symlink(key, path).unwrap();
        assert!(open().is_err());
    }

    struct Empty;
    impl Files for Empty {
        fn read(&self, _: &str) -> Option<Arc<Vec<u8>>> {
            None
        }
        fn stat(&self, _: &str) -> Option<Stat> {
            None
        }
    }

    struct Count(Store, Arc<AtomicUsize>);
    impl CacheKvStore for Count {
        fn get(&self, k: &[u8]) -> Option<Cow<'_, [u8]>> {
            let v = self.0.get(k)?;
            self.1.fetch_add(1, Relaxed);
            Some(v)
        }
        fn insert(&mut self, k: &[u8], v: Vec<u8>) {
            self.0.insert(k, v);
        }
    }

    #[test]
    fn sampled_loop_joins_only_the_cycle_and_invalidates_all_its_entries() {
        let mut m = Machine::new(Box::new(Empty), true).unwrap();
        m.vm.jit.sample_dispatches(true);
        let at = 0x1_8000_0000;
        m.map(at, 0x1000).unwrap();
        // xor eax,eax; jmp A; A: add eax,ecx; jmp B; B: dec ecx; jne A; ret
        m.write(at, &[
            0x31, 0xc0, 0xeb, 1, 0x90, 0x01, 0xc8, 0xeb, 1, 0x90, 0xff, 0xc9, 0x75, 0xf7, 0xc3,
        ]).unwrap();
        m.executable(at, 0x1000).unwrap();
        m.start().unwrap();
        let n = 900_000u64;
        assert_eq!(m.call(at, &[n]).unwrap(), n * (n + 1) / 2 & 0xffff_ffff);
        assert_eq!(m.hot_loops.entries(), 2);
        let before = m.vm.jit.jit_hit;
        assert_eq!(m.call(at, &[10_000]).unwrap(), 50_005_000);
        assert!(m.vm.jit.jit_hit - before < 10);
        // The alternate entry starts with dec ecx, skipping the first addition.
        assert_eq!(m.call(at + 10, &[3]).unwrap(), 3);
        let id = m.vm.code.blocks.iter().position(|b| b.entry == Some(at + 10)).unwrap();
        m.vm.jit.invalidate(id);
        assert!(!m.vm.jit.entry_points.contains_key(&(at + 5)));
        assert!(!m.vm.jit.entry_points.contains_key(&(at + 10)));
        assert!(m.vm.jit.entry_points.contains_key(&at));
        assert!(m.vm.jit.entry_points.contains_key(&(at + 14)));
        assert_eq!(m.call(at, &[3]).unwrap(), 6);
    }

    #[test]
    fn a_new_vm_relocates_prior_code_and_recompiles_changed_instructions() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("private");
        let run = |value: u8| {
            let hits = Arc::new(AtomicUsize::new(0));
            let cache = Count(Store::open(&root, b"image").unwrap(), hits.clone());
            let mut m = cranelift_jit::build_cached_module(Box::new(cache), || {
                Machine::new(Box::new(Empty), true)
            })
            .unwrap();
            let at = 0x1_8000_0000;
            m.map(at, 0x1000).unwrap();
            m.write(at, &[0xb8, value, 0, 0, 0, 0xc3]).unwrap();
            m.executable(at, 0x1000).unwrap();
            m.start().unwrap();
            assert_eq!(m.call(at, &[]).unwrap(), u64::from(value));
            drop(m);
            hits.load(Relaxed)
        };
        assert_eq!(run(42), 0);
        assert!(run(42) > 0);
        let before = fs::metadata(pack(&root)).unwrap().len();
        run(43);
        assert!(fs::metadata(pack(&root)).unwrap().len() > before);
        assert!(run(43) > 0);
    }

    #[test]
    fn cached_fault_exits_to_the_current_block_after_a_different_lift_order() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("private");
        let mut ids = Vec::new();
        for extra in [false, true] {
            let hits = Arc::new(AtomicUsize::new(0));
            let cache = Count(Store::open(&root, b"fault").unwrap(), hits.clone());
            let mut m = cranelift_jit::build_cached_module(Box::new(cache), || {
                Machine::new(Box::new(Empty), true)
            })
            .unwrap();
            let at = 0x1_8000_0000;
            m.map(at, 0x1000).unwrap();
            // mov rax,[rcx] from an unmapped guest address, then ret.
            m.write(at, &[0x48, 0x8b, 0x01, 0xc3]).unwrap();
            m.write(at + 64, &[0x31, 0xc0, 0xc3]).unwrap();
            m.executable(at, 0x1000).unwrap();
            m.start().unwrap();
            if extra {
                m.vm.lift(at + 64).unwrap();
            }
            let mut frame = m.begin_call(at, &[0]).unwrap();
            assert!(m.resume_call(&mut frame).is_err());
            assert_eq!(hits.load(Relaxed) > 0, extra);
            let block = m.vm.cpu.block_id;
            assert_eq!(m.vm.code.blocks[block as usize].entry, Some(at));
            ids.push(block);
        }
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn cached_code_reads_live_registers_and_reenters_the_current_host() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("private");
        for (attempt, bias) in [5u64, 29, 13].into_iter().enumerate() {
            let hits = Arc::new(AtomicUsize::new(0));
            let cache = Count(Store::open(&root, b"callback").unwrap(), hits.clone());
            let mut m = cranelift_jit::build_cached_module(Box::new(cache), || {
                Machine::new(Box::new(Empty), true)
            })
            .unwrap();
            let at = 0x1_8000_0000;
            m.map(at, 0x1000).unwrap();
            // Call through the import slot. The callback invokes the guest again,
            // where AX overrides the low half of EAX before a full RAX read.
            m.write(
                at,
                &[
                    0x48, 0x83, 0xec, 0x28, 0xff, 0x15, 6, 0, 0, 0, 0x48, 0x83, 0xc4, 0x28, 0xc3,
                ],
            )
            .unwrap();
            m.write(at + 24, &[0x89, 0xc8, 0x66, 0x89, 0xd0, 0xc3])
                .unwrap();
            m.executable(at, 0x1000).unwrap();
            m.start().unwrap();
            let slot = m.provide(
                "Test::Import",
                Arc::new(move |m| {
                    let args = [m.arg(0)?, m.arg(1)?];
                    Ok(crate::Out::Ret(m.call(at + 24, &args)? + bias))
                }),
            );
            m.w64(at + 16, slot).unwrap();
            let input = 0x1234_0000 + (bias << 16);
            assert_eq!(
                m.call(at, &[input, 0xcafe_0042]).unwrap(),
                input + 0x42 + bias
            );
            assert_eq!(hits.load(Relaxed) > 0, attempt != 0);
        }
    }
}
