//! Panels people and agents both read and act on: agents, tasks, jobprogress,
//! log, feed, kanban, approvals, alert, clock, checks, inspect, diffstat and
//! thread. Each reads rows from its source (`items`, or the first array in the
//! result) and each row's parts by role (`fields`, with defaults that match
//! common keys). Pure; `ui::agents` draws them.

use anyhow::{Result, bail};
use jiff::{Timestamp, tz::TimeZone};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

use super::mapping::{Expr, NumFmt, display, to_number};
use super::spec::{Kind, PanelSpec, Size};

impl Kind {
    /// The kinds this module evaluates and `ui::agents` draws.
    pub fn is_collab(self) -> bool {
        matches!(
            self,
            Kind::Agents
                | Kind::Tasks
                | Kind::JobProgress
                | Kind::Log
                | Kind::Feed
                | Kind::Kanban
                | Kind::Approvals
                | Kind::Alert
                | Kind::Clock
                | Kind::Checks
                | Kind::Inspect
                | Kind::DiffStat
                | Kind::Thread
                | Kind::Needs
                | Kind::Calls
                | Kind::Quota
                | Kind::Diff
        )
    }
}

pub fn default_size(kind: Kind) -> Size {
    match kind {
        Kind::Alert | Kind::Agents | Kind::Kanban | Kind::Diff => Size::Full,
        Kind::Clock | Kind::Quota => Size::Medium,
        _ => Size::Large,
    }
}

const DIFF_FIELDS: [&str; 3] = ["diff", "patch", "text"];

/// Each kind's roles and the paths tried, in order, when `fields` leaves one out.
fn roles(kind: Kind) -> &'static [(&'static str, &'static str)] {
    match kind {
        Kind::Agents => &[
            ("label", "label ?? name ?? title ?? id"),
            ("state", "state ?? status"),
            ("since", "since ?? updated_at ?? started_at ?? started"),
            ("last", "msg ?? last ?? message ?? last_line ?? title"),
        ],
        Kind::Tasks => &[
            ("title", "title ?? name ?? text ?? task"),
            ("done", "done ?? completed ?? checked"),
            ("status", "status ?? state"),
            ("owner", "owner ?? assignee ?? who"),
        ],
        Kind::JobProgress => &[
            ("name", "name ?? title ?? step"),
            ("state", "state ?? status"),
            ("started", "started ?? started_at ?? start"),
            ("ended", "ended ?? finished ?? finished_at ?? end"),
            ("secs", "secs ?? seconds ?? duration ?? elapsed"),
            ("expected", "expected ?? estimate"),
        ],
        Kind::Log => &[
            ("time", "time ?? ts ?? timestamp ?? at"),
            ("level", "level ?? severity ?? lvl"),
            ("text", "msg ?? message ?? text ?? line"),
        ],
        Kind::Feed => &[
            ("at", "at ?? time ?? ts ?? timestamp ?? date ?? created_at"),
            ("who", "who ?? actor ?? user ?? author ?? by"),
            ("what", "what ?? text ?? message ?? action ?? title ?? event"),
        ],
        Kind::Kanban => &[
            ("status", "status ?? state ?? lane ?? column"),
            ("title", "title ?? name ?? text"),
            ("owner", "owner ?? assignee ?? who"),
        ],
        Kind::Approvals => &[
            ("what", "what ?? title ?? request ?? action ?? summary"),
            ("who", "who ?? by ?? requester ?? agent ?? from"),
            ("risk", "risk ?? severity ?? level"),
            ("at", "at ?? asked ?? time ?? created_at ?? since"),
            ("status", "status ?? state"),
        ],
        Kind::Alert => &[
            ("severity", "severity ?? level ?? status"),
            ("message", "message ?? msg ?? text ?? title ?? what"),
            ("since", "since ?? at ?? started ?? time"),
        ],
        Kind::Clock => &[("until", "until"), ("since", "since")],
        Kind::Checks => &[
            ("name", "name ?? check ?? service ?? id ?? title"),
            ("status", "status ?? state ?? up ?? ok"),
            ("latency", "latency_ms ?? latency ?? ms ?? duration"),
            ("last", "last ?? checked ?? checked_at ?? at ?? since"),
        ],
        Kind::DiffStat => &[
            ("path", "path ?? file ?? filename ?? name"),
            ("added", "added ?? additions ?? insertions ?? plus"),
            ("removed", "removed ?? deletions ?? minus"),
        ],
        Kind::Thread => &[
            ("who", "who ?? from ?? author ?? sender ?? role ?? user"),
            ("text", "text ?? message ?? content ?? body ?? msg"),
            ("at", "at ?? time ?? ts ?? created_at"),
        ],
        Kind::Needs => &[
            ("label", "label ?? name ?? title ?? id"),
            ("state", "state ?? status"),
            ("since", "since ?? updated_at ?? started_at ?? started"),
            ("question", "question ?? msg ?? last ?? message ?? last_line ?? title"),
            ("where", "where ?? window ?? place ?? host"),
        ],
        Kind::Calls => &[
            ("call", "command ?? cmd ?? call ?? tool ?? name ?? toolName"),
            ("verb", "verb ?? action"),
            ("status", "exit ?? exit_code ?? code ?? status ?? state"),
            ("secs", "duration ?? secs ?? seconds ?? took ?? elapsed"),
            ("output", "output ?? stdout ?? result ?? tail ?? text ?? errorText ?? error"),
            // A tool call's arguments: with one, a call draws as a tool call.
            ("input", "input ?? args ?? arguments ?? parameters"),
            ("at", "at ?? time ?? started ?? ts"),
        ],
        Kind::Quota => &[
            ("name", "name ?? label ?? title ?? metric"),
            ("used", "used ?? value ?? spent ?? current ?? count"),
            ("limit", "limit ?? max ?? budget ?? quota ?? total ?? capacity"),
            ("unit", "unit ?? units"),
            ("resets", "resets ?? reset_at ?? resets_at ?? reset"),
        ],
        _ => &[],
    }
}

// ---------------------------------------------------------------------------
// The compiled spec
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Config {
    pub items: Option<Expr>,
    pub fields: BTreeMap<&'static str, Expr>,
    pub lanes: Vec<String>,
    pub zones: Vec<Zone>,
    pub until: Option<i64>,
    pub since: Option<i64>,
    pub wrap: bool,
    /// A calls panel that names `fields.input`: the tool_calls variant.
    pub tool_calls: bool,
}

#[derive(Debug, Clone)]
pub struct Zone {
    pub label: String,
    pub tz: TimeZone,
}

/// "local", "UTC" or an IANA name ("America/New_York" shows as "New York").
pub fn zone(name: &str) -> Result<Zone> {
    let tz = match name {
        "local" => local(),
        "UTC" | "utc" => TimeZone::UTC,
        n => TimeZone::get(n).map_err(|e| anyhow::anyhow!("unknown time zone {n:?}: {e}"))?,
    };
    let label = name.rsplit('/').next().unwrap_or(name).replace('_', " ");
    Ok(Zone { label, tz })
}

pub fn compile(p: &PanelSpec) -> Result<Config> {
    let known = roles(p.kind);
    let mut fields = BTreeMap::new();
    for (role, default) in known {
        let src = p
            .fields
            .get(*role)
            .map(String::as_str)
            .unwrap_or(default);
        fields.insert(*role, Expr::parse(src)?);
    }
    if let Some(bad) = p.fields.keys().find(|k| !known.iter().any(|(r, _)| r == k)) {
        let names: Vec<&str> = known.iter().map(|(r, _)| *r).collect();
        bail!(
            "fields: {bad:?} is not a role of a {:?} panel (roles: {})",
            p.kind,
            if names.is_empty() {
                "none".into()
            } else {
                names.join(", ")
            }
        );
    }
    let time = |what: &str, s: &Option<String>| -> Result<Option<i64>> {
        s.as_deref()
            .map(|t| {
                epoch(&Value::String(t.into()))
                    .ok_or_else(|| anyhow::anyhow!("{what}: {t:?} is not a time (2026-12-07T09:00)"))
            })
            .transpose()
    };
    let zones = p
        .zones
        .iter()
        .map(|z| zone(z))
        .collect::<Result<Vec<_>>>()?;
    if p.kind != Kind::Clock && (!p.zones.is_empty() || p.until.is_some() || p.since.is_some()) {
        bail!("zones, until and since are for clock panels");
    }
    if p.kind != Kind::Kanban && !p.lanes.is_empty() {
        bail!("lanes are for kanban panels");
    }
    Ok(Config {
        items: p.items.as_deref().map(Expr::parse).transpose()?,
        fields,
        lanes: p.lanes.clone(),
        zones,
        until: time("until", &p.until)?,
        since: time("since", &p.since)?,
        wrap: p.wrap.unwrap_or(false),
        tool_calls: p.kind == Kind::Calls && p.fields.contains_key("input"),
    })
}

// ---------------------------------------------------------------------------
// Words, states and times
// ---------------------------------------------------------------------------

/// What an agent, task, step or check is doing, drawn as a glyph plus the
/// source's own word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Error,
    Blocked,
    Working,
    Todo,
    Idle,
    Done,
    Unknown,
}

impl State {
    /// Rex's program status words (OSC 7501), plus `todo` for plans.
    pub fn word(self) -> &'static str {
        match self {
            State::Error => "error",
            State::Blocked => "blocked",
            State::Working => "working",
            State::Todo => "todo",
            State::Idle => "idle",
            State::Done => "done",
            State::Unknown => "unknown",
        }
    }
}

pub fn state(word: &str) -> State {
    match word
        .trim()
        .to_lowercase()
        .replace([' ', '-'], "_")
        .as_str()
    {
        "working" | "running" | "busy" | "active" | "in_progress" | "doing" | "started"
        | "thinking" | "progress" | "wip" => State::Working,
        // GitHub's neutral conclusions: neither passed nor failed.
        "idle" | "waiting" | "ready" | "paused" | "sleeping" | "standby" | "cancelled" | "canceled"
        | "skipped" | "neutral" | "stale" => State::Idle,
        "blocked" | "needs_input" | "attention" | "waiting_for_input" | "stuck" | "degraded"
        | "warn" | "warning" | "slow" | "review" | "question" | "action_required"
        | "approval_requested" => State::Blocked,
        // The AI SDK's tool call states.
        "input_streaming" | "input_available" | "approval_responded" => State::Working,
        "output_available" => State::Done,
        "output_error" => State::Error,
        "output_denied" | "denied" => State::Idle,
        "error" | "failed" | "fail" | "failure" | "crashed" | "down" | "critical" | "dead"
        | "timeout" | "timed_out" | "startup_failure" | "unhealthy" | "false" => State::Error,
        "done" | "complete" | "completed" | "success" | "succeeded" | "finished" | "passed"
        | "pass" | "ok" | "up" | "healthy" | "merged" | "approved" | "true" | "x" => State::Done,
        "todo" | "open" | "pending" | "queued" | "new" | "not_started" | "backlog" | "" => {
            State::Todo
        }
        _ => State::Unknown,
    }
}

