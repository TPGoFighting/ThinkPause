//! Desktop verification host for `riddle-core`.
//!
//! Opens a window, simulates the stylus with the mouse (left = pen,
//! right = eraser), and drives the diary with `Diary::step()` once per
//! rendered frame. Quit with Esc or by closing the window.
//!
//! On first launch the window itself shows an oracle-setup form (API key,
//! base URL, model) with editable text boxes — no terminal input, no secrets
//! written anywhere. Config lands only in this process's memory (environment).

use font8x8::unicode::UnicodeFonts;
use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};
use riddle_core::host::{Host, PenSample, Tool};
use riddle_core::{Diary, Frame};

const WIN_W: usize = 810;
const WIN_H: usize = 1080;
const SCALE: f32 = 2.0; // window px -> frame px
const TS: i32 = 2; // text scale: each font pixel -> 2x2 device px
const MAX_LEN: usize = 400;

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    0xFF000000 | ((b as u32) << 16) | ((g as u32) << 8) | (r as u32)
}
const BG: u32 = rgb(0x10, 0x14, 0x18);
const WHITE: u32 = rgb(0xFF, 0xFF, 0xFF);
const GRAY: u32 = rgb(0x5A, 0x60, 0x68);
const DIM: u32 = rgb(0x7A, 0x80, 0x88);
const ACCENT: u32 = rgb(0x3A, 0xA0, 0xFF);

/// One editable field in the setup form.
struct Field {
    label: &'static str,
    value: String,
    placeholder: &'static str,
    secret: bool,
}

/// The on-screen config state.
struct ConfigState {
    fields: Vec<Field>,
    active: usize,
    done: bool,
    tick: u64,
}

impl ConfigState {
    fn new() -> Self {
        Self {
            fields: vec![
                Field {
                    label: "API Key",
                    value: String::new(),
                    placeholder: "(paste your key, or blank to skip)",
                    secret: true,
                },
                Field {
                    label: "Base URL",
                    value: String::new(),
                    placeholder: "https://openrouter.ai",
                    secret: false,
                },
                Field {
                    label: "Model",
                    value: String::new(),
                    placeholder: "openai/gpt-4o-mini",
                    secret: false,
                },
            ],
            active: 0,
            done: false,
            tick: 0,
        }
    }
}

struct DemoHost {
    window: Window,
    buf: Vec<u32>,
    pending: Vec<PenSample>,
    quit: bool,
    prev_down: bool,
    prev_x: f32,
    prev_y: f32,
    config: ConfigState,
}

impl DemoHost {
    fn new() -> Self {
        let window = Window::new(
            "RIDDLE — diary demo (Esc to quit)",
            WIN_W,
            WIN_H,
            WindowOptions::default(),
        )
        .expect("open window");
        DemoHost {
            window,
            buf: vec![0; WIN_W * WIN_H],
            pending: Vec::new(),
            quit: false,
            prev_down: false,
            prev_x: 0.0,
            prev_y: 0.0,
            config: ConfigState::new(),
        }
    }

    /// Read mouse / keyboard into the pending queue. Called once per frame,
    /// before `step()`, so input is captured even while the core is idle.
    fn poll_input(&mut self) {
        if !self.window.is_open() {
            self.quit = true;
            return;
        }
        if self.window.is_key_down(Key::Escape) {
            self.quit = true;
            return;
        }

        let left = self.window.get_mouse_down(MouseButton::Left);
        let right = self.window.get_mouse_down(MouseButton::Right);
        let down = left || right;
        let eraser = right;

        if let Some((mx, my)) = self.window.get_mouse_pos(MouseMode::Discard) {
            let fx = mx * SCALE;
            let fy = my * SCALE;
            if down {
                let dx = fx - self.prev_x;
                let dy = fy - self.prev_y;
                let dist = (dx * dx + dy * dy).sqrt();
                // Faster strokes press a little lighter, like a quick hand.
                // Range ~2000-4000: thick enough for vision models to read.
                let pressure = (3600.0 - dist * 3.0).clamp(2000.0, 4000.0) as i32;
                self.pending.push(PenSample {
                    x: fx as i32,
                    y: fy as i32,
                    pressure,
                    tool: if eraser { Tool::Eraser } else { Tool::Pen },
                    touching: true,
                    proximity: true,
                });
            } else if self.prev_down {
                // Pen-lift: send one not-touching sample so the core
                // finalizes the stroke (and starts the 2.8s timer).
                self.pending.push(PenSample {
                    x: fx as i32,
                    y: fy as i32,
                    pressure: 0,
                    tool: if eraser { Tool::Eraser } else { Tool::Pen },
                    touching: false,
                    proximity: true,
                });
            }
            self.prev_x = fx;
            self.prev_y = fy;
        }
        self.prev_down = down;
    }

