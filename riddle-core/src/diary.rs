//! The diary orchestration — the state machine extracted from the original
//! `main.rs` and made host-driven.
//!
//! The original `run()` opened a framebuffer, grabbed evdev devices, hooked
//! SIGTERM, and ran one big loop mixing pen input, display flushes, and state
//! transitions. Here all of that hardware is gone: a `Host` supplies pen
//! samples and receives the frame, and [`Diary::run`] is a thin loop over
//! [`Diary::tick`] + [`Diary::advance`]. The diary *logic* is unchanged.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use ab_glyph::FontRef;

use crate::fb::{BBox, SCREEN_H, SCREEN_W};
use crate::frame::{Frame, BLACK, FADED, WHITE};
use crate::guide::{self, Guide};
use crate::host::{Host, Tool};
use crate::ink::Ink;
use crate::memory::{MemoryStore, Strokes};
use crate::oracle::{Event, Oracle, TurnContext};
use crate::script::{self, Fonts};

const FONT_TTF: &[u8] = include_bytes!("../fonts/DancingScript.ttf");
const FONT_CJK_TTF: &[u8] = include_bytes!("../fonts/MaShanZheng-Regular.ttf");
#[cfg(feature = "android-jni")]
const PNG_PATH: &str = "/data/data/com.riddle.diary/page.png";
#[cfg(not(feature = "android-jni"))]
const PNG_PATH: &str = "/tmp/riddle-page.png";

const IDLE_COMMIT: Duration = Duration::from_millis(2800);
/// How long the diary waits on a silent oracle before giving up on the turn.
const ORACLE_PATIENCE: Duration = Duration::from_secs(120);
const REPLY_PX: f32 = 96.0;
const MARGIN_X: i32 = 120;
// Leave the lower paper area clear for the Android writing controls and keep
// a little breathing room around the rendered handwriting.
const REPLY_BOTTOM_INSET: i32 = 300;
const REPLY_MIN_LINE_SPACE: i32 = 150;
const REPLY_LINE_GAP: i32 = 20;

type OracleRx = mpsc::Receiver<Result<Event, String>>;

enum State {
    Listening { last_pen: Option<Instant> },
    Drinking { stage: u32, next: Instant, region: BBox, rx: OracleRx },
    Thinking { rx: OracleRx, pulse: Instant, blot_on: bool, since: Instant },
    Replying { plan: WritePlan, next: Instant, rx: Option<OracleRx> },
    Lingering { until: Instant, region: BBox },
    FadingReply { stage: u32, next: Instant, region: BBox },
    /// The guide panel.
    Help { panel: Option<Guide>, until: Instant },
    /// A remembered page rising through the paper.
    Conjuring { plan: ConjurePlan, next: Instant, saved: Vec<u8> },
    /// The conjured memory rests on the page.
    MemoryShown { saved: Option<Vec<u8>>, until: Instant, region: BBox },
}

/// A memory being rewritten onto the page: pre-positioned strokes with their
/// original radii, drawn in faded ink.
struct ConjurePlan {
    strokes: Vec<Vec<(i32, i32, i32)>>,
    stroke_i: usize,
    point_i: usize,
    region: BBox,
}

struct WritePlan {
    strokes: Vec<Vec<(i32, i32)>>,
    stroke_i: usize,
    point_i: usize,
    region: BBox,
    next_y: i32,
    /// No additional full handwritten line fits in the paper's safe area.
    hit_boundary: bool,
}

pub struct Diary<H: Host> {
    pub host: H,
    frame: Frame,
    oracle: Option<Oracle>,
    store: Option<MemoryStore>,
    fonts: Fonts,
    user_ink: Ink,
    state: State,
    pen_down: bool,
    stylus_on: bool,
    stylus_tapped: bool,
    dirty: bool,
    turn_id: u64,
    turn_strokes: Strokes,
    turn_reply: String,
    turn_transcript: Option<String>,
    turn_failed: bool,
    /// Where the oracle's reply should start, just below the user's writing.
    reply_y: i32,
}

