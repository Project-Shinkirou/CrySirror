// SPDX-License-Identifier: MPL-2.0
//! Process-scoped context for this cdylib's CPAL/Oboe instance.
use crate::{boundary, native::Failure};
use shinki_emu_abi as abi;
use std::{ffi::c_void, sync::OnceLock};

static BINDING: OnceLock<(usize, usize)> = OnceLock::new();
const CODE: &str = "CRYSIRROR_ANDROID_CONTEXT";

pub(super) static CONTEXT: abi::AndroidContextV1 = abi::AndroidContextV1 {
    header: abi::Header::of::<abi::AndroidContextV1>(),
    initialize: Some(initialize),
};

unsafe extern "C" fn initialize(
    vm: *mut c_void,
    application: *mut c_void,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        if vm.is_null() || application.is_null() {
            return Err(Failure::new(
                abi::INVALID_ARGUMENT,
                CODE,
                "JavaVM and Application global reference are required",
            ));
        }
        let requested = (vm.addr(), application.addr());
        if *BINDING.get_or_init(|| {
            // SAFETY: Manager owns both JNI handles for the process lifetime.
            // No CPAL workers may start before the binding is published.
            unsafe { ndk_context::initialize_android_context(vm, application) };
            requested
        }) != requested
        {
            return Err(Failure::new(
                abi::INVALID_STATE,
                CODE,
                "CrySirror is already bound to a different Android context",
            ));
        }
        Ok(())
    })
}

pub(super) fn require_context() -> Result<(), Failure> {
    if BINDING.get().is_none() {
        return Err(Failure::new(
            abi::INVALID_STATE,
            CODE,
            "Activate the Android context before opening CrySirror",
        ));
    }
    Ok(())
}