/// A count with its noun in the singular or plural: "1 event", "1,204 lines".
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", super::mapping::fmt_num(n as f64, &NumFmt::default()), if n == 1 { one } else { many })
}

/// The machine's zone; UTC in tests, so captures match on every machine.
pub fn local() -> TimeZone {
    if cfg!(test) { TimeZone::UTC } else { TimeZone::system() }
}

/// Severity of an alert, log line or request, most severe first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Critical,
    Error,
    Warning,
    Info,
    Debug,
    Ok,
    None,
}

pub fn level(word: &str) -> Level {
    match word.trim().to_lowercase().as_str() {
        "critical" | "crit" | "fatal" | "panic" | "emergency" | "emerg" | "alert" | "sev1"
        | "p0" => Level::Critical,
        "error" | "err" | "high" | "severe" | "sev2" | "p1" | "down" | "failed" => Level::Error,
        "warning" | "warn" | "medium" | "med" | "moderate" | "sev3" | "p2" | "degraded" => {
            Level::Warning
        }
        "info" | "information" | "notice" | "low" | "sev4" | "p3" => Level::Info,
        "debug" | "trace" | "verbose" => Level::Debug,
        "ok" | "resolved" | "clear" | "healthy" | "up" | "none" | "safe" => Level::Ok,
        _ => Level::None,
    }
}

/// Unix milliseconds from epoch seconds or milliseconds, RFC 3339, or a
/// civil date-time without an offset (read in the local time zone): the
/// millisecond a time falls in.
pub fn epoch_ms(v: &Value) -> Option<i64> {
    epoch_ns(v).and_then(|ns| i64::try_from(ns.div_euclid(1_000_000)).ok())
}

/// `epoch_ms` to the nanosecond, the precision a time was written in.
pub fn epoch_ns(v: &Value) -> Option<i128> {
    match v {
        Value::Number(n) => {
            let n = n.as_f64()?;
            // Whole milliseconds, then what is left below one: a product
            // in nanoseconds would lose the last digits of a float.
            let ms = if n > 1e11 { n } else { n * 1000.0 };
            // Past the last date a time can name (year 9999) is no time.
            (n > 1e8 && ms < 253_402_300_800_000.0).then(|| ms.floor() as i128 * 1_000_000 + ((ms - ms.floor()) * 1e6).round() as i128)
        }
        // A refresh windows the same times again and again: each text is
        // read once.
        // ponytail: 4096 texts, then the memo starts over.
        Value::String(s) => {
            thread_local! {
                static READ: std::cell::RefCell<std::collections::HashMap<String, Option<i128>>> = Default::default();
            }
            if let Some(ns) = READ.with(|r| r.borrow().get(s.as_str()).copied()) {
                return ns;
            }
            let ns = text_ns(v, s);
            READ.with(|r| {
                let mut r = r.borrow_mut();
                if r.len() >= 4096 {
                    r.clear();
                }
                r.insert(s.clone(), ns);
            });
            ns
        }
        _ => None,
    }
}

#[cfg(test)]
thread_local! {
    /// How many texts `epoch_ns` read afresh, for the refresh test.
    pub static READ_TIMES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `epoch_ns` of a text, read afresh.
fn text_ns(v: &Value, s: &str) -> Option<i128> {
    #[cfg(test)]
    READ_TIMES.with(|n| n.set(n.get() + 1));
    let s = s.trim();
    if let Ok(t) = s.parse::<Timestamp>() {
        return Some(t.as_nanosecond());
    }
    let civil = s.replace(' ', "T");
    if let Ok(dt) = civil.parse::<jiff::civil::DateTime>() {
        return dt.to_zoned_datetime(local()).ok().map(|z| z.timestamp().as_nanosecond());
    }
    if let Ok(d) = s.parse::<jiff::civil::Date>() {
        return d.to_zoned_datetime(local()).ok().map(|z| z.timestamp().as_nanosecond());
    }
    to_number(v).and_then(|n| epoch_ns(&Value::from(n)))
}

/// `epoch_ms` in whole seconds.
pub fn epoch(v: &Value) -> Option<i64> {
    epoch_ms(v).map(|t| t.div_euclid(1000))
}

/// Seconds from a number, or "1m 12s", "90s", "1.5h", "120ms".
pub fn secs(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return Some(n);
    }
    let s = v.as_str()?.trim();
    if let Some(n) = to_number(v) {
        return Some(n);
    }
    let mut total = 0.0;
    let mut num = String::new();
    let mut any = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
            continue;
        }
        if c.is_whitespace() {
            continue;
        }
        let mut unit = c.to_string();
        while let Some(&n) = chars.peek().filter(|n| n.is_ascii_alphabetic()) {
            unit.push(n);
            chars.next();
        }
        let n: f64 = num.parse().ok()?;
        num.clear();
        total += n * match unit.as_str() {
            "ms" => 0.001,
            "s" | "sec" | "secs" => 1.0,
            "m" | "min" | "mins" => 60.0,
            "h" | "hr" | "hrs" => 3600.0,
            "d" => 86_400.0,
            _ => return None,
        };
        any = true;
    }
    (any && num.is_empty()).then_some(total)
}

/// "45s", "12m", "3h 05m", "2d 4h": short enough for a column.
pub fn dur(secs: i64) -> String {
    let s = secs.max(0);
    match s {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h {:02}m", s / 3600, s % 3600 / 60),
        s => format!("{}d {}h", s / 86_400, s % 86_400 / 3600),
    }
}

/// "1m 12s" for step timings, where seconds matter.
pub fn dur_precise(secs: i64) -> String {
    let s = secs.max(0);
    match s {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m {:02}s", s / 60, s % 60),
        s => format!("{}h {:02}m", s / 3600, s % 3600 / 60),
    }
}

/// A value as one line of text an agent wrote: control characters and
/// bidi overrides go, so it cannot move the cursor or reorder the line.
fn text(v: &Value) -> String {
    clean(&raw(v)).replace(['\n', '\t'], " ")
}

fn raw(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        other => display(other, &NumFmt::default()),
    }
}

/// Keeps line breaks and tabs (numstat columns); drops other controls.
fn clean(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            c == '\n'
                || c == '\t'
                || !(c.is_control()
                    || matches!(c, '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Agent {
    pub label: String,
    pub state: State,
    pub word: String,
    pub since: Option<i64>,
    pub last: String,
    /// Where it runs (a window or host), for the needs-you card.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub place: String,
    #[serde(skip)]
    pub row: Value,
}

/// One command or tool call an agent made, Codex style.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Call {
    pub verb: String,
    pub call: String,
    pub state: State,
    pub word: String,
    pub secs: Option<f64>,
    pub output: Vec<String>,
    pub at: Option<i64>,
    /// A tool call's arguments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    #[serde(skip)]
    pub row: Value,
}

/// How much of a limit is used: context, tokens, spend, a rate limit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Meter {
    pub name: String,
    pub used: f64,
    pub limit: Option<f64>,
    pub unit: String,
    pub resets: Option<i64>,
    #[serde(skip)]
    pub row: Value,
}

