// SPDX-License-Identifier: MIT OR Apache-2.0
use shinki_emu_abi as abi;
use std::{
    ffi::c_void,
    sync::{
        Arc,
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

struct DiagnosticSink(abi::Diagnostics);

// The ABI sink lives through process exit and can be called from any thread.
unsafe impl Send for DiagnosticSink {}

static DIAGNOSTICS: Mutex<Option<DiagnosticSink>> = Mutex::new(None);

pub(super) fn bind_diagnostics(sink: abi::Diagnostics) {
    *DIAGNOSTICS.lock().unwrap() = Some(DiagnosticSink(sink));
}

pub(super) fn report_text_input_failure(error: &dyn std::fmt::Display) {
    let Some(sink) = DIAGNOSTICS.lock().unwrap().as_ref().map(|sink| sink.0) else {
        return;
    };
    let message = error.to_string();
    let record = abi::LogRecord {
        level: abi::LOG_WARN,
        dropped_fields: 0,
        target: abi::Bytes::from_static(b"crysirror"),
        event: abi::Bytes::from_static(b"game_text_input_failed"),
        message: abi::Bytes::new(message.as_bytes()),
        fields: std::ptr::null(),
        field_count: 0,
    };
    unsafe { sink.emit.expect("validated at initialize")(sink.context, &record) };
}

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
    pub host_window: Option<abi::WindowService>,
}

// Both services may be called on the worker until close joins it. The host's
// window invalidation callback may also run concurrently with a blocked request.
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
        let next = self.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        if let Some(service) = self.host_window {
            if let Some(invalidate) = service.invalidate {
                unsafe { invalidate(service.context, self.session, next) };
            }
        }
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