    /// Blit the core's RGBA frame (1620x2160) into our window buffer
    /// (810x1080) by averaging 2x2 blocks. This also avoids indexing
    /// `self.buf` out of bounds (the frame holds 4x the pixels).
    fn blit(&mut self, frame: &Frame) {
        let fw = frame.w as usize;
        let fh = frame.h as usize;
        let sx = fw / WIN_W; // 2
        let sy = fh / WIN_H; // 2
        let n = (sx * sy) as u32;
        for wy in 0..WIN_H {
            for wx in 0..WIN_W {
                let fx = wx * sx;
                let fy = wy * sy;
                let mut r = 0u32;
                let mut g = 0u32;
                let mut b = 0u32;
                let mut a = 0u32;
                for dy in 0..sy {
                    for dx in 0..sx {
                        let idx = ((fy + dy) * fw + (fx + dx)) * 4;
                        r += frame.buf[idx] as u32;
                        g += frame.buf[idx + 1] as u32;
                        b += frame.buf[idx + 2] as u32;
                        a += frame.buf[idx + 3] as u32;
                    }
                }
                let o = wy * WIN_W + wx;
                self.buf[o] = ((a / n) << 24) | ((b / n) << 16) | ((g / n) << 8) | (r / n);
            }
        }
    }

    /// Capture keystrokes for the setup form. Tab moves fields, Enter starts,
    /// Esc quits, Backspace deletes, printable keys append.
    fn poll_config_input(&mut self) {
        if !self.window.is_open() {
            self.quit = true;
            return;
        }
        if self.window.is_key_down(Key::Escape) {
            self.quit = true;
            return;
        }
        let shift =
            self.window.is_key_down(Key::LeftShift) || self.window.is_key_down(Key::RightShift);
        let meta = self.window.is_key_down(Key::LeftSuper)
            || self.window.is_key_down(Key::RightSuper)
            || self.window.is_key_down(Key::LeftCtrl)
            || self.window.is_key_down(Key::RightCtrl);
        let keys = self.window.get_keys_pressed(KeyRepeat::No);
        let active = self.config.active;

        // Command/Ctrl + V: paste clipboard text into the active field.
        if meta && keys.iter().any(|k| *k == Key::V) {
            if let Ok(mut clip) = arboard::Clipboard::new() {
                if let Ok(text) = clip.get_text() {
                    // Flatten newlines so a multi-line paste stays on one line.
                    let cleaned: String =
                        text.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
                    let v = &mut self.config.fields[active].value;
                    for c in cleaned.chars() {
                        if v.chars().count() < MAX_LEN {
                            v.push(c);
                        }
                    }
                }
            }
        }

        for k in keys {
            if meta && k == Key::V {
                continue; // already handled as paste
            }
            match k {
                Key::Backspace => {
                    self.config.fields[active].value.pop();
                }
                Key::Tab => {
                    self.config.active = (self.config.active + 1) % self.config.fields.len();
                }
                Key::Enter => {
                    self.config.done = true;
                }
                _ => {
                    if let Some(c) = key_to_char(k, shift) {
                        let v = &mut self.config.fields[active].value;
                        if v.chars().count() < MAX_LEN {
                            v.push(c);
                        }
                    }
                }
            }
        }
    }

