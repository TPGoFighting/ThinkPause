//! Contract tests for the platform-neutral ThinkPause C ABI.
//!
//! These are deliberately RED until `riddle_core::ffi` exists. They specify
//! the boundary Dart FFI and the legacy JNI adapter will share: opaque handles,
//! copied UTF-8 configuration, PNG bytes supplied by the host, and polling from
//! the caller's thread instead of callbacks from a Rust worker thread.

use std::ptr;

use riddle_core::ffi::{
    tp_core_configure, tp_core_create, tp_core_destroy, tp_core_poll_event, tp_core_submit_png,
    TpByteSlice, TpCoreConfig, TpCoreEvent, TpCoreHandle, TP_CORE_API_VERSION, TP_EVENT_NONE,
    TP_STATUS_CLOUD_DISABLED, TP_STATUS_INVALID_ARGUMENT, TP_STATUS_NO_EVENT, TP_STATUS_OK,
};

fn bytes(value: &'static [u8]) -> TpByteSlice {
    TpByteSlice {
        ptr: value.as_ptr(),
        len: value.len(),
    }
}

fn disabled_config() -> TpCoreConfig {
    TpCoreConfig {
        api_version: TP_CORE_API_VERSION,
        cloud_enabled: 0,
        base_url: bytes(b""),
        api_key: bytes(b""),
        model: bytes(b""),
        reply_language: bytes("简体中文".as_bytes()),
        reply_length: bytes("适中".as_bytes()),
    }
}

fn enabled_config() -> TpCoreConfig {
    TpCoreConfig {
        api_version: TP_CORE_API_VERSION,
        cloud_enabled: 1,
        base_url: bytes(b"https://example.invalid/v1"),
        api_key: bytes(b"test-key"),
        model: bytes(b"vision-test-model"),
        reply_language: bytes("简体中文".as_bytes()),
        reply_length: bytes("适中".as_bytes()),
    }
}

#[test]
fn opaque_instances_have_independent_create_configure_destroy_lifecycles() {
    let mut first: *mut TpCoreHandle = ptr::null_mut();
    let mut second: *mut TpCoreHandle = ptr::null_mut();

    // SAFETY: Both config values and output pointers are valid for these calls.
    assert_eq!(unsafe { tp_core_create(&disabled_config(), &mut first) }, TP_STATUS_OK);
    // SAFETY: Both config values and output pointers are valid for these calls.
    assert_eq!(unsafe { tp_core_create(&disabled_config(), &mut second) }, TP_STATUS_OK);
    assert!(!first.is_null());
    assert!(!second.is_null());
    assert_ne!(first, second, "each session must own independent state");

    // SAFETY: `first` is a live opaque handle and the replacement config is valid.
    assert_eq!(unsafe { tp_core_configure(first, &enabled_config()) }, TP_STATUS_OK);

    // SAFETY: Each handle is destroyed exactly once after all calls using it finish.
    assert_eq!(unsafe { tp_core_destroy(first) }, TP_STATUS_OK);
    // SAFETY: Each handle is destroyed exactly once after all calls using it finish.
    assert_eq!(unsafe { tp_core_destroy(second) }, TP_STATUS_OK);
}

#[test]
fn cloud_configuration_rejects_missing_required_fields_without_allocating_a_handle() {
    let mut invalid = enabled_config();
    invalid.api_key = bytes(b"");
    let mut handle: *mut TpCoreHandle = ptr::null_mut();

    // SAFETY: `invalid` and `handle` are valid pointers; the call must reject
    // cloud-enabled configuration that cannot make an authenticated request.
    assert_eq!(
        unsafe { tp_core_create(&invalid, &mut handle) },
        TP_STATUS_INVALID_ARGUMENT
    );
    assert!(handle.is_null(), "failed creation must not leak a usable handle");

    let mut valid_handle: *mut TpCoreHandle = ptr::null_mut();
    // SAFETY: Disabled cloud mode permits an empty credential set.
    assert_eq!(
        unsafe { tp_core_create(&disabled_config(), &mut valid_handle) },
        TP_STATUS_OK
    );
    assert!(!valid_handle.is_null());

    // SAFETY: `valid_handle` remains live. Invalid replacement configuration
    // must be rejected synchronously rather than changing process-global state.
    assert_eq!(
        unsafe { tp_core_configure(valid_handle, &invalid) },
        TP_STATUS_INVALID_ARGUMENT
    );
    // SAFETY: `valid_handle` is destroyed exactly once.
    assert_eq!(unsafe { tp_core_destroy(valid_handle) }, TP_STATUS_OK);
}

#[test]
fn png_submission_rejects_empty_and_malformed_host_bytes_before_starting_a_turn() {
    let mut handle: *mut TpCoreHandle = ptr::null_mut();
    // SAFETY: A valid configuration is copied into the newly-created handle.
    assert_eq!(unsafe { tp_core_create(&enabled_config(), &mut handle) }, TP_STATUS_OK);

    let mut turn_id = 0_u64;
    // SAFETY: A null pointer with zero length explicitly represents missing PNG bytes.
    assert_eq!(
        unsafe { tp_core_submit_png(handle, ptr::null(), 0, &mut turn_id) },
        TP_STATUS_INVALID_ARGUMENT
    );
    assert_eq!(turn_id, 0, "rejected input must not allocate a turn id");

    let not_a_png = b"this is not a PNG";
    // SAFETY: `not_a_png` remains valid for the duration of this synchronous validation call.
    assert_eq!(
        unsafe { tp_core_submit_png(handle, not_a_png.as_ptr(), not_a_png.len(), &mut turn_id) },
        TP_STATUS_INVALID_ARGUMENT
    );
    assert_eq!(turn_id, 0, "malformed bytes must not start background network work");

    // SAFETY: `handle` is destroyed exactly once.
    assert_eq!(unsafe { tp_core_destroy(handle) }, TP_STATUS_OK);
}

