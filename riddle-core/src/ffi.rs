//! Stable, polling-based C ABI for non-Android hosts.
//!
//! This is deliberately independent from the legacy JNI `Diary` renderer. A
//! Flutter host owns high-frequency drawing, local persistence, and consent
//! UI; this boundary owns only copied configuration and page-turn inputs.
//! Network execution and reply-stroke production are added behind the same
//! opaque handle in a later migration step.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use crate::oracle::{Event, HttpOracle, HttpOracleConfig, TurnContext};

/// Bump only for breaking changes to the C layout or function contract.
pub const TP_CORE_API_VERSION: u32 = 1;

pub const TP_STATUS_OK: i32 = 0;
pub const TP_STATUS_INVALID_ARGUMENT: i32 = 1;
pub const TP_STATUS_NO_EVENT: i32 = 2;
pub const TP_STATUS_BUFFER_TOO_SMALL: i32 = 3;
pub const TP_STATUS_CLOUD_DISABLED: i32 = 4;
pub const TP_STATUS_INTERNAL_ERROR: i32 = 5;
/// The Phase 0 ABI is linked but has no model worker yet. Returning this is
/// safer than claiming that sensitive page bytes were sent or queued.
pub const TP_STATUS_NOT_READY: i32 = 6;
pub const TP_STATUS_TURN_ACTIVE: i32 = 7;

pub const TP_EVENT_NONE: u32 = 0;
pub const TP_EVENT_THINKING: u32 = 1;
pub const TP_EVENT_TEXT: u32 = 2;
pub const TP_EVENT_COMPLETED: u32 = 3;
pub const TP_EVENT_FAILED: u32 = 4;

const MAX_PAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_EVENT_PAYLOAD_BYTES: usize = 32 * 1024;
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const PNG_IEND: &[u8; 12] = b"\0\0\0\0IEND\xaeB`\x82";

/// Borrowed bytes supplied by C/Dart. Inputs are synchronously copied before
/// an ABI function returns; callers retain ownership of their buffers.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TpByteSlice {
    pub ptr: *const u8,
    pub len: usize,
}

/// User-provided cloud configuration. API keys are copied into the opaque
/// handle and never read from process environment variables by this ABI.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TpCoreConfig {
    pub api_version: u32,
    pub cloud_enabled: u8,
    pub base_url: TpByteSlice,
    pub api_key: TpByteSlice,
    pub model: TpByteSlice,
    pub reply_language: TpByteSlice,
    pub reply_length: TpByteSlice,
}

/// Metadata for the next event. Payload bytes are copied into the caller's
/// provided output buffer by `tp_core_poll_event`.
#[repr(C)]
pub struct TpCoreEvent {
    pub kind: u32,
    pub turn_id: u64,
    pub payload_len: usize,
}

#[derive(Clone)]
struct CoreConfig {
    cloud_enabled: bool,
    base_url: String,
    api_key: String,
    model: String,
    reply_language: String,
    reply_length: String,
}

impl CoreConfig {
    fn can_submit_to_cloud(&self) -> bool {
        self.cloud_enabled
            && self.api_key.len() >= 8
            && !has_control_or_space(&self.api_key)
            && valid_https_base_url(&self.base_url)
            && valid_model(&self.model)
            && self.reply_language.len() <= 64
            && self.reply_length.len() <= 64
    }

    fn supports_vision_upload(&self) -> bool {
        !self.base_url.contains("/anthropic") && !self.base_url.contains("openrouter.ai")
    }

    fn http_config(&self) -> HttpOracleConfig {
        HttpOracleConfig {
            base_url: self.base_url.clone(),
            api_key: self.api_key.clone(),
            model: self.model.clone(),
            reply_language: self.reply_language.clone(),
            reply_length: self.reply_length.clone(),
        }
    }
}

struct QueuedEvent {
    kind: u32,
    turn_id: u64,
    payload: Vec<u8>,
}

struct ActiveTurn {
    id: u64,
    receiver: Receiver<Result<Event, String>>,
    thinking_pending: bool,
}

struct CoreSession {
    config: CoreConfig,
    next_turn_id: u64,
    active_turn: Option<ActiveTurn>,
    prepared_event: Option<QueuedEvent>,
}

