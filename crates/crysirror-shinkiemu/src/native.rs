// SPDX-License-Identifier: MIT OR Apache-2.0
use shinki_emu_abi as abi;
use std::{
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

#[derive(Clone, Debug)]
pub struct Failure {
    pub status: abi::Status,
    code: &'static str,
    message: String,
}
impl Failure {
    pub fn new(status: abi::Status, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    pub fn diagnostic(&self) -> abi::Error {
        let mut error = abi::Error::default();
        error.set(self.code, &self.message);
        error
    }
}

pub struct ServiceContext {
    pub session: u64,
    pub epoch: AtomicU64,
    pub cancelled: AtomicBool,
    pub host_cancel: Option<abi::CancellationService>,
}

// Host cancellation can be called on the worker until close joins the worker.
unsafe impl Send for ServiceContext {}
unsafe impl Sync for ServiceContext {}

impl ServiceContext {
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
            || self.host_cancel.is_some_and(|service| {
                service
                    .is_cancelled
                    .is_some_and(|check| unsafe { check(service.context, self.session) != 0 })
            })
    }

    pub fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }

    pub fn cancel(&self) {
        if !self.cancelled.swap(true, Ordering::AcqRel) {
            self.invalidate();
        }
    }
}

struct FrameOwner {
    _pixels: Arc<Vec<u8>>,
    count: Arc<AtomicUsize>,
}

unsafe extern "C" fn release(owner: *mut c_void) {
    let owner = unsafe { Box::from_raw(owner.cast::<FrameOwner>()) };
    owner.count.fetch_sub(1, Ordering::AcqRel);
}

pub fn lease_cpu(
    pixels: &Arc<Vec<u8>>,
    count: &Arc<AtomicUsize>,
    bytes: fn(&Arc<Vec<u8>>) -> &[u8],
) -> Option<abi::CpuLease> {
    count
        .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < 3).then_some(n + 1)
        })
        .ok()?;
    let owner = Box::new(FrameOwner {
        _pixels: pixels.clone(),
        count: count.clone(),
    });
    Some(abi::CpuLease {
        pixels: abi::Bytes::new(bytes(pixels)),
        owner: Box::into_raw(owner).cast(),
        release: Some(release),
    })
}