impl Meter {
    pub fn ratio(&self) -> Option<f64> {
        self.limit.filter(|l| *l > 0.0).map(|l| self.used / l)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PatchKind {
    File,
    Hunk,
    Context,
    Add,
    Remove,
    Meta,
}

/// One line of a unified diff, with its line numbers on each side.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PatchLine {
    pub kind: PatchKind,
    pub file: String,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Task {
    pub title: String,
    pub state: State,
    pub word: String,
    pub owner: String,
    #[serde(skip)]
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub name: String,
    pub state: State,
    pub word: String,
    pub started: Option<i64>,
    pub ended: Option<i64>,
    pub secs: Option<f64>,
    pub expected: Option<f64>,
    #[serde(skip)]
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LogLine {
    pub time: String,
    pub level: Level,
    pub word: String,
    pub text: String,
    #[serde(skip)]
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    /// Whole seconds, as before; `at_ms` keeps the milliseconds, so two
    /// events in one second still read apart in `--json`.
    pub at: Option<i64>,
    pub at_ms: Option<i64>,
    pub when: String,
    pub who: String,
    pub what: String,
    #[serde(skip)]
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub lane: usize,
    pub title: String,
    pub owner: String,
    #[serde(skip)]
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ask {
    pub what: String,
    pub who: String,
    pub risk: Level,
    pub risk_word: String,
    pub at: Option<i64>,
    pub status: String,
    #[serde(skip)]
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Condition {
    pub level: Level,
    pub word: String,
    pub message: String,
    pub since: Option<i64>,
    #[serde(skip)]
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub name: String,
    pub state: State,
    pub word: String,
    pub latency: String,
    pub last: Option<i64>,
    #[serde(skip)]
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Node {
    pub depth: u16,
    pub key: String,
    pub path: String,
    /// The value for a scalar; Null for an object or array.
    pub value: Value,
    /// Children of an object or array (None for a scalar).
    pub children: Option<usize>,
    pub array: bool,
    /// One past this node's last descendant.
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileStat {
    pub path: String,
    /// None for a binary file.
    pub added: Option<u64>,
    pub removed: Option<u64>,
    #[serde(skip)]
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Message {
    pub who: String,
    pub text: String,
    pub at: Option<i64>,
    pub me: bool,
    #[serde(skip)]
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "items", rename_all = "lowercase")]
pub enum Collab {
    Agents(Vec<Agent>),
    Tasks(Vec<Task>),
    #[serde(rename = "jobprogress")]
    Job(Vec<Step>),
    Log(Vec<LogLine>),
    Feed(Vec<Event>),
    Kanban {
        lanes: Vec<String>,
        cards: Vec<Card>,
    },
    Approvals(Vec<Ask>),
    Alert(Vec<Condition>),
    Clock {
        until: Option<i64>,
        since: Option<i64>,
    },
    Checks(Vec<Check>),
    Inspect(Vec<Node>),
    #[serde(rename = "diffstat")]
    Diff(Vec<FileStat>),
    Thread(Vec<Message>),
    /// Blocked or failed agents, the one waiting longest first.
    Needs(Vec<Agent>),
    Calls(Vec<Call>),
    Quota(Vec<Meter>),
    #[serde(rename = "diff")]
    Patch(Vec<PatchLine>),
}

/// The rows a panel reads: its `items` path, else the result when it is a
/// list or text, else the first list in it.
fn items(cfg: &Config, root: &Value) -> Value {
    if let Some(e) = &cfg.items {
        return e.at(root, 0);
    }
    match root {
        Value::Object(o) => o
            .values()
            .find(|v| v.is_array())
            .cloned()
            .unwrap_or_else(|| root.clone()),
        other => other.clone(),
    }
}

/// A list of rows; a lone object is one row, text is one row per line.
fn rows(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a,
        Value::Null => vec![],
        Value::String(s) => s
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| Value::String(clean(l)))
            .collect(),
        other => vec![other],
    }
}

pub fn evaluate(kind: Kind, cfg: &Config, root: &Value) -> Result<Collab, String> {
    let f = |role: &str, row: &Value| -> Value {
        cfg.fields.get(role).map_or(Value::Null, |e| e.at(row, 0))
    };
    let s = |role: &str, row: &Value| text(&f(role, row));
    Ok(match kind {
        Kind::Agents | Kind::Needs => {
            let agents = rows(items(cfg, root)).into_iter().map(|r| {
                // An agent is in one of Rex's states; "pending" and the like are idle.
                let st = match s("state", &r) {
                    w if w.trim().is_empty() => State::Unknown,
                    w => match state(&w) {
                        State::Todo => State::Idle,
                        st => st,
                    },
                };
                Agent {
                    label: s("label", &r),
                    state: st,
                    word: st.word().into(),
                    since: epoch(&f("since", &r)),
                    // A question keeps its line breaks: it is shown verbatim.
                    last: match kind {
                        Kind::Needs => match f("question", &r) {
                            Value::String(q) => clean(&q).replace('\t', "    ").trim().to_string(),
                            v => text(&v),
                        },
                        _ => s("last", &r),
                    },
                    place: s("where", &r),
                    row: r,
                }
            });
            if kind == Kind::Agents {
                Collab::Agents(agents.collect())
            } else {
                let mut waiting: Vec<Agent> = agents
                    .filter(|a| matches!(a.state, State::Blocked | State::Error))
                    .collect();
                waiting.sort_by_key(|a| a.since.unwrap_or(i64::MAX));
                Collab::Needs(waiting)
            }
        }
        Kind::Calls => Collab::Calls(
            rows(items(cfg, root))
                .into_iter()
                .map(|r| {
                    let call = match f("call", &r) {
                        Value::Array(a) => a.iter().map(text).collect::<Vec<_>>().join(" "),
                        v => text(&v),
                    };
                    let (state, word) = match f("status", &r) {
                        Value::Null => (State::Working, "running".to_string()),
                        Value::Number(n) if n.as_i64() == Some(0) => (State::Done, "ok".into()),
                        Value::Number(n) => (State::Error, format!("exit {n}")),
                        Value::Bool(ok) => {
                            if ok { (State::Done, "ok".into()) } else { (State::Error, "failed".into()) }
                        }
                        v => {
                            let w = text(&v).to_lowercase();
                            (state(&w), w)
                        }
                    };
                    let output = match f("output", &r) {
                        Value::Array(a) => a.iter().map(text).collect(),
                        Value::Null => vec![],
                        Value::String(t) => clean(&t).lines().map(|l| l.replace('\t', "    ")).collect(),
                        v => vec![text(&v)],
                    };
                    let verb = match s("verb", &r) {
                        v if v.is_empty() => "Ran".to_string(),
                        v => v,
                    };
                    Call {
                        verb,
                        call,
                        state,
                        word,
                        secs: secs(&f("secs", &r)),
                        output,
                        at: epoch(&f("at", &r)),
                        input: Some(f("input", &r)).filter(|v| !v.is_null()),
                        row: r,
                    }
                })
                .collect(),
        ),
        Kind::Quota => Collab::Quota(
            rows(items(cfg, root))
                .into_iter()
                .filter_map(|r| {
                    Some(Meter {
                        name: s("name", &r),
                        used: to_number(&f("used", &r))?,
                        limit: to_number(&f("limit", &r)),
                        unit: s("unit", &r),
                        resets: epoch(&f("resets", &r)),
                        row: r,
                    })
                })
                .collect(),
        ),
        Kind::Diff => {
            let patch = match items(cfg, root) {
                Value::String(t) => t,
                Value::Array(a) => a.iter().map(raw).collect::<Vec<_>>().join("\n"),
                Value::Object(o) => DIFF_FIELDS
                    .iter()
                    .find_map(|k| o.get(*k)?.as_str().map(String::from))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            Collab::Patch(parse_patch(&patch))
        }
        Kind::Tasks => Collab::Tasks(
            rows(items(cfg, root))
                .into_iter()
                .filter_map(|r| match &r {
                    Value::String(line) => markdown_task(line),
                    _ => {
                        let status = s("status", &r);
                        let done = f("done", &r);
                        let st = if !status.is_empty() {
                            state(&status)
                        } else if done == true || state(&text(&done)) == State::Done {
                            State::Done
                        } else {
                            State::Todo
                        };
                        Some(Task {
                            title: s("title", &r),
                            word: if status.is_empty() { word_of(st) } else { status.to_lowercase() },
                            state: st,
                            owner: s("owner", &r),
                            row: r,
                        })
                    }
                })
                .collect(),
        ),
        Kind::JobProgress => Collab::Job(
            rows(items(cfg, root))
                .into_iter()
                .map(|r| {
                    let word = s("state", &r);
                    Step {
                        name: match &r {
                            Value::String(t) => t.clone(),
                            _ => s("name", &r),
                        },
                        state: state(&word),
                        word: if word.is_empty() { "pending".into() } else { word.to_lowercase() },
                        started: epoch(&f("started", &r)),
                        ended: epoch(&f("ended", &r)),
                        secs: secs(&f("secs", &r)),
                        expected: secs(&f("expected", &r)),
                        row: r,
                    }
                })
                .collect(),
        ),
        Kind::Log => Collab::Log(
            rows(items(cfg, root))
                .into_iter()
                .map(|r| match &r {
                    Value::String(line) => log_line(line, r.clone()),
                    _ => {
                        let word = s("level", &r);
                        LogLine {
                            time: short_time(&f("time", &r)),
                            level: level(&word),
                            word: word.to_uppercase(),
                            text: s("text", &r),
                            row: r,
                        }
                    }
                })
                .collect(),
        ),
        Kind::Feed => {
            let mut ev: Vec<(Option<i64>, Event)> = rows(items(cfg, root))
                .into_iter()
                .map(|r| {
                    let at = f("at", &r);
                    let ms = epoch_ms(&at);
                    (ms, Event { at: epoch(&at), at_ms: ms, when: text(&at), who: s("who", &r), what: s("what", &r), row: r })
                })
                .collect();
            // Newest first, to the millisecond; events without a time keep
            // their order at the end.
            ev.sort_by_key(|(ms, _)| std::cmp::Reverse(ms.unwrap_or(i64::MIN)));
            Collab::Feed(ev.into_iter().map(|(_, e)| e).collect())
        }
        Kind::Kanban => {
            let mut lanes = cfg.lanes.clone();
            let mut cards: Vec<Card> = rows(items(cfg, root))
                .into_iter()
                .map(|r| {
                    let status = s("status", &r);
                    let lane = match lanes.iter().position(|l| l.eq_ignore_ascii_case(&status)) {
                        Some(i) => i,
                        None => {
                            lanes.push(status);
                            lanes.len() - 1
                        }
                    };
                    Card {
                        lane,
                        title: s("title", &r),
                        owner: s("owner", &r),
                        row: r,
                    }
                })
                .collect();
            cards.sort_by_key(|c| c.lane);
            Collab::Kanban { lanes, cards }
        }
        Kind::Approvals => Collab::Approvals(
            rows(items(cfg, root))
                .into_iter()
                .map(|r| {
                    let risk = s("risk", &r);
                    Ask {
                        what: s("what", &r),
                        who: s("who", &r),
                        risk: level(&risk),
                        risk_word: risk.to_lowercase(),
                        at: epoch(&f("at", &r)),
                        status: s("status", &r).to_lowercase(),
                        row: r,
                    }
                })
                .collect(),
        ),
        Kind::Alert => {
            let mut c: Vec<Condition> = rows(items(cfg, root))
                .into_iter()
                .map(|r| {
                    let word = s("severity", &r);
                    Condition {
                        level: level(&word),
                        word: word.to_lowercase(),
                        message: match &r {
                            Value::String(t) => t.clone(),
                            _ => s("message", &r),
                        },
                        since: epoch(&f("since", &r)),
                        row: r,
                    }
                })
                .filter(|c| c.level != Level::Ok)
                .collect();
            c.sort_by_key(|c| c.level);
            Collab::Alert(c)
        }
        Kind::Clock => Collab::Clock {
            until: epoch(&f("until", root)).or(cfg.until),
            since: epoch(&f("since", root)).or(cfg.since),
        },
        Kind::Checks => {
            let list = match items(cfg, root) {
                // {"api": "up", "db": {"status": "down"}} reads as named checks.
                Value::Object(o) if !o.values().any(Value::is_array) => o
                    .into_iter()
                    .map(|(k, v)| match v {
                        Value::Object(mut m) => {
                            m.entry("name").or_insert(Value::String(k));
                            Value::Object(m)
                        }
                        other => json!({"name": k, "status": other}),
                    })
                    .collect(),
                other => rows(other),
            };
            Collab::Checks(
                list.into_iter()
                    .map(|r| {
                        let status = f("status", &r);
                        let word = match &status {
                            Value::Bool(true) => "up".to_string(),
                            Value::Bool(false) => "down".to_string(),
                            other => text(other).to_lowercase().replace('_', " "),
                        };
                        let lat = f("latency", &r);
                        Check {
                            name: s("name", &r),
                            state: state(&word),
                            word,
                            latency: match (&lat, to_number(&lat)) {
                                (Value::Null, _) => String::new(),
                                (_, Some(ms)) => format!("{ms:.0}ms"),
                                (other, None) => text(other),
                            },
                            last: epoch(&f("last", &r)),
                            row: r,
                        }
                    })
                    .collect(),
            )
        }
        Kind::Inspect => {
            let v = match &cfg.items {
                Some(e) => e.at(root, 0),
                None => root.clone(),
            };
            let mut nodes = vec![];
            flatten(&v, "", "", 0, &mut nodes);
            Collab::Inspect(nodes)
        }
        Kind::DiffStat => Collab::Diff(
            rows(items(cfg, root))
                .into_iter()
                .filter_map(|r| match &r {
                    Value::String(line) => numstat(line),
                    _ => {
                        let n = |role| to_number(&f(role, &r)).map(|n| n.max(0.0) as u64);
                        Some(FileStat {
                            path: s("path", &r),
                            added: n("added"),
                            removed: n("removed"),
                            row: r,
                        })
                    }
                })
                .collect(),
        ),
        Kind::Thread => {
            let mut m: Vec<Message> = rows(items(cfg, root))
                .into_iter()
                .map(|r| {
                    let who = s("who", &r);
                    Message {
                        me: ["me", "you", "owner", "user", "human"]
                            .contains(&who.to_lowercase().as_str()),
                        who,
                        text: clean(&raw(&f("text", &r))).replace('\t', " "),
                        at: epoch(&f("at", &r)),
                        row: r,
                    }
                })
                .collect();
            // Oldest first, so the newest sits at the bottom.
            if m.iter().all(|x| x.at.is_some()) {
                m.sort_by_key(|x| x.at);
            }
            Collab::Thread(m)
        }
        _ => return Err(format!("{kind:?} is not a collaboration panel")),
    })
}

fn word_of(s: State) -> String {
    match s {
        State::Done => "done",
        State::Todo => "todo",
        State::Working => "doing",
        State::Blocked => "blocked",
        State::Error => "failed",
        State::Idle => "idle",
        State::Unknown => "unknown",
    }
    .into()
}

/// `- [ ] title @owner`; `[x]` is done, `[-]`, `[~]` or `[/]` in progress,
/// `[!]` blocked. Other lines are not tasks.
fn markdown_task(line: &str) -> Option<Task> {
    let t = line.trim_start();
    let t = t
        .strip_prefix("- ")
        .or_else(|| t.strip_prefix("* "))
        .or_else(|| t.strip_prefix("+ "))?
        .trim_start();
    let mark = t.get(..3)?;
    let st = match mark {
        "[ ]" => State::Todo,
        "[x]" | "[X]" => State::Done,
        "[-]" | "[~]" | "[/]" => State::Working,
        "[!]" => State::Blocked,
        _ => return None,
    };
    let rest = t[3..].trim();
    let (title, owner) = match rest.rsplit_once(" @") {
        Some((a, b)) if !b.contains(' ') => (a.trim().to_string(), b.to_string()),
        _ => (rest.to_string(), String::new()),
    };
    Some(Task {
        word: word_of(st),
        state: st,
        owner,
        row: json!({"title": title, "status": word_of(st), "line": line.trim()}),
        title,
    })
}

/// `git diff --numstat`: added, removed and the path, tab-separated
/// (`-` for binary files).
fn numstat(line: &str) -> Option<FileStat> {
    let mut parts = line.splitn(3, '\t');
    let (a, r, p) = (parts.next()?, parts.next()?, parts.next()?);
    let n = |s: &str| if s == "-" { Ok(None) } else { s.parse().map(Some) };
    let (added, removed) = (n(a).ok()?, n(r).ok()?);
    Some(FileStat {
        path: p.to_string(),
        added,
        removed,
        row: json!({"path": p, "added": added, "removed": removed}),
    })
}

/// "12:04:05" from a timestamp, or the source's own text.
fn short_time(v: &Value) -> String {
    match epoch(v) {
        Some(t) => clock_time(t, &local(), true),
        None => text(v),
    }
}

pub fn clock_time(t: i64, tz: &TimeZone, seconds: bool) -> String {
    Timestamp::from_second(t)
        .map(|ts| {
            ts.to_zoned_datetime(tz.clone())
                .strftime(if seconds { "%H:%M:%S" } else { "%H:%M" })
                .to_string()
        })
        .unwrap_or_default()
}

/// A text log line: an optional leading time, an optional level word (also
/// `[INFO]` or `level=info`), then the message.
fn log_line(line: &str, row: Value) -> LogLine {
    let line = crate::translate::clean(line);
    let mut rest = line.trim_end();
    let mut time = String::new();
    if let Some((first, after)) = rest.split_once(' ') {
        let timeish = first.contains(':')
            && first
                .chars()
                .all(|c| c.is_ascii_digit() || ":-.TZ+".contains(c));
        if timeish {
            time = match epoch(&Value::String(first.into())) {
                Some(t) if first.len() > 12 => clock_time(t, &local(), true),
                _ => first.to_string(),
            };
            rest = after.trim_start();
        }
    }
    let (word, msg) = match rest.split_once(' ') {
        Some((w, m)) => {
            let bare = w
                .trim_matches(|c| matches!(c, '[' | ']' | ':' | '(' | ')'))
                .trim_start_matches("level=");
            match level(bare) {
                Level::None | Level::Ok => (String::new(), rest),
                _ => (bare.to_uppercase(), m.trim_start()),
            }
        }
        None => (String::new(), rest),
    };
    LogLine {
        time,
        level: if word.is_empty() { Level::None } else { level(&word) },
        word,
        text: msg.replace('\t', " "),
        row,
    }
}

const MAX_NODES: usize = 5000;

fn flatten(v: &Value, key: &str, path: &str, depth: u16, out: &mut Vec<Node>) {
    if out.len() >= MAX_NODES {
        return;
    }
    let at = out.len();
    let children = match v {
        Value::Object(o) => Some(o.len()),
        Value::Array(a) => Some(a.len()),
        _ => None,
    };
    out.push(Node {
        depth,
        key: key.to_string(),
        path: if path.is_empty() { "(root)".into() } else { path.to_string() },
        value: if children.is_some() { Value::Null } else { v.clone() },
        children,
        array: v.is_array(),
        end: at + 1,
    });
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                let p = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                flatten(x, k, &p, depth + 1, out);
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                flatten(x, &format!("[{i}]"), &format!("{path}[{i}]"), depth + 1, out);
            }
        }
        _ => {}
    }
    out[at].end = out.len();
}

/// A scalar as JSON would show it, strings quoted and clipped.
pub fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => {
            let s = crate::translate::clean(s).replace('\n', "⏎");
            if s.chars().count() > 200 {
                format!("\"{}…\"", s.chars().take(200).collect::<String>())
            } else {
                format!("\"{s}\"")
            }
        }
        other => other.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Selection, captions and summaries
// ---------------------------------------------------------------------------

fn join(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" · ")
}

impl Collab {
    /// For `--json`: the parts by role, the summary line, and each item's
    /// text as the caption shows it.
    pub fn json(&self, now: i64) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or(Value::Null);
        v["summary"] = Value::String(self.summary(now));
        v["text"] = (0..self.len())
            .filter_map(|i| self.caption(i, now))
            .collect::<Vec<_>>()
            .into();
        v
    }

    pub fn len(&self) -> usize {
        match self {
            Collab::Agents(x) => x.len(),
            Collab::Tasks(x) => x.len(),
            Collab::Job(x) => x.len(),
            Collab::Log(x) => x.len(),
            Collab::Feed(x) => x.len(),
            Collab::Kanban { cards, .. } => cards.len(),
            Collab::Approvals(x) => x.len(),
            Collab::Alert(x) => x.len(),
            Collab::Clock { .. } => 0,
            Collab::Checks(x) => x.len(),
            Collab::Inspect(x) => x.len(),
            Collab::Diff(x) => x.len(),
            Collab::Thread(x) => x.len(),
            Collab::Needs(x) => x.len(),
            Collab::Calls(x) => x.len(),
            Collab::Quota(x) => x.len(),
            Collab::Patch(x) => x.len(),
        }
    }

    /// The row an action's `{fields}` read.
    pub fn row(&self, i: usize) -> Option<Value> {
        Some(match self {
            Collab::Agents(x) => x.get(i)?.row.clone(),
            Collab::Tasks(x) => x.get(i)?.row.clone(),
            Collab::Job(x) => x.get(i)?.row.clone(),
            Collab::Log(x) => x.get(i)?.row.clone(),
            Collab::Feed(x) => x.get(i)?.row.clone(),
            // A card says its lane and its neighbours, for actions that move it.
            Collab::Kanban { cards, lanes } => {
                let c = cards.get(i)?;
                let mut row = match &c.row {
                    Value::Object(m) => m.clone(),
                    other => serde_json::Map::from_iter([("value".to_string(), other.clone())]),
                };
                row.insert("lane".into(), lanes[c.lane].clone().into());
                if let Some(next) = lanes.get(c.lane + 1) {
                    row.insert("lane_next".into(), next.clone().into());
                }
                if let Some(prev) = c.lane.checked_sub(1).and_then(|p| lanes.get(p)) {
                    row.insert("lane_prev".into(), prev.clone().into());
                }
                Value::Object(row)
            }
            Collab::Approvals(x) => x.get(i)?.row.clone(),
            Collab::Alert(x) => x.get(i)?.row.clone(),
            Collab::Clock { .. } => return None,
            Collab::Checks(x) => x.get(i)?.row.clone(),
            Collab::Inspect(x) => {
                let n = x.get(i)?;
                match n.children {
                    None => json!({"path": n.path, "value": n.value}),
                    Some(c) => json!({"path": n.path, "items": c}),
                }
            }
            Collab::Diff(x) => x.get(i)?.row.clone(),
            Collab::Thread(x) => x.get(i)?.row.clone(),
            Collab::Needs(x) => x.get(i)?.row.clone(),
            Collab::Calls(x) => x.get(i)?.row.clone(),
            Collab::Quota(x) => x.get(i)?.row.clone(),
            Collab::Patch(x) => serde_json::to_value(x.get(i)?).unwrap_or(Value::Null),
        })
    }

    /// The item's exact parts, for the panel's bottom edge.
    pub fn caption(&self, i: usize, now: i64) -> Option<String> {
        Some(match self {
            Collab::Agents(x) => {
                let a = x.get(i)?;
                let since = a.since.map(|t| format!("{} for {}", a.word, dur(now - t)));
                join(&[&a.label, since.as_deref().unwrap_or(&a.word), &a.last])
            }
            Collab::Tasks(x) => {
                let t = x.get(i)?;
                join(&[&t.title, &t.word, &t.owner])
            }
            Collab::Job(x) => {
                let s = x.get(i)?;
                let took = step_secs(s, now).map(|d| dur_precise(d as i64)).unwrap_or_default();
                join(&[&s.name, &s.word, &took])
            }
            Collab::Log(x) => {
                let l = x.get(i)?;
                join(&[&l.time, &l.word, &l.text])
            }
            Collab::Feed(x) => {
                let e = x.get(i)?;
                join(&[&e.when, &e.who, &e.what])
            }
            Collab::Kanban { lanes, cards } => {
                let c = cards.get(i)?;
                join(&[&c.title, &lanes[c.lane], &c.owner])
            }
            Collab::Approvals(x) => {
                let a = x.get(i)?;
                let risk = if a.risk_word.is_empty() {
                    String::new()
                } else {
                    format!("{} risk", a.risk_word)
                };
                let age = a.at.map(|t| format!("{} ago", dur(now - t)));
                join(&[&a.what, &risk, &a.who, age.as_deref().unwrap_or(""), &a.status])
            }
            Collab::Alert(x) => {
                let c = x.get(i)?;
                let since = c.since.map(|t| format!("for {}", dur(now - t)));
                join(&[&c.word, &c.message, since.as_deref().unwrap_or("")])
            }
            Collab::Clock { .. } => return None,
            Collab::Checks(x) => {
                let c = x.get(i)?;
                let last = c.last.map(|t| format!("checked {} ago", dur(now - t)));
                join(&[&c.name, &c.word, &c.latency, last.as_deref().unwrap_or("")])
            }
            Collab::Inspect(x) => {
                let n = x.get(i)?;
                match n.children {
                    None => format!("{} = {}", n.path, scalar(&n.value)),
                    Some(c) => format!(
                        "{} · {c} {}",
                        n.path,
                        match (n.array, c) {
                            (true, 1) => "item",
                            (true, _) => "items",
                            (false, 1) => "key",
                            (false, _) => "keys",
                        }
                    ),
                }
            }
            Collab::Diff(x) => {
                let d = x.get(i)?;
                match (d.added, d.removed) {
                    (Some(a), Some(r)) => format!("{} · +{} −{}", d.path, lines(a), lines(r)),
                    _ => format!("{} · binary", d.path),
                }
            }
            Collab::Thread(x) => {
                let m = x.get(i)?;
                let at = m.at.map(|t| clock_time(t, &local(), false));
                join(&[&m.who, at.as_deref().unwrap_or(""), &m.text])
            }
            Collab::Needs(x) => {
                let a = x.get(i)?;
                let wait = a.since.map(|t| format!("{} for {}", a.word, dur(now - t)));
                join(&[&a.label, wait.as_deref().unwrap_or(&a.word), &a.place, &a.last.replace('\n', " ")])
            }
            Collab::Calls(x) => {
                let c = x.get(i)?;
                let took = c.secs.map(|s| dur_precise(s.round() as i64)).unwrap_or_default();
                match &c.input {
                    // A tool call: its name, state word, time and whole input.
                    Some(v) => join(&[&c.call, &super::cards::tool_word(c), &took, &super::cards::fold(v)]),
                    None => join(&[&format!("{} {}", c.verb, c.call), &c.word, &took]),
                }
            }
            Collab::Quota(x) => meter_text(x.get(i)?, now),
            Collab::Patch(x) => {
                let l = x.get(i)?;
                match l.kind {
                    PatchKind::File | PatchKind::Hunk | PatchKind::Meta => join(&[&l.file, &l.text]),
                    _ => {
                        let at = l.new.or(l.old).map(|n| format!("{}:{n}", l.file)).unwrap_or_default();
                        let sign = match l.kind {
                            PatchKind::Add => "added",
                            PatchKind::Remove => "removed",
                            _ => "context",
                        };
                        join(&[&at, sign, &l.text])
                    }
                }
            }
        })
    }

    /// One line that says what the panel shows: for compact forms, `dash
    /// check` and agents.
    pub fn summary(&self, now: i64) -> String {
        match self {
            Collab::Agents(x) => {
                let mut by: Vec<(State, &str, usize)> = vec![];
                for a in x {
                    match by.iter_mut().find(|b| b.0 == a.state) {
                        Some(b) => b.2 += 1,
                        None => by.push((a.state, &a.word, 1)),
                    }
                }
                by.sort_by_key(|b| b.0);
                // The one who has waited longest for you, by name.
                let oldest = x
                    .iter()
                    .filter(|a| a.state == State::Blocked)
                    .min_by_key(|a| a.since.unwrap_or(i64::MAX));
                if by.is_empty() {
                    "no agents".into()
                } else {
                    let mut parts: Vec<String> =
                        by.iter().map(|(_, w, n)| format!("{n} {w}")).collect();
                    if let Some(a) = oldest {
                        let wait = a.since.map(|t| format!(" for {}", dur(now - t))).unwrap_or_default();
                        parts.push(format!("waiting longest: {}{wait}", a.label));
                    }
                    parts.join(" · ")
                }
            }
            Collab::Tasks(x) => {
                let n = |s: State| x.iter().filter(|t| t.state == s).count();
                let mut out = format!("{}/{} done", n(State::Done), x.len());
                for s in [State::Error, State::Blocked] {
                    if n(s) > 0 {
                        out += &format!(" · {} {}", n(s), s.word());
                    }
                }
                out
            }
            Collab::Job(x) => {
                let t = job_timing(x, now);
                match t.current {
                    Some(c) => format!(
                        "step {} of {}: {} · {:.0}%",
                        c + 1,
                        x.len(),
                        x[c].name,
                        t.ratio * 100.0
                    ),
                    None => format!("{} · {:.0}%", count(x.len(), "step", "steps"), t.ratio * 100.0),
                }
            }
            Collab::Log(x) => {
                let errors = x.iter().filter(|l| l.level <= Level::Error).count();
                let mut s = count(x.len(), "line", "lines");
                if errors > 0 {
                    s.push_str(&format!(" · {}", count(errors, "error", "errors")));
                }
                s
            }
            Collab::Feed(x) => match x.first() {
                Some(e) => format!(
                    "{} · latest: {}",
                    count(x.len(), "event", "events"),
                    Some(join(&[e.who.trim(), e.what.trim()])).filter(|s| !s.is_empty()).as_deref().unwrap_or("untitled")
                ),
                None => "no events".into(),
            },
            Collab::Kanban { lanes, cards } => lanes
                .iter()
                .enumerate()
                .map(|(i, l)| format!("{l} {}", cards.iter().filter(|c| c.lane == i).count()))
                .collect::<Vec<_>>()
                .join(" · "),
            Collab::Approvals(x) => {
                let waiting = x.iter().filter(|a| pending(&a.status)).count();
                let high = x
                    .iter()
                    .filter(|a| pending(&a.status) && a.risk <= Level::Error)
                    .count();
                let mut s = format!("{waiting} waiting");
                if high > 0 {
                    s.push_str(&format!(" · {high} high risk"));
                }
                s
            }
            Collab::Alert(x) => match x.first() {
                Some(c) => format!("{}: {}", c.word, c.message),
                None => "all clear".into(),
            },
            Collab::Clock { until, since } => match (until, since) {
                (Some(u), _) if *u >= now => format!("{} left", dur(u - now)),
                (Some(u), _) => format!("{} past", dur(now - u)),
                (None, Some(s)) => format!("{} elapsed", dur(now - s)),
                _ => clock_time(now, &local(), false),
            },
            Collab::Checks(x) => {
                let up = x.iter().filter(|c| c.state == State::Done).count();
                let down: Vec<&str> = x
                    .iter()
                    .filter(|c| c.state == State::Error)
                    .map(|c| c.name.as_str())
                    .collect();
                let mut s = format!("{up}/{} up", x.len());
                if !down.is_empty() {
                    s.push_str(&format!(" · down: {}", down.join(", ")));
                }
                s
            }
            Collab::Inspect(x) => match x.first() {
                Some(n) => match n.children {
                    Some(c) if n.array => count(c, "item", "items"),
                    Some(c) => count(c, "key", "keys"),
                    None => scalar(&n.value),
                },
                None => "empty".into(),
            },
            Collab::Diff(x) => {
                let (a, r) = diff_totals(x);
                format!("{} · +{} −{}", count(x.len(), "file", "files"), lines(a), lines(r))
            }
            Collab::Thread(x) => match x.last() {
                Some(m) => format!(
                    "{} · latest {}: {}",
                    count(x.len(), "message", "messages"),
                    m.who,
                    m.text
                ),
                None => "no messages".into(),
            },
            Collab::Needs(x) => match x.first() {
                Some(a) => {
                    let wait = a.since.map(|t| format!(" for {}", dur(now - t))).unwrap_or_default();
                    format!("{} waiting on you · longest: {}{wait}", x.len(), a.label)
                }
                None => "nobody is waiting on you".into(),
            },
            Collab::Calls(x) => {
                let failed = x.iter().filter(|c| c.state == State::Error).count();
                let running = x.iter().filter(|c| c.state == State::Working).count();
                let mut parts = vec![count(x.len(), "call", "calls")];
                if failed > 0 {
                    parts.push(format!("{failed} failed"));
                }
                if running > 0 {
                    parts.push(format!("{running} running"));
                }
                if let Some(c) = x.last() {
                    parts.push(format!("last: {} {} {}", c.verb, c.call, c.word));
                }
                parts.join(" · ")
            }
            Collab::Quota(x) => {
                if x.is_empty() {
                    return "no quotas".into();
                }
                x.iter()
                    .map(|m| match m.ratio() {
                        Some(r) => format!("{} {:.0}%", m.name, r * 100.0),
                        None => format!("{} {}", m.name, amount(m.used, &m.unit)),
                    })
                    .collect::<Vec<_>>()
                    .join(" · ")
            }
            Collab::Patch(x) => {
                let files = patch_files(x);
                let (a, r) = files.iter().fold((0, 0), |(a, r), f| (a + f.1, r + f.2));
                let hunks = x.iter().filter(|l| l.kind == PatchKind::Hunk).count();
                format!("{} · +{a} −{r} · {}", count(files.len(), "file", "files"), count(hunks, "hunk", "hunks"))
            }
        }
    }
}

impl Collab {
    /// Each row's name and state, for kinds whose rows have one: what a
    /// toast compares between two fetches.
    pub fn states(&self) -> Vec<(&str, State, &str)> {
        match self {
            Collab::Agents(x) | Collab::Needs(x) => x.iter().map(|a| (a.label.as_str(), a.state, a.word.as_str())).collect(),
            Collab::Tasks(x) => x.iter().map(|t| (t.title.as_str(), t.state, t.word.as_str())).collect(),
            Collab::Job(x) => x.iter().map(|s| (s.name.as_str(), s.state, s.word.as_str())).collect(),
            Collab::Checks(x) => x.iter().map(|c| (c.name.as_str(), c.state, c.word.as_str())).collect(),
            _ => vec![],
        }
    }
}

/// A meter as words: "context · 62% · 124k of 200k tokens · resets in 1h".
pub fn meter_text(m: &Meter, now: i64) -> String {
    let pct = m.ratio().map(|r| format!("{:.0}%{}", r * 100.0, match meter_word(r) {
        "" => String::new(),
        w => format!(" {w}"),
    }));
    join(&[&m.name, pct.as_deref().unwrap_or(""), &meter_tail(m, now)])
}

/// The amounts and the reset: "124k of 200k tokens · resets in 1h".
pub fn meter_tail(m: &Meter, now: i64) -> String {
    let money = matches!(m.unit.to_lowercase().as_str(), "$" | "usd");
    let of = match m.limit {
        _ if m.unit == "%" => String::new(),
        Some(l) if money => format!("{} of {}", amount(m.used, &m.unit), amount(l, &m.unit)),
        Some(l) => format!("{} of {}", amount(m.used, ""), amount(l, &m.unit)),
        None => amount(m.used, &m.unit),
    };
    let resets = m.resets.map(|t| match t - now {
        d if d > 0 => format!("resets in {}", dur(d)),
        _ => "reset".into(),
    });
    join(&[&of, resets.as_deref().unwrap_or("")])
}

/// "high" from 80%, "full" from 100%, so the level is a word, not a colour.
pub fn meter_word(ratio: f64) -> &'static str {
    if ratio >= 1.0 {
        "full"
    } else if ratio >= 0.8 {
        "high"
    } else {
        ""
    }
}