    /// Draw the setup form into the window buffer.
    fn render_config(&mut self) {
        for p in self.buf.iter_mut() {
            *p = BG;
        }
        self.config.tick = self.config.tick.wrapping_add(1);
        let cursor_on = (self.config.tick / 30) % 2 == 0;

        draw_text(&mut self.buf, 30, 30, TS, ACCENT, "RIDDLE - Oracle Setup");
        draw_text(
            &mut self.buf,
            30,
            58,
            TS,
            DIM,
            "type in the boxes, then ENTER to open the diary",
        );

        let start_y = 130;
        let lh = 150;
        for (i, f) in self.config.fields.iter().enumerate() {
            let y = (start_y + i * lh) as i32;
            let active = i == self.config.active;
            draw_text(&mut self.buf, 30, y, TS, WHITE, f.label);

            let bx = 30;
            let by = y + 26;
            let bw = WIN_W as i32 - 60;
            let bh = 40;
            draw_rect(&mut self.buf, bx, by, bw, bh, if active { ACCENT } else { GRAY });
            draw_rect(&mut self.buf, bx + 1, by + 1, bw - 2, bh - 2, BG);

            let empty = f.value.is_empty();
            let disp: String = if empty {
                f.placeholder.to_string()
            } else if f.secret {
                "*".repeat(f.value.chars().count())
            } else {
                f.value.clone()
            };
            let color = if empty { DIM } else { WHITE };
            let tx = bx + 10;
            let ty = by + (bh - 8 * TS) / 2;
            draw_text(&mut self.buf, tx, ty, TS, color, &disp);

            if active && cursor_on {
                // Caret sits at the start when empty, after the typed text otherwise.
                let caret_off = if empty {
                    0
                } else {
                    text_width(&disp, TS)
                };
                draw_rect(
                    &mut self.buf,
                    tx + caret_off,
                    ty - 2,
                    8 * TS,
                    8 * TS,
                    WHITE,
                );
            }
        }

        draw_text(
            &mut self.buf,
            30,
            (start_y + 3 * lh + 10) as i32,
            TS,
            DIM,
            "TAB next field | ENTER start | ESC quit",
        );
    }

    /// Push the entered values into this process's environment (memory only).
    fn apply_config(&self) {
        let f = &self.config.fields;
        if !f[0].value.is_empty() {
            std::env::set_var("RIDDLE_OPENAI_KEY", &f[0].value);
        }
        let base = if f[1].value.is_empty() {
            f[1].placeholder
        } else {
            &f[1].value
        };
        std::env::set_var("RIDDLE_OPENAI_BASE", base);
        let model = if f[2].value.is_empty() {
            f[2].placeholder
        } else {
            &f[2].value
        };
        std::env::set_var("RIDDLE_OPENAI_MODEL", model);
    }
}

impl Host for DemoHost {
    fn drain_pen(&mut self) -> Vec<PenSample> {
        std::mem::take(&mut self.pending)
    }

    fn present(&mut self, frame: &Frame) {
        self.blit(frame);
    }

    fn should_quit(&self) -> bool {
        self.quit
    }
}

/// Load `oracle.env` (KEY=VALUE lines) if the key isn't already in the
/// environment. Keeps the no-terminal path for CI / headless runs.
fn load_oracle_env() {
    if std::env::var("RIDDLE_OPENAI_KEY").is_ok() {
        return;
    }
    if let Ok(text) = std::fs::read_to_string("oracle.env") {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                std::env::set_var(k.trim(), v.trim());
            }
        }
    }
}

/// Run the on-screen setup form until the user presses Enter (or Esc).
fn run_config(host: &mut DemoHost) {
    while !host.quit {
        host.poll_config_input();
        if host.config.done {
            break;
        }
        host.render_config();
        host.window
            .update_with_buffer(&host.buf, WIN_W, WIN_H)
            .expect("update window");
    }
    if !host.quit {
        host.apply_config();
    }
}

fn main() {
    load_oracle_env();
    let mut host = DemoHost::new();

    // Skip the form when a key is already configured (env or oracle.env),
    // so headless / CI runs still work without a window prompt.
    if std::env::var("RIDDLE_OPENAI_KEY").is_err() {
        run_config(&mut host);
        if host.quit {
            eprintln!("demo-host: quit from setup");
            return;
        }
    } else {
        eprintln!("demo-host: key present in environment — skipping setup form");
    }

    if std::env::var("RIDDLE_OPENAI_KEY").is_err() {
        eprintln!(
            "demo-host: no RIDDLE_OPENAI_KEY — the diary will open but \
             cannot call the oracle."
        );
    }

    let mut diary = Diary::new(host);

    while !diary.host.quit && diary.host.window.is_open() {
        diary.host.poll_input();
        diary.step();
        diary.host
            .window
            .update_with_buffer(&diary.host.buf, WIN_W, WIN_H)
            .expect("update window");
    }
    eprintln!("demo-host: closed");
}

