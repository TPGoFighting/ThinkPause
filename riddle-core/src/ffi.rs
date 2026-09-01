//! Stable, polling-based C ABI for non-Android hosts.
//!
//! This is deliberately independent from the legacy JNI `Diary` renderer. A
//! Flutter host owns high-frequency drawing, local persistence, and consent
//! UI; this boundary owns only copied configuration and page-turn inputs.
//! Network execution and reply-stroke production are added behind the same
//! opaque handle in a later migration step.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use ab_glyph::FontRef;

use crate::oracle::{Event, HttpOracle, HttpOracleConfig, TurnContext};
use crate::script::{self, Fonts};

/// Version 2 requires a host that understands reply-stroke backpressure.
/// Version 1 hosts are rejected at creation rather than being allowed to stall
/// after receiving an event kind they cannot consume.
pub const TP_CORE_API_VERSION: u32 = 2;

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
/// A zero-payload signal that one reply-stroke batch can be read for this turn.
pub const TP_EVENT_REPLY_STROKES_READY: u32 = 5;

/// Optional ABI features. Hosts must only call a feature's functions after
/// confirming the corresponding bit is present.
pub const TP_CAPABILITY_REPLY_STROKES: u64 = 1 << 0;

const MAX_PAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_REPLY_TEXT_CHARS: usize = 512;
const MAX_REPLY_STROKES_PER_BATCH: usize = 64;
const MAX_REPLY_POINTS_PER_BATCH: usize = 4_096;
const MAX_REPLY_BATCHES_PER_EVENT: usize = 16;
const REPLY_PATH_WIDTH: f32 = 0.012;
const REPLY_RASTER_PX: f32 = 72.0;
const REPLY_LOGICAL_WIDTH: f32 = 1_000.0;
const REPLY_LINE_WIDTH: f32 = 760.0;
const REPLY_TOP: f32 = 0.28;
const REPLY_LINE_GAP: f32 = 0.13;
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const PNG_IEND: &[u8; 12] = b"\0\0\0\0IEND\xaeB`\x82";
const REPLY_LATIN_FONT: &[u8] = include_bytes!("../fonts/DancingScript.ttf");
const REPLY_CJK_FONT: &[u8] = include_bytes!("../fonts/MaShanZheng-Regular.ttf");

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

/// One normalized point in a reply path. Values are finite and constrained to
/// the inclusive `[0, 1]` range before they cross the ABI boundary.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TpReplyPoint {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
}

/// One reply path, pointing into the contiguous `TpReplyPoint` output array.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TpReplyStroke {
    pub first_point: u32,
    pub point_count: u32,
    pub width: f32,
}

/// Metadata for exactly one reply-stroke batch returned by
/// `tp_core_take_reply_strokes`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TpReplyStrokeBatch {
    pub turn_id: u64,
    pub stroke_count: usize,
    pub point_count: usize,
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

#[derive(Clone, Copy)]
struct ReplyPointData {
    x: f32,
    y: f32,
    pressure: f32,
}

impl ReplyPointData {
    #[cfg(test)]
    fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            pressure: 1.0,
        }
    }
}

struct ReplyStrokeData {
    points: Vec<ReplyPointData>,
    width: f32,
}

struct ReplyStrokeBatch {
    turn_id: u64,
    strokes: Vec<ReplyStrokeData>,
}

impl ReplyStrokeBatch {
    fn point_count(&self) -> usize {
        self.strokes.iter().map(|stroke| stroke.points.len()).sum()
    }
}

fn reply_batch_is_valid(batch: &ReplyStrokeBatch) -> bool {
    let point_count = batch.point_count();
    !batch.strokes.is_empty()
        && batch.strokes.len() <= MAX_REPLY_STROKES_PER_BATCH
        && point_count > 0
        && point_count <= MAX_REPLY_POINTS_PER_BATCH
        && batch.strokes.iter().all(|stroke| {
            !stroke.points.is_empty()
                && stroke.width.is_finite()
                && stroke.width > 0.0
                && stroke.width <= 0.1
                && stroke.points.iter().all(|point| {
                    point.x.is_finite()
                        && point.y.is_finite()
                        && point.pressure.is_finite()
                        && (0.0..=1.0).contains(&point.x)
                        && (0.0..=1.0).contains(&point.y)
                        && (0.0..=1.0).contains(&point.pressure)
                })
        })
}

