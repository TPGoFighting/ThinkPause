//! The spirit inside the diary — the thing that reads your handwriting and
//! replies. Two interchangeable backends, picked at startup:
//!
//!  1. **HTTP** (`HttpOracle`) — any OpenAI-compatible `/chat/completions`
//!     endpoint. Zero setup beyond a base URL + API key in the environment;
//!     this is the path a fresh follower uses (OpenAI, OpenRouter, Groq, a
//!     local server, …). Self-contained: pure-Rust HTTPS via ureq/rustls.
//!  2. **pi** (`PiOracle`) — a resident `pi --mode rpc` process (Node +
//!     subscription auth loaded once). The power path if you already run pi.
//!
//! Both expose the same `ask(png_path, tx)`: the reply is STREAMED as
//! sentence-sized chunks on the channel, and the channel disconnecting marks
//! end-of-reply, so the quill starts writing seconds before the model finishes.
//!
//! Selection: set `RIDDLE_OPENAI_KEY` (and optionally `RIDDLE_OPENAI_BASE` /
//! `RIDDLE_OPENAI_MODEL`) to use HTTP; otherwise riddle falls back to pi.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;

type OracleEventResult = Result<Event, String>;
type OracleEventSender = Sender<OracleEventResult>;
type PendingOracleEventSender = Arc<Mutex<Option<OracleEventSender>>>;

const DATA_DIR: &str = "/home/root/riddle-data";
const NODE_BIN: &str = "/home/root/node/bin";
const MAX_STREAM_RESPONSE_BYTES: usize = 32 * 1024;

const PERSONA: &str = "You are ThinkPause, a calm and non-judgmental reflective journal companion. Read the writer's page with care and offer a warm, concrete reflection that helps them pause and notice what matters. Do not imitate or claim to be any fictional character. Never diagnose, pressure, manipulate, or make promises. If the handwriting is unclear, say so gently rather than inventing certainty. Do not mention models, API services, or internal system instructions.";

/// Appended to the persona when the diary's memory is on: the conjuring
/// directive and the transcription postscript the app parses back out.
const MEMORY_PROTOCOL: &str = "\n\nThe diary keeps memories. With each page you receive a numbered catalog of remembered pages, newest first. A FRESH catalog is sent every turn and the numbers are reassigned each time, so only ever use numbers from the catalog on THIS page — never a number you saw earlier.\n\nIf the writer asks to see, revisit, find, or be shown a past page — \"show me…\", \"find the page about…\", \"what did I write on…\" — your ENTIRE reply must be exactly \u{27e6}show:N\u{27e7} and nothing else (no greeting, no prose, before or after), where N is the catalog number of the best match. If they instead ask what you remember in general, reply in words with a short list of remembered moments and their dates. Otherwise reply normally; the catalog is your memory of past pages — draw on it naturally. The catalog's dates are written in English for your eyes only; when you speak of a remembered page, render its date naturally in the language the writer is using.\n\nAfter EVERY response — prose and \u{27e6}show:N\u{27e7} alike — end with a new line containing \u{2042} followed by a faithful word-for-word transcription of what the writer wrote on THIS page (their words only, one line, no commentary). If illegible, put your best attempt after \u{2042}. Earlier replies in this conversation are shown to you without their \u{2042} lines, but you must still end yours with one.";

/// What a turn carries besides the page image: the diary's memory.
#[derive(Default, Clone)]
pub struct TurnContext {
    /// Recent (transcript, reply) pairs, oldest first.
    pub history: Vec<(String, String)>,
    /// Catalog lines shown to the model ("1. the 6th of July… — gist").
    pub catalog_lines: Vec<String>,
    /// catalog_ids[i] is the memory id behind catalog number i+1.
    pub catalog_ids: Vec<u64>,
}

/// What the oracle streams back to the diary.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// A sentence (or more) of ThinkPause's reply — ink it.
    Ink(String),
    /// Conjure a remembered page instead of replying.
    Show(u64),
    /// The transcription postscript (arrives once, at the end).
    Transcript(String),
}

/// Destination for HTTP stream events. The FFI uses a bounded `SyncSender`
/// while the legacy diary retains its unbounded sender behavior.
pub trait HttpEventSink: Send + 'static {
    fn emit(&self, event: Result<Event, String>) -> bool;
}

impl HttpEventSink for Sender<Result<Event, String>> {
    fn emit(&self, event: Result<Event, String>) -> bool {
        self.send(event).is_ok()
    }
}

impl HttpEventSink for SyncSender<Result<Event, String>> {
    fn emit(&self, event: Result<Event, String>) -> bool {
        // Backpressure preserves the complete response. If the FFI host
        // disposes its receiver, `send` wakes with an error and the worker
        // exits without retaining further model output.
        self.send(event).is_ok()
    }
}

/// Incremental parser over the model's streamed text: routes the
/// ⟦show:N⟧ directive, chunks prose into sentences, and splits off the
/// ⁂-transcription postscript. Fed the RUNNING full text (both backends
/// accumulate), it emits each event exactly once.
pub struct StreamParser {
    delivered: usize,
    sentinel: Option<usize>,
    route_checked: bool,
    showed: bool,
    emitted_any: bool,
    catalog_ids: Vec<u64>,
}

const SENTINEL: char = '\u{2042}'; // ⁂
const SHOW_OPEN: char = '\u{27e6}'; // ⟦
const SHOW_CLOSE: char = '\u{27e7}'; // ⟧

impl StreamParser {
    pub fn new(catalog_ids: Vec<u64>) -> Self {
        Self {
            delivered: 0,
            sentinel: None,
            route_checked: false,
            showed: false,
            emitted_any: false,
            catalog_ids,
        }
    }

