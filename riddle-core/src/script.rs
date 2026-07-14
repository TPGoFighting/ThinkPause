//! Tom Riddle's hand: rasterize reply text in Dancing Script (Latin) and
//! MaShanZheng (CJK), thin it to single-pixel pen paths (Zhang-Suen), trace
//! them into ordered strokes, and yield them for stroke-by-stroke animation.

use ab_glyph::{Font, FontRef, Glyph, PxScale, ScaleFont};

/// Pair of fonts: Latin (Dancing Script) + CJK (MaShanZheng).
pub struct Fonts {
    pub latin: FontRef<'static>,
    pub cjk: FontRef<'static>,
}

/// Returns true for CJK Unified Ideographs + common CJK punctuation.
fn is_cjk(c: char) -> bool {
    let cp = c as u32;
    (0x4E00..=0x9FFF).contains(&cp)      // CJK Unified Ideographs
        || (0x3400..=0x4DBF).contains(&cp) // CJK Extension A
        || (0x3000..=0x303F).contains(&cp) // CJK Symbols & Punctuation
        || (0xFF00..=0xFFEF).contains(&cp) // Fullwidth Forms
        || (0x3040..=0x309F).contains(&cp) // Hiragana
        || (0x30A0..=0x30FF).contains(&cp) // Katakana
}

/// Pick the right font for a character.
fn font_for<'a>(fonts: &'a Fonts, c: char) -> &'a FontRef<'static> {
    if is_cjk(c) { &fonts.cjk } else { &fonts.latin }
}

pub struct Line {
    pub width: usize,
    pub height: usize,
    /// Bit mask of inked pixels, row-major.
    pub mask: Vec<bool>,
}

/// Rasterize one line of text at `px` height into a boolean mask.
/// Uses `fonts.latin` for ASCII/Latin and `fonts.cjk` for CJK characters.
pub fn rasterize_line(fonts: &Fonts, text: &str, px: f32) -> Line {
    let chars: Vec<char> = text.chars().collect();
    // First pass: build glyphs with per-character font selection.
    let mut glyphs: Vec<Glyph> = Vec::new();
    let mut caret = 0.0f32;
    for &c in &chars {
        let f = font_for(fonts, c);
        let scaled = f.as_scaled(PxScale::from(px));
        let id = scaled.glyph_id(c);
        let mut g = id.with_scale(PxScale::from(px));
        g.position = ab_glyph::point(caret, scaled.ascent());
        caret += scaled.h_advance(id);
        glyphs.push(g);
    }
    let width = (caret.ceil() as usize + 4).max(1);
    let height = (fonts.latin.as_scaled(PxScale::from(px)).height().ceil() as usize + 4).max(1);
    let mut mask = vec![false; width * height];
    // Second pass: draw each glyph using its character's font.
    for (g, &c) in glyphs.iter().zip(chars.iter()) {
        let f = font_for(fonts, c);
        if let Some(outline) = f.outline_glyph(g.clone()) {
            let bounds = outline.px_bounds();
            outline.draw(|x, y, cov| {
                if cov > 0.5 {
                    let px_x = bounds.min.x as i32 + x as i32;
                    let px_y = bounds.min.y as i32 + y as i32;
                    if px_x >= 0 && px_y >= 0 && (px_x as usize) < width && (px_y as usize) < height {
                        mask[px_y as usize * width + px_x as usize] = true;
                    }
                }
            });
        }
    }
    Line { width, height, mask }
}

/// Measure the advance width of text at `px` without rasterizing.
pub fn measure(fonts: &Fonts, text: &str, px: f32) -> f32 {
    let mut caret = 0.0f32;
    for c in text.chars() {
        let f = font_for(fonts, c);
        let scaled = f.as_scaled(PxScale::from(px));
        let id = scaled.glyph_id(c);
        caret += scaled.h_advance(id);
    }
    caret
}