// ---------- tiny bitmap-font text rendering (font8x8, ASCII only) ----------

fn set_px(buf: &mut [u32], x: i32, y: i32, c: u32) {
    if x < 0 || y < 0 {
        return;
    }
    let (x, y) = (x as usize, y as usize);
    if x < WIN_W && y < WIN_H {
        buf[y * WIN_W + x] = c;
    }
}

fn draw_rect(buf: &mut [u32], x: i32, y: i32, w: i32, h: i32, c: u32) {
    for yy in y..y + h {
        for xx in x..x + w {
            set_px(buf, xx, yy, c);
        }
    }
}

fn draw_glyph(buf: &mut [u32], ox: i32, oy: i32, scale: i32, c: u32, glyph: [u8; 8]) {
    for ry in 0..8 {
        let row = glyph[ry];
        for rx in 0..8 {
            // font8x8: bit 0 is the leftmost pixel of each row.
            if row & (1 << rx) != 0 {
                draw_rect(
                    buf,
                    ox + (rx as i32) * scale,
                    oy + (ry as i32) * scale,
                    scale,
                    scale,
                    c,
                );
            }
        }
    }
}

fn draw_text(buf: &mut [u32], mut x: i32, y: i32, scale: i32, c: u32, s: &str) {
    for ch in s.chars() {
        if let Some(glyph) = font8x8::BASIC_FONTS.get(ch) {
            draw_glyph(buf, x, y, scale, c, glyph);
        }
        x += 8 * scale + 2 * scale;
    }
}

fn text_width(s: &str, scale: i32) -> i32 {
    (s.chars().count() as i32) * (8 * scale + 2 * scale)
}

/// Map a minifb `Key` (+ shift) to a printable ASCII char for text entry.
fn key_to_char(key: Key, shift: bool) -> Option<char> {
    use Key::*;
    let lower = match key {
        Key0 => '0',
        Key1 => '1',
        Key2 => '2',
        Key3 => '3',
        Key4 => '4',
        Key5 => '5',
        Key6 => '6',
        Key7 => '7',
        Key8 => '8',
        Key9 => '9',
        A => 'a',
        B => 'b',
        C => 'c',
        D => 'd',
        E => 'e',
        F => 'f',
        G => 'g',
        H => 'h',
        I => 'i',
        J => 'j',
        K => 'k',
        L => 'l',
        M => 'm',
        N => 'n',
        O => 'o',
        P => 'p',
        Q => 'q',
        R => 'r',
        S => 's',
        T => 't',
        U => 'u',
        V => 'v',
        W => 'w',
        X => 'x',
        Y => 'y',
        Z => 'z',
        NumPad0 => '0',
        NumPad1 => '1',
        NumPad2 => '2',
        NumPad3 => '3',
        NumPad4 => '4',
        NumPad5 => '5',
        NumPad6 => '6',
        NumPad7 => '7',
        NumPad8 => '8',
        NumPad9 => '9',
        Space => ' ',
        Minus => '-',
        Equal => '=',
        Slash => '/',
        Backslash => '\\',
        Period => '.',
        Comma => ',',
        Semicolon => ';',
        Apostrophe => '\'',
        LeftBracket => '[',
        RightBracket => ']',
        Backquote => '`',
        _ => return None,
    };
    let shifted = match lower {
        'a'..='z' => lower.to_ascii_uppercase(),
        '-' => '_',
        '=' => '+',
        '/' => '?',
        '\\' => '|',
        '.' => '>',
        ',' => '<',
        ';' => ':',
        '\'' => '"',
        '[' => '{',
        ']' => '}',
        '`' => '~',
        '0' => ')',
        '1' => '!',
        '2' => '@',
        '3' => '#',
        '4' => '$',
        '5' => '%',
        '6' => '^',
        '7' => '&',
        '8' => '*',
        '9' => '(',
        _ => lower,
    };
    Some(if shift { shifted } else { lower })
}