/// Plans bounded, normalized handwriting batches without retaining model text
/// after the caller has converted it to geometry.
fn plan_reply_batches(turn_id: u64, text: &str) -> Result<Vec<ReplyStrokeBatch>, ()> {
    if text.chars().count() > MAX_REPLY_TEXT_CHARS {
        return Err(());
    }
    let fonts = Fonts {
        latin: FontRef::try_from_slice(REPLY_LATIN_FONT).map_err(|_| ())?,
        cjk: FontRef::try_from_slice(REPLY_CJK_FONT).map_err(|_| ())?,
    };
    let lines = script::wrap(&fonts, text, REPLY_RASTER_PX, REPLY_LINE_WIDTH);
    let mut batches = Vec::new();
    let mut strokes = Vec::new();
    let mut point_count = 0usize;
    for (line_index, line_text) in lines.iter().enumerate() {
        let line_top = REPLY_TOP + line_index as f32 * REPLY_LINE_GAP;
        if line_top >= 1.0 {
            return Err(());
        }
        let mut raster = script::rasterize_line(&fonts, line_text, REPLY_RASTER_PX);
        script::thin(&mut raster);
        let x_origin = ((REPLY_LOGICAL_WIDTH - raster.width as f32) / 2.0).max(0.0);
        for path in script::trace(&raster) {
            if path.is_empty() || path.len() > MAX_REPLY_POINTS_PER_BATCH {
                return Err(());
            }
            if strokes.len() == MAX_REPLY_STROKES_PER_BATCH
                || point_count.checked_add(path.len()).ok_or(())? > MAX_REPLY_POINTS_PER_BATCH
            {
                if batches.len() == MAX_REPLY_BATCHES_PER_EVENT {
                    return Err(());
                }
                batches.push(ReplyStrokeBatch {
                    turn_id,
                    strokes: std::mem::take(&mut strokes),
                });
                point_count = 0;
            }
            point_count = point_count.checked_add(path.len()).ok_or(())?;
            if point_count > MAX_REPLY_POINTS_PER_BATCH {
                return Err(());
            }
            let points = path
                .into_iter()
                .map(|(x, y)| ReplyPointData {
                    x: ((x_origin + x as f32) / REPLY_LOGICAL_WIDTH).clamp(0.0, 1.0),
                    y: (line_top + y as f32 / REPLY_LOGICAL_WIDTH).clamp(0.0, 1.0),
                    pressure: 1.0,
                })
                .collect();
            strokes.push(ReplyStrokeData {
                points,
                width: REPLY_PATH_WIDTH,
            });
        }
    }
    if strokes.is_empty() || batches.len() == MAX_REPLY_BATCHES_PER_EVENT {
        return Err(());
    }
    batches.push(ReplyStrokeBatch { turn_id, strokes });
    batches
        .iter()
        .all(reply_batch_is_valid)
        .then_some(batches)
        .ok_or(())
}

struct CoreSession {
    config: CoreConfig,
    next_turn_id: u64,
    active_turn: Option<ActiveTurn>,
    prepared_event: Option<QueuedEvent>,
    reply_batches: VecDeque<ReplyStrokeBatch>,
    reply_batch_announced: bool,
}

