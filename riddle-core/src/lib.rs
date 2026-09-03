//! riddle-core — the hardware-agnostic soul of RIDDLE.
//!
//! This crate carries everything that does NOT depend on the reMarkable
//! Paper Pro's framebuffer, evdev input, or e-ink engine:
//!
//! - `oracle`  — streaming vision-LLM client (OpenAI-compatible) + the
//!               `StreamParser` that turns a model's text stream into
//!               Ink / Show / Transcript events.
//! - `script`  — Tom's hand: rasterize reply text, thin it to single-pixel
//!               pen paths (Zhang-Suen), trace into ordered strokes.
//! - `ink`     — user ink capture, the "drinks your ink" dissolve effect,
//!               and rasterizing a page to a PNG for the oracle.
//! - `memory`  — the diary's on-device memory (strokes + transcript + reply).
//! - `frame`   — a platform-neutral RGBA pixel buffer that replaces the
//!               original `Surface` (which wrote straight to a framebuffer).
//! - `fb`      — grow-only bounding-box geometry used for update regions.
//!
//! A host (desktop demo, web, or Android) owns the real display + input and
//! drives these pieces. See PLAN-verify-core.md.

pub mod diary;
pub mod ffi;
pub mod fb;
pub mod frame;
pub mod guide;
pub mod host;
pub mod ink;
pub mod memory;
pub mod oracle;
pub mod script;

#[cfg(feature = "android-jni")]
pub mod jni;

// Re-exports for a flatter public surface.
pub use diary::Diary;
pub use frame::Frame;
