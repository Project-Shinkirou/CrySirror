// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::native::ServiceContext;
use crysirror_launch::core;
use shinki_emu_abi as abi;
use std::{fmt, sync::atomic::Ordering};

pub(super) const CONTROL_TEXT_INPUT: u32 = abi::CONTROL_CORE_BASE;

static ITEMS: [abi::SessionMenuItem; 1] = [abi::SessionMenuItem {
    control: CONTROL_TEXT_INPUT,
    icon: abi::MENU_ICON_GENERIC,
    label: abi::Bytes::from_static(b"Enter Text"),
}];

pub(super) static MENU: abi::SessionMenuApi = abi::SessionMenuApi {
    header: abi::SessionMenuApi::HEADER,
    items: ITEMS.as_ptr(),
    count: ITEMS.len(),
};

const CONFIRM: u32 = 1;
const CANCEL: u32 = 2;
const BUTTONS: [abi::WindowButton; 2] = [
    abi::WindowButton {
        id: CONFIRM,
        reserved: 0,
        label: abi::Bytes::from_static(b"Insert"),
    },
    abi::WindowButton {
        id: CANCEL,
        reserved: 0,
        label: abi::Bytes::from_static(b"Cancel"),
    },
];

/// A menu action failure, distinct from an error committing text to the game.
#[derive(Debug)]
pub(super) struct TextInputError {
    pub(super) status: abi::Status,
    message: &'static str,
}

impl fmt::Display for TextInputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (ABI status {})", self.message, self.status)
    }
}

impl std::error::Error for TextInputError {}

pub(super) struct WindowInput {
    service: abi::WindowService,
    request_id: u64,
}

// SAFETY: HostServices lends the context through failed open or close. The
// session joins this worker before returning either. The host owns the context
// and wakes blocked requests on cancellation; the worker alone calls request.
unsafe impl Send for WindowInput {}

impl WindowInput {
    pub(super) fn new(service: abi::WindowService) -> Option<Self> {
        service.request?;
        // Close must be able to wake a worker blocked in the modal.
        service.invalidate?;
        Some(Self {
            service,
            request_id: 0,
        })
    }

    pub(super) fn has_target(player: &mut core::Core) -> bool {
        let host = &player.rt().host;
        host.engine.ui.focused_text_field()
            || host
                .text_input
                .presentation()
                .is_some_and(|input| input.focused && input.spec.capture)
    }

    pub(super) fn request(
        &mut self,
        player: &mut core::Core,
        services: &ServiceContext,
    ) -> anyhow::Result<()> {
        // The same session worker owns both the current target and this
        // blocking request. No VM tick or queued game input runs between them.
        self.with_text(services, Self::has_target(player), |text| {
            core::commit_text(player.rt(), text)
        })
    }