impl CoreSession {
    fn new(config: CoreConfig) -> Self {
        Self {
            config,
            next_turn_id: 1,
            active_turn: None,
            prepared_event: None,
        }
    }

    fn begin_with_receiver(
        &mut self,
        turn_id: u64,
        receiver: Receiver<Result<Event, String>>,
    ) -> Result<(), ()> {
        if self.active_turn.is_some() {
            return Err(());
        }
        self.active_turn = Some(ActiveTurn {
            id: turn_id,
            receiver,
            thinking_pending: true,
        });
        Ok(())
    }

    fn prepare_next_event(&mut self) -> Option<&QueuedEvent> {
        if self.prepared_event.is_some() {
            return self.prepared_event.as_ref();
        }

        loop {
            let active = self.active_turn.as_mut()?;
            if active.thinking_pending {
                active.thinking_pending = false;
                self.prepared_event = Some(QueuedEvent {
                    kind: TP_EVENT_THINKING,
                    turn_id: active.id,
                    payload: Vec::new(),
                });
                return self.prepared_event.as_ref();
            }
            match active.receiver.try_recv() {
                Ok(Ok(Event::Ink(text))) => {
                    self.prepared_event = Some(QueuedEvent {
                        kind: if text.len() > MAX_EVENT_PAYLOAD_BYTES {
                            TP_EVENT_FAILED
                        } else {
                            TP_EVENT_TEXT
                        },
                        turn_id: active.id,
                        payload: if text.len() > MAX_EVENT_PAYLOAD_BYTES {
                            b"response_too_large".to_vec()
                        } else {
                            text.into_bytes()
                        },
                    });
                    return self.prepared_event.as_ref();
                }
                Ok(Ok(Event::Transcript(_))) => continue,
                Ok(Ok(Event::Show(_))) => {
                    self.prepared_event = Some(QueuedEvent {
                        kind: TP_EVENT_FAILED,
                        turn_id: active.id,
                        payload: b"unsupported_memory_event".to_vec(),
                    });
                    return self.prepared_event.as_ref();
                }
                Ok(Err(error)) => {
                    self.prepared_event = Some(QueuedEvent {
                        kind: TP_EVENT_FAILED,
                        turn_id: active.id,
                        payload: if error == "response_too_large" {
                            b"response_too_large".to_vec()
                        } else {
                            b"request_failed".to_vec()
                        },
                    });
                    return self.prepared_event.as_ref();
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    self.prepared_event = Some(QueuedEvent {
                        kind: TP_EVENT_COMPLETED,
                        turn_id: active.id,
                        payload: Vec::new(),
                    });
                    return self.prepared_event.as_ref();
                }
            }
        }
    }

    fn consume_prepared_event(&mut self) -> QueuedEvent {
        let event = self
            .prepared_event
            .take()
            .expect("event prepared before consumption");
        if matches!(event.kind, TP_EVENT_COMPLETED | TP_EVENT_FAILED) {
            self.active_turn = None;
        }
        event
    }

    #[cfg(test)]
    fn new_for_test(config: CoreConfig) -> Self {
        Self::new(config)
    }
}

/// Opaque per-session handle. It must be destroyed exactly once with
/// `tp_core_destroy` after the host stops using it.
pub struct TpCoreHandle {
    session: CoreSession,
}

fn ffi_status(work: impl FnOnce() -> i32) -> i32 {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or(TP_STATUS_INTERNAL_ERROR)
}

unsafe fn input_bytes<'a>(slice: TpByteSlice) -> Result<&'a [u8], ()> {
    if slice.len == 0 {
        return Ok(&[]);
    }
    if slice.ptr.is_null() {
        return Err(());
    }
    // SAFETY: FFI callers promise `ptr` points to `len` readable bytes for
    // this synchronous call. The bytes are copied before the call returns.
    Ok(unsafe { std::slice::from_raw_parts(slice.ptr, slice.len) })
}

unsafe fn utf8_input(slice: TpByteSlice, max_len: usize) -> Result<String, ()> {
    let bytes = unsafe { input_bytes(slice) }?;
    if bytes.len() > max_len {
        return Err(());
    }
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| ())
}