impl CoreSession {
    fn new(config: CoreConfig) -> Self {
        Self {
            config,
            next_turn_id: 1,
            active_turn: None,
            prepared_event: None,
            reply_batches: VecDeque::new(),
            reply_batch_announced: false,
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

        if let Some(batch) = self.reply_batches.front() {
            if self.reply_batch_announced {
                // The host must copy the announced batch before the worker is
                // advanced. This is bounded backpressure, not a busy poll.
                return None;
            }
            self.prepared_event = Some(QueuedEvent {
                kind: TP_EVENT_REPLY_STROKES_READY,
                turn_id: batch.turn_id,
                payload: Vec::new(),
            });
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
                    let turn_id = active.id;
                    let Ok(batches) = plan_reply_batches(turn_id, &text) else {
                        self.prepared_event = Some(QueuedEvent {
                            kind: TP_EVENT_FAILED,
                            turn_id,
                            payload: b"reply_too_large".to_vec(),
                        });
                        return self.prepared_event.as_ref();
                    };
                    self.reply_batches.extend(batches);
                    self.prepared_event = Some(QueuedEvent {
                        kind: TP_EVENT_REPLY_STROKES_READY,
                        turn_id,
                        payload: Vec::new(),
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
        if event.kind == TP_EVENT_REPLY_STROKES_READY {
            self.reply_batch_announced = true;
        }
        if matches!(event.kind, TP_EVENT_COMPLETED | TP_EVENT_FAILED) {
            self.active_turn = None;
        }
        event
    }

    fn announced_reply_batch(&self, turn_id: u64) -> Result<&ReplyStrokeBatch, i32> {
        let Some(batch) = self.reply_batches.front() else {
            return Err(TP_STATUS_NO_EVENT);
        };
        if !self.reply_batch_announced || batch.turn_id != turn_id {
            return Err(TP_STATUS_INVALID_ARGUMENT);
        }
        Ok(batch)
    }

    fn consume_announced_reply_batch(&mut self) {
        self.reply_batch_announced = false;
        let _ = self
            .reply_batches
            .pop_front()
            .expect("announced reply batch exists before consumption");
    }

    #[cfg(test)]
    fn new_for_test(config: CoreConfig) -> Self {
        Self::new(config)
    }

    #[cfg(test)]
    fn queue_reply_batch_for_test(&mut self, turn_id: u64, strokes: Vec<ReplyStrokeData>) {
        self.reply_batches
            .push_back(ReplyStrokeBatch { turn_id, strokes });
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

/// Reports the optional C ABI features exported by this library. This has no
/// handle or cloud side effects and is safe to call before `tp_core_create`.
#[no_mangle]
pub extern "C" fn tp_core_capabilities() -> u64 {
    TP_CAPABILITY_REPLY_STROKES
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

/// Copies the one reply-stroke batch previously announced for `turn_id`.
///
/// This is a two-step operation: callers may first pass null arrays with zero
/// capacities to obtain `out_required_strokes` and `out_required_points`. A
/// `TP_STATUS_BUFFER_TOO_SMALL` result never consumes or partially writes the
/// batch, so an adequately sized retry observes identical data.
///
/// # Safety
/// `handle`, `out_batch`, `out_required_strokes`, and `out_required_points`
/// must point to live writable memory. `strokes` and `points` may be null only
/// when their respective capacities are zero; otherwise each must point to a
/// writable array with the declared capacity.
#[no_mangle]
pub unsafe extern "C" fn tp_core_take_reply_strokes(
    handle: *mut TpCoreHandle,
    turn_id: u64,
    out_batch: *mut TpReplyStrokeBatch,
    strokes: *mut TpReplyStroke,
    stroke_capacity: usize,
    points: *mut TpReplyPoint,
    point_capacity: usize,
    out_required_strokes: *mut usize,
    out_required_points: *mut usize,
) -> i32 {
    ffi_status(|| {
        if handle.is_null()
            || out_batch.is_null()
            || out_required_strokes.is_null()
            || out_required_points.is_null()
            || (strokes.is_null() && stroke_capacity != 0)
            || (points.is_null() && point_capacity != 0)
        {
            return TP_STATUS_INVALID_ARGUMENT;
        }
        // SAFETY: All output metadata pointers were checked above. Clear them
        // first so failures never expose stale caller-visible values.
        unsafe {
            *out_batch = TpReplyStrokeBatch {
                turn_id: 0,
                stroke_count: 0,
                point_count: 0,
            };
            *out_required_strokes = 0;
            *out_required_points = 0;
        }
        // SAFETY: The caller guarantees exclusive access to a live handle.
        let session = unsafe { &mut (*handle).session };
        let batch = match session.announced_reply_batch(turn_id) {
            Ok(batch) => batch,
            Err(status) => return status,
        };
        if !reply_batch_is_valid(batch) {
            return TP_STATUS_INTERNAL_ERROR;
        }
        let required_strokes = batch.strokes.len();
        let required_points = batch.point_count();
        if required_strokes > u32::MAX as usize || required_points > u32::MAX as usize {
            return TP_STATUS_INTERNAL_ERROR;
        }
        // SAFETY: Output metadata pointers were checked above.
        unsafe {
            *out_batch = TpReplyStrokeBatch {
                turn_id: batch.turn_id,
                stroke_count: required_strokes,
                point_count: required_points,
            };
            *out_required_strokes = required_strokes;
            *out_required_points = required_points;
        }
        if stroke_capacity < required_strokes || point_capacity < required_points {
            return TP_STATUS_BUFFER_TOO_SMALL;
        }

        let mut point_offset = 0usize;
        for (stroke_index, stroke) in batch.strokes.iter().enumerate() {
            // SAFETY: Capacity checks above prove both indexed output writes
            // fit their caller-provided arrays. The values are POD C layouts.
            unsafe {
                *strokes.add(stroke_index) = TpReplyStroke {
                    first_point: point_offset as u32,
                    point_count: stroke.points.len() as u32,
                    width: stroke.width,
                };
                for (point_index, point) in stroke.points.iter().enumerate() {
                    *points.add(point_offset + point_index) = TpReplyPoint {
                        x: point.x,
                        y: point.y,
                        pressure: point.pressure,
                    };
                }
            }
            point_offset += stroke.points.len();
        }
        session.consume_announced_reply_batch();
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
        session.reply_batches.clear();
        session.reply_batch_announced = false;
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

    fn empty_reply_batch() -> TpReplyStrokeBatch {
        TpReplyStrokeBatch {
            turn_id: 0,
            stroke_count: 0,
            point_count: 0,
        }
    }

    fn empty_reply_stroke() -> TpReplyStroke {
        TpReplyStroke {
            first_point: 0,
            point_count: 0,
            width: 0.0,
        }
    }

    fn empty_reply_point() -> TpReplyPoint {
        TpReplyPoint {
            x: 0.0,
            y: 0.0,
            pressure: 0.0,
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
    fn reply_stroke_abi_v2_rejects_a_v1_host_before_it_can_stall_on_ready_events() {
        let mut config = enabled_ffi_config();
        config.api_version = 1;
        // SAFETY: The fixture's byte slices remain readable for this
        // synchronous parse and intentionally exercise the version gate.
        assert!(unsafe { parse_config(&config) }.is_err());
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
    fn polling_a_queued_stream_is_ordered_and_reply_batches_delay_completion() {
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
        // SAFETY: The planned reply batch is announced without copying the
        // model's plaintext across the C ABI.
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
        assert_eq!(event.kind, TP_EVENT_REPLY_STROKES_READY);
        assert_eq!(event.turn_id, 91);

        let mut batch = empty_reply_batch();
        let mut required_strokes = 0;
        let mut required_points = 0;
        // SAFETY: The zero-capacity probe reports a bounded batch without
        // consuming it, so the exact arrays can be allocated below.
        assert_eq!(
            unsafe {
                tp_core_take_reply_strokes(
                    &mut handle,
                    91,
                    &mut batch,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    &mut required_strokes,
                    &mut required_points,
                )
            },
            TP_STATUS_BUFFER_TOO_SMALL
        );
        assert!(required_strokes > 0);
        assert!(required_points >= required_strokes);
        let mut strokes = vec![empty_reply_stroke(); required_strokes];
        let mut points = vec![empty_reply_point(); required_points];
        // SAFETY: The output arrays have the exact capacities reported above.
        assert_eq!(
            unsafe {
                tp_core_take_reply_strokes(
                    &mut handle,
                    91,
                    &mut batch,
                    strokes.as_mut_ptr(),
                    strokes.len(),
                    points.as_mut_ptr(),
                    points.len(),
                    &mut required_strokes,
                    &mut required_points,
                )
            },
            TP_STATUS_OK
        );
        assert_eq!(batch.turn_id, 91);
        assert!(points.iter().all(|point| {
            point.x.is_finite()
                && point.y.is_finite()
                && (0.0..=1.0).contains(&point.x)
                && (0.0..=1.0).contains(&point.y)
        }));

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
        assert_eq!(required_payload_len, b"reply_too_large".len());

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
        assert_eq!(payload, b"reply_too_large");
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

    #[test]
    fn reply_batches_are_fifo_and_short_buffers_do_not_consume_them() {
        let mut handle = TpCoreHandle {
            session: CoreSession::new_for_test(enabled_core_config()),
        };
        handle.session.queue_reply_batch_for_test(
            151,
            vec![ReplyStrokeData {
                points: vec![ReplyPointData::new(0.1, 0.2), ReplyPointData::new(0.3, 0.4)],
                width: 0.02,
            }],
        );
        handle.session.queue_reply_batch_for_test(
            151,
            vec![ReplyStrokeData {
                points: vec![ReplyPointData::new(0.8, 0.9)],
                width: 0.02,
            }],
        );

        let mut event = empty_event();
        let mut required_payload_len = 0;
        // SAFETY: The stack-backed handle and output values are live for this
        // synchronous poll; a reply-ready event has no payload.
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
        assert_eq!(event.kind, TP_EVENT_REPLY_STROKES_READY);
        assert_eq!(event.turn_id, 151);

        let mut batch = empty_reply_batch();
        let mut required_strokes = 0;
        let mut required_points = 0;
        // SAFETY: Null output arrays are permitted only for this zero-capacity
        // probe and must not consume the announced batch.
        assert_eq!(
            unsafe {
                tp_core_take_reply_strokes(
                    &mut handle,
                    151,
                    &mut batch,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    &mut required_strokes,
                    &mut required_points,
                )
            },
            TP_STATUS_BUFFER_TOO_SMALL
        );
        assert_eq!((required_strokes, required_points), (1, 2));

        let mut strokes = vec![empty_reply_stroke(); required_strokes];
        let mut points = vec![empty_reply_point(); required_points];
        // SAFETY: Both arrays have exactly the required capacity reported by
        // the preceding probe and remain valid for this synchronous call.
        assert_eq!(
            unsafe {
                tp_core_take_reply_strokes(
                    &mut handle,
                    151,
                    &mut batch,
                    strokes.as_mut_ptr(),
                    strokes.len(),
                    points.as_mut_ptr(),
                    points.len(),
                    &mut required_strokes,
                    &mut required_points,
                )
            },
            TP_STATUS_OK
        );
        assert_eq!(
            (batch.turn_id, batch.stroke_count, batch.point_count),
            (151, 1, 2)
        );
        assert_eq!((strokes[0].first_point, strokes[0].point_count), (0, 2));
        assert_eq!((points[0].x, points[1].y), (0.1, 0.4));
        let mut event = empty_event();
        let mut required_payload_len = 0;
        // SAFETY: After the first successful take, the second FIFO batch must
        // be announced before the queue becomes empty.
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
        assert_eq!(event.kind, TP_EVENT_REPLY_STROKES_READY);
        assert_eq!(
            unsafe {
                tp_core_take_reply_strokes(
                    &mut handle,
                    151,
                    &mut batch,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    &mut required_strokes,
                    &mut required_points,
                )
            },
            TP_STATUS_BUFFER_TOO_SMALL
        );
        assert_eq!((required_strokes, required_points), (1, 1));
    }

    #[test]
    fn cancelling_an_announced_reply_batch_prevents_late_reads() {
        let mut handle = TpCoreHandle {
            session: CoreSession::new_for_test(enabled_core_config()),
        };
        let (_, receiver) = sync_channel(1);
        assert!(handle.session.begin_with_receiver(161, receiver).is_ok());
        handle.session.queue_reply_batch_for_test(
            161,
            vec![ReplyStrokeData {
                points: vec![ReplyPointData::new(0.1, 0.2)],
                width: 0.02,
            }],
        );
        let mut event = empty_event();
        let mut required_payload_len = 0;
        // SAFETY: The active handle and output values are valid for one poll.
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
        assert_eq!(event.kind, TP_EVENT_REPLY_STROKES_READY);

        // SAFETY: Cancellation clears all per-turn pending native output.
        assert_eq!(unsafe { tp_core_cancel(&mut handle, 161) }, TP_STATUS_OK);
        let mut batch = empty_reply_batch();
        let mut required_strokes = 0;
        let mut required_points = 0;
        // SAFETY: Null arrays with zero capacities are valid capacity probes.
        assert_eq!(
            unsafe {
                tp_core_take_reply_strokes(
                    &mut handle,
                    161,
                    &mut batch,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    &mut required_strokes,
                    &mut required_points,
                )
            },
            TP_STATUS_NO_EVENT
        );
    }
}