    fn with_text(
        &mut self,
        services: &ServiceContext,
        has_target: bool,
        commit: impl FnOnce(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let context_epoch = services.epoch.load(Ordering::Acquire);
        if services.is_cancelled() {
            return Ok(());
        }
        if !has_target {
            return Err(TextInputError {
                status: abi::INVALID_STATE,
                message: "Focus a text field in the game first",
            }
            .into());
        }
        self.request_id = self.request_id.checked_add(1).ok_or(TextInputError {
            status: abi::CAPACITY,
            message: "Game text input request IDs exhausted",
        })?;
        // Manager's text field submits button index 0 on Enter. This confirms
        // the insertion only; the core never sends that Enter to the game.
        let buttons = BUTTONS;
        let request = abi::WindowRequest {
            session_epoch: services.session,
            context_epoch,
            request_id: self.request_id,
            kind: abi::WINDOW_MODAL,
            flags: abi::MODAL_TEXT_INPUT,
            text: abi::Bytes::from_static(b"Insert text into the current game field."),
            pixels: abi::Bytes::EMPTY,
            width: 0,
            height: 0,
            x: 0,
            y: 0,
            autohide_ms: 0,
            buttons: buttons.as_ptr(),
            button_count: buttons.len(),
            caption: abi::Bytes::from_static(b"Enter Game Text"),
            // This is an IME-style insertion, not a replacement of game text.
            initial_text: abi::Bytes::EMPTY,
        };
        let mut bytes = vec![0; abi::MAX_MODAL_TEXT];
        let mut result = abi::WindowResult {
            selected_button: 0,
            reserved: 0,
            valid_fields: 0,
            fullscreen: 0,
            width: 0,
            height: 0,
            x: 0,
            y: 0,
            input: abi::TextBuffer {
                data: bytes.as_mut_ptr(),
                capacity: bytes.len(),
                len: 0,
            },
            visible: 0,
            minimized: 0,
        };
        let status = unsafe {
            self.service.request.unwrap()(
                self.service.context,
                &request,
                &mut result,
                std::ptr::null_mut(),
            )
        };
        if matches!(status, abi::CANCELLED | abi::STALE_CONTEXT)
            || services.is_cancelled()
            || services.epoch.load(Ordering::Acquire) != context_epoch
        {
            return Ok(());
        }
        if status != abi::OK {
            return Err(TextInputError {
                status,
                message: "Host game text input request failed",
            }
            .into());
        }
        if let Some(text) = confirmed_text(&result, &bytes)? {
            commit(text)?;
        }
        Ok(())
    }
}

fn confirmed_text<'a>(
    result: &abi::WindowResult,
    bytes: &'a [u8],
) -> Result<Option<&'a str>, TextInputError> {
    let invalid = || TextInputError {
        status: abi::INVALID_ARGUMENT,
        message: "Invalid host game text input result",
    };
    if result.reserved != 0
        || result.valid_fields & abi::WINDOW_RESULT_MODAL == 0
        || result.input.data.cast_const() != bytes.as_ptr()
        || result.input.capacity != bytes.len()
    {
        return Err(invalid());
    }
    match result.selected_button {
        CANCEL => return Ok(None),
        CONFIRM => {}
        _ => return Err(invalid()),
    }
    let input = bytes.get(..result.input.len).ok_or_else(invalid)?;
    let text = std::str::from_utf8(input).map_err(|_| invalid())?;
    if text.contains('\0') {
        return Err(invalid());
    }
    Ok((!text.is_empty()).then_some(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ffi::c_void, ptr};

    #[derive(Clone, Copy)]
    enum Reply {
        Text(&'static [u8]),
        Button(u32),
        Dismiss(abi::Status),
        Oversized,
        ChangedBuffer,
        MissingModalResult,
        Invalidated,
    }

    struct Host<'a> {
        services: &'a ServiceContext,
        ids: Vec<(u64, u64, u64)>,
        reply: Reply,
    }

    impl Host<'_> {
        fn window(&mut self) -> abi::WindowService {
            abi::WindowService {
                context: ptr::from_mut(self).cast(),
                request: Some(respond),
                invalidate: Some(invalidate),
            }
        }
    }

    // The fake request returns immediately, so it has no waiter to wake.
    unsafe extern "C" fn invalidate(_: *mut c_void, _: u64, _: u64) {}

    unsafe extern "C" fn respond(
        context: *mut c_void,
        request: *const abi::WindowRequest,
        result: *mut abi::WindowResult,
        _: *mut abi::Error,
    ) -> abi::Status {
        let host = unsafe { &mut *context.cast::<Host<'_>>() };
        let request = unsafe { &*request };
        let result = unsafe { &mut *result };
        host.ids.push((
            request.session_epoch,
            request.context_epoch,
            request.request_id,
        ));
        let Ok([insert, cancel]) =
            (unsafe { abi::borrowed_array(request.buttons, request.button_count, 2) })
        else {
            return abi::INVALID_ARGUMENT;
        };
        if request.kind != abi::WINDOW_MODAL
            || request.flags != abi::MODAL_TEXT_INPUT
            || request.initial_text.len != 0
            || insert.id != CONFIRM
            || cancel.id != CANCEL
            || result.input.capacity < abi::MAX_MODAL_TEXT
        {
            return abi::INVALID_ARGUMENT;
        }
        let text = match host.reply {
            Reply::Text(text) => text,
            _ => b"discard me",
        };
        unsafe { ptr::copy_nonoverlapping(text.as_ptr(), result.input.data, text.len()) };
        result.input.len = text.len();
        result.valid_fields = abi::WINDOW_RESULT_MODAL;
        result.selected_button = insert.id;
        match host.reply {
            Reply::Text(_) => {}
            Reply::Button(id) => result.selected_button = id,
            Reply::Dismiss(status) => return status,
            Reply::Oversized => result.input.len = result.input.capacity + 1,
            Reply::ChangedBuffer => result.input.data = ptr::null_mut(),
            Reply::MissingModalResult => result.valid_fields = 0,
            Reply::Invalidated => {
                host.services.epoch.fetch_add(1, Ordering::Release);
            }
        };
        abi::OK
    }

    fn services() -> ServiceContext {
        let services = crate::session::Session::services(
            17,
            abi::CancellationService {
                context: ptr::null_mut(),
                is_cancelled: None,
            },
            None,
        );
        services.epoch.store(4, Ordering::Release);
        services
    }

    #[test]
    fn declines_a_modal_service_without_invalidation() {
        let services = services();
        let mut host = Host {
            services: &services,
            ids: Vec::new(),
            reply: Reply::Text(b""),
        };
        let mut service = host.window();
        service.invalidate = None;
        assert!(WindowInput::new(service).is_none());
    }

    #[test]
    fn commits_only_explicit_nonempty_confirmations_with_monotonic_ids() {
        let services = services();
        let mut host = Host {
            services: &services,
            ids: Vec::new(),
            reply: Reply::Text("日本語".as_bytes()),
        };
        let mut input = WindowInput::new(host.window()).unwrap();
        let mut committed = String::new();
        for reply in [
            Reply::Text("日本語".as_bytes()),
            Reply::Button(CANCEL),
            Reply::Dismiss(abi::CANCELLED),
            Reply::Dismiss(abi::STALE_CONTEXT),
            Reply::Text(b""),
            Reply::Invalidated,
            Reply::Text("你好".as_bytes()),
        ] {
            host.reply = reply;
            input
                .with_text(&services, true, |text| {
                    committed.push_str(text);
                    Ok(())
                })
                .unwrap();
        }
        services.cancelled.store(true, Ordering::Release);
        input
            .with_text(&services, true, |_| panic!("cancelled before request"))
            .unwrap();
        assert_eq!(committed, "日本語你好");
        assert_eq!(
            host.ids,
            [
                (17, 4, 1),
                (17, 4, 2),
                (17, 4, 3),
                (17, 4, 4),
                (17, 4, 5),
                (17, 4, 6),
                (17, 5, 7),
            ]
        );
    }

    #[test]
    fn rejects_invalid_results_and_preserves_host_failure_status() {
        let services = services();
        let mut host = Host {
            services: &services,
            ids: Vec::new(),
            reply: Reply::Oversized,
        };
        let mut input = WindowInput::new(host.window()).unwrap();
        let error = input
            .with_text(&services, false, |_| panic!("unfocused input was committed"))
            .unwrap_err();
        assert_eq!(
            error.downcast_ref::<TextInputError>().unwrap().status,
            abi::INVALID_STATE
        );
        assert!(host.ids.is_empty());
        for (reply, status) in [
            (Reply::Oversized, abi::INVALID_ARGUMENT),
            (Reply::ChangedBuffer, abi::INVALID_ARGUMENT),
            (Reply::MissingModalResult, abi::INVALID_ARGUMENT),
            (Reply::Button(0), abi::INVALID_ARGUMENT),
            (Reply::Text(b"\xc3"), abi::INVALID_ARGUMENT),
            (Reply::Text(b"a\0b"), abi::INVALID_ARGUMENT),
            (Reply::Dismiss(abi::UNSUPPORTED), abi::UNSUPPORTED),
            (Reply::Dismiss(abi::CAPACITY), abi::CAPACITY),
        ] {
            host.reply = reply;
            let error = input
                .with_text(&services, true, |_| panic!("invalid result was committed"))
                .unwrap_err();
            assert_eq!(error.downcast_ref::<TextInputError>().unwrap().status, status);
        }
        host.reply = Reply::Text(b"valid");
        let error = input
            .with_text(&services, true, |_| {
                anyhow::bail!("failed to commit to the game")
            })
            .unwrap_err();
        assert!(error.downcast_ref::<TextInputError>().is_none());
        assert_eq!(error.to_string(), "failed to commit to the game");
    }
}
