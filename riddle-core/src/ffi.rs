//! Stable, polling-based C ABI for non-Android hosts.
//!
//! This is deliberately independent from the legacy JNI `Diary` renderer. A
//! Flutter host owns high-frequency drawing, local persistence, and consent
//! UI; this boundary owns only copied configuration and page-turn inputs.
//! Network execution and reply-stroke production are added behind the same
//! opaque handle in a later migration step.

use std::panic::{catch_unwind, AssertUnwindSafe};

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

pub const TP_EVENT_NONE: u32 = 0;

const MAX_PAGE_BYTES: usize = 16 * 1024 * 1024;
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
}

struct CoreSession {
    config: CoreConfig,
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
    std::str::from_utf8(bytes).map(str::to_owned).map_err(|_| ())
}

fn has_control_or_space(value: &str) -> bool {
    value.chars().any(|character| character.is_whitespace() || character.is_control())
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
        let session = CoreSession {
            config,
        };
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
        unsafe { (*handle).session.config = config };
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

/// Validates a complete PNG page. Phase 0 intentionally does not retain or
/// send sensitive page bytes until the explicit-config model worker exists.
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
        TP_STATUS_NOT_READY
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
        if handle.is_null() || event.is_null() || required_payload_len.is_null()
            || (payload.is_null() && payload_capacity != 0)
        {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        // SAFETY: Pointers were checked and are output-only for this call.
        unsafe {
            *event = TpCoreEvent { kind: TP_EVENT_NONE, turn_id: 0, payload_len: 0 };
            *required_payload_len = 0;
        }
        TP_STATUS_NO_EVENT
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

    #[test]
    fn disabled_config_does_not_require_cloud_credentials() {
        let config = TpCoreConfig {
            api_version: TP_CORE_API_VERSION,
            cloud_enabled: 0,
            base_url: TpByteSlice { ptr: std::ptr::null(), len: 0 },
            api_key: TpByteSlice { ptr: std::ptr::null(), len: 0 },
            model: TpByteSlice { ptr: std::ptr::null(), len: 0 },
            reply_language: TpByteSlice { ptr: std::ptr::null(), len: 0 },
            reply_length: TpByteSlice { ptr: std::ptr::null(), len: 0 },
        };

        // SAFETY: Every empty slice uses the ABI's allowed null + zero form.
        assert!(unsafe { parse_config(&config) }.is_ok());
    }
}
