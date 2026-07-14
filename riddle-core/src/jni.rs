//! JNI bridge for Android. Exposes a thin `extern "C"` API over `Diary`
//! backed by an in-memory host: pen samples accumulate in a queue, and the
//! frame is rendered into a shared byte buffer the Kotlin/Java side reads.
//!
//! Build with `cargo ndk --target aarch64-linux-android --platform 24 -- build`
//! and copy `libriddle_core.so` into the app's `jniLibs/arm64-v8a/`.

use std::sync::Mutex;

use crate::frame::Frame;
use crate::host::{Host, PenSample, Tool};

/// In-memory host: pen samples queued by JNI, frame copied into a shared
/// `Vec<u8>` RGBA buffer the Android side paints onto a Canvas.
struct AndroidHost {
    pending: Vec<PenSample>,
    frame_pixels: Vec<u32>,
    frame_revision: u64,
    quit: bool,
}

impl AndroidHost {
    fn new(w: usize, h: usize) -> Self {
        AndroidHost {
            pending: Vec::new(),
            frame_pixels: vec![0xFFFF_FFFF; w * h],
            frame_revision: 0,
            quit: false,
        }
    }
}

impl Host for AndroidHost {
    fn drain_pen(&mut self) -> Vec<PenSample> {
        std::mem::take(&mut self.pending)
    }

    fn present(&mut self, frame: &Frame) {
        // Convert into Android's AARRGGBB pixels once, only for frames the
        // core actually marks dirty. JNI can then bulk-copy the packed ints.
        copy_rgba_as_argb(&frame.buf, &mut self.frame_pixels);
        self.frame_revision = self.frame_revision.wrapping_add(1);
    }

    fn should_quit(&self) -> bool {
        self.quit
    }
}

/// Global diary handle. The Android side calls `init` once, then `step` on a
/// timer, and `feed_pen` from the touch listener. We box the diary so the raw
/// pointer stays stable across JNI calls.
static DIARY: Mutex<Option<crate::diary::Diary<AndroidHost>>> = Mutex::new(None);