/// A number with its unit, short: "$4.20", "124k tokens", "62%".
pub fn amount(n: f64, unit: &str) -> String {
    let short = |n: f64| {
        let a = n.abs();
        if a >= 1e9 {
            format!("{:.1}B", n / 1e9)
        } else if a >= 1e6 {
            format!("{:.1}M", n / 1e6)
        } else if a >= 1e4 {
            format!("{:.0}k", n / 1e3)
        } else if a >= 1e3 {
            format!("{:.1}k", n / 1e3)
        } else if n.fract() == 0.0 {
            format!("{n:.0}")
        } else {
            format!("{n:.2}")
        }
    };
    match unit.to_lowercase().as_str() {
        "$" | "usd" => format!("${n:.2}"),
        "%" => format!("{n:.0}%"),
        "" => short(n),
        u => format!("{} {u}", short(n)),
    }
}

/// Files in a patch with lines added and removed.
pub fn patch_files(x: &[PatchLine]) -> Vec<(String, u64, u64)> {
    let mut out: Vec<(String, u64, u64)> = vec![];
    for l in x {
        if l.kind == PatchKind::File || out.last().is_none_or(|f| f.0 != l.file) {
            if l.kind == PatchKind::File || !l.file.is_empty() {
                out.push((l.file.clone(), 0, 0));
            }
        }
        if let Some(f) = out.last_mut() {
            match l.kind {
                PatchKind::Add => f.1 += 1,
                PatchKind::Remove => f.2 += 1,
                _ => {}
            }
        }
    }
    out.dedup_by(|b, a| a.0 == b.0 && b.1 == 0 && b.2 == 0);
    out
}

