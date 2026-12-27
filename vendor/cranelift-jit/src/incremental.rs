//! One-shot cache injection for VM builders which own their JITModule.
use crate::CacheKvStore;
use std::cell::Cell;

type Store = Box<dyn CacheKvStore + Send + Sync>;
thread_local! {
    static NEXT: Cell<Option<Store>> = const { Cell::new(None) };
}

pub(super) fn take() -> Option<Store> {
    NEXT.take()
}

/// Supply trusted Cranelift stencils to just the next module built by this
/// closure on the calling thread. Relocation and publication are unchanged.
/// The caller must authenticate persisted code before returning it on a hit.
pub fn build_cached_module<T>(
    store: Box<dyn CacheKvStore + Send + Sync>,
    build: impl FnOnce() -> T,
) -> T {
    struct Restore(Option<Store>);
    impl Drop for Restore {
        fn drop(&mut self) {
            NEXT.set(self.0.take());
        }
    }
    let _restore = Restore(NEXT.replace(Some(store)));
    build()
}
