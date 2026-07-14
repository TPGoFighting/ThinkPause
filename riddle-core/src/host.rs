//! The host contract. A "host" is whatever real platform drives the diary:
//! a desktop window, a web canvas, or (later) an Android `SurfaceView`.
//!
//! The core never touches the framebuffer, evdev, or any OS input API — it
//! only asks the host for pen samples and tells the host to show the frame.
//! This is what makes `riddle-core` portable.

use crate::frame::Frame;

/// Which end of the marker is touching the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Eraser,
}

/// One captured stylus sample, in screen pixels.
///
/// `pressure` uses the original reMarkable range (0..4096) so the core's
/// pressure→brush-radius math is unchanged; a host maps its own input
/// (e.g. Android `MotionEvent.getPressure()` in 0..1) into this range.
#[derive(Clone, Copy, Debug)]
pub struct PenSample {
    pub x: i32,
    pub y: i32,
    pub pressure: i32,
    pub tool: Tool,
    pub touching: bool,
    /// True from tool-in-range until it leaves the digitizer.
    pub proximity: bool,
}

/// What the core needs from the outside world.
pub trait Host {
    /// Pull every pen sample accumulated since the last call. Empty if none.
    fn drain_pen(&mut self) -> Vec<PenSample>;

    /// Blit the current frame to the real display. The host decides whether to
    /// push the whole frame or diff dirty regions — the core passes the full
    /// `Frame` and a flag is unnecessary.
    fn present(&mut self, frame: &Frame);

    /// The host wants to leave the diary (window closed, 5-finger tap, back
    /// button, …). The core's run loop checks this each iteration.
    fn should_quit(&self) -> bool;
}