/// A unified diff (`git diff`, `diff -u`) as lines with their numbers.
/// The hunk header's counts say where a hunk ends, so a removed line that
/// starts "---" is still content.
pub fn parse_patch(text: &str) -> Vec<PatchLine> {
    let mut out = vec![];
    let (mut file, mut old, mut new, mut old_left, mut new_left) = (String::new(), 0u32, 0u32, 0u32, 0u32);
    let push = |out: &mut Vec<PatchLine>, kind, file: &str, old, new, text: &str| {
        out.push(PatchLine { kind, file: file.to_string(), old, new, text: clean(text).replace('\t', "    ") });
    };
    for line in text.lines() {
        let in_hunk = old_left > 0 || new_left > 0;
        if in_hunk {
            match line.chars().next() {
                Some('+') => {
                    push(&mut out, PatchKind::Add, &file, None, Some(new), &line[1..]);
                    new += 1;
                    new_left = new_left.saturating_sub(1);
                }
                Some('-') => {
                    push(&mut out, PatchKind::Remove, &file, Some(old), None, &line[1..]);
                    old += 1;
                    old_left = old_left.saturating_sub(1);
                }
                Some('\\') => push(&mut out, PatchKind::Meta, &file, None, None, line),
                _ => {
                    let body = line.get(1..).unwrap_or("");
                    push(&mut out, PatchKind::Context, &file, Some(old), Some(new), body);
                    old += 1;
                    new += 1;
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("diff --git ") {
            file = rest.split(" b/").nth(1).unwrap_or(rest).to_string();
            push(&mut out, PatchKind::File, &file, None, None, &file.clone());
        } else if let Some(rest) = line.strip_prefix("+++ ") {
            let name = rest.trim().trim_start_matches("b/").to_string();
            if name != file && name != "/dev/null" {
                file = name;
                push(&mut out, PatchKind::File, &file, None, None, &file.clone());
            }
        } else if line.starts_with("--- ") || line.starts_with("index ") {
        } else if line.starts_with("@@") {
            // @@ -a,b +c,d @@ context
            let nums: Vec<(u32, u32)> = line
                .split_whitespace()
                .skip(1)
                .take(2)
                .map(|p| {
                    let mut it = p[1..].split(',');
                    let start = it.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                    let len = it.next().and_then(|n| n.parse().ok()).unwrap_or(1);
                    (start, len)
                })
                .collect();
            if let [(a, b), (c, d)] = nums[..] {
                (old, old_left, new, new_left) = (a, b, c, d);
            }
            push(&mut out, PatchKind::Hunk, &file, None, None, line);
        } else if !line.trim().is_empty() {
            push(&mut out, PatchKind::Meta, &file, None, None, line);
        }
    }
    out
}

pub fn pending(status: &str) -> bool {
    matches!(status, "" | "pending" | "waiting" | "open" | "asked" | "new")
}

pub fn diff_totals(x: &[FileStat]) -> (u64, u64) {
    let sum = |n: fn(&FileStat) -> Option<u64>| x.iter().filter_map(n).fold(0, u64::saturating_add);
    (sum(|d| d.added), sum(|d| d.removed))
}

/// A line count as text. One that reached u64::MAX, a total or a count too
/// large to hold, is at least that many and says so.
pub fn lines(n: u64) -> String {
    if n == u64::MAX { format!("≥{n}") } else { n.to_string() }
}

/// How long a step took or has run (None when it has not started).
pub fn step_secs(s: &Step, now: i64) -> Option<f64> {
    s.secs.or(match (s.started, s.ended) {
        (Some(a), Some(b)) => Some((b - a) as f64),
        (Some(a), None) if s.state == State::Working => Some((now - a) as f64),
        _ => None,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Timing {
    /// The running step, else the first that is not done.
    pub current: Option<usize>,
    pub done: usize,
    /// Done steps plus the running step's share of its expected time.
    pub ratio: f64,
    pub elapsed: Option<i64>,
    pub eta: Option<i64>,
}

/// Elapsed time, progress and an ETA from the steps' own timings: steps
/// left times the mean done step (or each step's `expected`).
pub fn job_timing(steps: &[Step], now: i64) -> Timing {
    let done = steps.iter().filter(|s| s.state == State::Done).count();
    let current = steps
        .iter()
        .position(|s| s.state == State::Working)
        .or_else(|| steps.iter().position(|s| s.state != State::Done));
    let took: Vec<f64> = steps
        .iter()
        .filter(|s| s.state == State::Done)
        .filter_map(|s| step_secs(s, now))
        .collect();
    let mean = (!took.is_empty()).then(|| took.iter().sum::<f64>() / took.len() as f64);
    let mut eta = 0.0;
    let mut known = true;
    let mut partial = 0.0;
    for s in steps.iter().filter(|s| s.state != State::Done) {
        let want = s.expected.or(mean);
        match (want, s.state) {
            (Some(w), State::Working) => {
                let ran = step_secs(s, now).unwrap_or(0.0);
                eta += (w - ran).max(0.0);
                partial = (ran / w.max(1.0)).min(0.95);
            }
            (Some(w), _) => eta += w,
            (None, _) => known = false,
        }
    }
    let first = steps.iter().filter_map(|s| s.started).min();
    let elapsed = match first {
        Some(t) => {
            let end = if done == steps.len() {
                steps.iter().filter_map(|s| s.ended).max().unwrap_or(now)
            } else {
                now
            };
            Some(end - t)
        }
        None if !took.is_empty() => Some(took.iter().sum::<f64>() as i64),
        None => None,
    };
    Timing {
        current: current.filter(|_| done < steps.len()),
        done,
        ratio: if steps.is_empty() {
            0.0
        } else {
            (done as f64 + partial) / steps.len() as f64
        },
        elapsed,
        eta: (known && done < steps.len()).then_some(eta as i64),
    }
}

/// Which day an event falls on, as a group heading: Today, Yesterday, or
/// "Mon 7 Dec".
pub fn day_label(t: i64, now: i64, tz: &TimeZone) -> String {
    let day = |t: i64| {
        Timestamp::from_second(t)
            .ok()
            .map(|ts| ts.to_zoned_datetime(tz.clone()).date())
    };
    let (Some(d), Some(today)) = (day(t), day(now)) else {
        return String::new();
    };
    if d == today {
        "Today".into()
    } else if today.yesterday().ok() == Some(d) {
        "Yesterday".into()
    } else if d.year() == today.year() {
        d.strftime("%a %-d %b").to_string()
    } else {
        d.strftime("%a %-d %b %Y").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::model::{PanelData, evaluate as eval_panel};
    use crate::dash::spec::Dashboard;

    fn people_section() -> &'static str {
        let docs = include_str!("../../docs/DASHBOARDS.md");
        let (_, section) = docs.split_once("## Panels for people and agents\n").unwrap();
        section.split_once("\nWhere a motion kind").unwrap().0
    }

    fn assert_people_roles(table: &str) {
        let mut kinds = std::collections::BTreeSet::new();
        for row in table.lines().filter(|row| row.starts_with("| `")) {
            let mut columns = row.trim_matches('|').split('|').map(str::trim);
            let name = columns.next().unwrap().trim_matches('`');
            let kind: Kind = serde_json::from_value(json!(name)).unwrap();
            assert!(kind.is_collab() && kinds.insert(name), "{name}");
            let documented: Vec<_> = columns.nth(1).unwrap().split("<br>").collect();
            let mut expected: Vec<_> = roles(kind)
                .iter()
                .map(|(role, paths)| {
                    let names = paths.split(" ?? ").map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ");
                    format!("`{role}` → {names}")
                })
                .collect();
            if expected.is_empty() {
                expected.push("None.".into());
            }
            assert_eq!(documented, expected, "roles for {name}");
        }
        assert_eq!(kinds.len(), 17);
    }

    #[test]
    fn the_people_and_agents_table_matches_every_kinds_default_roles() {
        assert_people_roles(people_section());
    }

    #[test]
    #[should_panic(expected = "roles for agents")]
    fn the_roles_table_rejects_an_extra_role_line() {
        let section = people_section();
        let row = section.lines().find(|row| row.starts_with("| `agents` |")).unwrap();
        let extra = format!("{}<br>`invented` → `invented` |", row.trim_end_matches('|').trim_end());
        assert_people_roles(&section.replacen(row, &extra, 1));
    }

    #[test]
    fn the_people_and_agents_table_documents_the_options_it_uses() {
        let section = people_section();
        let example = section.split_once("```toml\n").unwrap().1.split_once("\n```").unwrap().0;
        let source = "title = \"t\"\n[[source]]\nid = \"fleet\"\nfile = \"fleet.json\"\n";
        let board = Dashboard::parse(&format!("{source}{example}")).unwrap();
        let panel = &board.panels[0];
        let root = json!({"panes": [{"display_name": "Worker", "latest_message": "Done"}]});
        let Collab::Agents(agents) = evaluate(panel.kind, panel.collab.as_ref().unwrap(), &root).unwrap() else {
            panic!("the example should draw agents");
        };
        assert_eq!((agents[0].label.as_str(), agents[0].last.as_str()), ("Worker", "Done"));

        let note = |kind: &str| {
            let start = format!("| `{kind}` |");
            let row = section.lines().find_map(|row| row.strip_prefix(&start)).unwrap();
            let shows = row.split_once('|').unwrap().0.trim();
            shows.split_once("<br>").unwrap().1
        };
        let option = |kind: &str, tail: &str, values: &str| {
            let (key, text) = note(kind).strip_prefix('`').unwrap().split_once('`').unwrap();
            assert_eq!(text, tail, "{kind} note");
            Dashboard::parse(&format!(
                "{source}[[panel]]\ntitle = \"{kind}\"\nsource = \"fleet\"\nkind = \"{kind}\"\n{key} = {values}"
            ))
            .unwrap()
        };
        let kanban = option("kanban", " sets the lane order.", r#"["Done", "Ready"]"#);
        let panel = &kanban.panels[0];
        let root = json!([{"status": "Ready"}, {"status": "Done"}]);
        let Collab::Kanban { lanes, cards } = evaluate(panel.kind, panel.collab.as_ref().unwrap(), &root).unwrap() else {
            panic!("the lanes note should apply to kanban");
        };
        assert_eq!(lanes, ["Done", "Ready"]);
        assert_eq!(cards[0].row["status"], "Done");
        let clock = option("clock", " shows other time zones.", r#"["UTC", "America/New_York"]"#);
        let zones = &clock.panels[0].collab.as_ref().unwrap().zones;
        assert_eq!(zones.iter().map(|zone| zone.label.as_str()).collect::<Vec<_>>(), ["UTC", "New York"]);
        let names = DIFF_FIELDS.map(|key| format!("`{key}`")).join(", ");
        assert_eq!(note("diff"), format!("Reads text directly or tries {names} in an object."));
    }

    #[test]
    fn line_counts_past_u64_saturate_and_say_so() {
        let stat = |a, r| FileStat { path: "a".into(), added: Some(a), removed: Some(r), row: Value::Null };
        let x = [stat(u64::MAX, 2), stat(7, 3)];
        assert_eq!(diff_totals(&x), (u64::MAX, 5));
        assert_eq!(Collab::Diff(x.to_vec()).caption(0, 0).unwrap(), "a · +≥18446744073709551615 −2");
        assert_eq!(Collab::Diff(x.to_vec()).summary(0), "2 files · +≥18446744073709551615 −5");
        assert_eq!(lines(12), "12");
    }

    fn data(kind: &str, extra: &str, v: Value) -> Collab {
        let text = format!(
            "title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"x\"]\ntool = \"list\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\nkind = \"{kind}\"\n{extra}"
        );
        let d = Dashboard::parse(&text).unwrap();
        let r = json!({"content": [{"type": "text", "text": match &v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        }}]});
        match eval_panel(&d.panels[0], Some(&r)).unwrap() {
            PanelData::Collab(c) => c,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn words_map_to_states_and_levels() {
        assert_eq!(state("Working"), State::Working);
        assert_eq!(state("in progress"), State::Working);
        assert_eq!(state("needs-input"), State::Blocked);
        assert_eq!(state("FAILED"), State::Error);
        assert_eq!(state("up"), State::Done);
        // GitHub's check conclusions.
        assert_eq!(state("startup_failure"), State::Error);
        assert_eq!(state("timed_out"), State::Error);
        assert_eq!(state("action_required"), State::Blocked);
        for neutral in ["cancelled", "skipped", "neutral", "stale"] {
            assert_eq!(state(neutral), State::Idle, "{neutral}");
        }
        assert_eq!(state("whatever"), State::Unknown);
        assert_eq!(level("WARN"), Level::Warning);
        assert_eq!(level("high"), Level::Error);
        assert!(Level::Critical < Level::Info, "most severe sorts first");
        assert_eq!(secs(&json!("1m 12s")), Some(72.0));
        assert_eq!(secs(&json!("120ms")), Some(0.12));
        assert_eq!(secs(&json!(3)), Some(3.0));
        assert_eq!(secs(&json!("soon")), None);
        assert_eq!(dur(45), "45s");
        assert_eq!(dur(3 * 3600 + 5 * 60), "3h 05m");
        assert_eq!(dur_precise(72), "1m 12s");
        assert_eq!(epoch(&json!("2026-12-06T02:00:00Z")), Some(1_796_522_400));
        assert_eq!(epoch(&json!(1_796_522_400_000_i64)), Some(1_796_522_400));
        assert!(epoch(&json!("2026-12-06 02:00")).is_some(), "local civil time");
        assert_eq!(epoch(&json!(42)), None, "small numbers are not times");
    }

    #[test]
    fn agents_read_rex_status_rows() {
        let c = data(
            "agents",
            "",
            json!({"session": "s", "blocks": [
                {"label": "lane-a", "state": "working", "msg": "editing", "since": "2026-12-06T02:00:00Z", "block_id": "block:a"},
                {"label": "lane-b", "state": "blocked", "msg": null, "title": "Question"},
                {"label": "shell", "state": "idle"}
            ]}),
        );
        let Collab::Agents(a) = &c else { panic!() };
        assert_eq!(a.len(), 3);
        assert_eq!((a[0].state, a[0].last.as_str()), (State::Working, "editing"));
        assert_eq!(a[1].last, "Question", "msg falls back to the title");
        assert_eq!(c.row(0).unwrap()["block_id"], "block:a");
        assert_eq!(c.summary(0), "1 blocked · 1 working · 1 idle · waiting longest: lane-b");
        assert!(c.caption(0, 1_796_522_400 + 720).unwrap().contains("working for 12m"));
    }

    #[test]
    fn tasks_from_json_and_markdown() {
        let c = data(
            "tasks",
            "fields = { owner = \"who\" }",
            json!([{"title": "a", "done": true, "who": "lead"}, {"title": "b", "done": false}, {"title": "c", "status": "blocked"}]),
        );
        assert_eq!(c.summary(0), "1/3 done · 1 blocked");
        let Collab::Tasks(t) = &c else { panic!() };
        assert_eq!((t[0].owner.as_str(), t[2].state), ("lead", State::Blocked));
        let md = "# Plan\n- [x] write brief @lead\n- [ ] gallery spec @recipes\n- [-] port motion\nnot a task\n- [!] approvals UX @agents";
        let c = data("tasks", "", json!(md));
        let Collab::Tasks(t) = &c else { panic!() };
        assert_eq!(t.len(), 4);
        assert_eq!((t[0].title.as_str(), t[0].owner.as_str()), ("write brief", "lead"));
        assert_eq!(t[2].state, State::Working);
        assert_eq!(t[3].state, State::Blocked);
        assert_eq!(c.summary(0), "1/4 done · 1 blocked");
    }

    #[test]
    fn job_progress_timing_and_eta() {
        let t0 = 1_796_522_400;
        let c = data(
            "jobprogress",
            "",
            json!({"steps": [
                {"name": "build", "state": "done", "started": t0, "ended": t0 + 60},
                {"name": "test", "state": "done", "secs": 120},
                {"name": "migrate", "state": "running", "started": t0 + 180},
                {"name": "deploy", "state": "pending"}
            ]}),
        );
        let Collab::Job(steps) = &c else { panic!() };
        let t = job_timing(steps, t0 + 210);
        assert_eq!(t.current, Some(2));
        assert_eq!(t.done, 2);
        assert_eq!(t.elapsed, Some(210));
        assert_eq!(t.eta, Some(60 + 90), "mean of 60 and 120 for each step left");
        assert!(t.ratio > 0.5 && t.ratio < 0.75, "{}", t.ratio);
        assert!(c.summary(t0 + 210).starts_with("step 3 of 4: migrate"));
    }

    #[test]
    fn logs_parse_times_and_levels() {
        let c = data(
            "log",
            "",
            json!("02:41:07 INFO fetched 12 rows\n02:41:09 [WARN] slow response\nplain line\n2026-12-06T02:41:12Z level=error connection reset"),
        );
        let Collab::Log(l) = &c else { panic!() };
        assert_eq!(l.len(), 4);
        assert_eq!((l[0].time.as_str(), l[0].level, l[0].text.as_str()), ("02:41:07", Level::Info, "fetched 12 rows"));
        assert_eq!(l[1].word, "WARN");
        assert_eq!((l[2].level, l[2].text.as_str()), (Level::None, "plain line"));
        assert_eq!(l[3].level, Level::Error);
        assert_eq!(c.summary(0), "4 lines · 1 error");
    }

    /// Review finding 4: two events in one second, sent oldest first.
    #[test]
    fn feed_orders_events_in_one_second_by_their_milliseconds() {
        let c = data(
            "feed",
            "",
            json!([{"at": "2026-12-05T05:00:00.100Z", "who": "ci", "what": "started"}, {"at": "2026-12-05T05:00:00.900Z", "who": "ci", "what": "passed"}]),
        );
        let Collab::Feed(e) = &c else { panic!() };
        assert_eq!(e[0].what, "passed");
        assert_eq!(c.summary(0), "2 events · latest: ci · passed");
        // Verify round, finding 4: --json gave both the same numeric time.
        let j = c.json(0);
        assert_eq!((j["items"][0]["at_ms"].clone(), j["items"][1]["at_ms"].clone()), (json!(1796446800900i64), json!(1796446800100i64)));
        assert_eq!((epoch_ms(&json!(1796500000.25)), epoch_ms(&json!(1796500000250i64))), (Some(1796500000250), Some(1796500000250)));
    }

    #[test]
    fn feed_newest_first_and_days() {
        let t0 = 1_796_522_400; // 2026-12-06T02:00:00Z
        let c = data(
            "feed",
            "",
            json!([{"at": t0 - 86_400, "who": "owner", "what": "approved"}, {"at": t0, "who": "lead", "what": "merged"}]),
        );
        let Collab::Feed(e) = &c else { panic!() };
        assert_eq!(e[0].what, "merged");
        assert_eq!(day_label(t0, t0, &TimeZone::UTC), "Today");
        assert_eq!(day_label(t0 - 86_400, t0, &TimeZone::UTC), "Yesterday");
        assert_eq!(day_label(t0 - 3 * 86_400, t0, &TimeZone::UTC), "Thu 3 Dec");
    }

    #[test]
    fn kanban_lanes_in_order() {
        let c = data(
            "kanban",
            "lanes = [\"todo\", \"doing\", \"done\"]",
            json!([{"title": "a", "status": "done"}, {"title": "b", "status": "todo"}, {"title": "c", "status": "review"}, {"title": "d", "status": "Todo"}]),
        );
        let Collab::Kanban { lanes, cards } = &c else { panic!() };
        assert_eq!(lanes, &["todo", "doing", "done", "review"]);
        assert_eq!(cards.iter().map(|c| c.title.as_str()).collect::<String>(), "bdac");
        assert_eq!(c.summary(0), "todo 2 · doing 0 · done 1 · review 1");
    }

    #[test]
    fn approvals_alerts_and_checks() {
        let c = data(
            "approvals",
            "",
            json!([{"what": "deploy", "who": "lead", "risk": "high"}, {"what": "read mail", "who": "agent", "risk": "low", "status": "approved"}]),
        );
        assert_eq!(c.summary(0), "1 waiting · 1 high risk");
        assert_eq!(c.row(0).unwrap()["what"], "deploy");

        let c = data(
            "alert",
            "",
            json!([{"severity": "warning", "message": "slow"}, {"severity": "ok", "message": "fine"}, {"severity": "critical", "message": "disk full"}]),
        );
        assert_eq!(c.summary(0), "critical: disk full");
        assert_eq!(c.len(), 2, "ok conditions are not alerts");
        assert_eq!(data("alert", "", json!([])).summary(0), "all clear");

        let c = data("checks", "", json!({"api": "up", "db": {"status": "down", "latency_ms": 812}, "cache": true}));
        assert_eq!(c.summary(0), "2/3 up · down: db");
        assert_eq!(c.caption(1, 0).unwrap(), "db · down · 812ms");
    }

    #[test]
    fn inspect_flattens_a_tree() {
        let c = data("inspect", "", json!({"a": {"b": [1, 2]}, "c": "x"}));
        let Collab::Inspect(n) = &c else { panic!() };
        let paths: Vec<&str> = n.iter().map(|n| n.path.as_str()).collect();
        assert_eq!(paths, ["(root)", "a", "a.b", "a.b[0]", "a.b[1]", "c"]);
        assert_eq!((n[1].end, n[2].children), (5, Some(2)));
        assert_eq!(c.caption(3, 0).unwrap(), "a.b[0] = 1");
        assert_eq!(c.caption(5, 0).unwrap(), "c = \"x\"");
        assert_eq!(c.summary(0), "2 keys");
    }

    #[test]
    fn diffstat_from_numstat_and_json() {
        let c = data("diffstat", "", json!("120\t14\tsrc/dash/ui.rs\n840\t0\tsrc/dash/collab.rs\n-\t-\tlogo.png"));
        assert_eq!(c.summary(0), "3 files · +960 −14");
        assert_eq!(c.caption(2, 0).unwrap(), "logo.png · binary");
        let c = data("diffstat", "", json!({"files": [{"filename": "a.rs", "additions": 3, "deletions": 1}]}));
        assert_eq!(c.caption(0, 0).unwrap(), "a.rs · +3 −1");
    }

    #[test]
    fn needs_keep_who_waits_and_the_oldest_first() {
        let c = data(
            "needs",
            "",
            json!({"blocks": [
                {"label": "a", "state": "working", "msg": "busy"},
                {"label": "b", "state": "blocked", "msg": "Merge now?", "since": 1_000_000_600, "window": "Main"},
                {"label": "c", "state": "error", "msg": "tests failed", "since": 1_000_000_000},
                {"label": "d", "state": "idle"}
            ]}),
        );
        let Collab::Needs(n) = &c else { panic!() };
        let order: Vec<&str> = n.iter().map(|a| a.label.as_str()).collect();
        assert_eq!(order, ["c", "b"], "only blocked and failed, oldest first");
        assert_eq!(c.caption(1, 1_000_001_200).unwrap(), "b · blocked for 10m · Main · Merge now?");
        assert_eq!(c.summary(1_000_001_200), "2 waiting on you · longest: c for 20m");
        assert_eq!(data("needs", "", json!([{"state": "idle"}])).summary(0), "nobody is waiting on you");
    }

    #[test]
    fn calls_read_exit_codes_and_output() {
        let c = data(
            "calls",
            "",
            json!([
                {"command": ["cargo", "test"], "exit": 101, "duration": "38s", "output": "a\nb"},
                {"command": "ls", "exit": 0, "output": ["x"]},
                {"verb": "Edited", "command": "a.rs", "status": "ok"},
                {"command": "sleep 9"}
            ]),
        );
        let Collab::Calls(x) = &c else { panic!() };
        assert_eq!((x[0].call.as_str(), x[0].state, x[0].word.as_str()), ("cargo test", State::Error, "exit 101"));
        assert_eq!(x[0].output, ["a", "b"], "text output keeps its lines");
        assert_eq!(x[0].secs, Some(38.0));
        assert_eq!((x[1].state, x[1].word.as_str()), (State::Done, "ok"));
        assert_eq!((x[2].verb.as_str(), x[2].state), ("Edited", State::Done));
        assert_eq!((x[3].state, x[3].word.as_str()), (State::Working, "running"), "no exit yet");
        assert_eq!(c.caption(0, 0).unwrap(), "Ran cargo test · exit 101 · 38s");
        assert_eq!(c.summary(0), "4 calls · 1 failed · 1 running · last: Ran sleep 9 running");
    }

    #[test]
    fn quota_says_the_level_in_words_and_when_it_resets() {
        let c = data(
            "quota",
            "",
            json!({"meters": [
                {"name": "context", "used": 124000, "limit": 200000, "unit": "tokens"},
                {"name": "5-hour", "used": 86, "limit": 100, "unit": "%", "resets": 1_000_004_380},
                {"name": "spend", "used": 25.5, "limit": 25, "unit": "usd"},
                {"name": "cache", "used": 1240000, "unit": "tokens"},
                {"name": "no number", "used": "n/a"}
            ]}),
        );
        assert_eq!(c.len(), 4, "a meter needs a number");
        let now = 1_000_000_000;
        assert_eq!(c.caption(0, now).unwrap(), "context · 62% · 124k of 200k tokens");
        assert_eq!(c.caption(1, now).unwrap(), "5-hour · 86% high · resets in 1h 13m");
        assert_eq!(c.caption(2, now).unwrap(), "spend · 102% full · $25.50 of $25.00");
        assert_eq!(c.caption(3, now).unwrap(), "cache · 1.2M tokens");
        assert_eq!(c.summary(now), "context 62% · 5-hour 86% · spend 102% · cache 1.2M tokens");
    }

    #[test]
    fn diff_numbers_both_sides_and_ends_hunks_by_their_counts() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/gallery/data/patch.json")).unwrap();
        let c = data("diff", "", serde_json::from_str(&text).unwrap());
        let Collab::Patch(x) = &c else { panic!() };
        assert_eq!(c.summary(0), "2 files · +5 −3 · 3 hunks");
        let removed = x.iter().find(|l| l.text == "    let frame = FRAMES[step as usize % 8];").unwrap();
        assert_eq!((removed.kind, removed.old, removed.new), (PatchKind::Remove, Some(13), None));
        let added = x.iter().find(|l| l.text == "            State::Busy => \"working\",").unwrap();
        assert_eq!((added.kind, added.new, added.file.as_str()), (PatchKind::Add, Some(43), "src/clock.rs"));
        let dashes = x.iter().find(|l| l.text == "-- spinners: smooth").unwrap();
        assert_eq!((dashes.kind, dashes.old), (PatchKind::Remove, Some(3)), "--- inside a hunk is a removed line");
        assert_eq!(x.last().unwrap().kind, PatchKind::Meta);
        let blank = x.iter().find(|l| l.file == "docs/MOTION.md" && l.old == Some(2)).unwrap();
        assert_eq!((blank.kind, blank.new), (PatchKind::Context, Some(2)));
        assert_eq!(c.caption(x.iter().position(|l| l == added).unwrap(), 0).unwrap(), "src/clock.rs:43 · added ·             State::Busy => \"working\",");
        assert_eq!(c.json(0)["kind"], "diff");
        assert_eq!(data("diffstat", "", json!("1\t2\ta")).json(0)["kind"], "diffstat");
    }

    #[test]
    fn thread_oldest_first() {
        let c = data(
            "thread",
            "",
            json!([{"from": "lead", "text": "second", "at": 20}, {"from": "me", "text": "first", "at": 10}]),
        );
        let Collab::Thread(m) = &c else { panic!() };
        assert_eq!(m.len(), 2);
        assert_eq!(m[1].who, "me");
        assert!(!m[0].me && m[1].me);
    }

    #[test]
    fn spec_errors_name_the_roles() {
        let bad = "title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"x\"]\ntool = \"list\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\nkind = \"agents\"\nfields = { colour = \"x\" }\nlanes = [\"a\"]\n[[panel]]\ntitle = \"c\"\nkind = \"clock\"\nzones = [\"Mars/Olympus\"]";
        let err = Dashboard::parse(bad).unwrap_err().to_string();
        assert!(err.contains("roles: label, state, since, last"), "{err}");
        assert!(err.contains("Mars/Olympus"), "{err}");
        let ok = "title = \"t\"\n[[panel]]\ntitle = \"c\"\nkind = \"clock\"\nzones = [\"local\", \"UTC\", \"America/New_York\"]\nuntil = \"2026-12-07T09:00:00Z\"";
        let d = Dashboard::parse(ok).unwrap();
        let cfg = d.panels[0].collab.as_ref().unwrap();
        assert_eq!(cfg.zones[2].label, "New York");
        assert_eq!(cfg.until, Some(1_796_634_000));
        let PanelData::Collab(Collab::Clock { until, .. }) = eval_panel(&d.panels[0], None).unwrap() else {
            panic!()
        };
        assert_eq!(until, Some(1_796_634_000));
    }
}