impl<H: Host> Diary<H> {
    pub fn new(host: H) -> Self {
        let fonts = Fonts {
            latin: FontRef::try_from_slice(FONT_TTF).expect("DancingScript font"),
            cjk: FontRef::try_from_slice(FONT_CJK_TTF).expect("MaShanZheng font"),
        };
        let store = MemoryStore::open();
        if let Some(ref s) = store {
            eprintln!("riddle-core: memory holds {} pages", s.entries.len());
        }
        // Warm the oracle now, while you're still picking up the pen.
        let oracle = match Oracle::spawn(store.is_some()) {
            Ok(o) => {
                eprintln!("riddle-core: oracle ready");
                Some(o)
            }
            Err(e) => {
                eprintln!("riddle-core: oracle spawn failed: {e}");
                None
            }
        };
        // The HTTP oracle owns its configuration after construction. Do not keep a copy
        // of user-supplied credentials in process environment variables.
        for name in ["RIDDLE_OPENAI_KEY", "RIDDLE_OPENAI_BASE", "RIDDLE_OPENAI_MODEL", "RIDDLE_OPENAI_STYLE"] {
            std::env::remove_var(name);
        }
        let mut frame = Frame::new(SCREEN_W, SCREEN_H);
        frame.fill_rect(0, 0, SCREEN_W, SCREEN_H, WHITE);
        Diary {
            host,
            frame,
            oracle,
            store,
            fonts,
            user_ink: Ink::new(),
            state: State::Listening { last_pen: None },
            pen_down: false,
            stylus_on: false,
            stylus_tapped: false,
            dirty: true,
            turn_id: 0,
            turn_strokes: Vec::new(),
            turn_reply: String::new(),
            turn_transcript: None,
            turn_failed: false,
            reply_y: 200,
        }
    }