fn has_control_or_space(value: &str) -> bool {
    value
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
}

fn valid_model(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value.starts_with('.')
        && !value.contains("..")
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | ':' | '/')
        })
}

fn valid_https_base_url(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    !rest.is_empty()
        && rest.len() <= 248
        && !has_control_or_space(rest)
        && !rest.contains('@')
        && !rest.contains('?')
        && !rest.contains('#')
}

unsafe fn parse_config(raw: *const TpCoreConfig) -> Result<CoreConfig, ()> {
    if raw.is_null() {
        return Err(());
    }
    // SAFETY: The FFI caller supplies a readable config structure for this
    // synchronous call. All borrowed strings are copied below.
    let raw = unsafe { &*raw };
    if raw.api_version != TP_CORE_API_VERSION || raw.cloud_enabled > 1 {
        return Err(());
    }
    let base_url = unsafe { utf8_input(raw.base_url, 256) }?;
    let api_key = unsafe { utf8_input(raw.api_key, 512) }?;
    let model = unsafe { utf8_input(raw.model, 128) }?;
    let reply_language = unsafe { utf8_input(raw.reply_language, 64) }?;
    let reply_length = unsafe { utf8_input(raw.reply_length, 64) }?;
    let cloud_enabled = raw.cloud_enabled == 1;

    if cloud_enabled
        && (api_key.len() < 8
            || has_control_or_space(&api_key)
            || !valid_https_base_url(&base_url)
            || !valid_model(&model))
    {
        return Err(());
    }

    Ok(CoreConfig {
        cloud_enabled,
        base_url,
        api_key,
        model,
        reply_language,
        reply_length,
    })
}