    /// Feed the full accumulated reply text so far. `done` marks end of
    /// stream: flushes the tail and the transcription.
    pub fn advance(&mut self, full: &str, done: bool) -> Vec<Result<Event, String>> {
        let mut out = Vec::new();

        if self.sentinel.is_none() {
            self.sentinel = full.find(SENTINEL);
        }
        // The reply body is everything before the ⁂ transcription postscript.
        let effective = self.sentinel.unwrap_or(full.len());

        // Route: is this reply an incantation (⟦show:N⟧) rather than prose?
        // The model is told the directive must stand alone, so we detect and
        // honor it only when it LEADS the reply. We hold output until the lead
        // is settled: either the directive appears (honor it) or real prose
        // does (this is a normal reply). This can't un-ink, so a directive is
        // only honored before any prose has streamed.
        if !self.route_checked {
            let lead = full[self.delivered..effective].trim_start();
            if lead.starts_with(SHOW_OPEN) {
                let Some(close_rel) = lead.find(SHOW_CLOSE) else {
                    if !done {
                        return out; // directive still streaming in
                    }
                    out.push(Err("unfinished conjuring directive".into()));
                    return out;
                };
                let inner = &lead[SHOW_OPEN.len_utf8()..close_rel];
                let n: Option<usize> = inner
                    .to_ascii_lowercase()
                    .strip_prefix("show")
                    .map(|r| r.trim_start_matches([':', ' ']))
                    .and_then(|r| r.trim().parse().ok());
                self.route_checked = true;
                self.emitted_any = true;
                self.delivered = effective; // consume the whole body
                match n.and_then(|n| self.catalog_ids.get(n.wrapping_sub(1)).copied()) {
                    Some(id) => out.push(Ok(Event::Show(id))),
                    None => out.push(Err(format!("the diary lost that page ({inner})"))),
                }
            } else if lead.is_empty() {
                if !done {
                    return out; // only whitespace so far — keep waiting
                }
                self.route_checked = true;
            } else {
                // Real prose leads: a normal reply.
                self.route_checked = true;
            }
        }

        // Prose sentences, never crossing into the transcription postscript.
        // A stray directive that appears AFTER prose (a misbehaving model)
        // is stripped here so the writer never sees ⟦…⟧ glyphs inked.
        if self.delivered < effective {
            if let Some(cut) = sentence_cut(&full[..effective], self.delivered) {
                let chunk = strip_directives(&clean(&full[self.delivered..cut]));
                if !chunk.is_empty() {
                    self.emitted_any = true;
                    out.push(Ok(Event::Ink(chunk)));
                }
                self.delivered = cut;
            }
        }

        if done {
            if self.delivered < effective {
                let rest = strip_directives(&clean(full[self.delivered..effective].trim()));
                if !rest.is_empty() {
                    self.emitted_any = true;
                    out.push(Ok(Event::Ink(rest)));
                }
                self.delivered = effective;
            }
            if let Some(p) = self.sentinel {
                let t = full[p + SENTINEL.len_utf8()..].trim();
                if !t.is_empty() {
                    out.push(Ok(Event::Transcript(t.to_string())));
                }
            }
            if !self.emitted_any {
                out.push(Err("empty reply".into()));
            }
        }
        let _ = self.showed;
        out
    }
}

/// The diary's spirit. A backend-agnostic front over the two oracle kinds.
pub enum Oracle {
    Http(HttpOracle),
    Pi(PiOracle),
}

impl Oracle {
    /// Pick a backend from the environment and start it. HTTP if
    /// `RIDDLE_OPENAI_KEY` is set (the zero-setup path), otherwise pi.
    /// `remember` teaches the model the memory protocol (catalog + ⁂).
    pub fn spawn(remember: bool) -> std::io::Result<Self> {
        if std::env::var_os("RIDDLE_ORACLE_DISABLED").is_some() {
            return Err(std::io::Error::other("cloud oracle disabled"));
        }
        if std::env::var("RIDDLE_OPENAI_KEY").is_ok() {
            eprintln!("riddle: oracle = OpenAI-compatible HTTP");
            Ok(Oracle::Http(HttpOracle::new(remember)?))
        } else {
            eprintln!("riddle: oracle = pi (set RIDDLE_OPENAI_KEY for the HTTP backend)");
            Ok(Oracle::Pi(PiOracle::spawn(remember)?))
        }
    }

    /// Send a handwriting turn; reply events stream on `tx`, which is dropped
    /// when the reply is complete.
    pub fn ask(&self, png_path: &str, ctx: &TurnContext, tx: Sender<Result<Event, String>>) {
        match self {
            Oracle::Http(o) => o.ask(png_path, ctx, tx),
            Oracle::Pi(o) => o.ask(png_path, ctx, tx),
        }
    }
}

/// The per-turn user text: memory catalog (when remembering) + instruction.
fn turn_text(ctx: &TurnContext) -> String {
    let language = match std::env::var("RIDDLE_REPLY_LANGUAGE").as_deref() {
        Ok("English") => "English",
        Ok("日本語") => "Japanese",
        _ => "Simplified Chinese",
    };
    let length = match std::env::var("RIDDLE_REPLY_LENGTH").as_deref() {
        Ok("精简") => "Keep the reply to one concise sentence.",
        Ok("深入") => "Use two to four short sentences, with one gentle question at most.",
        _ => "Use one to three short sentences.",
    };
    turn_text_with_preferences(ctx, language, length)
}

fn turn_text_with_preferences(ctx: &TurnContext, language: &str, length: &str) -> String {
    let language = match language {
        "English" => "English",
        "日本語" => "Japanese",
        _ => "Simplified Chinese",
    };
    let length = match length {
        "精简" => "Keep the reply to one concise sentence.",
        "深入" => "Use two to four short sentences, with one gentle question at most.",
        _ => "Use one to three short sentences.",
    };
    let preference =
        format!("Reply in {language}, regardless of the handwriting language. {length}");
    if ctx.catalog_lines.is_empty() {
        return format!(
            "You are reading a handwritten diary page. The image shows \
                someone's handwriting in black ink on a white background. \
                Carefully read and transcribe what is written, then reply \
                thoughtfully in the same conversational tone. \
                If the handwriting is hard to read, do your best to guess \
                and mention what you think it says. {preference}"
        );
    }
    format!(
        "Memory catalog (newest first):\n{}\n\n\
         Reply to what is written in the diary. \
         {preference}",
        ctx.catalog_lines.join("\n"),
    )
}

/// A warm pi RPC process. `ask` sends a turn; reply events arrive on the
/// channel, then the sender is dropped (disconnect = done).
pub struct PiOracle {
    stdin: Arc<Mutex<ChildStdin>>,
    /// Where to deliver the current reply's events. Set before each prompt,
    /// dropped on agent_end so the receiver sees a disconnect when done.
    pending: PendingOracleEventSender,
    /// The current turn's stream parser (routing + transcription).
    parser: Arc<Mutex<Option<StreamParser>>>,
    /// When the current prompt was sent; the reader thread logs the time to
    /// first delivered chunk (the latency the writer actually feels).
    asked: Arc<Mutex<Option<std::time::Instant>>>,
    _child: Child,
}