    /// Open the diary and run until the host asks to quit.
    pub fn run(&mut self) {
        self.frame.fill_rect(0, 0, SCREEN_W, SCREEN_H, WHITE);
        self.mark();
        self.flush();
        eprintln!("riddle-core: the diary is open");
        while !self.host.should_quit() {
            self.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        eprintln!("riddle-core: the diary closes");
    }

    /// One iteration of the diary loop (pull input, advance, present).
    /// A host that owns its own event loop (e.g. a GUI window) can call
    /// this directly instead of `run()`.
    pub fn step(&mut self) {
        self.tick();
    }

    fn mark(&mut self) {
        self.dirty = true;
    }

    fn flush(&mut self) {
        if self.dirty {
            self.host.present(&self.frame);
            self.dirty = false;
        }
    }

    /// One loop iteration: pull pen input, then advance the state machine.
    fn tick(&mut self) {
        // ---- pen input (host-supplied) ----
        for s in self.host.drain_pen() {
            let writing = s.touching && s.pressure > 40;
            self.stylus_on = writing;
            self.stylus_tapped |= writing;
            if !writing {
                if self.pen_down {
                    self.pen_down = false;
                    self.user_ink.pen_up();
                    if let State::Listening { .. } = self.state {
                        self.state = State::Listening { last_pen: Some(Instant::now()) };
                    }
                }
                continue;
            }
            match self.state {
                State::Listening { .. } => {
                    self.pen_down = true;
                    match s.tool {
                        Tool::Pen => {
                            let r = 2 + s.pressure * 3 / 4096;
                            self.user_ink.pen_point(&mut self.frame, s.x, s.y, r);
                            self.mark();
                        }
                        Tool::Eraser => {
                            self.user_ink.erase_point(&mut self.frame, s.x, s.y, 22);
                            self.mark();
                        }
                    }
                    self.state = State::Listening { last_pen: Some(Instant::now()) };
                }
                State::Lingering { until: _, region } => {
                    self.state = State::FadingReply { stage: 0, next: Instant::now(), region };
                }
                _ => {}
            }
        }

        // ---- state machine ----
        self.advance();

        // ---- present if anything changed ----
        self.flush();
    }

    fn advance(&mut self) {
        let state = std::mem::replace(&mut self.state, State::Listening { last_pen: None });
        let new_state = match state {
            State::Listening { last_pen } => match last_pen {
                Some(t)
                    if !self.pen_down
                        && t.elapsed() >= IDLE_COMMIT
                        && !self.user_ink.is_empty() =>
                {
                    self.on_commit()
                }
                _ => State::Listening { last_pen },
            },

            State::Drinking { stage, next, region, rx } => {
                const STAGES: u32 = 14;
                if Instant::now() >= next {
                    dissolve_pass(&mut self.frame, region, stage, STAGES);
                    self.mark();
                    if stage + 1 >= STAGES {
                        self.user_ink.clear();
                        State::Thinking { rx, pulse: Instant::now(), blot_on: false, since: Instant::now() }
                    } else {
                        State::Drinking { stage: stage + 1, next: Instant::now() + Duration::from_millis(70), region, rx }
                    }
                } else {
                    State::Drinking { stage, next, region, rx }
                }
            }

            State::Thinking { rx, pulse, blot_on, since } => match rx.try_recv() {
                Ok(result) => {
                    self.frame.fill_rect(SCREEN_W / 2 - 14, SCREEN_H / 2 - 14, 28, 28, WHITE);
                    self.mark();
                    match result {
                        Ok(Event::Show(id)) => match self.conjure(id) {
                            Some(st) => st,
                            None => {
                                eprintln!("riddle-core: memory {id} is missing");
                                let plan = plan_reply(&self.fonts, &oracle_excuse("lost page"), Some(self.reply_y));
                                self.turn_failed = true;
                                State::Replying { plan, next: Instant::now(), rx: None }
                            }
                        },
                        Ok(Event::Ink(text)) => {
                            self.turn_reply.push_str(&text);
                            let plan = plan_reply(&self.fonts, &text, Some(self.reply_y));
                            let rx = if plan.hit_boundary { None } else { Some(rx) };
                            State::Replying { plan, next: Instant::now(), rx }
                        }
                        Ok(Event::Transcript(t)) => {
                            self.turn_transcript = Some(t);
                            State::Thinking { rx, pulse, blot_on, since }
                        }
                        Err(e) => {
                            eprintln!("riddle-core: oracle failed: {e}");
                            self.turn_failed = true;
                            let plan = plan_reply(&self.fonts, &oracle_excuse(&e), Some(self.reply_y));
                            State::Replying { plan, next: Instant::now(), rx: None }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    if since.elapsed() >= ORACLE_PATIENCE {
                        eprintln!("riddle-core: oracle timed out after {}s", ORACLE_PATIENCE.as_secs());
                        self.frame.fill_rect(SCREEN_W / 2 - 14, SCREEN_H / 2 - 14, 28, 28, WHITE);
                        self.mark();
                        let plan = plan_reply(&self.fonts, &oracle_excuse("timed out"), None);
                        State::Replying { plan, next: Instant::now(), rx: None }
                    } else if pulse.elapsed() >= Duration::from_millis(600) {
                        let (cx, cy) = (SCREEN_W as i32 / 2, SCREEN_H as i32 / 2);
                        if blot_on {
                            self.frame.fill_rect(SCREEN_W / 2 - 14, SCREEN_H / 2 - 14, 28, 28, WHITE);
                        } else {
                            self.frame.stamp(cx, cy, 9, BLACK);
                        }
                        self.mark();
                        State::Thinking { rx, pulse: Instant::now(), blot_on: !blot_on, since }
                    } else {
                        State::Thinking { rx, pulse, blot_on, since }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => State::Listening { last_pen: None },
            },

            State::Replying { mut plan, next, mut rx } => {
                if let Some(ref r) = rx {
                    let drop_rx = match r.try_recv() {
                        Ok(Ok(Event::Ink(more))) => {
                            if !append_reply(&self.fonts, &mut plan, &more) {
                                eprintln!("riddle-core: reply reached page bottom; trailing text dropped");
                                true
                            } else {
                                self.turn_reply.push_str(" ");
                                self.turn_reply.push_str(&more);
                                false
                            }
                        }
                        Ok(Ok(Event::Transcript(t))) => {
                            self.turn_transcript = Some(t);
                            false
                        }
                        Ok(Ok(Event::Show(_))) => {
                            eprintln!("riddle-core: conjuring directive mid-reply ignored");
                            false
                        }
                        Ok(Err(e)) => {
                            eprintln!("riddle-core: oracle failed mid-reply: {e}");
                            self.turn_failed = true;
                            true
                        }
                        Err(mpsc::TryRecvError::Disconnected) => true,
                        Err(mpsc::TryRecvError::Empty) => false,
                    };
                    if drop_rx {
                        rx = None;
                    }
                }
                if Instant::now() >= next {
                    let mut dirty = BBox::empty();
                    let mut budget = 26;
                    while budget > 0 && plan.stroke_i < plan.strokes.len() {
                        let stroke = &plan.strokes[plan.stroke_i];
                        if plan.point_i >= stroke.len() {
                            plan.stroke_i += 1;
                            plan.point_i = 0;
                            continue;
                        }
                        let (x, y) = stroke[plan.point_i];
                        if plan.point_i > 0 {
                            let (px, py) = stroke[plan.point_i - 1];
                            self.frame.brush_line(px, py, x, y, 2, BLACK);
                        } else {
                            self.frame.stamp(x, y, 2, BLACK);
                        }
                        dirty.add(x, y, 4);
                        plan.point_i += 1;
                        budget -= 1;
                    }
                    if !dirty.is_empty() {
                        self.mark();
                    }
                    if plan.stroke_i >= plan.strokes.len() && rx.is_none() {
                        if !self.turn_failed && !self.turn_reply.is_empty() {
                            if let Some(ref mut s) = self.store {
                                s.append(
                                    self.turn_id,
                                    self.turn_transcript.as_deref().unwrap_or(""),
                                    self.turn_reply.trim(),
                                    &self.turn_strokes,
                                );
                            }
                        }
                        self.turn_strokes = Vec::new();
                        let chars: usize = plan.strokes.iter().map(|s| s.len()).sum();
                        let linger = Duration::from_millis(4000 + (chars as u64) * 2);
                        let region = plan.region;
                        State::Lingering { until: Instant::now() + linger.min(Duration::from_secs(20)), region }
                    } else {
                        State::Replying { plan, next: Instant::now() + Duration::from_millis(14), rx }
                    }
                } else {
                    State::Replying { plan, next, rx }
                }
            }

            State::Lingering { until, region } => {
                if Instant::now() >= until {
                    State::FadingReply { stage: 0, next: Instant::now(), region }
                } else {
                    State::Lingering { until, region }
                }
            }

            State::Help { panel, until } => match panel {
                Some(p) => {
                    if self.stylus_tapped || Instant::now() >= until {
                        let region = p.dismiss(&mut self.frame);
                        let _ = region;
                        self.mark();
                        eprintln!("riddle-core: guide dismissed");
                        State::Help { panel: None, until }
                    } else {
                        State::Help { panel: Some(p), until }
                    }
                }
                None if self.stylus_on => State::Help { panel: None, until },
                None => State::Listening { last_pen: None },
            },

            State::Conjuring { mut plan, next, saved } => {
                if self.stylus_tapped {
                    self.frame.paste_rect(0, 0, SCREEN_W, SCREEN_H, &saved);
                    self.mark();
                    State::MemoryShown { saved: None, until: Instant::now(), region: plan.region }
                } else if Instant::now() >= next {
                    let mut dirty = BBox::empty();
                    let mut budget = 48;
                    while budget > 0 && plan.stroke_i < plan.strokes.len() {
                        let stroke = &plan.strokes[plan.stroke_i];
                        if plan.point_i >= stroke.len() {
                            plan.stroke_i += 1;
                            plan.point_i = 0;
                            continue;
                        }
                        let (x, y, r) = stroke[plan.point_i];
                        if plan.point_i > 0 {
                            let (px, py, pr) = stroke[plan.point_i - 1];
                            self.frame.brush_line(px, py, x, y, r.min(pr + 1), FADED);
                        } else {
                            self.frame.stamp(x, y, r, FADED);
                        }
                        dirty.add(x, y, r + 2);
                        plan.point_i += 1;
                        budget -= 1;
                    }
                    if !dirty.is_empty() {
                        self.mark();
                    }
                    if plan.stroke_i >= plan.strokes.len() {
                        let region = plan.region;
                        State::MemoryShown {
                            saved: Some(saved),
                            until: Instant::now() + Duration::from_secs(120),
                            region,
                        }
                    } else {
                        State::Conjuring { plan, next: Instant::now() + Duration::from_millis(10), saved }
                    }
                } else {
                    State::Conjuring { plan, next, saved }
                }
            }

            State::MemoryShown { saved, until, region } => match saved {
                Some(s) => {
                    if self.stylus_tapped || Instant::now() >= until {
                        self.frame.paste_rect(0, 0, SCREEN_W, SCREEN_H, &s);
                        self.mark();
                        eprintln!("riddle-core: memory dismissed");
                        State::MemoryShown { saved: None, until, region }
                    } else {
                        State::MemoryShown { saved: Some(s), until, region }
                    }
                }
                None if self.stylus_on => State::MemoryShown { saved: None, until, region },
                None => State::Listening { last_pen: None },
            },

            State::FadingReply { stage, next, region } => {
                const STAGES: u32 = 10;
                if Instant::now() >= next {
                    dissolve_pass(&mut self.frame, region, stage, STAGES);
                    self.mark();
                    if stage + 1 >= STAGES {
                        self.mark();
                        State::Listening { last_pen: None }
                    } else {
                        State::FadingReply { stage: stage + 1, next: Instant::now() + Duration::from_millis(80), region }
                    }
                } else {
                    State::FadingReply { stage, next, region }
                }
            }
        };

        self.state = new_state;
        // stylus_tapped is edge-triggered: clear after a full tick.
        self.stylus_tapped = false;
    }

    /// The user paused: decide what the committed ink means and act on it.
    fn on_commit(&mut self) -> State {
        if region_all_white(&self.frame, self.user_ink.bbox) {
            self.user_ink.clear();
            return State::Listening { last_pen: None };
        }
        if guide::looks_like_question_mark(self.user_ink.stroke_list()) {
            let (qx, qy, qw, qh) = self.user_ink.bbox.rect();
            self.frame.fill_rect(qx as usize, qy as usize, qw as usize, qh as usize, WHITE);
            self.mark();
            self.user_ink.clear();
            let panel = guide::show(&mut self.frame, &self.fonts);
            self.mark();
            eprintln!("riddle-core: guide shown");
            return State::Help { panel: Some(panel), until: Instant::now() + Duration::from_secs(45) };
        }
        if self.oracle.is_none() {
            // Local Only means retain the writer's ink without fabricating an error reply.
            self.user_ink.clear();
            return State::Listening { last_pen: None };
        }
        // Commit the page: rasterize, remember strokes, ask the oracle NOW so
        // the model streams while the diary drinks the ink.
        if self.user_ink.to_png(&self.frame, PNG_PATH).is_err() {
            eprintln!("riddle-core: rasterize failed");
        }
        self.turn_id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.turn_strokes = self.user_ink.stroke_list().to_vec();
        self.turn_reply.clear();
        self.turn_transcript = None;
        self.turn_failed = false;
        // The reply starts just below the user's writing.
        self.reply_y = (self.user_ink.bbox.y1 + 90).min(reply_bottom_y() - REPLY_MIN_LINE_SPACE);
        let (tx, rx) = mpsc::channel();
        if let Some(ref o) = self.oracle {
            o.ask(PNG_PATH, &build_ctx(&self.store), tx);
        }
        if std::env::var_os("RIDDLE_KEEP_PAGE").is_none() {
            let _ = std::fs::remove_file(PNG_PATH);
        }
        let region = self.user_ink.bbox;
        State::Drinking { stage: 0, next: Instant::now(), region, rx }
    }

    /// Summon a remembered page: snapshot today, clear, and plan the memory's
    /// rewriting — date, the writer's own strokes, Tom's old reply — faded.
    fn conjure(&mut self, id: u64) -> Option<State> {
        let s = self.store.as_ref()?;
        let entry = s.get(id)?.clone();
        let strokes = s.strokes(id).unwrap_or_default();
        eprintln!("riddle-core: conjuring memory {id} ({})", crate::memory::spoken_date(id));

        let saved = self.frame.copy_rect(0, 0, SCREEN_W, SCREEN_H);
        self.frame.fill_rect(0, 0, SCREEN_W, SCREEN_H, WHITE);
        self.mark();

        let mut all: Vec<Vec<(i32, i32, i32)>> = Vec::new();
        let mut region = BBox::empty();

        let date = crate::memory::spoken_date(entry.id);
        let mut raster = script::rasterize_line(&self.fonts, &date, 54.0);
        script::thin(&mut raster);
        let x0 = (SCREEN_W as i32 - raster.width as i32) / 2;
        let mut ink_bottom = 64;
        for stroke in script::trace(&raster) {
            let mapped: Vec<(i32, i32, i32)> =
                stroke.iter().map(|&(sx, sy)| (x0 + sx, 64 + sy, 1)).collect();
            for &(x, y, r) in &mapped {
                region.add(x, y, r + 2);
                ink_bottom = ink_bottom.max(y);
            }
            all.push(mapped);
        }

        for stroke in &strokes {
            for &(x, y, r) in stroke {
                region.add(x, y, r + 2);
                ink_bottom = ink_bottom.max(y);
            }
            all.push(stroke.clone());
        }

        if !entry.reply.is_empty() {
            let y = (ink_bottom + 130).min(reply_bottom_y() - REPLY_MIN_LINE_SPACE);
            let reply = plan_reply(&self.fonts, &entry.reply, Some(y));
            for stroke in reply.strokes {
                let mapped: Vec<(i32, i32, i32)> = stroke.iter().map(|&(x, y)| (x, y, 2)).collect();
                for &(x, y, r) in &mapped {
                    region.add(x, y, r + 2);
                }
                all.push(mapped);
            }
        }

        Some(State::Conjuring {
            plan: ConjurePlan { strokes: all, stroke_i: 0, point_i: 0, region },
            next: Instant::now(),
            saved,
        })
    }
}

/// What the diary sends alongside the page: its memory of recent turns and the
/// catalog the oracle picks conjured pages from. Empty when memory is off.
fn build_ctx(store: &Option<MemoryStore>) -> TurnContext {
    let Some(s) = store else { return TurnContext::default() };
    let turns: usize = std::env::var("RIDDLE_MEMORY_TURNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(6);
    let (catalog_lines, catalog_ids) = s.catalog(40);
    TurnContext { history: s.recent_dialogue(turns), catalog_lines, catalog_ids }
}

/// True if the region no longer holds any dark pixels (fully erased).
fn region_all_white(surf: &Frame, region: BBox) -> bool {
    if region.is_empty() {
        return true;
    }
    for y in region.y0..=region.y1 {
        for x in region.x0..=region.x1 {
            if surf.luma(x, y) < 200 {
                return false;
            }
        }
    }
    true
}

/// What Tom writes when the spirit cannot answer: short, in a diary's voice.
fn oracle_excuse(e: &str) -> String {
    if e.contains("no oracle") {
        "The diary lies dormant: it found no oracle. Put an API key in oracle.env, then open me again.".into()
    } else if e.starts_with("http 401") || e.starts_with("http 403") {
        "The oracle refused the diary's key. Check RIDDLE_OPENAI_KEY in oracle.env.".into()
    } else if e.starts_with("http ") {
        let code = e.split(':').next().unwrap_or("an error");
        format!("The oracle rejected the diary's plea ({code}). Check the model and endpoint in oracle.env.")
    } else if e.contains("request failed") || e.contains("timed out") {
        "The diary cannot reach its oracle. Is the tablet connected to Wi-Fi?".into()
    } else if e.contains("empty reply") {
        "The spirit read your words but said nothing. Write again.".into()
    } else {
        "The ink blurred before it could answer. Write again.".into()
    }
}

/// Lay out reply text and produce screen-space strokes.
fn plan_reply(fonts: &Fonts, text: &str, y_start: Option<i32>) -> WritePlan {
    plan_reply_at(fonts, text, y_start, true)
}

/// The lowest y coordinate that can contain reply ink. This is deliberately
/// above the page bottom so tablet navigation and the writing toolbar never
/// cover an animated stroke.
fn reply_bottom_y() -> i32 {
    SCREEN_H as i32 - REPLY_BOTTOM_INSET
}

fn plan_reply_at(fonts: &Fonts, text: &str, y_start: Option<i32>, may_reposition: bool) -> WritePlan {
    // Rasterization adds a few pixels of bearing around the measured advance,
    // hence the small extra horizontal inset.
    let max_w = (SCREEN_W as i32 - 2 * (MARGIN_X + 8)) as f32;
    let lines = script::wrap(fonts, text, REPLY_PX, max_w);
    let estimated_h = REPLY_MIN_LINE_SPACE * (lines.len().min(3) as i32);
    let mut y = y_start.unwrap_or(((reply_bottom_y() - estimated_h) / 3).max(60));
    if may_reposition {
        y = y.min(reply_bottom_y() - REPLY_MIN_LINE_SPACE);
    }
    let mut strokes = Vec::new();
    let mut region = BBox::empty();
    let mut hit_boundary = false;
    let mut seed = 0x1234u32;
    let mut jitter = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((seed >> 16) % 7) as i32 - 3
    };

    for line_text in &lines {
        let mut raster = script::rasterize_line(fonts, line_text, REPLY_PX);
        script::thin(&mut raster);
        let wobble = jitter();
        // A line is atomic: either its whole raster (including brush radius)
        // fits, or it is not drawn. This avoids the previous clipped-glyph
        // effect at the bottom of the SurfaceView.
        if y + raster.height as i32 + wobble + 5 >= reply_bottom_y() {
            hit_boundary = true;
            break;
        }
        let line_strokes = script::trace(&raster);
        let x0 = (SCREEN_W as i32 - raster.width as i32) / 2;
        for s in line_strokes {
            let mapped: Vec<(i32, i32)> = s.iter().map(|&(sx, sy)| (x0 + sx, y + sy + wobble)).collect();
            for &(x, yy) in &mapped {
                region.add(x, yy, 5);
            }
            strokes.push(mapped);
        }
        y += raster.height as i32 + REPLY_LINE_GAP;
    }

    WritePlan { strokes, stroke_i: 0, point_i: 0, region, next_y: y, hit_boundary }
}

/// Splice a streamed continuation chunk into a running write animation.
fn append_reply(fonts: &Fonts, plan: &mut WritePlan, more: &str) -> bool {
    if plan.hit_boundary {
        return false;
    }
    // Continuations must never move upward to make space: doing so could
    // overlap an already-written line. If no full new line fits, stop the
    // stream cleanly instead.
    let cont = plan_reply_at(fonts, more, Some(plan.next_y), false);
    if cont.strokes.is_empty() {
        plan.hit_boundary = true;
        return false;
    }
    plan.region.add(cont.region.x0, cont.region.y0, 0);
    plan.region.add(cont.region.x1, cont.region.y1, 0);
    plan.strokes.extend(cont.strokes);
    plan.next_y = cont.next_y;
    plan.hit_boundary = cont.hit_boundary;
    !plan.hit_boundary
}

/// One pass of the "diary drinks the ink" effect (re-exported for convenience).
pub use crate::ink::dissolve_pass;

#[cfg(test)]
mod tests {
    use super::*;

    fn test_fonts() -> Fonts {
        Fonts {
            latin: FontRef::try_from_slice(FONT_TTF).unwrap(),
            cjk: FontRef::try_from_slice(FONT_CJK_TTF).unwrap(),
        }
    }

    #[test]
    fn reply_plan_keeps_every_stroke_inside_the_safe_paper_area() {
        let fonts = test_fonts();
        let text = "这一段很长的中文回复必须自动换行，并且在纸张底部安全区域之前完整停止，绝不能让任何一个笔画被屏幕边缘截断。".repeat(12);
        let plan = plan_reply(&fonts, &text, Some(SCREEN_H as i32 - 20));
        let bottom = SCREEN_H as i32 - REPLY_BOTTOM_INSET;

        assert!(!plan.strokes.is_empty());
        for stroke in &plan.strokes {
            for &(x, y) in stroke {
                assert!(x >= MARGIN_X && x < SCREEN_W as i32 - MARGIN_X, "x={x} is outside the reply area");
                assert!(y >= 0 && y < bottom, "y={y} is outside the reply area");
            }
        }
    }
}