/// Creates a new independent core session and copies its configuration.
///
/// # Safety
/// `config` and `out_handle` must point to readable/writable memory for this
/// call. The returned handle must be destroyed exactly once.
#[no_mangle]
pub unsafe extern "C" fn tp_core_create(
    config: *const TpCoreConfig,
    out_handle: *mut *mut TpCoreHandle,
) -> i32 {
    ffi_status(|| {
        if out_handle.is_null() {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        // SAFETY: Checked non-null; this synchronously initializes the output.
        unsafe { *out_handle = std::ptr::null_mut() };
        let Ok(config) = (unsafe { parse_config(config) }) else {
            return TP_STATUS_INVALID_ARGUMENT;
        };
        let session = CoreSession::new(config);
        // SAFETY: Checked non-null and the new Box becomes caller-owned.
        unsafe { *out_handle = Box::into_raw(Box::new(TpCoreHandle { session })) };
        TP_STATUS_OK
    })
}

/// Replaces a session configuration without touching process-global state.
///
/// # Safety
/// `handle` must be live and `config` must be readable for this call.
#[no_mangle]
pub unsafe extern "C" fn tp_core_configure(
    handle: *mut TpCoreHandle,
    config: *const TpCoreConfig,
) -> i32 {
    ffi_status(|| {
        if handle.is_null() {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        let Ok(config) = (unsafe { parse_config(config) }) else {
            return TP_STATUS_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees exclusive access to a live handle.
        let session = unsafe { &mut (*handle).session };
        if session.active_turn.is_some() {
            return TP_STATUS_TURN_ACTIVE;
        }
        session.config = config;
        TP_STATUS_OK
    })
}

fn is_supported_png(png: &[u8]) -> bool {
    if !png.ends_with(PNG_IEND) {
        return false;
    }
    let Ok(mut reader) = png::Decoder::new(std::io::Cursor::new(png)).read_info() else {
        return false;
    };
    let info = reader.info();
    let pixels = (info.width as usize).saturating_mul(info.height as usize);
    if info.width == 0
        || info.height == 0
        || info.width > 4096
        || info.height > 4096
        || pixels > 16_000_000
    {
        return false;
    }
    let mut decoded = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut decoded).is_ok()
}

/// Validates a complete PNG page and begins one explicit-config HTTP turn.
///
/// # Safety
/// `handle`, `png_ptr`, and `out_turn_id` must be valid for this call.
#[no_mangle]
pub unsafe extern "C" fn tp_core_submit_png(
    handle: *mut TpCoreHandle,
    png_ptr: *const u8,
    png_len: usize,
    out_turn_id: *mut u64,
) -> i32 {
    ffi_status(|| {
        if out_turn_id.is_null() {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        // SAFETY: Checked non-null; every failure path clears a stale id.
        unsafe { *out_turn_id = 0 };
        if handle.is_null() || png_ptr.is_null() || png_len > MAX_PAGE_BYTES {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        if png_len < PNG_SIGNATURE.len() {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        // SAFETY: FFI caller guarantees the page buffer is readable for `png_len`.
        let png = unsafe { std::slice::from_raw_parts(png_ptr, png_len) };
        if !png.starts_with(PNG_SIGNATURE) || !is_supported_png(png) {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        // SAFETY: Caller guarantees exclusive access to a live handle.
        let session = unsafe { &mut (*handle).session };
        if !session.config.can_submit_to_cloud() {
            return TP_STATUS_CLOUD_DISABLED;
        }
        if !session.config.supports_vision_upload() {
            // The legacy Anthropic path intentionally omits images. Do not
            // claim it can understand a handwritten page through this ABI.
            return TP_STATUS_INVALID_ARGUMENT;
        }
        if session.active_turn.is_some() {
            return TP_STATUS_TURN_ACTIVE;
        }
        let oracle = match HttpOracle::from_config(session.config.http_config(), false) {
            Ok(oracle) => oracle,
            Err(_) => return TP_STATUS_INTERNAL_ERROR,
        };
        // Bound streamed model events so an unresponsive Flutter host cannot
        // accumulate an unbounded response in native memory.
        let (sender, receiver) = mpsc::sync_channel(64);
        let turn_id = session.next_turn_id;
        session.next_turn_id = session.next_turn_id.saturating_add(1);
        oracle.ask_png_bytes(png.to_vec(), TurnContext::default(), sender);
        if session.begin_with_receiver(turn_id, receiver).is_err() {
            return TP_STATUS_TURN_ACTIVE;
        }
        // SAFETY: Checked non-null at entry and written only after a real turn starts.
        unsafe { *out_turn_id = turn_id };
        TP_STATUS_OK
    })
}

/// Polls at most one event. If `payload` is too small, no event is consumed
/// and `required_payload_len` reports the exact required capacity.
///
/// # Safety
/// `handle`, `event`, and `required_payload_len` must be live writable values.
/// `payload` may be null only when `payload_capacity` is zero.
#[no_mangle]
pub unsafe extern "C" fn tp_core_poll_event(
    handle: *mut TpCoreHandle,
    event: *mut TpCoreEvent,
    payload: *mut u8,
    payload_capacity: usize,
    required_payload_len: *mut usize,
) -> i32 {
    ffi_status(|| {
        if handle.is_null()
            || event.is_null()
            || required_payload_len.is_null()
            || (payload.is_null() && payload_capacity != 0)
        {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        // SAFETY: Pointers were checked and are output-only for this call.
        unsafe {
            *event = TpCoreEvent {
                kind: TP_EVENT_NONE,
                turn_id: 0,
                payload_len: 0,
            };
            *required_payload_len = 0;
        }
        // SAFETY: Caller guarantees exclusive access to a live handle.
        let session = unsafe { &mut (*handle).session };
        let Some(next) = session.prepare_next_event() else {
            return TP_STATUS_NO_EVENT;
        };
        // SAFETY: `required_payload_len` was checked above.
        unsafe { *required_payload_len = next.payload.len() };
        // SAFETY: `event` was checked above.
        unsafe {
            *event = TpCoreEvent {
                kind: next.kind,
                turn_id: next.turn_id,
                payload_len: next.payload.len(),
            };
        }
        if next.payload.len() > payload_capacity {
            return TP_STATUS_BUFFER_TOO_SMALL;
        }
        if !next.payload.is_empty() {
            // SAFETY: Capacity was validated above; the caller-provided buffer
            // has room for this copied event payload.
            unsafe {
                std::ptr::copy_nonoverlapping(next.payload.as_ptr(), payload, next.payload.len())
            };
        }
        let _ = session.consume_prepared_event();
        TP_STATUS_OK
    })
}

/// Stops delivery for the active turn. This drops queued and future model
/// events; it cannot retract an image that was already transmitted over HTTPS.
///
/// # Safety
/// `handle` must be a live pointer returned by `tp_core_create`.
#[no_mangle]
pub unsafe extern "C" fn tp_core_cancel(handle: *mut TpCoreHandle, turn_id: u64) -> i32 {
    ffi_status(|| {
        if handle.is_null() {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        // SAFETY: Caller guarantees exclusive access to a live handle.
        let session = unsafe { &mut (*handle).session };
        if session.active_turn.as_ref().map(|turn| turn.id) != Some(turn_id) {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        session.active_turn = None;
        session.prepared_event = None;
        TP_STATUS_OK
    })
}

/// Destroys a handle exactly once. Passing a null handle is rejected.
///
/// # Safety
/// `handle` must be a live pointer returned by `tp_core_create` and must not
/// be used after this call.
#[no_mangle]
pub unsafe extern "C" fn tp_core_destroy(handle: *mut TpCoreHandle) -> i32 {
    ffi_status(|| {
        if handle.is_null() {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        // SAFETY: Ownership returns to Rust exactly once, as required by the ABI.
        unsafe { drop(Box::from_raw(handle)) };
        TP_STATUS_OK
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle::Event;
    use std::sync::mpsc::sync_channel;

    fn enabled_core_config() -> CoreConfig {
        CoreConfig {
            cloud_enabled: true,
            base_url: "https://example.invalid/v1".to_owned(),
            api_key: "test-key".to_owned(),
            model: "vision-test-model".to_owned(),
            reply_language: "en".to_owned(),
            reply_length: "short".to_owned(),
        }
    }

    fn enabled_ffi_config() -> TpCoreConfig {
        TpCoreConfig {
            api_version: TP_CORE_API_VERSION,
            cloud_enabled: 1,
            base_url: TpByteSlice {
                ptr: b"https://replacement.example.invalid/v1".as_ptr(),
                len: b"https://replacement.example.invalid/v1".len(),
            },
            api_key: TpByteSlice {
                ptr: b"replacement-key".as_ptr(),
                len: b"replacement-key".len(),
            },
            model: TpByteSlice {
                ptr: b"replacement-model".as_ptr(),
                len: b"replacement-model".len(),
            },
            reply_language: TpByteSlice {
                ptr: b"en".as_ptr(),
                len: b"en".len(),
            },
            reply_length: TpByteSlice {
                ptr: b"short".as_ptr(),
                len: b"short".len(),
            },
        }
    }

    fn empty_event() -> TpCoreEvent {
        TpCoreEvent {
            kind: TP_EVENT_NONE,
            turn_id: 0,
            payload_len: 0,
        }
    }

    #[test]
    fn disabled_config_does_not_require_cloud_credentials() {
        let config = TpCoreConfig {
            api_version: TP_CORE_API_VERSION,
            cloud_enabled: 0,
            base_url: TpByteSlice {
                ptr: std::ptr::null(),
                len: 0,
            },
            api_key: TpByteSlice {
                ptr: std::ptr::null(),
                len: 0,
            },
            model: TpByteSlice {
                ptr: std::ptr::null(),
                len: 0,
            },
            reply_language: TpByteSlice {
                ptr: std::ptr::null(),
                len: 0,
            },
            reply_length: TpByteSlice {
                ptr: std::ptr::null(),
                len: 0,
            },
        };

        // SAFETY: Every empty slice uses the ABI's allowed null + zero form.
        assert!(unsafe { parse_config(&config) }.is_ok());
    }

    #[test]
    fn phase_one_event_and_active_turn_constants_are_stable() {
        assert_ne!(TP_EVENT_THINKING, TP_EVENT_NONE);
        assert_ne!(TP_EVENT_TEXT, TP_EVENT_THINKING);
        assert_ne!(TP_EVENT_COMPLETED, TP_EVENT_TEXT);
        assert_ne!(TP_STATUS_TURN_ACTIVE, TP_STATUS_OK);
    }

    #[test]
    fn configuring_or_starting_a_second_turn_is_rejected_while_a_turn_is_active() {
        let original_config = enabled_core_config();
        let (_, receiver) = sync_channel(1);
        let mut handle = TpCoreHandle {
            session: CoreSession::new_for_test(original_config.clone()),
        };

        assert!(handle.session.begin_with_receiver(73, receiver).is_ok());
        let (_, second_receiver) = sync_channel(1);
        assert!(handle
            .session
            .begin_with_receiver(74, second_receiver)
            .is_err());

        let replacement = enabled_ffi_config();
        // SAFETY: The stack-backed opaque handle and FFI config are valid for
        // this synchronous call. This test never transfers ownership to
        // `tp_core_destroy`.
        assert_eq!(
            unsafe { tp_core_configure(&mut handle, &replacement) },
            TP_STATUS_TURN_ACTIVE
        );
        assert_eq!(handle.session.config.base_url, original_config.base_url);
        assert_eq!(handle.session.config.api_key, original_config.api_key);
        assert_eq!(handle.session.config.model, original_config.model);
    }

    #[test]
    fn polling_a_queued_stream_is_ordered_and_a_short_buffer_does_not_consume_text() {
        let (sender, receiver) = sync_channel(1);
        let mut handle = TpCoreHandle {
            session: CoreSession::new_for_test(enabled_core_config()),
        };
        assert!(handle.session.begin_with_receiver(91, receiver).is_ok());

        let mut event = empty_event();
        let mut required_payload_len = 0;
        // SAFETY: The stack-backed handle and output values remain valid for
        // each synchronous poll. A null payload is valid with zero capacity.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    std::ptr::null_mut(),
                    0,
                    &mut required_payload_len,
                )
            },
            TP_STATUS_OK
        );
        assert_eq!(event.kind, TP_EVENT_THINKING);
        assert_eq!(event.turn_id, 91);
        assert_eq!(event.payload_len, 0);
        assert_eq!(required_payload_len, 0);

        sender
            .send(Ok(Event::Ink("The rain remembers.".to_owned())))
            .expect("test receiver stays active");
        drop(sender);

        event = empty_event();
        required_payload_len = 0;
        // SAFETY: See the first poll. This deliberately asks for metadata
        // before allocating a payload buffer.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    std::ptr::null_mut(),
                    0,
                    &mut required_payload_len,
                )
            },
            TP_STATUS_BUFFER_TOO_SMALL
        );
        assert_eq!(event.kind, TP_EVENT_TEXT);
        assert_eq!(event.turn_id, 91);
        assert_eq!(event.payload_len, "The rain remembers.".len());
        assert_eq!(required_payload_len, event.payload_len);

        let mut payload = vec![0; required_payload_len];
        event = empty_event();
        required_payload_len = 0;
        // SAFETY: `payload` has exactly the required capacity and all output
        // pointers stay valid for this synchronous poll.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    payload.as_mut_ptr(),
                    payload.len(),
                    &mut required_payload_len,
                )
            },
            TP_STATUS_OK
        );
        assert_eq!(event.kind, TP_EVENT_TEXT);
        assert_eq!(event.turn_id, 91);
        assert_eq!(payload, b"The rain remembers.");
        assert_eq!(required_payload_len, payload.len());

        event = empty_event();
        required_payload_len = 0;
        // SAFETY: A completed event has no payload, so the null + zero form is valid.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    std::ptr::null_mut(),
                    0,
                    &mut required_payload_len,
                )
            },
            TP_STATUS_OK
        );
        assert_eq!(event.kind, TP_EVENT_COMPLETED);
        assert_eq!(event.turn_id, 91);
        assert_eq!(event.payload_len, 0);
        assert_eq!(required_payload_len, 0);

        // SAFETY: Once the completion event is consumed, the same valid
        // output pointers must observe an empty queue.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    std::ptr::null_mut(),
                    0,
                    &mut required_payload_len,
                )
            },
            TP_STATUS_NO_EVENT
        );
    }

    #[test]
    fn oversized_model_text_becomes_a_small_stable_failure_event() {
        let (sender, receiver) = sync_channel(1);
        let mut handle = TpCoreHandle {
            session: CoreSession::new_for_test(enabled_core_config()),
        };
        assert!(handle.session.begin_with_receiver(101, receiver).is_ok());

        let mut event = empty_event();
        let mut required_payload_len = 0;
        // SAFETY: Consume the deterministic thinking event before injecting text.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    std::ptr::null_mut(),
                    0,
                    &mut required_payload_len,
                )
            },
            TP_STATUS_OK
        );

        sender
            .send(Ok(Event::Ink("x".repeat(32 * 1024 + 1))))
            .expect("test receiver stays active");
        drop(sender);

        event = empty_event();
        required_payload_len = 0;
        // SAFETY: A null payload is valid for metadata polling.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    std::ptr::null_mut(),
                    0,
                    &mut required_payload_len,
                )
            },
            TP_STATUS_BUFFER_TOO_SMALL
        );
        assert_eq!(event.kind, TP_EVENT_FAILED);
        assert_eq!(required_payload_len, b"response_too_large".len());

        let mut payload = vec![0; required_payload_len];
        // SAFETY: The payload buffer has exactly the reported capacity.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    payload.as_mut_ptr(),
                    payload.len(),
                    &mut required_payload_len,
                )
            },
            TP_STATUS_OK
        );
        assert_eq!(payload, b"response_too_large");
    }

    #[test]
    fn worker_error_becomes_a_small_stable_failure_event() {
        let (sender, receiver) = sync_channel(1);
        let mut handle = TpCoreHandle {
            session: CoreSession::new_for_test(enabled_core_config()),
        };
        assert!(handle.session.begin_with_receiver(111, receiver).is_ok());

        let mut event = empty_event();
        let mut required_payload_len = 0;
        // SAFETY: Consume the deterministic thinking event before injecting
        // the provider error produced by the HTTPS worker.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    std::ptr::null_mut(),
                    0,
                    &mut required_payload_len,
                )
            },
            TP_STATUS_OK
        );

        sender
            .send(Err("http 503: fixture down".to_owned()))
            .expect("test receiver stays active");
        drop(sender);

        event = empty_event();
        required_payload_len = 0;
        // SAFETY: A null payload is valid while discovering a failure's stable
        // payload size; the provider's error body must not cross the C ABI.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    std::ptr::null_mut(),
                    0,
                    &mut required_payload_len,
                )
            },
            TP_STATUS_BUFFER_TOO_SMALL
        );
        assert_eq!(event.kind, TP_EVENT_FAILED);
        assert_eq!(required_payload_len, b"request_failed".len());

        let mut payload = vec![0; required_payload_len];
        // SAFETY: The payload buffer has exactly the reported capacity.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    payload.as_mut_ptr(),
                    payload.len(),
                    &mut required_payload_len,
                )
            },
            TP_STATUS_OK
        );
        assert_eq!(payload, b"request_failed");
    }

    #[test]
    fn cancelling_an_active_turn_drops_future_events_and_allows_reconfiguration() {
        let (_, receiver) = sync_channel(1);
        let mut handle = TpCoreHandle {
            session: CoreSession::new_for_test(enabled_core_config()),
        };
        assert!(handle.session.begin_with_receiver(131, receiver).is_ok());

        // SAFETY: The stack-backed handle is live for this synchronous call.
        assert_eq!(unsafe { tp_core_cancel(&mut handle, 131) }, TP_STATUS_OK);

        let replacement = enabled_ffi_config();
        // SAFETY: Cancellation releases the active-turn guard before config replacement.
        assert_eq!(
            unsafe { tp_core_configure(&mut handle, &replacement) },
            TP_STATUS_OK
        );

        let mut event = empty_event();
        let mut required_payload_len = 0;
        // SAFETY: A cancelled turn must not leak thinking/text/completed events.
        assert_eq!(
            unsafe {
                tp_core_poll_event(
                    &mut handle,
                    &mut event,
                    std::ptr::null_mut(),
                    0,
                    &mut required_payload_len,
                )
            },
            TP_STATUS_NO_EVENT
        );
    }
}