/// Zhang-Suen thinning: reduce the mask to 1px-wide skeleton lines.
pub fn thin(line: &mut Line) {
    let (w, h) = (line.width, line.height);
    let idx = |x: usize, y: usize| y * w + x;
    loop {
        let mut changed = false;
        for phase in 0..2 {
            let mut to_clear = Vec::new();
            for y in 1..h.saturating_sub(1) {
                for x in 1..w.saturating_sub(1) {
                    if !line.mask[idx(x, y)] {
                        continue;
                    }
                    let p = [
                        line.mask[idx(x, y - 1)],     // p2 N
                        line.mask[idx(x + 1, y - 1)], // p3 NE
                        line.mask[idx(x + 1, y)],     // p4 E
                        line.mask[idx(x + 1, y + 1)], // p5 SE
                        line.mask[idx(x, y + 1)],     // p6 S
                        line.mask[idx(x - 1, y + 1)], // p7 SW
                        line.mask[idx(x - 1, y)],     // p8 W
                        line.mask[idx(x - 1, y - 1)], // p9 NW
                    ];
                    let b: u32 = p.iter().map(|&v| v as u32).sum();
                    if !(2..=6).contains(&b) {
                        continue;
                    }
                    let mut a = 0;
                    for i in 0..8 {
                        if !p[i] && p[(i + 1) % 8] {
                            a += 1;
                        }
                    }
                    if a != 1 {
                        continue;
                    }
                    let (c1, c2) = if phase == 0 {
                        (!(p[0] && p[2] && p[4]), !(p[2] && p[4] && p[6]))
                    } else {
                        (!(p[0] && p[2] && p[6]), !(p[0] && p[4] && p[6]))
                    };
                    if c1 && c2 {
                        to_clear.push(idx(x, y));
                    }
                }
            }
            if !to_clear.is_empty() {
                changed = true;
                for i in to_clear {
                    line.mask[i] = false;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

/// Trace the skeleton into polyline strokes, ordered left-to-right so the
/// animation writes like a hand.
pub fn trace(line: &Line) -> Vec<Vec<(i32, i32)>> {
    let (w, h) = (line.width, line.height);
    let at = |x: i32, y: i32| -> bool {
        x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && line.mask[y as usize * w + x as usize]
    };
    let neighbors = |x: i32, y: i32| -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        for dy in -1..=1i32 {
            for dx in -1..=1i32 {
                if (dx != 0 || dy != 0) && at(x + dx, y + dy) {
                    out.push((x + dx, y + dy));
                }
            }
        }
        out
    };

    let mut visited = vec![false; w * h];
    let vis = |v: &mut Vec<bool>, x: i32, y: i32| {
        v[y as usize * w + x as usize] = true;
    };
    let seen = |v: &Vec<bool>, x: i32, y: i32| -> bool { v[y as usize * w + x as usize] };

    // Endpoints first (degree 1), then any remaining pixels (loops).
    let mut starts: Vec<(i32, i32)> = Vec::new();
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            if at(x, y) && neighbors(x, y).len() == 1 {
                starts.push((x, y));
            }
        }
    }
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            if at(x, y) {
                starts.push((x, y));
            }
        }
    }

    let mut strokes: Vec<Vec<(i32, i32)>> = Vec::new();
    for (sx, sy) in starts {
        if seen(&visited, sx, sy) {
            continue;
        }
        let mut path = vec![(sx, sy)];
        vis(&mut visited, sx, sy);
        let (mut cx, mut cy) = (sx, sy);
        loop {
            let next = neighbors(cx, cy)
                .into_iter()
                .find(|&(nx, ny)| !seen(&visited, nx, ny));
            match next {
                Some((nx, ny)) => {
                    vis(&mut visited, nx, ny);
                    path.push((nx, ny));
                    cx = nx;
                    cy = ny;
                }
                None => break,
            }
        }
        if path.len() >= 3 {
            strokes.push(path);
        }
    }
    strokes.sort_by_key(|s| s.iter().map(|&(x, _)| x).min().unwrap_or(0));
    strokes
}

/// Word-wrap `text` to lines that fit `max_px` at scale `px`.
pub fn wrap(fonts: &Fonts, text: &str, px: f32, max_px: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.lines() {
        let mut cur = String::new();
        let mut pending_space = false;
        // Chinese (and Japanese) normally have no whitespace between words, so
        // wrapping only on `split_whitespace` lets an entire model reply run
        // off the page. Build lines character by character instead; spaces
        // are retained for Latin text and discarded at a line edge.
        for ch in para.chars() {
            if ch.is_whitespace() {
                pending_space = !cur.is_empty();
                continue;
            }
            let mut candidate = cur.clone();
            if pending_space && !candidate.is_empty() {
                candidate.push(' ');
            }
            candidate.push(ch);
            if measure(fonts, &candidate, px) <= max_px || cur.is_empty() {
                cur = candidate;
            } else {
                lines.push(std::mem::take(&mut cur));
                cur.push(ch);
            }
            pending_space = false;
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_fonts() -> Fonts {
        Fonts {
            latin: FontRef::try_from_slice(include_bytes!("../fonts/DancingScript.ttf")).unwrap(),
            cjk: FontRef::try_from_slice(include_bytes!("../fonts/MaShanZheng-Regular.ttf")).unwrap(),
        }
    }

    #[test]
    fn pipeline_produces_strokes() {
        let fonts = test_fonts();
        let mut line = rasterize_line(&fonts, "Yes, Harry?", 96.0);
        assert!(line.width > 100 && line.height > 50);
        let inked_before: usize = line.mask.iter().filter(|&&v| v).count();
        thin(&mut line);
        let inked_after: usize = line.mask.iter().filter(|&&v| v).count();
        assert!(inked_after * 3 < inked_before, "thinning should slim the glyphs: {inked_before} -> {inked_after}");
        let strokes = trace(&line);
        assert!(!strokes.is_empty());
        let total: usize = strokes.iter().map(|s| s.len()).sum();
        println!("strokes={} total_points={} ({}x{})", strokes.len(), total, line.width, line.height);
        assert!(total > 200, "expected a decent path length, got {total}");
        // Wrap sanity.
        let lines = wrap(&fonts, "Do you know anything about the Chamber of Secrets?", 96.0, 1380.0);
        assert!(lines.len() >= 2);
    }

    #[test]
    fn cjk_rasterize() {
        let fonts = test_fonts();
        let line = rasterize_line(&fonts, "你好世界", 96.0);
        assert!(line.width > 100, "CJK should produce wide output");
        let inked: usize = line.mask.iter().filter(|&&v| v).count();
        assert!(inked > 500, "CJK glyphs should have many inked pixels, got {inked}");
    }

    #[test]
    fn wrap_breaks_a_long_cjk_reply_to_the_requested_width() {
        let fonts = test_fonts();
        let max_px = 600.0;
        let lines = wrap(&fonts, "这一段没有空格的中文回复也必须自动换行，避免手写内容超出纸张的有效宽度。", 96.0, max_px);

        assert!(lines.len() > 1);
        assert!(lines.iter().all(|line| measure(&fonts, line, 96.0) <= max_px));
    }
}
