// SPDX-License-Identifier: MPL-2.0
//! OHAudio transport for CrySirror's existing bounded PCM callback.
use anyhow::{Result, ensure};
use crysirror_audio::pcm_output::{
    DeviceConsumer, OUTPUT_RATE, OpenedOutput, OutputBackend, OutputConsumer, OutputFormat,
    OutputSignals, OutputStream,
};
use std::{ffi::c_void, ptr::NonNull, sync::Mutex};

pub(super) struct Backend;
const CHANNELS: u16 = 2;

struct Callback {
    // The native implementation may use a different callback thread after
    // device changes. Only one call may advance the consumer at a time.
    consumer: Mutex<DeviceConsumer>,
    signals: OutputSignals,
}

#[repr(C)]
struct CallbackApi {
    context: *const c_void,
    fill: unsafe extern "C" fn(*const c_void, *mut i32, usize),
    report_error: unsafe extern "C" fn(*const c_void, i32),
}

unsafe extern "C" {
    fn crysirror_ohos_pcm_open(
        renderer: *mut *mut c_void,
        callback: *const CallbackApi,
        rate: i32,
        channels: i32,
    ) -> i32;
    fn crysirror_ohos_pcm_close(renderer: *mut c_void);
}

unsafe extern "C" fn fill(context: *const c_void, samples: *mut i32, count: usize) {
    // The renderer owns this buffer for the callback and close keeps Callback
    // alive through Stop/Release. C checks alignment before calling Rust.
    let (context, samples) = unsafe {
        (
            &*context.cast::<Callback>(),
            std::slice::from_raw_parts_mut(samples, count),
        )
    };
    let Ok(mut consumer) = context.consumer.try_lock() else {
        samples.fill(0);
        return;
    };
    if let Err(error) = consumer.fill(samples, |sample| (sample * 2_147_483_648.0) as i32) {
        context.signals.fail(error);
    }
}

unsafe extern "C" fn report_error(context: *const c_void, error: i32) {
    let context = unsafe { &*context.cast::<Callback>() };
    context.signals.fail(format_args!("OHAudio renderer error: {error}"));
}

struct Stream {
    renderer: NonNull<c_void>,
    _context: Box<Callback>,
    _callback: Box<CallbackApi>,
}
impl OutputStream for Stream {}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { crysirror_ohos_pcm_close(self.renderer.as_ptr()) };
    }
}

impl OutputBackend for Backend {
    fn open(&self, consumer: OutputConsumer, signals: OutputSignals) -> Result<OpenedOutput> {
        ensure!(!signals.is_cancelled(), "audio opening cancelled");
        let context = Box::new(Callback {
            consumer: Mutex::new(consumer.configure(OUTPUT_RATE, CHANNELS)?),
            signals,
        });
        let callback = Box::new(CallbackApi {
            context: std::ptr::from_ref(context.as_ref()).cast(),
            fill,
            report_error,
        });
        let mut raw = std::ptr::null_mut();
        let status = unsafe {
            crysirror_ohos_pcm_open(
                &mut raw,
                callback.as_ref(),
                OUTPUT_RATE as i32,
                CHANNELS.into(),
            )
        };
        ensure!(status == 0, "OHAudio renderer could not start: {status}");
        let renderer = NonNull::new(raw).ok_or_else(|| anyhow::anyhow!("missing OHAudio renderer"))?;
        OpenedOutput::new(
            OutputFormat {
                sample_rate: OUTPUT_RATE,
                channels: CHANNELS,
                sample_format: "i32".into(),
            },
            Stream {
                renderer,
                _context: context,
                _callback: callback,
            },
        )
    }
}
