//! The "?" gesture (pure geometry, no display) and the guide panel, ported
//! from the original `help.rs` to draw into a platform-neutral `Frame`.
//!
//! Only the parts needed by the core state machine are kept: detecting a lone
//! big "?" and drawing/dismissing the guide panel. The sleep page (power
//! button) is takeover-only UI and lives out of core.

use crate::fb::{BBox, SCREEN_H, SCREEN_W};
use crate::frame::{Frame, BLACK, WHITE};
use crate::script::{self, Fonts};

/// Does the committed ink look like a single big "?" (with or without its
/// dot)? Deliberately forgiving: a false positive only shows the guide.
/// Ported verbatim from the original `help.rs` — it operates on strokes, not
/// on a framebuffer.
pub fn looks_like_question_mark(strokes: &[Vec<(i32, i32, i32)>]) -> bool {
    if strokes.is_empty() || strokes.len() > 3 {
        return false;
    }
    let main_i = (0..strokes.len()).max_by_key(|&i| strokes[i].len()).unwrap();
    let main = &strokes[main_i];
    if main.len() < 12 {
        return false;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for &(x, y, _) in main {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    let (w, h) = (x1 - x0, y1 - y0);
    if h < 280 || w < 70 || h < w {
        return false;
    }
    for (i, s) in strokes.iter().enumerate() {
        if i == main_i {
            continue;
        }
        let (mut dx0, mut dy0, mut dx1, mut dy1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(x, y, _) in s {
            dx0 = dx0.min(x);
            dy0 = dy0.min(y);
            dx1 = dx1.max(x);
            dy1 = dy1.max(y);
        }
        if (dx1 - dx0).max(dy1 - dy0) > 90 {
            return false;
        }
        if (dy0 + dy1) / 2 < y0 + h * 60 / 100 {
            return false;
        }
        if (dx0 + dx1) / 2 < x0 - 80 || (dx0 + dx1) / 2 > x1 + 80 {
            return false;
        }
    }
    let mut pts: Vec<(i32, i32)> = main.iter().map(|&(x, y, _)| (x, y)).collect();
    if pts[0].1 > pts[pts.len() - 1].1 {
        pts.reverse();
    }
    let start = pts[0];
    let end = pts[pts.len() - 1];
    if start.1 > y0 + h * 40 / 100 || end.1 < y0 + h * 55 / 100 {
        return false;
    }
    let (mut top_minx, mut top_maxx, mut top_maxx_y) = (i32::MAX, i32::MIN, 0);
    for &(x, y) in &pts {
        if y <= y0 + h * 45 / 100 {
            if x > top_maxx {
                top_maxx = x;
                top_maxx_y = y;
            }
            top_minx = top_minx.min(x);
        }
    }
    if top_maxx == i32::MIN || top_maxx - top_minx < w * 55 / 100 {
        return false;
    }
    if top_maxx_y < y0 + h * 8 / 100 {
        return false;
    }
    let (mut bot_minx, mut bot_maxx) = (i32::MAX, i32::MIN);
    for &(x, y) in &pts {
        if y >= y0 + h * 66 / 100 {
            bot_minx = bot_minx.min(x);
            bot_maxx = bot_maxx.max(x);
        }
    }
    if bot_maxx != i32::MIN && bot_maxx - bot_minx > w * 60 / 100 {
        return false;
    }
    true
}

const TITLE: &str = "The Diary";
const BODY: &[&str] = &[
    "Write, then rest your quill:",
    "the diary drinks your ink and Tom replies.",
    "",
    "The diary remembers. Ask it:",
    "\"show me what I wrote about...\"",
    "and the page will rise again.",
    "",
    "Flip the marker to erase.",
    "Close the diary from the host.",
    "",
    "A large ? summons this guide.",
];
const FOOTER: &str = "Touch pen to page to close.";

const TITLE_PX: f32 = 88.0;
const BODY_PX: f32 = 54.0;
const FOOTER_PX: f32 = 40.0;
const PAD: usize = 64;

/// The open guide panel: remembers the pixels it covered so it can restore.
pub struct Guide {
    pub region: BBox,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    saved: Vec<u8>,
}

/// Draw the guide panel centered on the page; returns it for later dismissal.
pub fn show(surf: &mut Frame, fonts: &Fonts) -> Guide {
    let title_h = (TITLE_PX * 1.4) as usize;
    let line_h = (BODY_PX * 1.3) as usize;
    let footer_h = (FOOTER_PX * 1.4) as usize;

    let mut wmax = script::measure(fonts, TITLE, TITLE_PX);
    for l in BODY {
        wmax = wmax.max(script::measure(fonts, l, BODY_PX));
    }
    let pw = (wmax as usize + 2 * PAD).min(SCREEN_W - 40);
    let ph = PAD + title_h + line_h / 2 + BODY.len() * line_h + footer_h + PAD;
    let px = (SCREEN_W - pw) / 2;
    let py = (SCREEN_H.saturating_sub(ph)) / 2;

    let saved = surf.copy_rect(px, py, pw, ph);
    surf.fill_rect(px, py, pw, ph, WHITE);
    frame(surf, px, py, pw, ph, 4);
    frame(surf, px + 14, py + 14, pw - 28, ph - 28, 1);

    let mut y = py + PAD;
    blit_centered(surf, fonts, TITLE, TITLE_PX, px, pw, y);
    y += title_h + line_h / 2;
    for l in BODY {
        if !l.is_empty() {
            blit_centered(surf, fonts, l, BODY_PX, px, pw, y);
        }
        y += line_h;
    }
    blit_centered(surf, fonts, FOOTER, FOOTER_PX, px, pw, y);

    let mut region = BBox::empty();
    region.add(px as i32, py as i32, 2);
    region.add((px + pw) as i32, (py + ph) as i32, 2);
    Guide { region, x: px, y: py, w: pw, h: ph, saved }
}

impl Guide {
    /// Put back what the panel covered; returns the region to refresh.
    pub fn dismiss(self, surf: &mut Frame) -> BBox {
        surf.paste_rect(self.x, self.y, self.w, self.h, &self.saved);
        self.region
    }
}

fn frame(surf: &mut Frame, x: usize, y: usize, w: usize, h: usize, t: usize) {
    surf.fill_rect(x, y, w, t, BLACK);
    surf.fill_rect(x, y + h - t, w, t, BLACK);
    surf.fill_rect(x, y, t, h, BLACK);
    surf.fill_rect(x + w - t, y, t, h, BLACK);
}

fn blit_centered(surf: &mut Frame, fonts: &Fonts, text: &str, px_size: f32, panel_x: usize, panel_w: usize, y: usize) {
    let line = script::rasterize_line(fonts, text, px_size);
    let x = panel_x + panel_w.saturating_sub(line.width) / 2;
    for row in 0..line.height {
        for col in 0..line.width {
            if line.mask[row * line.width + col] {
                surf.put_px((x + col) as i32, (y + row) as i32, BLACK);
            }
        }
    }
}
