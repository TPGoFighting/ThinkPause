//! Platform-neutral RGBA pixel buffer.
//!
//! A faithful port of the original `surface.rs`, but storing plain RGBA8
//! instead of writing into a vendor framebuffer. Colors are `Color` (RGBA)
//! at the API; the rest of the drawing code (ink, script, help) is unchanged
//! because the method set mirrors `Surface`.

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8, pub u8);

/// Warm paper — the page.
pub const WHITE: Color = Color(247, 244, 238, 255);
/// Opaque black — fresh ink.
pub const BLACK: Color = Color(13, 13, 13, 255);
/// Old ink: how the diary writes its memories (a readable e-ink gray,
/// approximating the original 0x7BCF RGB565).
pub const FADED: Color = Color(138, 106, 79, 255);

pub struct Frame {
    pub w: usize,
    pub h: usize,
    /// RGBA8, row-major, len = w*h*4.
    pub buf: Vec<u8>,
}

impl Frame {
    pub fn new(w: usize, h: usize) -> Self {
        Frame {
            w,
            h,
            buf: vec![0xFF; w * h * 4],
        }
    }

    #[inline]
    fn idx(&self, x: usize, y: usize) -> usize {
        (y * self.w + x) * 4
    }

    #[inline]
    pub fn put_px(&mut self, x: i32, y: i32, c: Color) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let i = self.idx(x as usize, y as usize);
        self.buf[i] = c.0;
        self.buf[i + 1] = c.1;
        self.buf[i + 2] = c.2;
        self.buf[i + 3] = c.3;
    }

    /// Luminance 0..255 — used by the PNG rasterizer and the dissolve test.
    #[inline]
    pub fn luma(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return 255;
        }
        let i = self.idx(x as usize, y as usize);
        let r = self.buf[i] as u32;
        let g = self.buf[i + 1] as u32;
        let b = self.buf[i + 2] as u32;
        // Rec.601 luma, good enough for mono ink.
        ((r * 77 + g * 150 + b * 29) / 256) as u8
    }

    pub fn fill_rect(&mut self, x: usize, y: usize, w: usize, h: usize, c: Color) {
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        for row in y..y1 {
            for col in x..x1 {
                self.put_px(col as i32, row as i32, c);
            }
        }
    }

    /// Snapshot a rect's raw RGBA bytes (for save-under panels).
    pub fn copy_rect(&self, x: usize, y: usize, w: usize, h: usize) -> Vec<u8> {
        let (x1, y1) = ((x + w).min(self.w), (y + h).min(self.h));
        let mut out = Vec::with_capacity((x1 - x) * (y1 - y) * 4);
        for row in y..y1 {
            let s = self.idx(x, row);
            out.extend_from_slice(&self.buf[s..s + (x1 - x) * 4]);
        }
        out
    }

    /// Put back bytes captured by `copy_rect` with the same geometry.
    pub fn paste_rect(&mut self, x: usize, y: usize, w: usize, h: usize, data: &[u8]) {
        let (x1, y1) = ((x + w).min(self.w), (y + h).min(self.h));
        let row_len = (x1 - x) * 4;
        for (i, row) in (y..y1).enumerate() {
            let s = self.idx(x, row);
            let src = i * row_len;
            if src + row_len <= data.len() {
                self.buf[s..s + row_len].copy_from_slice(&data[src..src + row_len]);
            }
        }
    }

    pub fn stamp(&mut self, cx: i32, cy: i32, r: i32, c: Color) {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r {
                    self.put_px(cx + dx, cy + dy, c);
                }
            }
        }
    }

    pub fn brush_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, r: i32, c: Color) {
        let dx = (x1 - x0).abs();
        let dy = (y1 - y0).abs();
        let steps = dx.max(dy).max(1);
        for i in 0..=steps {
            let x = x0 + (x1 - x0) * i / steps;
            let y = y0 + (y1 - y0) * i / steps;
            self.stamp(x, y, r, c);
        }
    }
}
