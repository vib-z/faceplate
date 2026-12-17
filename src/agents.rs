//! `faceplate agents`: the Claude Code and Codex sessions on this machine, read
//! from their own session files. Read-only and local: it opens files under
//! `${CLAUDE_CONFIG_DIR:-~/.claude}/projects` and `${CODEX_HOME:-~/.codex}/sessions`,
//! reads at most the head and the last 256 KB of each, and writes nothing.
//! Inside Rex it also asks Rex for each pane's own state (OSC 7501).

mod inbox;

use anyhow::Result;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::dash::{self, spec::Dashboard};

const SPEC: &str = include_str!("agents.toml");

/// Sessions changed longer ago than this are left out (`--since` widens it).
const SINCE: u64 = 24 * 3600;
const CAP: usize = 40;
const HEAD: u64 = 64 << 10;
const TAIL: u64 = 256 << 10;
/// A file written this recently is a session at work.
const WORKING: i64 = 10;
/// A tool call quiet this long, with no result, is likely a permission prompt.
const PROMPT_QUIET: i64 = 60;
/// A tool that asks the owner a question waits on them almost at once.
const ASK_QUIET: i64 = 3;
/// A session quiet this long is idle.
const IDLE: i64 = 30 * 60;
/// Tools that ask the owner something, so a pending one is waiting on them.
const ASKS: [&str; 4] = ["AskUserQuestion", "ExitPlanMode", "request_user_input", "request_user_input_async"];
/// Tools that run for a long time on their own: never read as a prompt.
const LONG: [&str; 3] = ["Task", "Agent", "Workflow"];

/// The source a board names with `builtin = "agents"`. It holds no path: the
/// folders come from the environment, so a spec cannot aim it elsewhere.
#[derive(Debug, Clone, PartialEq)]
pub struct Reader {
    since: u64,
    limit: usize,
    demo: bool,
    view: View,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum View {
    Custom,
    Sessions,
    Inbox,
    RedactedInbox,
}

impl View {
    fn is_inbox(self) -> bool {
        matches!(self, Self::Inbox | Self::RedactedInbox)
    }
}

impl Reader {
    pub fn new(since: Option<u64>) -> Reader {
        Reader { since: since.unwrap_or(SINCE), limit: CAP, demo: false, view: View::Custom }
    }

    pub fn describe(&self) -> String {
        if self.demo { "made-up agent sessions (--demo)".into() } else { format!("agent sessions changed in the last {}", short(secs(self.since))) }
    }

    /// The document as a tool result, as every other source gives it.
    pub fn result(&self) -> Result<Value> {
        let doc = self.doc(Roots::from_env);
        Ok(json!({"content": [{"type": "text", "text": doc.to_string()}]}))
    }

    /// `--demo` never asks for the folders, so it reads nothing of HOME.
    fn doc(&self, roots: impl FnOnce() -> Roots) -> Value {
        if self.demo {
            let doc = demo(crate::views::now());
            return if self.view.is_inbox() { inbox::project(&doc, self.view, None) } else { doc };
        }
        let start = Instant::now();
        let roots = roots();
        let panes = if in_rex() { rex_panes() } else { None };
        let mut doc = collect_view(&roots, self.since, SystemTime::now(), panes.as_deref(), self.view, self.limit);
        if self.view.is_inbox() {
            return doc;
        }
        doc["summary"]["read_ms"] = json!(start.elapsed().as_millis() as u64);
        doc
    }
}

fn in_rex() -> bool {
    crate::rex::env("REX_BLOCK").is_some() || crate::rex::env("REX_SERVER").is_some()
}

/// The longest one lookup of Rex's pane states may take; past it, or on any
/// error, the board reads the session files alone.
const REX_DEADLINE: Duration = Duration::from_millis(1500);

/// Rex's pane states. Asking Rex runs `rex` a few times a pane, so after the
/// first answer it is asked again in the background, at most every
/// `REX_EVERY`, and each refresh uses the latest answer. Every lookup stops
/// at `REX_DEADLINE`, so a `rex` that never answers costs the opening read
/// 1.5 s once and later reads nothing.
fn rex_panes() -> Option<Vec<Pane>> {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    static LAST: Mutex<Option<(Instant, Option<Vec<Pane>>)>> = Mutex::new(None);
    static ASKING: AtomicBool = AtomicBool::new(false);
    const REX_EVERY: Duration = Duration::from_secs(5);
    let ask = || crate::fleet::collect_by("rex", true, Instant::now() + REX_DEADLINE).ok().map(|(d, cwds)| panes(&d, &cwds));
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    match &*last {
        None => {
            let p = ask();
            *last = Some((Instant::now(), p.clone()));
            p
        }
        Some((at, p)) => {
            if at.elapsed() > REX_EVERY && !ASKING.swap(true, Ordering::SeqCst) {
                std::thread::spawn(move || {
                    let p = ask();
                    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), p));
                    ASKING.store(false, Ordering::SeqCst);
                });
            }
            p.clone()
        }
    }
}

/// The largest cost total the board shows, in dollars.
const MAX_COST: f64 = 1e12;

/// Where the board built into the binary says it comes from.
fn stock_name(view: View, demo: bool) -> &'static str {
    match (view, demo) {
        (View::Inbox | View::RedactedInbox, true) => "agents-inbox-demo",
        (View::Inbox | View::RedactedInbox, false) => "agents-inbox",
        (_, true) => "agents-demo",
        (_, false) => "agents",
    }
}

/// The board built into the binary: it reads the sessions without asking.
/// Any other board that names `builtin = "agents"` asks once.
pub fn stock(board: &Dashboard) -> bool {
    let [source] = board.sources.as_slice() else { return false };
    let dash::spec::Fetch::Agents(r) = &source.fetch else { return false };
    r.view != View::Custom && board.spec == Path::new(&format!("<built in>/{}.toml", stock_name(r.view, r.demo)))
}

/// `faceplate agents`: the board built into the binary.
pub fn open(since: Option<&str>, demo: bool, inbox: bool, redact: bool, limit: Option<u16>, o: &dash::Options) -> Result<()> {
    let since = since.map(crate::views::parse_duration).transpose()?;
    let view = if redact {
        View::RedactedInbox
    } else if inbox {
        View::Inbox
    } else {
        View::Sessions
    };
    dash::open_board(stock_name(view, demo), stock_board(since, demo, view, limit.map_or(CAP, usize::from))?, o)
}

/// The board built into the binary, ready to open.
#[cfg(test)]
pub(crate) fn board(since: Option<u64>, demo: bool) -> Result<Dashboard> {
    stock_board(since, demo, View::Sessions, CAP)
}

fn stock_board(since: Option<u64>, demo: bool, view: View, limit: usize) -> Result<Dashboard> {
    let mut board = Dashboard::parse(if view.is_inbox() { include_str!("agents-inbox.toml") } else { SPEC })?;
    if view == View::RedactedInbox {
        board.title = "Redacted agent inbox".into();
        board.panels[0].title = "Redacted inbox".into();
    }
    for s in &mut board.sources {
        if let dash::spec::Fetch::Agents(r) = &mut s.fetch {
            r.since = since.unwrap_or(r.since);
            r.limit = limit;
            r.demo = demo;
            r.view = view;
        }
    }
    // Not a file: the cache name and folder are the board's own.
    board.dir = std::env::temp_dir();
    board.spec = PathBuf::from(format!("<built in>/{}.toml", stock_name(view, demo)));
    dash::blocks::apply(&mut board, None);
    Ok(board)
}

// ---------------------------------------------------------------------------
// Where sessions live
// ---------------------------------------------------------------------------

pub struct Roots {
    claude: PathBuf,
    codex: PathBuf,
    home: Option<PathBuf>,
}

impl Roots {
    fn from_env() -> Roots {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        Roots::new(var("HOME"), var("CLAUDE_CONFIG_DIR"), var("CODEX_HOME"))
    }

    /// `${CLAUDE_CONFIG_DIR:-~/.claude}/projects` and `${CODEX_HOME:-~/.codex}`.
    fn new(home: Option<PathBuf>, claude: Option<PathBuf>, codex: Option<PathBuf>) -> Roots {
        let under = |dot: &str| home.clone().unwrap_or_default().join(dot);
        Roots {
            claude: claude.unwrap_or_else(|| under(".claude")).join("projects"),
            codex: codex.unwrap_or_else(|| under(".codex")),
            home,
        }
    }

    /// A folder as the owner would type it: `~/.claude/projects`.
    fn show(&self, p: &Path) -> String {
        match self.home.as_deref().filter(|h| !h.as_os_str().is_empty()).and_then(|h| p.strip_prefix(h).ok()) {
            Some(rest) => format!("~/{}", rest.display()),
            None => p.display().to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tool {
    Claude,
    Codex,
}

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::Codex => "Codex",
        }
    }
}

struct Found {
    tool: Tool,
    path: PathBuf,
    modified: SystemTime,
    size: u64,
}

/// A regular file, never a link, pipe or device: those are skipped.
fn regular(path: &Path) -> Option<std::fs::Metadata> {
    std::fs::symlink_metadata(path).ok().filter(|m| m.file_type().is_file())
}

#[derive(Default)]
struct ReadErrors(std::cell::Cell<usize>);

impl ReadErrors {
    fn observe<T>(&self, result: std::io::Result<T>) -> Option<T> {
        result.inspect_err(|e| {
            if e.kind() != std::io::ErrorKind::NotFound {
                self.0.set(self.0.get() + 1);
            }
        }).ok()
    }