#[test]
fn png_submission_rejects_a_signature_without_a_valid_png_payload() {
    let mut handle: *mut TpCoreHandle = ptr::null_mut();
    // SAFETY: The configuration is valid and copied into the handle.
    assert_eq!(unsafe { tp_core_create(&enabled_config(), &mut handle) }, TP_STATUS_OK);

    let signature_only = b"\x89PNG\r\n\x1a\n";
    let mut turn_id = 42_u64;
    // SAFETY: The byte slice stays valid through this synchronous call.
    assert_eq!(
        unsafe {
            tp_core_submit_png(
                handle,
                signature_only.as_ptr(),
                signature_only.len(),
                &mut turn_id,
            )
        },
        TP_STATUS_INVALID_ARGUMENT
    );
    assert_eq!(turn_id, 0, "rejected PNG must clear a stale turn id");

    // SAFETY: `handle` is destroyed exactly once.
    assert_eq!(unsafe { tp_core_destroy(handle) }, TP_STATUS_OK);
}

#[test]
fn png_submission_rejects_truncated_image_data_after_a_valid_header() {
    let mut handle: *mut TpCoreHandle = ptr::null_mut();
    // SAFETY: The configuration is valid and copied into the handle.
    assert_eq!(unsafe { tp_core_create(&enabled_config(), &mut handle) }, TP_STATUS_OK);
    let png = valid_png();
    let truncated = &png[..png.len() - 1];
    let mut turn_id = 7_u64;

    // SAFETY: The truncated byte slice remains valid for this synchronous call.
    assert_eq!(
        unsafe { tp_core_submit_png(handle, truncated.as_ptr(), truncated.len(), &mut turn_id) },
        TP_STATUS_INVALID_ARGUMENT
    );
    assert_eq!(turn_id, 0);

    // SAFETY: `handle` is destroyed exactly once.
    assert_eq!(unsafe { tp_core_destroy(handle) }, TP_STATUS_OK);
}

#[test]
fn cloud_disabled_submission_rejects_a_valid_png_without_allocating_a_turn() {
    let mut handle: *mut TpCoreHandle = ptr::null_mut();
    // SAFETY: Disabled cloud mode cannot start external I/O.
    assert_eq!(unsafe { tp_core_create(&disabled_config(), &mut handle) }, TP_STATUS_OK);
    let png = valid_png();
    let mut turn_id = 0_u64;

    // SAFETY: `png` is valid and remains readable for the synchronous call.
    assert_eq!(
        unsafe { tp_core_submit_png(handle, png.as_ptr(), png.len(), &mut turn_id) },
        TP_STATUS_CLOUD_DISABLED
    );
    assert_eq!(turn_id, 0, "disabled cloud mode must not create a turn");

    // SAFETY: `handle` is destroyed exactly once.
    assert_eq!(unsafe { tp_core_destroy(handle) }, TP_STATUS_OK);
}

#[test]
fn invalid_handle_submission_clears_a_stale_turn_id() {
    let png = valid_png();
    let mut turn_id = 99_u64;

    // SAFETY: The null handle is intentionally invalid; remaining pointers are valid.
    assert_eq!(
        unsafe { tp_core_submit_png(ptr::null_mut(), png.as_ptr(), png.len(), &mut turn_id) },
        TP_STATUS_INVALID_ARGUMENT
    );
    assert_eq!(turn_id, 0);
}

#[test]
fn polling_an_idle_instance_returns_no_event_without_allocating_a_payload() {
    let mut handle: *mut TpCoreHandle = ptr::null_mut();
    // SAFETY: Disabled cloud mode gives this test an instance that cannot start I/O.
    assert_eq!(unsafe { tp_core_create(&disabled_config(), &mut handle) }, TP_STATUS_OK);

    let mut event = TpCoreEvent {
        kind: u32::MAX,
        turn_id: u64::MAX,
        payload_len: usize::MAX,
    };
    let mut required_payload_len = usize::MAX;

    // SAFETY: `event` and `required_payload_len` are writable outputs. A null
    // payload buffer with capacity zero asks only for event metadata.
    assert_eq!(
        unsafe {
            tp_core_poll_event(
                handle,
                &mut event,
                ptr::null_mut(),
                0,
                &mut required_payload_len,
            )
        },
        TP_STATUS_NO_EVENT
    );
    assert_eq!(event.kind, TP_EVENT_NONE);
    assert_eq!(event.turn_id, 0);
    assert_eq!(event.payload_len, 0);
    assert_eq!(required_payload_len, 0);

    // SAFETY: `handle` is destroyed exactly once.
    assert_eq!(unsafe { tp_core_destroy(handle) }, TP_STATUS_OK);
}

fn valid_png() -> Vec<u8> {
    // A real 1×1 RGBA PNG keeps this contract independent from a hand-copied
    // fixture whose image data or CRC could accidentally be malformed.
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("test PNG header");
    writer
        .write_image_data(&[0x28, 0x23, 0x1f, 0xff])
        .expect("test PNG pixels");
    drop(writer);
    bytes
}