/// Packs only the pixels that fit in `destination`, with no temporary frame-sized allocation.
fn copy_rgba_as_argb(source: &[u8], destination: &mut [u32]) -> usize {
    let pixels = (source.len() / 4).min(destination.len());
    for (index, pixel) in destination.iter_mut().take(pixels).enumerate() {
        let offset = index * 4;
        *pixel = ((source[offset + 3] as u32) << 24)
            | ((source[offset] as u32) << 16)
            | ((source[offset + 1] as u32) << 8)
            | source[offset + 2] as u32;
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_rgba_as_argb_packs_android_pixels_without_allocating() {
        let rgba = [0x11, 0x22, 0x33, 0x44, 0xAA, 0xBB, 0xCC, 0xDD];
        let mut argb = [0; 2];

        let copied = copy_rgba_as_argb(&rgba, &mut argb);

        assert_eq!(copied, 2);
        assert_eq!(argb, [0x44112233, 0xDDAABBCC]);
    }
}

/// Initialize the diary with a framebuffer of `w`×`h`. Returns 0 on success.
///
/// # Safety
/// Standard JNI: called from Kotlin `external fun init(w: Int, h: Int): Int`.
#[no_mangle]
pub unsafe extern "C" fn Java_com_riddle_diary_DiaryView_nativeInit(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    w: i32,
    h: i32,
) -> i32 {
    let w = w.max(1) as usize;
    let h = h.max(1) as usize;
    let host = AndroidHost::new(w, h);
    let diary = crate::diary::Diary::new(host);
    *DIARY.lock().unwrap() = Some(diary);
    0
}

/// Feed one pen sample. `touching` 0 = pen-lifted, 1 = pen-down.
/// `tool` 0 = pen, 1 = eraser. `pressure` is 0..4096.
///
/// # Safety
/// JNI export called from Java.
#[no_mangle]
pub unsafe extern "C" fn Java_com_riddle_diary_DiaryView_nativeFeedPen(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    x: i32,
    y: i32,
    pressure: i32,
    touching: i32,
    tool: i32,
) {
    if let Some(d) = DIARY.lock().unwrap().as_mut() {
        d.host.pending.push(PenSample {
            x,
            y,
            pressure,
            tool: if tool == 1 { Tool::Eraser } else { Tool::Pen },
            touching: touching != 0,
            proximity: true,
        });
    }
}

/// Advance the diary one tick. Returns 1 only when the core presented a new frame.
///
/// # Safety
/// JNI export called from Kotlin.
#[no_mangle]
pub unsafe extern "C" fn Java_com_riddle_diary_DiaryView_nativeStep(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
) -> u8 {
    let mut guard = DIARY.lock().unwrap();
    if let Some(d) = guard.as_mut() {
        let revision = d.host.frame_revision;
        d.step();
        return (d.host.frame_revision != revision) as u8;
    }
    0
}

/// Copy the latest frame into `out` (a Java int[] of AARRGGBB pixels).
///
/// The core's `Frame` is RGBA. `AndroidHost::present` pre-packs it to Android
/// `0xAARRGGBB` integers whenever the core has a dirty frame.
///
/// # Safety
/// JNI export called from Kotlin. `out` is a `jbyteArray` (not a raw ptr).
#[no_mangle]
pub unsafe extern "C" fn Java_com_riddle_diary_DiaryView_nativeGetFrame(
    env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    out: *mut std::ffi::c_void,
    _out_len: i32,
) {
    let guard = DIARY.lock().unwrap();
    if let Some(d) = guard.as_ref() {
        // Keep the JNI critical section to a single bulk memory copy. No JNI
        // calls or allocations occur while the VM has the array pinned.
        type GetArrayLength = unsafe extern "C" fn(
            *mut std::ffi::c_void,
            *mut std::ffi::c_void,
        ) -> i32;
        type GetPrimitiveArrayCritical = unsafe extern "C" fn(
            *mut std::ffi::c_void,
            *mut std::ffi::c_void,
            *mut u8,
        ) -> *mut u8;
        type ReleasePrimitiveArrayCritical = unsafe extern "C" fn(
            *mut std::ffi::c_void,
            *mut std::ffi::c_void,
            *mut u8,
            i32,
        );
        let vtable = *(env as *mut *mut *mut std::ffi::c_void);
        let get_array_length: GetArrayLength = std::mem::transmute(*vtable.add(171));
        let get_critical: GetPrimitiveArrayCritical = std::mem::transmute(*vtable.add(222));
        let release_critical: ReleasePrimitiveArrayCritical = std::mem::transmute(*vtable.add(223));
        let array_len = get_array_length(env, out).max(0) as usize;
        let copy_len = array_len.min(d.host.frame_pixels.len());
        if copy_len > 0 {
            let destination = get_critical(env, out, std::ptr::null_mut());
            if !destination.is_null() {
                // SAFETY: `destination` is a live primitive array of at least `array_len` i32s,
                // and `frame_pixels` contains `copy_len` initialized pixels.
                std::ptr::copy_nonoverlapping(
                    d.host.frame_pixels.as_ptr(),
                    destination.cast::<u32>(),
                    copy_len,
                );
                release_critical(env, out, destination, 0);
            }
        }
    }
}

/// Request the diary to quit.
///
/// # Safety
/// JNI export called from Kotlin.
#[no_mangle]
pub unsafe extern "C" fn Java_com_riddle_diary_DiaryView_nativeQuit(
    _env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
) {
    if let Some(d) = DIARY.lock().unwrap().as_mut() {
        d.host.quit = true;
    }
}

/// Configure the oracle from Java (testing convenience). Sets the env vars the
/// oracle reads at `Diary::new` time, so call this BEFORE `nativeInit`.
///
/// # Safety
/// JNI export called from Kotlin.
#[no_mangle]
pub unsafe extern "C" fn Java_com_riddle_diary_DiaryView_nativeConfigure(
    env: *mut std::ffi::c_void,
    _this: *mut std::ffi::c_void,
    key: *mut std::ffi::c_void,
    base: *mut std::ffi::c_void,
    model: *mut std::ffi::c_void,
    enabled: u8,
    reply_language: *mut std::ffi::c_void,
    reply_length: *mut std::ffi::c_void,
) {
    type GetStringUTFChars = unsafe extern "C" fn(
        *mut std::ffi::c_void, // JNIEnv*
        *mut std::ffi::c_void, // jstring
        *mut u8,               // isCopy*
    ) -> *const i8;            // const char*
    type ReleaseStringUTFChars = unsafe extern "C" fn(
        *mut std::ffi::c_void,
        *mut std::ffi::c_void,
        *const i8,
    );

    let vtable = *(env as *mut *mut *mut std::ffi::c_void);
    let get_utf: GetStringUTFChars = std::mem::transmute(*vtable.add(169));
    let release_utf: ReleaseStringUTFChars = std::mem::transmute(*vtable.add(170));

    let fetch = |s: *mut std::ffi::c_void| -> Option<String> {
        if s.is_null() {
            return None;
        }
        let ptr = get_utf(env, s, std::ptr::null_mut());
        if ptr.is_null() {
            return None;
        }
        #[cfg(target_os = "android")]
        let cstr = std::ffi::CStr::from_ptr(ptr as *const u8);
        #[cfg(not(target_os = "android"))]
        let cstr = std::ffi::CStr::from_ptr(ptr);
        let result = cstr.to_string_lossy().into_owned();
        release_utf(env, s, ptr);
        Some(result)
    };

    let key = fetch(key).filter(|value| !value.trim().is_empty());
    let base = fetch(base).filter(|value| !value.trim().is_empty());
    let model = fetch(model).filter(|value| !value.trim().is_empty());
    let reply_language = fetch(reply_language).unwrap_or_else(|| "简体中文".to_string());
    let reply_length = fetch(reply_length).unwrap_or_else(|| "适中".to_string());
    // Android history is saved separately through an encrypted Java repository.
    // Never let the legacy core write plaintext handwriting to a shared path.
    std::env::set_var("RIDDLE_MEMORY", "off");
    std::env::set_var("RIDDLE_REPLY_LANGUAGE", reply_language);
    std::env::set_var("RIDDLE_REPLY_LENGTH", reply_length);
    if enabled == 0 || key.is_none() || base.is_none() || model.is_none() {
        for name in ["RIDDLE_OPENAI_KEY", "RIDDLE_OPENAI_BASE", "RIDDLE_OPENAI_MODEL", "RIDDLE_OPENAI_STYLE"] {
            std::env::remove_var(name);
        }
        std::env::set_var("RIDDLE_ORACLE_DISABLED", "1");
        return;
    }
    std::env::remove_var("RIDDLE_ORACLE_DISABLED");
    std::env::set_var("RIDDLE_OPENAI_KEY", key.unwrap());
    std::env::set_var("RIDDLE_OPENAI_BASE", base.unwrap());
    std::env::set_var("RIDDLE_OPENAI_MODEL", model.unwrap());
    std::env::set_var("RIDDLE_OPENAI_STYLE", "openai");
}