    fn entries(&self, dir: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
        self.observe(std::fs::read_dir(dir)).into_iter().flatten().filter_map(|e| self.observe(e))
    }
}

struct Scan {
    files: Vec<Found>,
    omitted: usize,
    read_errors: ReadErrors,
}

fn find(roots: &Roots, cutoff: SystemTime, limit: usize) -> Scan {
    let mut out = vec![];
    let read_errors = ReadErrors::default();
    let mut keep = |tool, entry: std::fs::DirEntry| {
        if let Some(m) = read_errors.observe(entry.metadata())
            && m.is_file()
            && let Some(modified) = read_errors.observe(m.modified())
            && modified >= cutoff
        {
            out.push(Found { tool, path: entry.path(), modified, size: m.len() });
        }
    };
    for project in read_errors.entries(&roots.claude) {
        if !read_errors.observe(project.metadata()).is_some_and(|m| m.is_dir()) {
            continue;
        }
        for f in read_errors.entries(&project.path()) {
            let name = f.file_name();
            let name = name.to_str().unwrap_or("");
            // Older Claude Code wrote each subagent beside its session as agent-*.jsonl.
            if name.ends_with(".jsonl") && !name.starts_with("agent-") {
                keep(Tool::Claude, f);
            }
        }
    }
    // sessions/YYYY/MM/DD/rollout-*.jsonl. Every folder is walked: a folder's
    // time changes only when an entry is added, never when a rollout in it
    // grows, so each file's own time decides.
    let codex = roots.codex.join("sessions");
    let mut stack = vec![(codex, 0)];
    while let Some((dir, depth)) = stack.pop() {
        for entry in read_errors.entries(&dir) {
            let Some(kind) = read_errors.observe(entry.file_type()) else { continue };
            if kind.is_dir() && depth < 3 {
                stack.push((entry.path(), depth + 1));
            } else if kind.is_file() {
                let name = entry.file_name();
                let name = name.to_str().unwrap_or("");
                if name.starts_with("rollout-") && name.ends_with(".jsonl") {
                    keep(Tool::Codex, entry);
                }
            }
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
    let omitted = out.len().saturating_sub(limit);
    out.truncate(limit);
    Scan { files: out, omitted, read_errors }
}

// ---------------------------------------------------------------------------
// Reading a file's ends
// ---------------------------------------------------------------------------

/// The complete JSON lines in the first `HEAD` and the last `TAIL` bytes. A
/// small file is read once and both are all of it. A line that does not
/// parse, or is cut by the window, is skipped.
#[derive(Default)]
struct Ends {
    head: Vec<Value>,
    tail: Vec<Value>,
}

fn read_ends(path: &Path, size: u64) -> std::io::Result<Ends> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !f.metadata()?.file_type().is_file() {
        return Ok(Ends { head: vec![], tail: vec![] });
    }
    if size <= HEAD + TAIL {
        let mut all = vec![];
        f.take(HEAD + TAIL).read_to_end(&mut all)?;
        let lines = parse(&all, false);
        return Ok(Ends { head: lines.clone(), tail: lines });
    }
    let mut head = vec![];
    (&mut f).take(HEAD).read_to_end(&mut head)?;
    let cut = head.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    f.seek(SeekFrom::Start(size - TAIL))?;
    let mut tail = vec![];
    f.take(TAIL).read_to_end(&mut tail)?;
    Ok(Ends { head: parse(&head[..cut], false), tail: parse(&tail, true) })
}

fn parse(bytes: &[u8], skip_first: bool) -> Vec<Value> {
    bytes
        .split(|b| *b == b'\n')
        .skip(usize::from(skip_first))
        .filter_map(|l| serde_json::from_slice::<Value>(l).ok())
        .filter(Value::is_object)
        .collect()
}

// ---------------------------------------------------------------------------
// One session
// ---------------------------------------------------------------------------

/// Where the conversation stands, read from the transcript alone.
#[derive(Debug, Clone, PartialEq)]
enum Turn {
    /// The owner (or a tool result) spoke last: the model is on it.
    Prompted,
    /// A tool call has no result yet.
    Tool { name: String, approval: bool, asked_at: Option<SystemTime> },
    /// The assistant replied and the turn ended.
    Replied,
    /// Nothing to go on.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    NeedsYou,
    Working,
    Waiting,
    Idle,
}

impl State {
    fn word(self) -> &'static str {
        match self {
            State::NeedsYou => "needs you",
            State::Working => "working",
            State::Waiting => "waiting for you",
            State::Idle => "idle",
        }
    }

    /// The word with its glyph, so the board reads without colour.
    fn shown(self) -> String {
        let glyph = match self {
            State::NeedsYou => "▲",
            State::Working => "◐",
            State::Waiting => "●",
            State::Idle => "○",
        };
        format!("{glyph} {}", self.word())
    }

    fn from_rex(word: &str, quiet: i64) -> Option<State> {
        match word {
            "working" => Some(State::Working),
            "blocked" | "error" => Some(State::NeedsYou),
            "idle" | "done" => Some(if quiet > IDLE { State::Idle } else { State::Waiting }),
            _ => None,
        }
    }
}

fn question_ready(asked_at: Option<SystemTime>, quiet: i64, now: SystemTime) -> bool {
    quiet > ASK_QUIET || asked_at.and_then(|at| now.duration_since(at).ok())
        .is_some_and(|age| age > Duration::from_secs(ASK_QUIET as u64))
}

fn pending_turn(calls: &[Call], pending: &[usize], approval: bool, phase: Turn, quiet: i64, now: SystemTime) -> Turn {
    let Some(&last) = pending.last() else { return phase };
    for &i in pending.iter().rev() {
        let call = &calls[i];
        if !ASKS.contains(&call.tool.as_str()) {
            continue;
        }
        let asked_at = call.at.parse::<jiff::Timestamp>().ok().and_then(|stamp| SystemTime::try_from(stamp).ok());
        if question_ready(asked_at, quiet, now) {
            return Turn::Tool { name: call.tool.clone(), approval, asked_at };
        }
    }
    Turn::Tool { name: calls[last].tool.clone(), approval, asked_at: None }
}

/// The state rules, in order. `quiet` is seconds since the file last changed.
/// docs/AGENTS-BOARD.md states them; the tests below check each one.
fn classify(turn: &Turn, quiet: i64, bypass: bool, now: SystemTime) -> State {
    match turn {
        Turn::Tool { approval: true, .. } => State::NeedsYou,
        Turn::Tool { name, asked_at, .. } if ASKS.contains(&name.as_str()) && question_ready(*asked_at, quiet, now) => State::NeedsYou,
        _ if quiet > IDLE => State::Idle,
        _ if quiet <= WORKING => State::Working,
        Turn::Tool { name, .. } if quiet > PROMPT_QUIET && !bypass && !LONG.contains(&name.as_str()) => State::NeedsYou,
        Turn::Tool { .. } | Turn::Prompted => State::Working,
        Turn::Replied | Turn::Unknown => State::Waiting,
    }
}

#[derive(Debug, Default)]
struct Session {
    id: String,
    cwd: String,
    branch: String,
    model: String,
    title: String,
    first_prompt: String,
    last_tool: String,
    context: Option<u64>,
    cost: Option<f64>,
    bypass: bool,
    calls: Vec<Call>,
    turn: Option<Turn>,
}