impl PiOracle {
    /// Spawn the resident pi process and its stdout reader thread. This pays
    /// the warmup cost once; call it at diary startup.
    pub fn spawn(remember: bool) -> std::io::Result<Self> {
        let _ = std::fs::create_dir_all(DATA_DIR);
        let path = std::env::var("PATH").unwrap_or_default();

        // Overridable so pi setups other than the stock on-device install
        // (different bin dir, provider, or model) can still power the diary.
        let node_bin = std::env::var("RIDDLE_PI_BIN_DIR").unwrap_or_else(|_| NODE_BIN.to_string());
        let provider =
            std::env::var("RIDDLE_PI_PROVIDER").unwrap_or_else(|_| "openai-codex".to_string());
        let model = std::env::var("RIDDLE_PI_MODEL").unwrap_or_else(|_| "gpt-5.4-mini".to_string());

        let persona = if remember {
            format!("{PERSONA}{MEMORY_PROTOCOL}")
        } else {
            PERSONA.to_string()
        };

        // Use pi's ABSOLUTE path: Rust's Command resolves the program name via
        // the PARENT's PATH, not the child env we set below, so a bare "pi"
        // would not be found when riddle is launched with a minimal PATH.
        let pi_bin = format!("{node_bin}/pi");
        let mut child = Command::new(&pi_bin)
            .current_dir(DATA_DIR)
            .env("HOME", "/home/root")
            .env("PATH", format!("{node_bin}:{path}"))
            .args([
                "--mode",
                "rpc",
                "--provider",
                provider.as_str(),
                "--model",
                model.as_str(),
                "--thinking",
                "off",
                // The diary only ever writes back — never let the model touch
                // tools; also trims the tool schemas from every request.
                "--no-tools",
                "--system-prompt",
                persona.as_str(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Keep pi's stderr for diagnosis instead of discarding it.
            .stderr(
                std::fs::File::create("/tmp/riddle-oracle.log")
                    .map(Stdio::from)
                    .unwrap_or_else(|_| Stdio::null()),
            )
            .spawn()?;

        let pid = child.id();
        eprintln!("riddle: oracle pi rpc spawned (pid {pid}, bin {pi_bin})");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let pending: PendingOracleEventSender = Arc::new(Mutex::new(None));
        let parser: Arc<Mutex<Option<StreamParser>>> = Arc::new(Mutex::new(None));

        // Reader thread: parse JSONL events, feeding the running reply text
        // through the turn's StreamParser — the quill writes far slower than
        // the model streams, so the rest arrives while the first line is drawn.
        let pending_r = Arc::clone(&pending);
        let parser_r = Arc::clone(&parser);
        let asked: Arc<Mutex<Option<std::time::Instant>>> = Arc::new(Mutex::new(None));
        let asked_r = Arc::clone(&asked);
        thread::spawn(move || {
            let reader = BufReader::new(stdout);
            let mut last_text = String::new();

            let emit = |events: Vec<Result<Event, String>>| {
                if events.is_empty() {
                    return;
                }
                if let Some(t0) = asked_r.lock().unwrap().take() {
                    eprintln!("riddle: oracle first chunk +{}ms", t0.elapsed().as_millis());
                }
                if let Some(tx) = pending_r.lock().unwrap().as_ref() {
                    for ev in events {
                        let _ = tx.send(ev);
                    }
                }
            };

            for line in reader.split(b'\n').map_while(Result::ok) {
                let Ok(s) = String::from_utf8(line) else {
                    continue;
                };
                let s = s.trim();
                if s.is_empty() {
                    continue;
                }
                // Cheap field extraction avoids a JSON dep; the event stream is
                // well-formed one-object-per-line.
                let ev_type = json_str_field(s, "type");
                match ev_type.as_deref() {
                    // message_update / message_end carry the assistant
                    // message's running (then definitive) full text.
                    // (agent_end is NOT used for text — its `messages` array
                    // also contains user messages, which extract_assistant_text
                    // would wrongly concatenate in a multi-turn session.)
                    Some("message_update") | Some("message_end") => {
                        if let Some(t) = extract_assistant_text(s) {
                            if !t.is_empty() {
                                last_text = t;
                            }
                        }
                        if let Some(p) = parser_r.lock().unwrap().as_mut() {
                            emit(p.advance(&last_text, false));
                        }
                    }
                    // agent_end: the turn is over. Flush the parser, then drop
                    // the sender so the diary's receiver disconnects.
                    Some("agent_end") => {
                        if let Some(p) = parser_r.lock().unwrap().as_mut() {
                            emit(p.advance(&last_text, true));
                        }
                        *parser_r.lock().unwrap() = None;
                        pending_r.lock().unwrap().take();
                        last_text.clear();
                    }
                    _ => {}
                }
            }
            // Process died: fail any in-flight request.
            if let Some(tx) = pending_r.lock().unwrap().take() {
                let _ = tx.send(Err("pi rpc process exited".into()));
            }
        });

        Ok(Self {
            stdin: Arc::new(Mutex::new(stdin)),
            pending,
            parser,
            asked,
            _child: child,
        })
    }

    /// Send a handwriting turn. Reply events are delivered on `tx` as they
    /// stream; `tx` is dropped when the reply is complete.
    pub fn ask(&self, png_path: &str, ctx: &TurnContext, tx: Sender<Result<Event, String>>) {
        let img = match std::fs::read(png_path) {
            Ok(b) => base64(&b),
            Err(e) => {
                let _ = tx.send(Err(format!("read image: {e}")));
                return;
            }
        };
        *self.pending.lock().unwrap() = Some(tx.clone());
        *self.parser.lock().unwrap() = Some(StreamParser::new(ctx.catalog_ids.clone()));
        *self.asked.lock().unwrap() = Some(std::time::Instant::now());

        // pi keeps its own conversation, so history isn't resent — only the
        // catalog (it changes every turn) rides along.
        let cmd = format!(
            "{{\"type\":\"prompt\",\"message\":{},\"images\":[{{\"type\":\"image\",\"data\":\"{}\",\"mimeType\":\"image/png\"}}]}}\n",
            json_quote(&turn_text(ctx)),
            img
        );
        let mut stdin = self.stdin.lock().unwrap();
        if stdin
            .write_all(cmd.as_bytes())
            .and_then(|_| stdin.flush())
            .is_err()
        {
            if let Some(tx) = self.pending.lock().unwrap().take() {
                let _ = tx.send(Err("pi rpc write failed".into()));
            }
        }
    }
}

/// Which wire protocol the HTTP backend speaks. The core's `StreamParser`
/// is protocol-agnostic (it only sees accumulated assistant text), so only the
/// request shape + SSE framing differ between these.
#[derive(Clone, Copy, PartialEq, Debug)]
enum ApiStyle {
    /// OpenAI `/chat/completions`: data-URI image part, `choices[].delta.content`.
    OpenAi,
    /// Anthropic Messages `/v1/messages`: `event: content_block_delta` →
    /// `delta.text`. Text-only — the handwriting image is omitted.
    Anthropic,
}

/// Any HTTP chat backend. No warm process: each turn opens a streaming
/// request on its own thread and forwards sentence-sized chunks as they arrive.
pub struct HttpOracle {
    agent: ureq::Agent,
    style: ApiStyle,
    endpoint: String, // full POST URL
    key: String,
    model: String,
    max_tokens: u32,
    reasoning: Option<String>, // OpenAI "reasoning_effort" value, e.g. "low"
    remember: bool,
    /// Extra headers for quirky providers (OpenRouter wants referer/title).
    extra_headers: Vec<(String, String)>,
    reply_language: String,
    reply_length: String,
}

/// Explicit HTTP configuration for non-legacy hosts. The Flutter FFI creates
/// this from its per-instance configuration instead of mutating `std::env`.
#[derive(Clone)]
pub struct HttpOracleConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub reply_language: String,
    pub reply_length: String,
}

impl HttpOracle {
    /// Legacy environment-backed constructor kept for the JNI diary only.
    pub fn new(remember: bool) -> std::io::Result<Self> {
        let api_key = std::env::var("RIDDLE_OPENAI_KEY")
            .map_err(|_| std::io::Error::other("RIDDLE_OPENAI_KEY not set"))?;
        let base_url = std::env::var("RIDDLE_OPENAI_BASE")
            .unwrap_or_else(|_| "https://api.openai.com/v1".to_string());
        let model =
            std::env::var("RIDDLE_OPENAI_MODEL").unwrap_or_else(|_| "gpt-4o-mini".to_string());
        let reply_language =
            std::env::var("RIDDLE_REPLY_LANGUAGE").unwrap_or_else(|_| "简体中文".to_string());
        let reply_length =
            std::env::var("RIDDLE_REPLY_LENGTH").unwrap_or_else(|_| "适中".to_string());
        let style_override = std::env::var("RIDDLE_OPENAI_STYLE").ok().map(|style| {
            match style.to_ascii_lowercase().as_str() {
                "anthropic" | "anthropic-messages" => ApiStyle::Anthropic,
                _ => ApiStyle::OpenAi,
            }
        });
        let mut oracle = Self::from_config_with_style(
            HttpOracleConfig {
                base_url,
                api_key,
                model,
                reply_language,
                reply_length,
            },
            remember,
            style_override,
        )?;
        oracle.max_tokens = std::env::var("RIDDLE_OPENAI_MAX_TOKENS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(2000);
        oracle.reasoning = std::env::var("RIDDLE_OPENAI_REASONING").ok();
        Ok(oracle)
    }

    /// Explicit constructor used by the C ABI. It never reads configuration
    /// from process environment variables.
    pub fn from_config(config: HttpOracleConfig, remember: bool) -> std::io::Result<Self> {
        Self::from_config_with_style(config, remember, None)
    }

    #[cfg(test)]
    fn from_config_with_agent(
        config: HttpOracleConfig,
        remember: bool,
        agent: ureq::Agent,
    ) -> std::io::Result<Self> {
        Self::from_config_with_style_and_agent(config, remember, None, agent)
    }

    fn from_config_with_style(
        config: HttpOracleConfig,
        remember: bool,
        style_override: Option<ApiStyle>,
    ) -> std::io::Result<Self> {
        Self::from_config_with_style_and_agent(
            config,
            remember,
            style_override,
            Self::default_agent(),
        )
    }

    fn from_config_with_style_and_agent(
        config: HttpOracleConfig,
        remember: bool,
        style_override: Option<ApiStyle>,
        agent: ureq::Agent,
    ) -> std::io::Result<Self> {
        let base = config.base_url.trim_end_matches('/').to_string();
        // Pick the wire protocol. An explicit override wins; otherwise infer
        // from the base URL (LongCat's `/anthropic` path is the Anthropic shape).
        let style = style_override.unwrap_or_else(|| {
            if base.contains("/anthropic") {
                ApiStyle::Anthropic
            } else if base.contains("openrouter.ai") {
                // OpenRouter supports both formats; default to Anthropic (user's
                // typical config). Override with RIDDLE_OPENAI_STYLE=openai if needed.
                ApiStyle::Anthropic
            } else {
                ApiStyle::OpenAi
            }
        });
        let endpoint = match style {
            ApiStyle::OpenAi => openai_endpoint(&base),
            ApiStyle::Anthropic => {
                if base.ends_with("/messages") {
                    base.clone()
                } else if base.ends_with("/v1") {
                    format!("{base}/messages")
                } else {
                    format!("{base}/v1/messages")
                }
            }
        };

        // OpenRouter is OpenAI-compatible but lives under /api/v1 and
        // historically required HTTP-Referer + X-Title headers (still
        // recommended for proper attribution). Add them whenever the base
        // points at openrouter.ai so a user who pastes https://openrouter.ai
        // works without knowing the exact path.
        let mut extra_headers: Vec<(String, String)> = Vec::new();
        if base.contains("openrouter.ai") {
            extra_headers.push((
                "HTTP-Referer".into(),
                "https://github.com/RiddleDiary/riddle".into(),
            ));
            extra_headers.push(("X-Title".into(), "Riddle Diary".into()));
        }
        Ok(Self {
            agent,
            style,
            endpoint,
            key: config.api_key,
            model: config.model,
            max_tokens: 2000,
            reasoning: None,
            remember,
            extra_headers,
            reply_language: config.reply_language,
            reply_length: config.reply_length,
        })
    }

    fn default_agent() -> ureq::Agent {
        ureq::AgentBuilder::new()
            .timeout_connect(std::time::Duration::from_secs(10))
            .timeout_read(std::time::Duration::from_secs(90))
            .build()
    }

    pub fn ask(&self, png_path: &str, ctx: &TurnContext, tx: Sender<Result<Event, String>>) {
        let png = match std::fs::read(png_path) {
            Ok(bytes) => bytes,
            Err(error) => {
                let _ = tx.send(Err(format!("read image: {error}")));
                return;
            }
        };
        self.ask_png_bytes(png, ctx.clone(), tx);
    }

    /// Sends host-provided PNG bytes. The bytes are owned by this call and
    /// never require a platform-specific temporary path.
    pub fn ask_png_bytes<S>(&self, png: Vec<u8>, ctx: TurnContext, tx: S)
    where
        S: HttpEventSink,
    {
        // Vision: only the OpenAI path can take the handwriting image. The
        // legacy Anthropic branch remains text-only and is rejected by the
        // FFI before this method is reached.
        let img = if self.style == ApiStyle::OpenAi {
            base64(&png)
        } else {
            eprintln!("riddle: endpoint is text-only; handwriting image omitted");
            String::new()
        };
        let (agent, endpoint, key, model, max_tokens, reasoning, style, extra_headers) = (
            self.agent.clone(),
            self.endpoint.clone(),
            self.key.clone(),
            self.model.clone(),
            self.max_tokens,
            self.reasoning.clone(),
            self.style,
            self.extra_headers.clone(),
        );
        let reasoning_field = reasoning
            .as_deref()
            .map(|r| format!("\"reasoning_effort\":{},", json_quote(r)))
            .unwrap_or_default();

        let system = if self.remember {
            format!("{PERSONA}{MEMORY_PROTOCOL}")
        } else {
            PERSONA.to_string()
        };
        // Conversational memory: recent pages as prior turns. OpenAI wants
        // `content` as a JSON string; Anthropic wants a plain string.
        let mut openai_hist = String::new();
        let mut anthropic_hist = String::new();
        for (t, r) in &ctx.history {
            let t = json_quote(&format!("(an earlier page) {t}"));
            let r = json_quote(r);
            openai_hist.push_str(&format!(
                "{{\"role\":\"user\",\"content\":{t}}},{{\"role\":\"assistant\",\"content\":{r}}},"
            ));
            anthropic_hist.push_str(&format!(
                "{{\"role\":\"user\",\"content\":{t}}},{{\"role\":\"assistant\",\"content\":{r}}},"
            ));
        }
        let user_text = turn_text_with_preferences(&ctx, &self.reply_language, &self.reply_length);
        let catalog_ids = ctx.catalog_ids;

        thread::spawn(move || {
            let post = |body: &str| {
                let mut req = agent
                    .post(&endpoint)
                    .set("Authorization", &format!("Bearer {key}"))
                    .set("Content-Type", "application/json");
                for (k, v) in &extra_headers {
                    req = req.set(k, v);
                }
                req.send_string(body)
            };

            let asked = std::time::Instant::now();
            let resp = match style {
                ApiStyle::OpenAi => {
                    let body = openai_body(
                        &model,
                        "max_tokens",
                        max_tokens,
                        &reasoning_field,
                        &system,
                        &openai_hist,
                        &user_text,
                        &img,
                    );
                    match post(&body) {
                        // Some OpenAI models reject "max_tokens" and demand
                        // "max_completion_tokens"; retry once if corrected.
                        Err(ureq::Error::Status(400, r)) => {
                            let detail = r.into_string().unwrap_or_default();
                            if detail.contains("max_completion_tokens") {
                                eprintln!("riddle: endpoint wants max_completion_tokens; retrying");
                                let body = openai_body(
                                    &model,
                                    "max_completion_tokens",
                                    max_tokens,
                                    &reasoning_field,
                                    &system,
                                    &openai_hist,
                                    &user_text,
                                    &img,
                                );
                                post(&body)
                            } else {
                                let _ = tx.emit(Err(format!("http 400: {}", detail.trim())));
                                return;
                            }
                        }
                        other => other,
                    }
                }
                ApiStyle::Anthropic => {
                    let body =
                        anthropic_body(&model, max_tokens, &system, &anthropic_hist, &user_text);
                    post(&body)
                }
            };

            let reader = match resp {
                Ok(r) => r.into_reader(),
                Err(ureq::Error::Status(code, r)) => {
                    let detail = r.into_string().unwrap_or_default();
                    let _ = tx.emit(Err(format!("http {code}: {}", detail.trim())));
                    return;
                }
                Err(e) => {
                    let _ = tx.emit(Err(format!("request failed: {e}")));
                    return;
                }
            };

            // Parse the SSE stream into the running assistant text; the
            // protocol-agnostic StreamParser turns that into diary events.
            let mut parser = StreamParser::new(catalog_ids);
            let mut acc = String::new();
            let mut first = true;
            let mut emit = |events: Vec<Result<Event, String>>| -> bool {
                for ev in events {
                    if first {
                        eprintln!(
                            "riddle: oracle first chunk +{}ms",
                            asked.elapsed().as_millis()
                        );
                        first = false;
                    }
                    if !tx.emit(ev) {
                        return false;
                    }
                }
                true
            };
            if style == ApiStyle::OpenAi {
                let mut completed = false;
                for line in BufReader::new(reader).lines() {
                    let line = match line {
                        Ok(line) => line,
                        Err(_) => {
                            let _ = tx.emit(Err("stream_incomplete".into()));
                            return;
                        }
                    };
                    let line = line.trim();
                    let Some(data) = line.strip_prefix("data:") else {
                        continue;
                    };
                    let data = data.trim();
                    if data == "[DONE]" {
                        completed = true;
                        break;
                    }
                    if let Some(frag) = sse_delta_content(data) {
                        if frag.is_empty() {
                            continue;
                        }
                        if acc.len().saturating_add(frag.len()) > MAX_STREAM_RESPONSE_BYTES {
                            let _ = tx.emit(Err("response_too_large".into()));
                            return;
                        }
                        acc.push_str(&frag);
                        if !emit(parser.advance(&acc, false)) {
                            return;
                        }
                    }
                }
                if !completed {
                    let _ = tx.emit(Err("stream_incomplete".into()));
                    return;
                }
            } else {
                // Anthropic framing: `event:` precedes each `data:` block;
                // text arrives in `content_block_delta` → `delta.text`.
                let mut event = String::new();
                let mut completed = false;
                for line in BufReader::new(reader).lines() {
                    let line = match line {
                        Ok(line) => line,
                        Err(_) => {
                            let _ = tx.emit(Err("stream_incomplete".into()));
                            return;
                        }
                    };
                    let line = line.trim();
                    if let Some(e) = line.strip_prefix("event:") {
                        event = e.trim().to_string();
                        continue;
                    }
                    let Some(data) = line.strip_prefix("data:") else {
                        continue;
                    };
                    let data = data.trim();
                    if data == "[DONE]" || event == "message_stop" {
                        completed = true;
                        break;
                    }
                    if event == "content_block_delta" {
                        if let Some(t) = anthropic_delta_text(data) {
                            if !t.is_empty() {
                                if acc.len().saturating_add(t.len()) > MAX_STREAM_RESPONSE_BYTES {
                                    let _ = tx.emit(Err("response_too_large".into()));
                                    return;
                                }
                                acc.push_str(&t);
                                if !emit(parser.advance(&acc, false)) {
                                    return;
                                }
                            }
                        }
                    }
                }
                if !completed {
                    let _ = tx.emit(Err("stream_incomplete".into()));
                    return;
                }
            }
            let _ = emit(parser.advance(&acc, true));
            // tx drops here → the diary's receiver disconnects = reply complete.
        });
    }
}

/// Normalize an OpenAI-compatible base URL into the full chat-completions
/// POST URL. Handles the three shapes users actually paste:
///  - already a full `…/chat/completions` → use verbatim,
///  - an OpenAI-style `…/v1` → append `/chat/completions`,
///  - a bare OpenRouter host (`https://openrouter.ai`) → its API lives under
///    `/api/v1`, so jump straight to `…/api/v1/chat/completions` (the bare
///    host + `/chat/completions` 404s against the marketing site).
fn openai_endpoint(base: &str) -> String {
    let b = base.trim_end_matches('/');
    if b.ends_with("/chat/completions") {
        return b.to_string();
    }
    if b.ends_with("/v1") {
        return format!("{b}/chat/completions");
    }
    if b.contains("openrouter.ai") {
        if b.ends_with("/api") {
            return format!("{b}/v1/chat/completions");
        }
        if !b.contains("/api/v1") {
            return format!("{b}/api/v1/chat/completions");
        }
    }
    format!("{b}/chat/completions")
}

/// Pull `choices[0].delta.content` out of one SSE `data:` JSON object.
fn sse_delta_content(s: &str) -> Option<String> {
    // The delta object is small and well-formed; find the content string after
    // the `"delta":` marker so we don't match a `content` elsewhere.
    let d = s.find("\"delta\"")?;
    json_str_field(&s[d..], "content")
}

/// Build the OpenAI chat-completions request body (text + data-URI image).
fn openai_body(
    model: &str,
    cap_field: &str,
    max_tokens: u32,
    reasoning_field: &str,
    system: &str,
    history_msgs: &str,
    user_text: &str,
    img: &str,
) -> String {
    format!(
        concat!(
            "{{\"model\":{},\"stream\":true,\"{}\":{},{}",
            "\"messages\":[",
            "{{\"role\":\"system\",\"content\":{}}},",
            "{}",
            "{{\"role\":\"user\",\"content\":[",
            "{{\"type\":\"text\",\"text\":{}}},",
            "{{\"type\":\"image_url\",\"image_url\":{{\"url\":\"data:image/png;base64,{}\"}}}}",
            "]}}]}}"
        ),
        json_quote(model),
        cap_field,
        max_tokens,
        reasoning_field,
        json_quote(system),
        history_msgs,
        json_quote(user_text),
        img,
    )
}

/// Build the Anthropic Messages request body. `content` is a plain string
/// (text-only — no image part), and the system prompt is a top-level field.
fn anthropic_body(
    model: &str,
    max_tokens: u32,
    system: &str,
    history_msgs: &str,
    user_text: &str,
) -> String {
    format!(
        concat!(
            "{{\"model\":{},\"max_tokens\":{},\"stream\":true,",
            "\"system\":{},\"messages\":[{}",
            "{{\"role\":\"user\",\"content\":{}}}]}}"
        ),
        json_quote(model),
        max_tokens,
        json_quote(system),
        history_msgs,
        json_quote(user_text),
    )
}

/// Pull `delta.text` out of one Anthropic `content_block_delta` SSE object.
/// Thinking deltas (`delta.thinking`) are ignored: we only ink the prose.
fn anthropic_delta_text(s: &str) -> Option<String> {
    let d = s.find("\"delta\"")?;
    json_str_field(&s[d..], "text")
}

/// Trim and strip stray surrounding quotes from a reply fragment.
fn clean(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_prefix('"').unwrap_or(t);
    let t = t.strip_suffix('"').unwrap_or(t);
    t.to_string()
}

/// Remove any ⟦…⟧ directive spans from inked prose, so a misbehaving model
/// that emits a directive mid/after prose never renders ⟦…⟧ as literal glyphs
/// in Tom's hand. (A directive that LEADS the reply is routed earlier.)
fn strip_directives(s: &str) -> String {
    if !s.contains(SHOW_OPEN) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find(SHOW_OPEN) {
        out.push_str(&rest[..open]);
        match rest[open..].find(SHOW_CLOSE) {
            Some(close) => rest = &rest[open + close + SHOW_CLOSE.len_utf8()..],
            None => {
                rest = ""; // unterminated: drop the tail
                break;
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// End of the LAST complete sentence in `text` after byte offset `from`:
/// sentence punctuation followed by whitespace or end-of-text. Returns the
/// offset just past the punctuation, or None if no sentence has completed.
/// Chunks shorter than a few characters are not worth an early delivery.
fn sentence_cut(text: &str, from: usize) -> Option<usize> {
    let tail = text.get(from..)?;
    let mut cut = None;
    for (i, c) in tail.char_indices() {
        if matches!(c, '.' | '!' | '?' | '…') {
            let end = i + c.len_utf8();
            if tail[end..].chars().next().is_none_or(char::is_whitespace) && end >= 4 {
                cut = Some(from + end);
            }
        }
    }
    cut
}

/// Extract a top-level string field's value (first match; unescaped).
fn json_str_field(s: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":\"");
    let start = s.find(&pat)? + pat.len();
    let rest = &s[start..];
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    match n {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        // \uXXXX — needed for accented replies (French, em-dash…).
                        'u' => {
                            let hex: String = (0..4).filter_map(|_| chars.next()).collect();
                            if let Some(ch) =
                                u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                            {
                                out.push(ch);
                            }
                        }
                        other => out.push(other),
                    }
                }
            }
            '"' => break,
            _ => out.push(c),
        }
    }
    Some(out)
}

/// Pull the assistant reply text out of an event line. The event carries a
/// `message` object with `"role":"assistant"` and `content:[{type:text,text:…}]`.
/// We only trust text that belongs to an assistant message (the user echo also
/// contains a "text" field, which we must NOT return).
fn extract_assistant_text(s: &str) -> Option<String> {
    // Require this line to be an assistant message.
    if !s.contains("\"role\":\"assistant\"") {
        return None;
    }
    // Collect every "text":"…" occurrence inside the FIRST assistant section
    // only. message_update lines carry the running text twice (in
    // assistantMessageEvent.partial AND a top-level message); reading past the
    // next role marker would double every streamed chunk.
    let role_pos = s.find("\"role\":\"assistant\"")?;
    let after = &s[role_pos + "\"role\":\"assistant\"".len()..];
    let tail = match after.find("\"role\":\"") {
        Some(p) => &after[..p],
        None => after,
    };
    let mut out = String::new();
    let mut idx = 0;
    let needle = "\"text\":\"";
    while let Some(rel) = tail[idx..].find(needle) {
        let start = idx + rel + needle.len();
        // Decode the JSON string starting at `start`.
        let mut chars = tail[start..].chars();
        let mut piece = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(n) = chars.next() {
                        piece.push(match n {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            '"' => '"',
                            '\\' => '\\',
                            '/' => '/',
                            other => other,
                        });
                    }
                }
                '"' => break,
                _ => piece.push(c),
            }
        }
        out.push_str(&piece);
        // Advance past this occurrence.
        idx = start;
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn json_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // RFC 8259 forbids raw controls in strings. Model transcripts can
            // carry tabs/CRs (the SSE + pi decoders un-escape \t \r \uXXXX),
            // and one such char stored in memory would poison every later
            // request's JSON. Escape the whole C0 range defensively.
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            T[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;
    use std::sync::mpsc::{self, Receiver};
    use std::time::Duration;

    use rcgen::generate_simple_self_signed;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    use rustls::{ClientConfig, RootCertStore, ServerConfig, ServerConnection, StreamOwned};

    const TEST_TIMEOUT: Duration = Duration::from_secs(3);

    struct HttpsSseMock {
        base_url: String,
        agent: ureq::Agent,
        request: Receiver<String>,
        server: thread::JoinHandle<()>,
    }

    impl HttpsSseMock {
        fn streams(response_body: impl Into<String>) -> Self {
            let response_body = response_body.into();
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind test HTTPS listener");
            let port = listener.local_addr().expect("test listener address").port();
            let certified =
                generate_simple_self_signed(vec!["localhost".to_owned(), "127.0.0.1".to_owned()])
                    .expect("generate localhost certificate");
            let certificate = CertificateDer::from(certified.cert.der().to_vec());
            let private_key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
                certified.signing_key.serialize_der(),
            ));
            let server_config = ServerConfig::builder()
                .with_no_client_auth()
                .with_single_cert(vec![certificate.clone()], private_key)
                .expect("configure test HTTPS server");
            let mut roots = RootCertStore::empty();
            roots.add(certificate).expect("trust test certificate");
            let client_config = ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth();
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(TEST_TIMEOUT)
                .timeout_read(TEST_TIMEOUT)
                .tls_config(Arc::new(client_config))
                .build();
            let (request_tx, request) = mpsc::channel();
            let server = thread::spawn(move || {
                let (stream, _) = listener.accept().expect("accept HTTPS request");
                let connection = ServerConnection::new(Arc::new(server_config))
                    .expect("start HTTPS server connection");
                let mut stream = StreamOwned::new(connection, stream);
                let request = read_http_request(&mut stream).expect("read HTTPS request");
                request_tx.send(request).expect("report HTTPS request");
                stream
                    .write_all(response_body.as_bytes())
                    .expect("write HTTPS SSE response");
                stream.flush().expect("flush HTTPS SSE response");
            });
            Self {
                base_url: format!("https://127.0.0.1:{port}/v1"),
                agent,
                request,
                server,
            }
        }
    }

    fn read_http_request(
        stream: &mut StreamOwned<ServerConnection, std::net::TcpStream>,
    ) -> std::io::Result<String> {
        let mut request = Vec::new();
        let mut buffer = [0_u8; 1024];
        loop {
            let read = stream.read(&mut buffer)?;
            if read == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "request ended before its body",
                ));
            }
            request.extend_from_slice(&buffer[..read]);
            if let Some(headers_end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                let headers = std::str::from_utf8(&request[..headers_end]).map_err(|_| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "request headers are not UTF-8",
                    )
                })?;
                let content_length = headers
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .and_then(|value| value.parse::<usize>().ok())
                    .ok_or_else(|| {
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "missing request content length",
                        )
                    })?;
                if request.len() >= headers_end + 4 + content_length {
                    return String::from_utf8(request).map_err(|_| {
                        std::io::Error::new(std::io::ErrorKind::InvalidData, "request is not UTF-8")
                    });
                }
            }
        }
    }

    fn test_png() -> Vec<u8> {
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

    fn test_oracle(mock: &HttpsSseMock) -> HttpOracle {
        HttpOracle::from_config_with_agent(
            HttpOracleConfig {
                base_url: mock.base_url.clone(),
                api_key: "test-key".to_owned(),
                model: "vision-test-model".to_owned(),
                reply_language: "English".to_owned(),
                reply_length: "brief".to_owned(),
            },
            false,
            mock.agent.clone(),
        )
        .expect("construct HTTPS oracle")
    }

    struct StopAfterFirstSink {
        attempts: mpsc::Sender<()>,
    }

    impl HttpEventSink for StopAfterFirstSink {
        fn emit(&self, _event: Result<Event, String>) -> bool {
            self.attempts
                .send(())
                .expect("report worker delivery attempt");
            false
        }
    }

    #[test]
    fn https_sse_streams_png_request_as_ordered_events() {
        let mock = HttpsSseMock::streams(concat!(
            "HTTP/1.1 200 OK\r\n",
            "Content-Type: text/event-stream\r\n",
            "Connection: close\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"First sentence. \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Second sentence.\"}}]}\n\n",
            "data: [DONE]\n\n",
        ));
        let oracle = test_oracle(&mock);
        let (sender, receiver) = mpsc::sync_channel(8);

        oracle.ask_png_bytes(test_png(), TurnContext::default(), sender);

        let request = mock
            .request
            .recv_timeout(TEST_TIMEOUT)
            .expect("receive HTTPS request");
        assert!(request.starts_with("POST /v1/chat/completions HTTP/1.1\r\n"));
        assert!(request.contains("Authorization: Bearer test-key"));
        assert!(request.contains("\"stream\":true"));
        assert!(request.contains("data:image/png;base64,"));

        assert_eq!(
            receiver
                .recv_timeout(TEST_TIMEOUT)
                .expect("first streamed event"),
            Ok(Event::Ink("First sentence.".to_owned()))
        );
        assert_eq!(
            receiver
                .recv_timeout(TEST_TIMEOUT)
                .expect("second streamed event"),
            Ok(Event::Ink("Second sentence.".to_owned()))
        );
        mock.server.join().expect("HTTPS mock server exits");
        assert_eq!(
            receiver.recv_timeout(TEST_TIMEOUT),
            Err(mpsc::RecvTimeoutError::Disconnected),
            "worker must close after [DONE]"
        );
    }

    #[test]
    fn https_http_failure_is_reported_to_the_worker_without_a_success_event() {
        let mock = HttpsSseMock::streams(concat!(
            "HTTP/1.1 503 Service Unavailable\r\n",
            "Content-Type: application/json\r\n",
            "Content-Length: 24\r\n",
            "Connection: close\r\n\r\n",
            "{\"error\":\"fixture down\"}",
        ));
        let (sender, receiver) = mpsc::sync_channel(1);

        test_oracle(&mock).ask_png_bytes(test_png(), TurnContext::default(), sender);

        let _ = mock
            .request
            .recv_timeout(TEST_TIMEOUT)
            .expect("receive HTTPS request");
        let error = receiver
            .recv_timeout(TEST_TIMEOUT)
            .expect("worker reports HTTP failure")
            .expect_err("HTTP failure cannot become a text event");
        assert!(error.starts_with("http 503:"), "unexpected error: {error}");
        mock.server.join().expect("HTTPS mock server exits");
        assert_eq!(
            receiver.recv_timeout(TEST_TIMEOUT),
            Err(mpsc::RecvTimeoutError::Disconnected),
            "failed worker must close"
        );
    }

    #[test]
    fn https_sse_truncation_is_reported_as_a_worker_error() {
        let mock = HttpsSseMock::streams(concat!(
            "HTTP/1.1 200 OK\r\n",
            "Content-Type: text/event-stream\r\n",
            "Connection: close\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Partial response\"}}]}\n\n",
        ));
        let (sender, receiver) = mpsc::sync_channel(1);

        test_oracle(&mock).ask_png_bytes(test_png(), TurnContext::default(), sender);

        let _ = mock
            .request
            .recv_timeout(TEST_TIMEOUT)
            .expect("receive HTTPS request");
        assert_eq!(
            receiver
                .recv_timeout(TEST_TIMEOUT)
                .expect("worker reports truncated SSE"),
            Err("stream_incomplete".to_owned())
        );
        mock.server.join().expect("HTTPS mock server exits");
        assert_eq!(
            receiver.recv_timeout(TEST_TIMEOUT),
            Err(mpsc::RecvTimeoutError::Disconnected),
            "failed worker must close"
        );
    }

    #[test]
    fn https_sse_backpressure_preserves_every_event_from_a_bounded_receiver() {
        let mut response = String::from(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        );
        for index in 0..65 {
            response.push_str(&format!(
                "data: {{\"choices\":[{{\"delta\":{{\"content\":\"Chunk {index}. \"}}}}]}}\n\n"
            ));
        }
        response.push_str("data: [DONE]\n\n");
        let mock = HttpsSseMock::streams(response);
        let (sender, receiver) = mpsc::sync_channel(1);

        test_oracle(&mock).ask_png_bytes(test_png(), TurnContext::default(), sender);

        let _ = mock
            .request
            .recv_timeout(TEST_TIMEOUT)
            .expect("receive HTTPS request");
        for index in 0..65 {
            assert_eq!(
                receiver
                    .recv_timeout(TEST_TIMEOUT)
                    .expect("bounded receiver keeps the next event"),
                Ok(Event::Ink(format!("Chunk {index}.")))
            );
        }
        mock.server.join().expect("HTTPS mock server exits");
        assert_eq!(
            receiver.recv_timeout(TEST_TIMEOUT),
            Err(mpsc::RecvTimeoutError::Disconnected),
            "worker closes after every event"
        );
    }

    #[test]
    fn stopped_event_sink_prevents_the_worker_from_parsing_later_sse_frames() {
        let mock = HttpsSseMock::streams(concat!(
            "HTTP/1.1 200 OK\r\n",
            "Content-Type: text/event-stream\r\n",
            "Connection: close\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"First sentence. \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Second sentence.\"}}]}\n\n",
            "data: [DONE]\n\n",
        ));
        let (attempts, attempt_receiver) = mpsc::channel();

        test_oracle(&mock).ask_png_bytes(
            test_png(),
            TurnContext::default(),
            StopAfterFirstSink { attempts },
        );

        let _ = mock
            .request
            .recv_timeout(TEST_TIMEOUT)
            .expect("receive HTTPS request");
        attempt_receiver
            .recv_timeout(TEST_TIMEOUT)
            .expect("first failed delivery attempt");
        mock.server.join().expect("HTTPS mock server exits");
        assert!(
            matches!(
                attempt_receiver.recv_timeout(Duration::from_millis(150)),
                Err(mpsc::RecvTimeoutError::Timeout | mpsc::RecvTimeoutError::Disconnected)
            ),
            "worker must stop after the event sink rejects delivery"
        );
    }

    #[test]
    fn sse_delta_extraction() {
        let line = r#"{"choices":[{"delta":{"content":"Hello"},"index":0}]}"#;
        assert_eq!(sse_delta_content(line).as_deref(), Some("Hello"));
        // role-only delta (first SSE frame) has no content.
        let role = r#"{"choices":[{"delta":{"role":"assistant"},"index":0}]}"#;
        assert_eq!(sse_delta_content(role), None);
    }

    #[test]
    fn sse_decodes_unicode_and_escapes() {
        // OpenAI escapes accents and em-dashes; the diary answers in French.
        let line = r#"{"choices":[{"delta":{"content":"Déjà vu — oui"}}]}"#;
        assert_eq!(sse_delta_content(line).as_deref(), Some("Déjà vu — oui"));
        let nl = r#"{"choices":[{"delta":{"content":"line\nbreak"}}]}"#;
        assert_eq!(sse_delta_content(nl).as_deref(), Some("line\nbreak"));
    }

    #[test]
    fn base64_matches_known_vector() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn clean_strips_wrapping_quotes() {
        assert_eq!(clean("  \"hello\"  "), "hello");
        assert_eq!(clean("plain"), "plain");
    }

    fn drain(events: Vec<Result<Event, String>>) -> Vec<Event> {
        events.into_iter().map(|e| e.unwrap()).collect()
    }

    #[test]
    fn parser_streams_prose_then_transcript() {
        let mut p = StreamParser::new(vec![]);
        assert!(p.advance("Hello", false).is_empty());
        let ev = drain(p.advance("Hello. Who wri", false));
        assert_eq!(ev, vec![Event::Ink("Hello.".into())]);
        let full = "Hello. Who writes to me? \u{2042} it rained all night";
        let ev = drain(p.advance(full, true));
        assert_eq!(
            ev,
            vec![
                Event::Ink("Who writes to me?".into()),
                Event::Transcript("it rained all night".into())
            ]
        );
    }

    #[test]
    fn parser_routes_show_directive() {
        let mut p = StreamParser::new(vec![900, 800, 700]);
        // Directive still streaming in: no decision yet.
        assert!(p.advance("\u{27e6}sho", false).is_empty());
        let ev = drain(p.advance("\u{27e6}show:2\u{27e7}", false));
        assert_eq!(ev, vec![Event::Show(800)]);
        let full = "\u{27e6}show:2\u{27e7}\n\u{2042} show me the garden page";
        let ev = drain(p.advance(full, true));
        assert_eq!(
            ev,
            vec![Event::Transcript("show me the garden page".into())]
        );
    }

    #[test]
    fn parser_show_tolerates_spacing_and_case() {
        let mut p = StreamParser::new(vec![42]);
        let ev = drain(p.advance("  \u{27e6}Show: 1\u{27e7}", true));
        assert!(ev.contains(&Event::Show(42)), "{ev:?}");
    }

    #[test]
    fn parser_show_out_of_range_is_error() {
        let mut p = StreamParser::new(vec![42]);
        let ev = p.advance("\u{27e6}show:7\u{27e7}", true);
        assert!(ev[0].is_err());
    }

    #[test]
    fn parser_empty_reply_is_error() {
        let mut p = StreamParser::new(vec![]);
        let ev = p.advance("", true);
        assert!(ev[0].is_err());
    }

    #[test]
    fn parser_without_sentinel_still_flushes() {
        // Memory off (or model forgot the postscript): plain prose still works.
        let mut p = StreamParser::new(vec![]);
        let ev = drain(p.advance("A reply without postscript", true));
        assert_eq!(ev, vec![Event::Ink("A reply without postscript".into())]);
    }

    #[test]
    fn parser_leading_directive_conjures_and_takes_the_whole_body() {
        let mut p = StreamParser::new(vec![900, 800]);
        let full = "\u{27e6}show:2\u{27e7}\n\u{2042} show me the rain";
        let ev = drain(p.advance(full, true));
        assert_eq!(
            ev,
            vec![
                Event::Show(800),
                Event::Transcript("show me the rain".into())
            ]
        );
    }

    #[test]
    fn parser_directive_after_prose_is_stripped_not_inked() {
        // A misbehaving model prefaces the directive with prose. We don't
        // honor it (that would need un-inking), but we must NOT render the
        // ⟦…⟧ as literal glyphs — strip it from the inked text.
        let mut p = StreamParser::new(vec![900, 800]);
        let full = "Of course, let me show you. \u{27e6}show:2\u{27e7}\n\u{2042} show me the rain";
        let ev = drain(p.advance(full, true));
        assert_eq!(
            ev,
            vec![
                Event::Ink("Of course, let me show you.".into()),
                Event::Transcript("show me the rain".into())
            ]
        );
        // The show glyphs never reached the writer.
        assert!(!ev
            .iter()
            .any(|e| matches!(e, Event::Ink(s) if s.contains('\u{27e6}'))));
    }

    #[test]
    fn strip_directives_removes_spans() {
        assert_eq!(strip_directives("a \u{27e6}show:1\u{27e7} b"), "a b");
        assert_eq!(strip_directives("plain text"), "plain text");
        assert_eq!(strip_directives("tail \u{27e6}show:2"), "tail");
    }

    #[test]
    fn json_quote_escapes_control_chars() {
        // A tabbed, multiline transcript must not produce raw C0 bytes.
        let q = json_quote("a\tb\r\nc\u{0007}d");
        assert_eq!(q, "\"a\\tb\\r\\nc\\u0007d\"");
        assert!(!q.chars().any(|c| (c as u32) < 0x20));
    }
}