#[derive(Debug, Clone)]
struct Call {
    id: String,
    at: String,
    tool: String,
    detail: String,
    error: bool,
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// One line, at most `n` characters.
fn line(text: &str, n: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let one = crate::translate::clean(&one);
    if one.chars().count() <= n { one } else { format!("{}…", one.chars().take(n - 1).collect::<String>()) }
}

/// A prompt worth a title: what the owner typed, not a command wrapper or
/// injected context.
fn prompt(text: &str) -> Option<String> {
    let t = text.trim();
    let wrapped = t.starts_with('<') || t.starts_with("# AGENTS.md") || t.starts_with("[Request interrupted") || t.starts_with("Caveat:");
    (!t.is_empty() && !wrapped).then(|| line(t, 80))
}

/// A tool call's input in a few words: what it ran or touched.
fn detail(input: &Value) -> String {
    let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
    let text = if let Some(d) = input["description"].as_str() {
        d.to_string()
    } else if let Some(p) = input["file_path"].as_str().or(input["path"].as_str()).or(input["notebook_path"].as_str()) {
        base(p)
    } else if let Some(c) = input["command"].as_str().or(input["cmd"].as_str()) {
        c.to_string()
    } else if let Some(a) = input["command"].as_array().or(input["cmd"].as_array()) {
        a.iter().map(s).collect::<Vec<_>>().join(" ")
    } else if let Some(p) = input["pattern"].as_str().or(input["query"].as_str()).or(input["url"].as_str()) {
        p.to_string()
    } else {
        String::new()
    };
    line(&text, 60)
}

fn claude(ends: &Ends, quiet: i64, now: SystemTime) -> Session {
    let mut x = Session::default();
    for r in &ends.head {
        if r["type"] == "user" && r["isMeta"] != true && r["isSidechain"] != true && x.first_prompt.is_empty() {
            let c = &r["message"]["content"];
            let text = c.as_str().or_else(|| c.as_array().and_then(|a| a.iter().find(|b| b["type"] == "text")).map(|b| s(&b["text"])));
            if let Some(p) = text.and_then(prompt) {
                x.first_prompt = p;
            }
        }
    }
    let (mut custom, mut ai, mut summary, mut last_prompt) = (None, None, None, None);
    let mut pending: Vec<usize> = vec![];
    let mut phase = Turn::Unknown;
    let mut results: HashMap<String, bool> = HashMap::new();
    for r in &ends.tail {
        if x.id.is_empty() {
            x.id = s(&r["sessionId"]).to_string();
        }
        if let Some(c) = r["cwd"].as_str() {
            x.cwd = c.to_string();
        }
        if let Some(b) = r["gitBranch"].as_str().filter(|b| !b.is_empty() && *b != "HEAD") {
            x.branch = b.to_string();
        }
        if let Some(m) = r["permissionMode"].as_str() {
            x.bypass = m == "bypassPermissions";
        }
        match s(&r["type"]) {
            "custom-title" => custom = r["customTitle"].as_str().map(str::to_string),
            "ai-title" => ai = r["aiTitle"].as_str().map(str::to_string),
            "summary" => summary = r["summary"].as_str().map(str::to_string),
            "last-prompt" => last_prompt = r["lastPrompt"].as_str().map(str::to_string),
            "permission-mode" => x.bypass = r["permissionMode"] == "bypassPermissions",
            "cost-state" => x.cost = r["totalCostUSD"].as_f64(),
            "assistant" if r["isSidechain"] != true => {
                let m = &r["message"];
                if let Some(model) = m["model"].as_str().filter(|m| !m.starts_with('<')) {
                    x.model = model.to_string();
                }
                let u = &m["usage"];
                if u.is_object() {
                    let n = |k: &str| u[k].as_u64().unwrap_or(0);
                    x.context = Some(n("input_tokens").saturating_add(n("cache_read_input_tokens")).saturating_add(n("cache_creation_input_tokens")));
                }
                for b in m["content"].as_array().into_iter().flatten() {
                    match s(&b["type"]) {
                        "tool_use" => {
                            let name = s(&b["name"]).to_string();
                            pending.push(x.calls.len());
                            x.calls.push(Call { id: s(&b["id"]).into(), at: s(&r["timestamp"]).into(), tool: name.clone(), detail: detail(&b["input"]), error: false });
                            x.last_tool = name;
                            phase = Turn::Prompted;
                        }
                        "text" => phase = Turn::Replied,
                        _ => {}
                    }
                }
                if m["stop_reason"] == "end_turn" {
                    pending.clear();
                    phase = Turn::Replied;
                }
            }
            "user" if r["isSidechain"] != true && r["isMeta"] != true => {
                let c = &r["message"]["content"];
                let mut said = c.as_str().map(str::to_string);
                for b in c.as_array().into_iter().flatten() {
                    match s(&b["type"]) {
                        "tool_result" => {
                            let id = s(&b["tool_use_id"]);
                            pending.retain(|&i| x.calls[i].id != id);
                            results.insert(id.to_string(), b["is_error"] == true);
                            phase = Turn::Prompted;
                        }
                        "text" => said = Some(s(&b["text"]).to_string()),
                        _ => {}
                    }
                }
                if let Some(t) = said {
                    // An interrupt hands the turn back to the owner and ends
                    // every call it cut off.
                    if t.starts_with("[Request interrupted") {
                        pending.clear();
                        phase = Turn::Replied;
                    } else {
                        phase = Turn::Prompted;
                    }
                }
            }
            _ => {}
        }
    }
    for call in &mut x.calls {
        call.error = results.get(&call.id).copied().unwrap_or(false);
    }
    x.turn = Some(pending_turn(&x.calls, &pending, false, phase, quiet, now));
    x.title = custom.or(ai).or(summary).map(|t| line(&t, 80)).filter(|t| !t.is_empty())
        .or_else(|| Some(x.first_prompt.clone()).filter(|t| !t.is_empty()))
        .or_else(|| last_prompt.as_deref().and_then(prompt))
        .unwrap_or_default();
    x
}

fn codex(ends: &Ends, names: &HashMap<String, String>, quiet: i64, now: SystemTime) -> Session {
    let mut x = Session::default();
    let user_text = |p: &Value| -> Option<String> {
        if p["type"] == "message" && p["role"] == "user" {
            p["content"].as_array()?.iter().find_map(|b| b["text"].as_str().and_then(prompt))
        } else if p["type"] == "user_message" {
            p["message"].as_str().and_then(prompt)
        } else {
            None
        }
    };
    for r in &ends.head {
        let p = &r["payload"];
        if r["type"] == "session_meta" {
            x.id = s(&p["id"]).to_string();
            x.cwd = s(&p["cwd"]).to_string();
            x.branch = s(&p["git"]["branch"]).to_string();
        }
        if x.first_prompt.is_empty()
            && let Some(t) = user_text(p)
        {
            x.first_prompt = t;
        }
    }
    let mut pending: Vec<usize> = vec![];
    // The calls Codex asked the owner to approve, by call id ("" when the
    // request named none); a call's own result answers its request.
    let mut asked: std::collections::HashSet<String> = Default::default();
    let mut phase = Turn::Unknown;
    let mut at: HashMap<String, usize> = HashMap::new();
    for r in &ends.tail {
        let p = &r["payload"];
        match (s(&r["type"]), s(&p["type"])) {
            ("turn_context", _) => {
                x.cwd = s(&p["cwd"]).to_string();
                x.model = s(&p["model"]).to_string();
            }
            ("event_msg", "task_started") | ("event_msg", "user_message") => phase = Turn::Prompted,
            ("event_msg", "task_complete") | ("event_msg", "turn_aborted") => {
                phase = Turn::Replied;
                pending.clear();
                asked.clear();
            }
            ("event_msg", w) if w.ends_with("approval_request") => {
                asked.insert(s(&p["call_id"]).to_string());
            }
            ("event_msg", "token_count") => {
                if let Some(n) = p["info"]["last_token_usage"]["input_tokens"].as_u64() {
                    x.context = Some(n);
                }
            }
            ("response_item", "function_call" | "custom_tool_call" | "local_shell_call") => {
                let name = s(&p["name"]).to_string();
                let name = if name.is_empty() { "shell".to_string() } else { name };
                let input = p["arguments"].as_str().and_then(|a| serde_json::from_str(a).ok()).unwrap_or_else(|| p["action"].clone());
                let id = s(&p["call_id"]).to_string();
                at.insert(id.clone(), x.calls.len());
                pending.push(x.calls.len());
                x.calls.push(Call { id, at: s(&r["timestamp"]).into(), tool: name.clone(), detail: detail(&input), error: false });
                x.last_tool = name;
            }
            ("response_item", "function_call_output" | "custom_tool_call_output" | "local_shell_call_output") => {
                let id = s(&p["call_id"]);
                pending.retain(|&i| x.calls[i].id != id);
                asked.remove(id);
                let out = p["output"].as_str().unwrap_or("");
                if let Some(&k) = at.get(id) {
                    x.calls[k].error = out.contains("\"exit_code\":1") || out.starts_with("Exit code: 1");
                }
            }
            _ => {}
        }
    }
    let approval = asked.contains("") || pending.iter().any(|&i| asked.contains(&x.calls[i].id));
    x.turn = Some(pending_turn(&x.calls, &pending, approval, phase, quiet, now));
    x.title = names.get(&x.id).map(|t| line(t, 80)).filter(|t| !t.is_empty()).unwrap_or_else(|| x.first_prompt.clone());
    x
}

/// Codex's own session names, `session_index.jsonl`, from its last 256 KB.
fn codex_names(codex: &Path) -> HashMap<String, String> {
    let path = codex.join("session_index.jsonl");
    let Some(m) = regular(&path) else { return HashMap::new() };
    read_ends(&path, m.len()).unwrap_or_default()
        .tail
        .into_iter()
        .filter_map(|r| Some((r["id"].as_str()?.to_string(), r["thread_name"].as_str()?.to_string())))
        .collect()
}

// ---------------------------------------------------------------------------
// Rex panes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Pane {
    tool: Tool,
    cwd: String,
    state: String,
}

/// The agent panes in `faceplate rex-status --json`, each with its folder
/// from `cwds` (by block id), which the document itself leaves out.
fn panes(doc: &Value, cwds: &HashMap<String, String>) -> Vec<Pane> {
    doc["blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let what = format!("{} {}", s(&b["app"]), s(&b["program"])).to_lowercase();
            let tool = if what.contains("claude") { Tool::Claude } else if what.contains("codex") { Tool::Codex } else { return None };
            let cwd = cwds.get(s(&b["block_id"])).cloned().unwrap_or_default();
            Some(Pane { tool, cwd, state: s(&b["state"]).to_string() })
        })
        .filter(|p| !p.cwd.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------
// The document
// ---------------------------------------------------------------------------

fn short(secs: i64) -> String {
    match secs.max(0) {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

fn tokens(n: u64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1e6),
        n if n >= 1000 => format!("{}k", n / 1000),
        n => n.to_string(),
    }
}

fn epoch(t: SystemTime) -> i64 {
    t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| secs(d.as_secs()))
}

/// Seconds as i64, clamped: a huge `--since` never wraps negative.
fn secs(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// Seconds at the start of today, local time.
fn midnight(now: i64) -> i64 {
    jiff::Timestamp::from_second(now)
        .ok()
        .and_then(|t| t.to_zoned_datetime(crate::dash::collab::local()).start_of_day().ok())
        .map_or(now - now % 86_400, |z| z.timestamp().as_second())
}

#[cfg(test)]
fn collect(roots: &Roots, since: u64, now: SystemTime, panes: Option<&[Pane]>) -> Value {
    collect_view(roots, since, now, panes, View::Sessions, CAP)
}

fn collect_view(roots: &Roots, since: u64, now: SystemTime, panes: Option<&[Pane]>, view: View, limit: usize) -> Value {
    // A window longer than the clock has run reaches back to 1970.
    let cutoff = now.checked_sub(Duration::from_secs(since)).unwrap_or(SystemTime::UNIX_EPOCH);
    let names = if view.is_inbox() { HashMap::new() } else { codex_names(&roots.codex) };
    let mut taken = vec![false; panes.map_or(0, <[Pane]>::len)];
    let mut rows = vec![];
    let mut calls: Vec<(String, Value)> = vec![];
    let (now_s, today) = (epoch(now), midnight(epoch(now)));
    let mut cost_today = 0.0;
    let scan = find(roots, cutoff, limit);
    for f in &scan.files {
        let ends = scan.read_errors.observe(read_ends(&f.path, f.size)).unwrap_or_default();
        let quiet = now_s.saturating_sub(epoch(f.modified));
        let x = match f.tool {
            Tool::Claude => claude(&ends, quiet, now),
            Tool::Codex => codex(&ends, &names, quiet, now),
        };
        let turn = x.turn.clone().unwrap_or(Turn::Unknown);
        let from_file = classify(&turn, quiet, x.bypass, now);
        // A pane running this tool in this folder: the newest session takes it.
        let pane = panes.and_then(|ps| {
            let k = ps.iter().enumerate().position(|(k, p)| !taken[k] && p.tool == f.tool && p.cwd == x.cwd && !x.cwd.is_empty())?;
            taken[k] = true;
            Some(&ps[k])
        });
        let (state, signal) = match pane.and_then(|p| State::from_rex(&p.state, quiet)) {
            Some(st) => (st, "rex"),
            None => (from_file, "file"),
        };
        if view.is_inbox() && signal == "file" && turn == Turn::Unknown {
            continue;
        }
        // From the file, "needs you" is certain only when the session asked:
        // a question to the owner or a recorded approval. A quiet tool call is
        // a guess, and says so.
        let asked = matches!(&turn, Turn::Tool { name, approval, .. } if *approval || ASKS.contains(&name.as_str()));
        let guess = state == State::NeedsYou && signal == "file" && !asked;
        let shown = if guess { format!("{}?", state.shown()) } else { state.shown() };
        let project = Path::new(&x.cwd)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .or_else(|| if view.is_inbox() { Some("Unknown".into()) } else { None })
            .or_else(|| f.path.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let id = if x.id.is_empty() {
            f.path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        } else {
            x.id.clone()
        };
        if view.is_inbox() {
            let reason = inbox::reason(&turn, signal, pane, guess);
            rows.push(json!({
                "id": id, "project": project, "tool": f.tool.name(),
                "state": state.word(), "reason": reason, "guess": guess, "signal": signal,
                "active_at": epoch(f.modified), "age": short(quiet),
            }));
            continue;
        }
        if epoch(f.modified) >= today {
            // A cost below zero or past any real bill is skipped or clamped,
            // so the total stays a number from 0 to MAX_COST.
            let c = x.cost.filter(|c| c.is_finite() && *c >= 0.0).unwrap_or(0.0);
            cost_today = (cost_today + c).min(MAX_COST);
        }
        for c in x.calls.iter().rev().take(8) {
            let msg = if c.detail.is_empty() { format!("{project} · {}", c.tool) } else { format!("{project} · {} · {}", c.tool, c.detail) };
            calls.push((c.at.clone(), json!({"time": c.at, "level": if c.error { "error" } else { "info" }, "msg": msg})));
        }
        rows.push(json!({
            "id": id,
            "tool": f.tool.name(),
            "project": project,
            "cwd": x.cwd,
            "branch": x.branch,
            "model": x.model,
            "state": state.word(),
            "shown": shown,
            "guess": guess,
            "signal": signal,
            "rank": state as u8,
            "active_at": epoch(f.modified),
            "age": short(quiet),
            "last_tool": x.last_tool,
            "context_tokens": x.context,
            "context": x.context.map(tokens).unwrap_or_default(),
            "cost_usd": x.cost,
            "title": x.title,
        }));
    }
    if view.is_inbox() {
        return inbox::project(&json!({"sessions": rows}), view, Some(&scan));
    }
    rows.sort_by_key(|r| (r["rank"].as_u64(), -r["active_at"].as_i64().unwrap_or(0)));
    calls.sort_by(|a, b| a.0.cmp(&b.0));
    let calls: Vec<Value> = calls.into_iter().rev().take(40).rev().map(|c| c.1).collect();
    let count = |st: State| rows.iter().filter(|r| r["state"] == st.word()).count();
    let looked = [roots.show(&roots.claude), roots.show(&roots.codex.join("sessions"))];
    let summary = json!({
        "sessions": rows.len(),
        "needs_you": count(State::NeedsYou),
        "working": count(State::Working),
        "waiting": count(State::Waiting),
        "idle": count(State::Idle),
        "cost_today_usd": (cost_today * 100.0).round() / 100.0,
        "since": short(secs(since)),
    });
    let note = if rows.is_empty() {
        format!(
            "No Claude Code or Codex sessions changed in the last {}.\n\nLooked in {} and {}.\n\nStart one with `claude` or `codex` in a project folder, widen the window with `faceplate agents --since 7d`, or see the board on made-up data with `faceplate agents --demo`.",
            short(secs(since)), looked[0], looked[1]
        )
    } else {
        format!("{} sessions changed in the last {} · read from {} and {} · local files, nothing is sent", rows.len(), short(secs(since)), looked[0], looked[1])
    };
    json!({
        "updated": jiff::Timestamp::from_second(now_s).map(|t| t.to_string()).unwrap_or_default(),
        "looked_in": looked,
        "rex": panes.is_some(),
        "summary": summary,
        "sessions": rows,
        "calls": calls,
        "note": note,
    })
}

// ---------------------------------------------------------------------------
// --demo: made-up sessions that move, for recordings. It reads no file.
// ---------------------------------------------------------------------------

pub fn demo(now: i64) -> Value {
    // One agent stuck on a prompt, one waiting on your reply, the rest at work:
    // the board's point, readable in the first second of a recording.
    const PEOPLE: [(&str, &str, &str, &str, State, &str); 7] = [
        ("Claude Code", "billing-api", "fix/invoice-rounding", "claude-opus-5-5", State::NeedsYou, "Migrate invoices on staging"),
        ("Codex", "web-app", "feat/dark-mode", "gpt-5.5-codex", State::Waiting, "Dark theme toggle"),
        ("Claude Code", "docs-site", "main", "claude-sonnet-5-5", State::Working, "Rewrite the quickstart"),
        ("Claude Code", "ios-client", "feat/offline-sync", "claude-opus-5-5", State::Working, "Queue edits while offline"),
        ("Codex", "data-pipeline", "chore/upgrade-arrow", "gpt-5.5-codex", State::Working, "Upgrade arrow, fix tests"),
        ("Claude Code", "infra", "ops/rotate-certs", "claude-sonnet-5-5", State::Working, "Rotate staging certs"),
        ("Claude Code", "design-system", "feat/tokens", "claude-haiku-5-5", State::Working, "Colour tokens from palette"),
    ];
    // Each agent's own run of calls, by project.
    const TOOLS: [[(&str, &str); 4]; 7] = [
        [("Read", "invoice.rs"), ("Edit", "invoice.rs"), ("Bash", "cargo test rounding"), ("Bash", "psql -f migrate.sql")],
        [("Read", "settings.tsx"), ("Edit", "settings.tsx"), ("Bash", "npm test"), ("Edit", "theme.css")],
        [("Read", "quickstart.md"), ("Write", "quickstart.md"), ("Grep", "faceplate dash"), ("Bash", "mdbook build")],
        [("Edit", "SyncQueue.swift"), ("Bash", "xcodebuild test"), ("Read", "Store.swift"), ("Edit", "Store.swift")],
        [("Bash", "uv lock --upgrade"), ("Bash", "pytest tests/parquet"), ("Read", "reader.py"), ("Edit", "reader.py")],
        [("Read", "staging.tf"), ("Write", "rotate_certs.sh"), ("Bash", "shellcheck rotate_certs.sh"), ("Edit", "README.md")],
        [("Read", "palette.json"), ("Write", "tokens.css"), ("Bash", "npm run build"), ("Grep", "--color-")],
    ];
    let tick = now / 2;
    let mut rows = vec![];
    let mut calls = vec![];
    for (i, (tool, project, branch, model, state, title)) in PEOPLE.iter().enumerate() {
        let (i, state) = (i as i64, *state);
        let (quiet, last) = match state {
            State::NeedsYou => (75 + now % 40, "Bash"),
            State::Waiting => (200 + now % 100, "Edit"),
            _ => ((now + i) % 6, TOOLS[i as usize][((tick + i) % 4) as usize].0),
        };
        let ctx = 18_000 + ((now / 2 + i * 7919) % 140) as u64 * 1000;
        rows.push(json!({
            "id": format!("demo-{i}"), "tool": tool, "project": project, "cwd": format!("~/code/{project}"),
            "branch": branch, "model": model, "state": state.word(), "shown": state.shown(), "guess": false, "signal": "demo",
            "rank": state as u8, "active_at": now - quiet, "age": short(quiet), "last_tool": last,
            "context_tokens": ctx, "context": tokens(ctx), "cost_usd": (i as f64 + 1.0) * 0.83, "title": title,
        }));
        if state == State::Working {
            for k in 0..4 {
                let t = tick - k * 3 - i;
                let (name, what) = TOOLS[i as usize][(t + i).rem_euclid(4) as usize];
                let at = jiff::Timestamp::from_second(t * 2 + i % 2).map(|t| t.to_string()).unwrap_or_default();
                let level = if (t * 7 + i * 3).rem_euclid(29) == 0 { "error" } else { "info" };
                calls.push(json!({"time": at, "level": level, "msg": format!("{project} · {name} · {what}")}));
            }
        }
    }
    calls.sort_by(|a, b| s(&a["time"]).cmp(s(&b["time"])));
    let count = |st: State| rows.iter().filter(|r| r["state"] == st.word()).count();
    json!({
        "updated": jiff::Timestamp::from_second(now).map(|t| t.to_string()).unwrap_or_default(),
        "looked_in": [],
        "rex": false,
        "summary": {
            "sessions": rows.len(), "needs_you": count(State::NeedsYou), "working": count(State::Working),
            "waiting": count(State::Waiting), "idle": count(State::Idle), "cost_today_usd": 23.24, "since": "24h",
        },
        "sessions": rows,
        "calls": calls,
        "note": "Made-up sessions (--demo). Run faceplate agents to see your own.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway folder with a Claude Code and a Codex home in it.
    struct Fixture {
        dir: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Fixture {
            let dir = std::env::temp_dir().join(format!("faceplate-agents-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Fixture { dir }
        }

        fn roots(&self) -> Roots {
            Roots::new(Some(self.dir.clone()), None, None)
        }

        /// Write a session file whose last change was `ago` seconds back.
        fn write(&self, rel: &str, lines: &[Value], ago: u64) -> PathBuf {
            let path = self.dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
            std::fs::write(&path, text).unwrap();
            touch(&path, ago);
            path
        }

        fn claude(&self, name: &str, lines: &[Value], ago: u64) -> PathBuf {
            self.write(&format!(".claude/projects/-work-{name}/{name}.jsonl"), lines, ago)
        }

        fn codex(&self, name: &str, lines: &[Value], ago: u64) -> PathBuf {
            self.write(&format!(".codex/sessions/2026/12/06/rollout-2026-12-06T10-00-00-{name}.jsonl"), lines, ago)
        }

        fn doc(&self) -> Value {
            collect(&self.roots(), SINCE, SystemTime::now(), None)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn touch(path: &Path, ago: u64) {
        let f = std::fs::File::options().write(true).open(path).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
    }

    fn prompt(id: &str, text: &str) -> Value {
        json!({"type": "user", "sessionId": id, "cwd": format!("/work/{id}"), "gitBranch": "feat/x", "timestamp": "2026-12-06T10:00:00Z",
               "message": {"role": "user", "content": text}})
    }

    fn tool(id: &str, call: &str, name: &str) -> Value {
        json!({"type": "assistant", "sessionId": id, "timestamp": "2026-12-06T10:00:01Z",
               "message": {"model": "claude-test-1", "content": [{"type": "tool_use", "id": call, "name": name, "input": {"command": "cargo test"}}],
                           "usage": {"input_tokens": 12, "cache_read_input_tokens": 40_000, "cache_creation_input_tokens": 3_000}}})
    }

    fn result(id: &str, call: &str) -> Value {
        json!({"type": "user", "sessionId": id, "timestamp": "2026-12-06T10:00:02Z",
               "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": call, "content": "ok"}]}})
    }

    fn reply(id: &str) -> Value {
        json!({"type": "assistant", "sessionId": id, "timestamp": "2026-12-06T10:00:03Z",
               "message": {"model": "claude-test-1", "content": [{"type": "text", "text": "Done."}], "stop_reason": "end_turn"}})
    }

    fn session<'a>(doc: &'a Value, project: &str) -> &'a Value {
        doc["sessions"].as_array().unwrap().iter().find(|s| s["project"] == project).unwrap_or_else(|| panic!("{project}: {doc:#}"))
    }

    #[test]
    fn each_state_rule_holds() {
        let classify = |turn: &Turn, quiet, bypass| classify(turn, quiet, bypass, SystemTime::UNIX_EPOCH);
        let pending = |name: &str| Turn::Tool { name: name.into(), approval: false, asked_at: None };
        // working: the file changed in the last 10 s, or a tool call is running.
        assert_eq!(classify(&Turn::Replied, 5, false), State::Working);
        assert_eq!(classify(&pending("Bash"), 30, false), State::Working);
        assert_eq!(classify(&Turn::Prompted, 300, false), State::Working);
        // waiting for you: the last turn ended with the assistant's reply.
        assert_eq!(classify(&Turn::Replied, 60, false), State::Waiting);
        assert_eq!(classify(&Turn::Unknown, 60, false), State::Waiting);
        // needs you: a call with no result, quiet past a minute.
        assert_eq!(classify(&pending("Bash"), 120, false), State::NeedsYou);
        // ...unless nothing can prompt (bypass) or the tool runs long on its own.
        assert_eq!(classify(&pending("Bash"), 120, true), State::Working);
        assert_eq!(classify(&pending("Task"), 120, false), State::Working);
        // A question to the owner, or a recorded approval request, needs them at once.
        assert_eq!(classify(&pending("AskUserQuestion"), 5, true), State::NeedsYou);
        assert_eq!(classify(&Turn::Tool { name: "shell".into(), approval: true, asked_at: None }, 1, false), State::NeedsYou);
        // idle: quiet for more than 30 minutes.
        assert_eq!(classify(&Turn::Replied, 3600, false), State::Idle);
        assert_eq!(classify(&pending("Bash"), 3600, false), State::Idle);
        // Rex's own word wins where a pane matches.
        assert_eq!(State::from_rex("blocked", 5000), Some(State::NeedsYou));
        assert_eq!(State::from_rex("idle", 60), Some(State::Waiting));
        assert_eq!(State::from_rex("unknown", 60), None);
    }

    #[test]
    fn claude_fixtures_read_as_each_state() {
        let f = Fixture::new("claude");
        f.claude("alpha", &[prompt("alpha", "Make the parser faster"), tool("alpha", "t1", "Bash")], 2);
        f.claude("beta", &[prompt("beta", "Tidy the docs"), tool("beta", "t1", "Read"), result("beta", "t1"), reply("beta")], 90);
        f.claude("gamma", &[prompt("gamma", "Delete the old cache"), tool("gamma", "t1", "Bash")], 200);
        f.claude("delta", &[prompt("delta", "Old work"), reply("delta")], 7200);
        let doc = f.doc();
        let alpha = session(&doc, "alpha");
        assert_eq!(alpha["state"], "working");
        assert_eq!((alpha["tool"].as_str(), alpha["branch"].as_str(), alpha["model"].as_str()), (Some("Claude Code"), Some("feat/x"), Some("claude-test-1")));
        assert_eq!((alpha["last_tool"].as_str(), alpha["context"].as_str()), (Some("Bash"), Some("43k")));
        assert_eq!(alpha["title"], "Make the parser faster");
        assert_eq!(session(&doc, "beta")["state"], "waiting for you");
        // A quiet tool call is a guess and is labelled as one; a question is not.
        assert_eq!(session(&doc, "gamma")["state"], "needs you");
        assert_eq!((session(&doc, "gamma")["shown"].as_str(), session(&doc, "gamma")["guess"].as_bool()), (Some("▲ needs you?"), Some(true)));
        assert_eq!(session(&doc, "delta")["state"], "idle");
        // Sorted needs-you first.
        assert_eq!(doc["sessions"][0]["project"], "gamma");
        assert_eq!(doc["summary"]["needs_you"], 1);
        assert_eq!(doc["summary"]["working"], 1);
        assert_eq!(doc["summary"]["waiting"], 1);
        assert!(doc["calls"].as_array().unwrap().iter().any(|c| c["msg"] == "alpha · Bash · cargo test"), "{doc:#}");
    }

    #[test]
    fn a_guessed_prompt_reads_needs_you_with_a_question_mark_in_print() {
        use crate::dash::ui::{Dash, Fetched};
        let f = Fixture::new("guess");
        f.claude("ask", &[prompt("ask", "Plan it"), tool("ask", "t1", "AskUserQuestion")], 30);
        f.claude("quiet", &[prompt("quiet", "Build it"), tool("quiet", "t1", "Bash")], 200);
        let doc = f.doc();
        assert_eq!(session(&doc, "ask")["shown"], "▲ needs you");
        assert_eq!(session(&doc, "quiet")["shown"], "▲ needs you?");
        assert_eq!(doc["summary"]["needs_you"], 2);
        let mut d = Dash::new(Dashboard::parse(SPEC).unwrap(), crate::theme::Palette::preset(crate::theme::Preset::Terminal), vec![]);
        d.set_fetched(0, Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": doc.to_string()}]}) });
        let text = dash::print(&d, 160);
        assert!(text.contains("▲ needs you?") && text.contains("▲ needs you "), "{text}");
        // Rex's own word is not a guess.
        let pane = Pane { tool: Tool::Claude, cwd: "/work/quiet".into(), state: "blocked".into() };
        let doc = collect(&f.roots(), SINCE, SystemTime::now(), Some(&[pane]));
        assert_eq!(session(&doc, "quiet")["shown"], "▲ needs you");
    }

    #[test]
    fn an_interruption_ends_the_pending_call() {
        let f = Fixture::new("interrupt");
        let stop = json!({"type": "user", "sessionId": "alpha", "timestamp": "2026-12-06T10:00:05Z",
                          "message": {"role": "user", "content": [{"type": "text", "text": "[Request interrupted by user for tool use]"}]}});
        f.claude("alpha", &[prompt("alpha", "Run it"), tool("alpha", "t1", "Bash"), stop], 200);
        assert_eq!(session(&f.doc(), "alpha")["state"], "waiting for you");
    }

    #[test]
    fn odd_numbers_give_an_error_or_a_clamp_never_a_panic() {
        assert!(crate::views::parse_duration("999999999999999999d").is_err());
        assert!(crate::views::parse_duration("99999999999999999999").is_err());
        let f = Fixture::new("odd");
        let huge = json!({"type": "assistant", "sessionId": "alpha", "timestamp": "2026-12-06T10:00:01Z",
                          "message": {"model": "m", "content": [{"type": "text", "text": "hi"}],
                                      "usage": {"input_tokens": u64::MAX, "cache_read_input_tokens": u64::MAX, "cache_creation_input_tokens": u64::MAX}}});
        let cost = json!({"type": "cost-state", "totalCostUSD": f64::MAX});
        f.claude("alpha", &[prompt("alpha", "Go"), huge, cost.clone()], 0);
        f.claude("beta", &[prompt("beta", "Go"), cost], 0);
        for since in [0, SINCE, i64::MAX as u64, u64::MAX] {
            let doc = collect(&f.roots(), since, SystemTime::now(), None);
            if since > 0 {
                assert_eq!(session(&doc, "alpha")["context_tokens"], u64::MAX);
                let total = doc["summary"]["cost_today_usd"].as_f64();
                assert!(total.is_some_and(|t| t.is_finite() && t == MAX_COST), "{total:?}");
            }
        }
        assert!(Reader::new(Some(u64::MAX)).describe().contains("d"));
        // Two costs of -f64::MAX are skipped: the total is 0, not null.
        let f = Fixture::new("odd-negative");
        let owed = json!({"type": "cost-state", "totalCostUSD": -f64::MAX});
        f.claude("alpha", &[prompt("alpha", "Go"), owed.clone()], 0);
        f.claude("beta", &[prompt("beta", "Go"), owed], 0);
        let doc = collect(&f.roots(), SINCE, SystemTime::now(), None);
        assert_eq!(doc["summary"]["cost_today_usd"].as_f64(), Some(0.0));
    }

    #[test]
    fn a_title_entry_beats_the_first_prompt() {
        let f = Fixture::new("title");
        let t = json!({"type": "custom-title", "sessionId": "alpha", "customTitle": "Parser speed-up"});
        f.claude("alpha", &[prompt("alpha", "<command-name>/clear</command-name>"), prompt("alpha", "Make it\nfaster"), reply("alpha"), t], 60);
        assert_eq!(session(&f.doc(), "alpha")["title"], "Parser speed-up");
        let g = Fixture::new("title2");
        g.claude("alpha", &[prompt("alpha", "<command-name>/clear</command-name>"), prompt("alpha", "Make it\nfaster"), reply("alpha")], 60);
        assert_eq!(session(&g.doc(), "alpha")["title"], "Make it faster");
    }

    #[test]
    fn codex_fixtures_read_as_each_state() {
        let f = Fixture::new("codex");
        let meta = |id: &str| json!({"type": "session_meta", "payload": {"id": id, "cwd": format!("/work/{id}")}});
        let ctx = |id: &str| json!({"type": "turn_context", "payload": {"cwd": format!("/work/{id}"), "model": "codex-test"}});
        let ev = |t: &str| json!({"type": "event_msg", "payload": {"type": t}});
        let user = json!({"type": "response_item", "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Fix the flaky test"}]}});
        let call = json!({"type": "response_item", "timestamp": "2026-12-06T10:00:01Z", "payload": {"type": "function_call", "name": "shell", "call_id": "c1", "arguments": "{\"command\":[\"npm\",\"test\"]}"}});
        let out = json!({"type": "response_item", "payload": {"type": "function_call_output", "call_id": "c1", "output": "ok"}});
        f.codex("one", &[meta("one"), user.clone(), ctx("one"), ev("task_started"), call.clone(), out.clone(), ev("task_complete")], 120);
        f.codex("two", &[meta("two"), user.clone(), ctx("two"), ev("task_started"), call.clone(), ev("exec_approval_request")], 20);
        f.codex("three", &[meta("three"), user.clone(), ctx("three"), ev("task_started"), call.clone()], 3);
        // An approval asked for c1 holds while an unrelated call c2 finishes.
        let ask = json!({"type": "event_msg", "payload": {"type": "exec_approval_request", "call_id": "c1"}});
        let call2 = json!({"type": "response_item", "payload": {"type": "function_call", "name": "shell", "call_id": "c2", "arguments": "{}"}});
        let out2 = json!({"type": "response_item", "payload": {"type": "function_call_output", "call_id": "c2", "output": "ok"}});
        f.codex("four", &[meta("four"), user.clone(), ctx("four"), ev("task_started"), call.clone(), ask.clone(), call2, out2], 5);
        // Its own result answers it.
        f.codex("five", &[meta("five"), user, ctx("five"), ev("task_started"), call, ask, out], 5);
        let doc = f.doc();
        let one = session(&doc, "one");
        assert_eq!((one["state"].as_str(), one["tool"].as_str(), one["model"].as_str()), (Some("waiting for you"), Some("Codex"), Some("codex-test")));
        assert_eq!(one["title"], "Fix the flaky test");
        assert_eq!(one["last_tool"], "shell");
        assert_eq!((session(&doc, "two")["shown"].as_str(), session(&doc, "two")["guess"].as_bool()), (Some("▲ needs you"), Some(false)));
        assert_eq!(session(&doc, "three")["state"], "working");
        assert_eq!((session(&doc, "four")["shown"].as_str(), session(&doc, "four")["guess"].as_bool()), (Some("▲ needs you"), Some(false)));
        assert_eq!(session(&doc, "five")["state"], "working");
    }

    #[test]
    fn a_malformed_line_is_skipped() {
        let f = Fixture::new("bad");
        let path = f.claude("alpha", &[prompt("alpha", "Ship it"), reply("alpha")], 0);
        let good = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("{{not json\n{good}\u{0}\u{0}garbage\n")).unwrap();
        touch(&path, 60);
        let doc = f.doc();
        assert_eq!(session(&doc, "alpha")["state"], "waiting for you");
        assert_eq!(session(&doc, "alpha")["title"], "Ship it");
    }

    #[test]
    fn a_huge_file_is_read_in_bounded_time() {
        let f = Fixture::new("huge");
        let path = f.claude("alpha", &[], 0);
        // 4 GB of holes, then a real last turn: only the ends are read.
        let mut file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_len(4 << 30).unwrap();
        file.seek(SeekFrom::End(0)).unwrap();
        use std::io::Write;
        writeln!(file, "\n{}\n{}", prompt("alpha", "Big one"), reply("alpha")).unwrap();
        drop(file);
        touch(&path, 60);
        let start = Instant::now();
        let doc = f.doc();
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
        assert_eq!(session(&doc, "alpha")["state"], "waiting for you");
    }

    #[test]
    fn a_fresh_rollout_under_old_folders_is_found() {
        let f = Fixture::new("olddirs");
        let meta = json!({"type": "session_meta", "payload": {"id": "fresh", "cwd": "/work/fresh"}});
        f.codex("fresh", &[meta], 90);
        // Year, month and day folders last changed days ago, as on a real machine.
        for rel in [".codex/sessions/2026", ".codex/sessions/2026/12", ".codex/sessions/2026/12/06"] {
            std::fs::File::open(f.dir.join(rel)).unwrap().set_modified(SystemTime::now() - Duration::from_secs(5 * 86_400)).unwrap();
        }
        assert_eq!(session(&f.doc(), "fresh")["tool"], "Codex");
    }

    #[test]
    fn no_sessions_gives_the_empty_state() {
        let f = Fixture::new("empty");
        let doc = f.doc();
        assert_eq!(doc["sessions"], json!([]));
        let note = doc["note"].as_str().unwrap();
        assert!(note.contains("No Claude Code or Codex sessions"), "{note}");
        assert!(note.contains("~/.claude/projects") && note.contains("~/.codex/sessions"), "{note}");
        assert!(note.contains("faceplate agents --demo"), "{note}");
    }

    #[test]
    fn old_sessions_and_strays_are_left_out() {
        let f = Fixture::new("old");
        f.claude("alpha", &[prompt("alpha", "Old")], 3 * 86_400);
        f.write(".claude/projects/-work-beta/notes.txt", &[prompt("beta", "Not a session")], 0);
        f.write(".claude/projects/-work-gamma/agent-1.jsonl", &[prompt("gamma", "A subagent")], 0);
        assert_eq!(f.doc()["sessions"], json!([]));
        let wide = collect(&f.roots(), 7 * 86_400, SystemTime::now(), None);
        assert_eq!(wide["sessions"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn the_config_folders_come_from_the_environment() {
        let r = Roots::new(Some("/h".into()), None, None);
        assert_eq!((r.claude.as_path(), r.codex.as_path()), (Path::new("/h/.claude/projects"), Path::new("/h/.codex")));
        let r = Roots::new(Some("/h".into()), Some("/c".into()), Some("/x".into()));
        assert_eq!((r.claude.as_path(), r.codex.as_path()), (Path::new("/c/projects"), Path::new("/x")));
        // An override is read, and HOME's folders are not.
        let f = Fixture::new("env");
        f.claude("home", &[prompt("home", "In HOME")], 0);
        f.write("alt/projects/-work-alt/alt.jsonl", &[prompt("alt", "In CLAUDE_CONFIG_DIR")], 0);
        let roots = Roots::new(Some(f.dir.clone()), Some(f.dir.join("alt")), None);
        let doc = collect(&roots, SINCE, SystemTime::now(), None);
        let projects: Vec<&str> = doc["sessions"].as_array().unwrap().iter().filter_map(|s| s["project"].as_str()).collect();
        assert_eq!(projects, ["alt"]);
    }

    #[test]
    fn a_spec_cannot_point_the_source_at_another_folder() {
        let parse = |src: &str| Dashboard::parse(&format!("title = \"t\"\n[[source]]\nid = \"a\"\n{src}\n"));
        assert!(parse("builtin = \"agents\"\nsince = \"3d\"").is_ok());
        for bad in [
            "builtin = \"agents\"\nfile = \"/etc/hosts\"",
            "builtin = \"agents\"\nexec = [\"cat\", \"/etc/hosts\"]",
            "builtin = \"agents\"\npath = \"/tmp\"",
            "builtin = \"agents\"\nargs = { dir = \"/tmp\" }",
            "builtin = \"files\"",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn rex_panes_decide_the_state_where_they_match() {
        let f = Fixture::new("rex");
        f.claude("alpha", &[prompt("alpha", "Go"), reply("alpha")], 60);
        f.claude("beta", &[prompt("beta", "Go"), reply("beta")], 60);
        let pane = Pane { tool: Tool::Claude, cwd: "/work/alpha".into(), state: "blocked".into() };
        let doc = collect(&f.roots(), SINCE, SystemTime::now(), Some(&[pane]));
        assert_eq!((session(&doc, "alpha")["state"].as_str(), session(&doc, "alpha")["signal"].as_str()), (Some("needs you"), Some("rex")));
        assert_eq!((session(&doc, "beta")["state"].as_str(), session(&doc, "beta")["signal"].as_str()), (Some("waiting for you"), Some("file")));
        let doc = json!({"blocks": [{"block_id": "b1", "app": "claude-code", "program": "claude", "state": "working"}, {"block_id": "b2", "app": "", "program": "zsh", "state": "idle"}]});
        let cwds = HashMap::from([("b1".to_string(), "/w".to_string()), ("b2".to_string(), "/w".to_string())]);
        let found = panes(&doc, &cwds);
        assert_eq!((found.len(), found[0].cwd.as_str()), (1, "/w"));
    }

    #[test]
    fn json_gives_each_session_and_a_summary() {
        use crate::dash::ui::{Dash, Fetched};
        let f = Fixture::new("json");
        f.claude("alpha", &[prompt("alpha", "Go"), reply("alpha")], 60);
        let board = Dashboard::parse(SPEC).unwrap();
        let doc = f.doc();
        let mut d = Dash::new(board, crate::theme::Palette::preset(crate::theme::Preset::Terminal), vec![]);
        let result = json!({"content": [{"type": "text", "text": doc.to_string()}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
        let out = dash::json_view(&d);
        assert_eq!(out["agents"]["sessions"][0]["project"], "alpha");
        assert_eq!(out["agents"]["summary"]["waiting"], 1);
        let panel = |t: &str| out["panels"].as_array().unwrap().iter().find(|p| p["title"] == t).cloned().unwrap();
        assert_eq!(panel("Waiting for you")["data"]["value"], 1);
        assert!(panel("Sessions")["error"].is_null(), "{out:#}");
        assert!(panel("Recent tool calls")["error"].is_null(), "{out:#}");
        let text = dash::print(&d, 120);
        assert!(text.contains("● waiting for you") && text.contains("alpha"), "{text}");
    }

    #[test]
    fn an_inconclusive_file_is_not_a_waiting_turn() {
        let f = Fixture::new("no-turn");
        f.codex("blank", &[], 110);
        f.codex("info", &[json!({"type":"session_meta","payload":{"id":"info","cwd":"/work/info"}})], 110);
        f.claude("title", &[json!({"type":"custom-title","sessionId":"title","customTitle":"work"})], 110);
        let cut = f.claude("cut", &[], 110);
        std::fs::write(&cut, b"{\"type\":").unwrap();
        touch(&cut, 110);
        for view in [View::Inbox, View::RedactedInbox] {
            let doc = collect_view(&f.roots(), SINCE, SystemTime::now(), None, view, CAP);
            assert_eq!(doc["inbox"], json!([]));
            assert_eq!(doc["coverage"]["scanned"], 4);
            assert_eq!(doc["coverage"]["unknown"], 4);
            assert!(doc["note"].as_str().unwrap().contains('4'));
        }
    }

    #[test]
    fn a_recognised_rex_state_can_supply_missing_turn_evidence() {
        let f = Fixture::new("unknown-rex");
        f.codex("info", &[json!({"type":"session_meta","payload":{"id":"info","cwd":"/work/info"}})], 110);
        assert_eq!(session(&f.doc(), "info")["state"], "waiting for you");
        for view in [View::Inbox, View::RedactedInbox] {
            let read = |state: &str| {
                let pane = Pane { tool: Tool::Codex, cwd: "/work/info".into(), state: state.into() };
                collect_view(&f.roots(), SINCE, SystemTime::now(), Some(&[pane]), view, CAP)
            };
            for (state, priority) in [("blocked", "needs_you"), ("done", "waiting")] {
                let doc = read(state);
                assert_eq!(doc["coverage"]["unknown"], 0);
                assert_eq!(doc["inbox"][0]["signal"], "rex");
                assert_eq!(doc["inbox"][0]["priority"], priority);
            }
            for (state, unknown) in [("working", 0), ("unrecognised", 1)] {
                let doc = read(state);
                assert_eq!(doc["inbox"], json!([]));
                assert_eq!(doc["coverage"]["unknown"], unknown);
            }
        }
    }

    #[test]
    fn newest_qualifying_question_keeps_its_own_reason() {
        let f = Fixture::new("two-questions");
        let now = SystemTime::try_from("2026-12-17T12:00:10Z".parse::<jiff::Timestamp>().unwrap()).unwrap();
        let read = |stamp: Option<&str>, quiet: u64, answers: &[&str]| {
            let mut a = vec![prompt("a", "Test"), tool("a", "old", "ExitPlanMode"), tool("a", "new", "AskUserQuestion")];
            let mut c = vec![
                json!({"type": "session_meta", "payload": {"id": "c", "cwd": "/work/c"}}),
                json!({"type": "response_item", "timestamp": "2026-12-17T12:00:00Z",
                       "payload": {"type": "function_call", "name": "request_user_input", "call_id": "old"}}),
                json!({"type": "response_item", "payload": {"type": "function_call", "name": "request_user_input_async", "call_id": "new"}}),
            ];
            a[2].as_object_mut().unwrap().remove("timestamp");
            if let Some(t) = stamp {
                a[2]["timestamp"] = json!(t);
                c[2]["timestamp"] = json!(t);
            }
            for id in answers {
                a.push(result("a", id));
                c.push(json!({"type": "response_item", "payload": {"type": "function_call_output", "call_id": id}}));
            }
            for path in [f.claude("a", &a, 0), f.codex("c", &c, 0)] {
                std::fs::File::open(path).unwrap().set_modified(now - Duration::from_secs(quiet)).unwrap();
            }
            let doc = collect_view(&f.roots(), SINCE, now, None, View::Inbox, CAP);
            doc["inbox"].as_array().unwrap().iter().map(|row| s(&row["reason"]).to_owned()).collect::<Vec<_>>()
        };
        let old = ["Plan review requested", "Question pending"];
        let new = ["Question pending", "Question pending"];
        for stamp in [Some("2026-12-17T12:00:07Z"), None, Some("bad"), Some("2026-12-17T12:01:00Z")] {
            assert_eq!(read(stamp, 0, &[]), old, "{stamp:?}");
            assert_eq!(read(stamp, 0, &["new"]), old);
            assert!(read(stamp, 0, &["old"]).is_empty());
            assert_eq!(read(stamp, 4, &[]), new);
        }
        let ready = Some("2026-12-17T12:00:06.999Z");
        assert_eq!(read(ready, 0, &[]), new);
        assert_eq!(read(ready, 0, &["old"]), new);
        assert_eq!(read(ready, 0, &["new"]), old);
        assert!(read(ready, 0, &["old", "new"]).is_empty());
    }

    #[test]
    fn only_the_open_question_supplies_its_timestamp() {
        let f = Fixture::new("busy-question");
        let now = SystemTime::try_from("2026-12-17T12:00:10Z".parse::<jiff::Timestamp>().unwrap()).unwrap();
        let codex_call = |id: &str, name: &str| json!({
            "type": "response_item", "timestamp": "2026-12-17T12:00:00Z",
            "payload": {"type": "function_call", "call_id": id, "name": name}
        });
        let read = |stamp: Option<&str>, quiet: u64| {
            let mut a = tool("a", "new", "AskUserQuestion");
            let mut c = codex_call("new", "request_user_input");
            for call in [&mut a, &mut c] {
                if let Some(t) = stamp {
                    call["timestamp"] = json!(t);
                } else {
                    call.as_object_mut().unwrap().remove("timestamp");
                }
            }
            let claude = f.claude("a", &[
                prompt("a", "Test"), tool("a", "old", "AskUserQuestion"), result("a", "old"),
                a, tool("a", "parallel", "Bash"), json!({"type": "progress"}),
            ], 0);
            let codex = f.codex("c", &[
                json!({"type": "session_meta", "payload": {"id": "c", "cwd": "/work/c"}}),
                codex_call("old", "request_user_input"),
                json!({"type": "response_item", "payload": {"type": "function_call_output", "call_id": "old"}}),
                c, codex_call("parallel", "exec_command"), json!({"type":"event_msg","payload":{"type":"token_count"}}),
            ], 0);
            for path in [claude, codex] {
                std::fs::File::open(path).unwrap().set_modified(now - Duration::from_secs(quiet)).unwrap();
            }
            collect_view(&f.roots(), SINCE, now, None, View::Inbox, CAP)["inbox"].clone()
        };
        for stamp in [None, Some("invalid"), Some("2026-12-17T12:00:15Z"), Some("2026-12-17T12:00:07Z")] {
            assert_eq!(read(stamp, 0), json!([]), "{stamp:?}");
            assert_eq!(read(stamp, 4).as_array().unwrap().len(), 2, "{stamp:?}");
        }
        let rows = read(Some("2026-12-17T12:00:06.999Z"), 0);
        assert_eq!(rows.as_array().unwrap().len(), 2);
        for row in rows.as_array().unwrap() {
            assert_eq!(row["reason"], "Question pending");
            assert_eq!(row["active_at"], epoch(now));
            assert_eq!(row["age"], "0s");
            assert_eq!(row["guess"], false);
        }
        let panes = [("a", Tool::Claude), ("c", Tool::Codex)].map(|(id, tool)| Pane {
            tool, cwd: format!("/work/{id}"), state: "working".into(),
        });
        assert_eq!(collect_view(&f.roots(), SINCE, now, Some(&panes), View::Inbox, CAP)["inbox"], json!([]));
    }

    #[test]
    fn a_skewed_question_clock_catching_up_cannot_hide_a_quiet_question() {
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
        let asked_at = modified + Duration::from_secs(5);
        let turn = Turn::Tool { name: "AskUserQuestion".into(), approval: false, asked_at: Some(asked_at) };
        for quiet in 4..=9 {
            let now = modified + Duration::from_secs(quiet);
            assert_eq!(classify(&turn, secs(quiet), false, now), State::NeedsYou, "{quiet}");
        }
    }

    #[test]
    fn inbox_keeps_a_question_visible_while_another_call_runs() {
        let f = Fixture::new("inbox-parallel");
        let mut lines = vec![
            prompt("alpha", "A sample task"),
            tool("alpha", "ask", "AskUserQuestion"),
            tool("alpha", "run", "Bash"),
        ];
        f.claude("alpha", &lines, 20);
        let read = || collect_view(&f.roots(), SINCE, SystemTime::now(), None, View::Inbox, CAP);
        assert_eq!(read()["inbox"][0]["reason"], "Question pending");
        lines.push(result("alpha", "ask"));
        f.claude("alpha", &lines, 20);
        assert_eq!(read()["inbox"], json!([]));
    }

    #[test]
    fn claude_plan_review_survives_an_unrelated_result() {
        let f = Fixture::new("claude-plan");
        let base = [prompt("alpha", "Plan"), tool("alpha", "ask", "ExitPlanMode"), tool("alpha", "run", "Task")];
        let read = |extra: &[Value]| {
            f.claude("alpha", &[&base[..], extra].concat(), 90);
            collect_view(&f.roots(), SINCE, SystemTime::now(), None, View::Inbox, CAP)["inbox"].clone()
        };
        assert_eq!(read(&[])[0]["reason"], "Plan review requested");
        assert_eq!(session(&f.doc(), "alpha")["last_tool"], "Task");
        assert_eq!(read(&[result("alpha", "run")])[0]["reason"], "Plan review requested");
        assert_eq!(read(&[result("alpha", "ask")]), json!([]));
        assert_eq!(read(&[reply("alpha")])[0]["priority"], "waiting");
        assert_eq!(read(&[prompt("alpha", "[Request interrupted by user]")])[0]["priority"], "waiting");
    }

    #[test]
    fn codex_questions_and_approvals_follow_their_own_calls() {
        let f = Fixture::new("codex-questions");
        let call = |id: &str, name: &str| json!({"type": "response_item", "payload": {"type": "function_call", "call_id": id, "name": name}});
        let out = |id: &str| json!({"type": "response_item", "payload": {"type": "function_call_output", "call_id": id, "output": "ok"}});
        let event = |kind: &str| json!({"type": "event_msg", "payload": {"type": kind}});
        let approval = json!({"type": "event_msg", "payload": {"type": "exec_approval_request", "call_id": "run"}});
        for name in ["request_user_input", "request_user_input_async"] {
            let base = [
                json!({"type": "session_meta", "payload": {"id": "alpha", "cwd": "/work/alpha"}}),
                event("task_started"), call("ask", name), call("run", "exec_command"),
            ];
            let read = |extra: &[Value]| {
                f.codex("alpha", &[&base[..], extra].concat(), 20);
                collect_view(&f.roots(), SINCE, SystemTime::now(), None, View::Inbox, CAP)["inbox"].clone()
            };
            assert_eq!(read(&[])[0]["reason"], "Question pending");
            let doc = f.doc();
            let row = session(&doc, "alpha");
            assert_eq!(row["state"], "needs you");
            assert_eq!(row["guess"], false);
            assert_eq!(row["last_tool"], "exec_command");
            assert_eq!(read(&[out("ask")]), json!([]));
            assert_eq!(read(std::slice::from_ref(&approval))[0]["reason"], "Approval requested");
            assert_eq!(read(&[approval.clone(), out("run")])[0]["reason"], "Question pending");
            assert_eq!(read(&[out("run"), out("ask")]), json!([]));
            for end in ["turn_aborted", "task_complete"] {
                assert_eq!(read(&[approval.clone(), event(end)])[0]["priority"], "waiting");
            }
        }
    }

    #[test]
    fn inbox_access_requires_the_embedded_reader() {
        for demo in [false, true] {
            let board = stock_board(None, demo, View::Inbox, CAP).unwrap();
            assert!(stock(&board));
            let mut copy = Dashboard::parse(include_str!("agents-inbox.toml")).unwrap();
            copy.spec = board.spec;
            assert!(!stock(&copy));
        }
        let reader = Reader { since: SINCE, limit: CAP, demo: true, view: View::Inbox };
        assert_eq!(reader.doc(|| panic!("demo read HOME"))["inbox"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn inbox_orders_evidence_and_omits_session_details() {
        let f = Fixture::new("inbox");
        for (id, name, age) in [("guess", "Bash", 300), ("ask", "AskUserQuestion", 15), ("plan", "ExitPlanMode", 90)] {
            f.claude(id, &[prompt(id, "private"), tool(id, "call", name)], age);
        }
        for (id, age) in [("waiting", 500), ("rex", 30), ("idle", 2000), ("working", 0)] {
            f.claude(id, &[prompt(id, "private"), reply(id)], age);
        }
        let pane = Pane { tool: Tool::Claude, cwd: "/work/rex".into(), state: "error".into() };
        let doc = collect_view(&f.roots(), SINCE, SystemTime::now(), Some(&[pane]), View::Inbox, CAP);
        let rows = doc["inbox"].as_array().unwrap();
        assert_eq!(rows.iter().map(|r| s(&r["id"])).collect::<Vec<_>>(), ["plan", "rex", "ask", "guess", "waiting"]);
        assert_eq!(rows[1]["reason"], "Rex reports error");
        assert_eq!(rows[2]["reason"], "Question pending");
        assert_eq!(rows[3]["priority"], "possible");
        assert_eq!(rows[3]["guess"], true);
        for secret in ["private", "cargo test", "feat/x", "/work/", "looked_in", "calls", "title"] {
            assert!(!doc.to_string().contains(secret));
        }
    }

    #[test]
    fn demo_never_reads_home() {
        let r = Reader { since: SINCE, limit: CAP, demo: true, view: View::Sessions };
        let doc = r.doc(|| panic!("--demo asked for the session folders"));
        assert_eq!(doc["sessions"].as_array().unwrap().len(), 7);
        assert_eq!(doc["looked_in"], json!([]));
        // The pain first: one needs you, on top; one waits on your reply; the rest work.
        let s = &doc["summary"];
        assert_eq!((s["needs_you"].as_u64(), s["waiting"].as_u64(), s["working"].as_u64()), (Some(1), Some(1), Some(5)));
        assert_eq!(doc["sessions"][0]["state"], "needs you");
        // It moves while the states hold still.
        assert_ne!(demo(1_000_000)["calls"], demo(1_000_010)["calls"]);
    }

    #[test]
    fn the_board_draws_with_and_without_sessions() {
        use crate::dash::ui::{Dash, Fetched};
        for doc in [demo(1_796_500_000), Fixture::new("draw").doc()] {
            let mut d = Dash::new(Dashboard::parse(SPEC).unwrap(), crate::theme::Palette::preset(crate::theme::Preset::Terminal), vec![]);
            let result = json!({"content": [{"type": "text", "text": doc.to_string()}]});
            d.set_fetched(0, Fetched { at: crate::views::now(), result });
            for w in [40, 100, 160] {
                dash::print(&d, w);
            }
        }
    }
}
