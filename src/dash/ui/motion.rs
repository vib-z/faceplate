//! Motion panels (progress, steps, meter, heartbeat, status, queue, transfer,
//! level, tape, countdown, typewriter, toggle, listening) and the motion the
//! whole dashboard uses: the needle while refreshing, a KPI that settles in
//! eighths, a ping on a panel whose data just changed, new rows that cascade
//! in, a breathing mark on whatever waits for the owner, and a skeleton with
//! a scan where data is still loading. `frames` draws only on change.
//!
//! Drawing is a pure function of (data, frame, wall clock). `Clock` pins both
//! for tests; `still` (reduced motion, `--print`) rests every animation on its
//! most informative frame. Every state is a glyph plus a word, never colour
//! alone, so `rex capture` and `--print` carry it as text.

use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use serde_json::Value;

use super::{Dash, Hit, big_text};
use crate::dash::mapping::{NumFmt, fmt_num, to_number};
use crate::dash::model::PanelData;
use crate::dash::model::motion::Item;
use crate::dash::spec::Kind;
use crate::motion as m;

mod alarm;
pub(crate) mod enter;
mod frames;
pub(super) mod grow;
mod line;
pub(crate) mod moves;
mod pace;
mod reshape;
mod switches;
pub(super) mod wipe;
pub use frames::Frames;

/// What a drawing reads the time from.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    /// A fixed frame (tests); None follows the process clock.
    pub pinned: Option<u64>,
    /// Reduced motion: every animation rests on its still frame.
    pub still: bool,
    /// A fixed wall clock in Unix seconds (tests); None reads the system.
    pub now: Option<i64>,
    /// Set while drawing when anything on screen animates, so the next tick
    /// draws again; otherwise the dashboard waits for data, input or the
    /// next second.
    pub moving: bool,
}

/// The values `flash` saw in one panel since its data last changed. A whole
/// frame counts them. After that, when over half changed at once, none
/// flash, since that is a new picture and not news about one number.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Tally {
    rev: u64,
    seen: usize,
    changed: usize,
    counted: bool,
    flashed: bool,
}

impl Tally {
    fn quiet(&self) -> bool {
        self.changed > 1 && self.changed * 2 > self.seen
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tick {
    pub frame: u64,
    pub still: bool,
}

impl Tick {
    pub fn t(self) -> f64 {
        m::secs(self.frame)
    }
}

/// A note that something finished, failed or now waits for the owner. It
/// shows for four seconds; every one stays in the log `@` opens.
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub frame: u64,
    /// Unix seconds, for the log.
    pub at: i64,
    pub state: State,
    pub text: String,
}

/// Four seconds of frames.
const TOAST_FRAMES: u64 = 40;
/// Every one-shot effect after a change ends within this many frames.
const ONE_SHOT: u64 = 24;
/// Most frames a cascade takes: up to this many new rows arrive one a
/// frame; more arrive a few a frame.
const CASCADE: usize = 8;

/// A row's identity for the cascade: its first text, or for a log, feed or
/// thread its whole line.
fn row_key(d: &PanelData, k: usize) -> Option<String> {
    use crate::dash::collab::Collab;
    match d {
        PanelData::List(items) => items.get(k).map(|x| x.0.clone()),
        PanelData::Table { cells, .. } => cells.get(k)?.first().cloned(),
        PanelData::Motion(items) => items.get(k).map(|x| x.label.clone()),
        PanelData::Collab(Collab::Log(x)) => x.get(k).map(|x| format!("{} {}", x.time, x.text)),
        PanelData::Collab(Collab::Feed(x)) => x.get(k).map(|x| format!("{} {} {}", x.when, x.who, x.what)),
        PanelData::Collab(Collab::Thread(x)) => x.get(k).map(|x| format!("{:?} {} {}", x.at, x.who, x.text)),
        PanelData::Card(c) => c.key(k),
        _ => None,
    }
}
/// The log keeps this many.
const TOAST_LOG: usize = 500;

/// A state word sorted into Rex's program-status words (OSC 7501): what it
/// means for the person watching. Each has a static glyph; the data's own
/// word is always printed beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Done,
    Error,
    Working,
    Blocked,
    Idle,
    Unknown,
}

impl State {
    /// Glyph plus word, as Rex and the research report spell them.
    pub fn glyph(self) -> &'static str {
        match self {
            State::Done => m::CHECK,
            State::Error => "✕",
            State::Working => "◐",
            State::Blocked => "▲",
            State::Idle => "○",
            State::Unknown => "·",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            State::Done => "done",
            State::Error => "error",
            State::Working => "working",
            State::Blocked => "blocked",
            State::Idle => "idle",
            State::Unknown => "unknown",
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many state words were classified, for the rail's test.
    pub static CLASSIFIED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub fn classify(word: &str) -> State {
    #[cfg(test)]
    CLASSIFIED.with(|n| n.set(n.get() + 1));
    let w = word.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    match w.as_str() {
        "done" | "ok" | "success" | "succeeded" | "successful" | "complete" | "completed"
        | "passed" | "pass" | "finished" | "merged" | "resolved" | "closed" | "shipped"
        | "deployed" | "yes" | "true" | "ready" | "healthy" | "up" | "green" => State::Done,
        "failed" | "fail" | "failure" | "error" | "errored" | "crashed" | "broken" | "rejected"
        | "down" | "red" | "timed_out" | "timeout" | "unhealthy" => State::Error,
        "working" | "running" | "active" | "in_progress" | "inprogress" | "busy" | "started"
        | "building" | "deploying" | "thinking" | "processing" | "syncing" | "loading"
        | "refreshing" | "testing" | "executing" | "doing" | "live" | "queued_running" => {
            State::Working
        }
        "waiting" | "blocked" | "needs_input" | "awaiting" | "awaiting_approval" | "approval"
        | "needs_review" | "review" | "input_required" | "asking" | "question" | "permission" => {
            State::Blocked
        }
        "idle" | "queued" | "pending" | "scheduled" | "paused" | "stopped" | "sleeping"
        | "inactive" | "off" | "skipped" | "cancelled" | "canceled" | "new" | "todo" | "open"
        | "no" | "false" => State::Idle,
        _ => State::Unknown,
    }
}

/// Motion kinds whose items are rows that select and scroll like a list.
pub fn scrolls(k: Kind) -> bool {
    matches!(
        k,
        Kind::Progress
            | Kind::Steps
            | Kind::Meter
            | Kind::Heartbeat
            | Kind::Status
            | Kind::Queue
            | Kind::Transfer
            | Kind::Countdown
            | Kind::Toggle
            | Kind::Listening
    )
}

/// Time left: "4:12 left", "42m left", "2h 10m left", "3d 4h left";
/// "overdue 3m" once it has passed.
pub fn fmt_left(secs: f64) -> String {
    if secs <= 0.0 {
        return format!("overdue {}", short(-secs));
    }
    let s = secs.ceil() as i64;
    match s {
        s if s < 600 => format!("{}:{:02} left", s / 60, s % 60),
        s => format!("{} left", short(s as f64)),
    }
}

/// A span of time, short: "42s", "12m", "2h 10m", "3d 4h".
pub fn short(secs: f64) -> String {
    let s = secs.max(0.0).round() as i64;
    match s {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => match s % 3600 / 60 {
            0 => format!("{}h", s / 3600),
            mm => format!("{}h {mm}m", s / 3600),
        },
        s => match s % 86_400 / 3600 {
            0 => format!("{}d", s / 86_400),
            hh => format!("{}d {hh}h", s / 86_400),
        },
    }
}

/// An age to the second under a minute: "just now", "32s ago", "3m ago".
pub fn ago(secs: f64) -> String {
    match secs {
        s if s < 5.0 => "just now".into(),
        s => format!("{} ago", short(s)),
    }
}

/// How long something took: "3.1s" under a minute, else as `short`.
pub fn took(secs: f64) -> String {
    if secs < 60.0 {
        format!("{secs:.1}s")
    } else {
        short(secs)
    }
}

/// The pieces of one row: a glyph, the right-hand text, and whether it draws
/// a graphic (bar, pulse, dots) between the label and the text.
struct Parts {
    glyph: Option<Span<'static>>,
    text: Vec<Span<'static>>,
    graphic: bool,
    label: Style,
}

fn width(spans: &[Span]) -> usize {
    spans.iter().map(Span::width).sum()
}

/// `s` in exactly `w` cells: padded, or cut with a `…`.
fn pad(s: &str, w: usize) -> String {
    if s.chars().count() <= w {
        return format!("{s:<w$}");
    }
    let t: String = s.chars().take(w.saturating_sub(1)).collect();
    if w == 0 { t } else { format!("{t}…") }
}

impl Dash {
    pub(super) fn tick(&self) -> Tick {
        let c = self.clock.get();
        Tick {
            frame: c.pinned.unwrap_or_else(m::frame),
            still: c.still || self.print,
        }
    }

    /// Rest every animation on its still frame from now on (reduced motion,
    /// `motion = false`, and every `--print` snapshot).
    pub fn hold_still(&self) {
        let mut c = self.clock.get();
        c.still = true;
        self.clock.set(c);
    }

    pub(in crate::dash::ui) fn wall(&self) -> i64 {
        self.clock.get().now.unwrap_or_else(crate::views::now)
    }

    /// This frame animates: draw again on the next tick.
    pub(super) fn moving(&self) {
        let mut c = self.clock.get();
        c.moving = true;
        self.clock.set(c);
    }

    /// Frames since panel `i`'s data last changed; None when still or never.
    /// The one-shot effects that read it (ping, settle, flash, check,
    /// cascade, typewriter, alarm) all finish within `ONE_SHOT` frames.
    pub(super) fn since(&self, i: usize, tick: Tick) -> Option<u64> {
        if tick.still {
            return None;
        }
        let s = tick.frame.saturating_sub(self.panels[i].changed?);
        if s < ONE_SHOT {
            self.moving();
        }
        Some(s)
    }

    /// The refresh needle: Cursor's two-cell needle, a step a frame.
    pub(super) fn needle(&self) -> String {
        let t = self.tick();
        if t.still {
            "⠒⠤".into()
        } else {
            self.moving();
            m::needle(t.t(), 0.8, 8, 1)
        }
    }

    /// The one-shot ping on a panel whose data just changed after a quiet
    /// spell.
    pub(super) fn ping(&self, i: usize) -> Option<&'static str> {
        let tick = self.tick();
        let at = self.panels[i].pinged.filter(|_| !tick.still)?;
        let g = m::ping_glyph(tick.frame.saturating_sub(at))?;
        self.moving();
        Some(g)
    }

    /// Cascade: the rows of panel `i` that came with its last change and
    /// have not arrived yet, by row index. New rows arrive top down, one a
    /// frame (a few a frame when many came), within `CASCADE` frames. Rows
    /// already there keep their place throughout. On first data (and when
    /// the board opens on data it had) a list and the people and agents
    /// kinds cascade every row in the same way. Reduced motion draws every
    /// row at once. A list, table, log or feed drawer skips the rows marked
    /// here.
    pub(crate) fn arriving(&self, i: usize) -> Vec<bool> {
        let ps = &self.panels[i];
        let (Some(s), Ok(now)) = (self.since(i, self.tick()), &ps.data) else {
            return vec![];
        };
        if s >= CASCADE as u64 {
            return vec![];
        }
        let Some(before) = &ps.before else {
            use crate::dash::spec::Kind::*;
            let rows = matches!(
                self.dash.panels[i].kind,
                List | Agents
                    | Tasks
                    | Approvals
                    | Alert
                    | Checks
                    | Needs
                    | Kanban
                    | Thread
                    | DiffStat
                    | JobProgress
                    | Inspect
                    | Diff
                    | Progress
                    | Meter
                    | Heartbeat
                    | Status
                    | Queue
                    | Transfer
                    | Countdown
                    | Toggle
                    | Agenda
                    | Log
                    | Feed
                    | Steps
                    | Calls
                    | Quota
                    | Notifications
            );
            return if rows { Self::cascade(vec![true; now.len()], s) } else { vec![] };
        };
        let mut old: std::collections::HashMap<String, usize> = Default::default();
        for k in 0..before.len() {
            if let Some(key) = row_key(before, k) {
                *old.entry(key).or_default() += 1;
            }
        }
        let new: Vec<bool> = (0..now.len())
            .map(|k| match row_key(now, k).map(|key| old.get_mut(&key)) {
                Some(Some(n)) if *n > 0 => {
                    *n -= 1;
                    false
                }
                Some(_) => true,
                None => false,
            })
            .collect();
        Self::cascade(new, s)
    }

    /// Of the `new` rows, those not yet arrived `s` frames in.
    /// `arriving`, with first data ranked over just the items in view, in
    /// their order: a panel that opens on its newest rows, as a log or a chat
    /// does, cascades those in rather than rows above the view.
    pub(crate) fn arriving_in_view(&self, i: usize, shown: &[usize]) -> Vec<bool> {
        let all = self.arriving(i);
        let (Some(s), None, false) = (self.since(i, self.tick()), &self.panels[i].before, all.is_empty()) else {
            return all;
        };
        let mut new = vec![false; all.len()];
        for &j in shown {
            if let Some(n) = new.get_mut(j) {
                *n = true;
            }
        }
        Self::cascade(new, s)
    }

    fn cascade(new: Vec<bool>, s: u64) -> Vec<bool> {
        let per = new.iter().filter(|n| **n).count().div_ceil(CASCADE).max(1);
        let shown = (s as usize + 1) * per;
        let mut rank = 0;
        new.into_iter()
            .map(|n| {
                rank += usize::from(n);
                n && rank > shown
            })
            .collect()
    }

    /// Work in flight with no progress to show: cell-motion's Thinking, three
    /// dots rolling at 1.2 s. Reduced motion rests on Rex's `◐`. The agents
    /// lane draws its working rows with this too.
    pub(crate) fn thinking(&self, color: Color) -> Span<'static> {
        let t = self.tick();
        if t.still {
            Span::styled(State::Working.glyph(), self.st(color))
        } else {
            self.moving();
            Span::styled(m::thinking_cells(t.t()), self.st(color))
        }
    }

    /// A shade breathing at 0.4 Hz: something waits for the owner.
    pub(super) fn breathe(&self) -> &'static str {
        let t = self.tick();
        if t.still {
            "▓"
        } else {
            self.moving();
            m::breathe_text(m::breathe(t.t(), 2.5))
        }
    }

    /// A KPI's number settling on its new value in eighths (Ticker).
    pub(super) fn settling(&self, i: usize, v: &Value) -> Value {
        let tick = self.tick();
        let before = match &self.panels[i].before {
            Some(PanelData::Kpi(b)) => to_number(b),
            _ => None,
        };
        match (self.since(i, tick), before, to_number(v)) {
            (Some(s), Some(b), Some(n)) if s < m::SETTLE => {
                serde_json::Number::from_f64(m::settle(b, n, s)).map_or(v.clone(), Value::Number)
            }
            _ => v.clone(),
        }
    }

    /// The same item before the last change, matched by label.
    fn before(&self, i: usize, label: &str) -> Option<&Item> {
        match &self.panels[i].before {
            Some(PanelData::Motion(items)) => items.iter().find(|x| x.label == label),
            _ => None,
        }
    }

    /// A number stepping from its value before the change to its value now.
    fn settled(&self, i: usize, it: &Item, tick: Tick, pick: fn(&Item) -> Option<f64>) -> Option<f64> {
        let v = pick(it)?;
        match (self.since(i, tick), self.before(i, &it.label).and_then(pick)) {
            (Some(s), Some(b)) if s < m::SETTLE => Some(m::settle(b, v, s)),
            _ => Some(v),
        }
    }

    /// A changed value for 300 ms after the change: the characters from the
    /// first one that differs go BOLD, then it is plain again. The caller keeps
    /// a ▲ or ▼ beside it until the next change. Reduced motion: no flash.
    pub(super) fn flash(&self, i: usize, old: Option<&str>, new: &str, base: Style) -> Vec<Span<'static>> {
        match self.flash_from(i, old, new) {
            Some(same) => {
                let (head, tail): (String, String) =
                    (new.chars().take(same).collect(), new.chars().skip(same).collect());
                vec![Span::styled(head, base), Span::styled(tail, base.add_modifier(Modifier::BOLD))]
            }
            None => vec![Span::styled(new.to_string(), base)],
        }
    }

    /// Where `new` goes bold for 300 ms after a change: from its first
    /// character that differs from `old`. None when nothing changed, under
    /// reduced motion, and when over half the panel's values changed at once.
    /// A caller drawing straight into the buffer uses this instead of `flash`.
    pub(super) fn flash_from(&self, i: usize, old: Option<&str>, new: &str) -> Option<usize> {
        let old = old.filter(|_| self.since(i, self.tick()).is_some_and(|s| s < m::SETTLE))?;
        let mut all = self.flashes.borrow_mut();
        let t = all.entry(i).or_default();
        if t.rev != self.panels[i].rev {
            *t = Tally { rev: self.panels[i].rev, ..Tally::default() };
        }
        if !t.counted {
            t.seen += 1;
            t.changed += usize::from(old != new);
        }
        if old == new || (t.counted && t.quiet()) {
            return None;
        }
        t.flashed |= !t.counted;
        Some(old.chars().zip(new.chars()).take_while(|(a, b)| a == b).count())
    }

    /// Ends a frame's count of the values `flash` saw. True when a panel that
    /// turned out mostly changed flashed some values before that was known,
    /// so the frame must be drawn again.
    pub(super) fn counted_flashes(&self) -> bool {
        self.flashes.borrow_mut().values_mut().filter(|t| !t.counted).fold(false, |again, t| {
            t.counted = true;
            again | (t.flashed && t.quiet())
        })
    }

    fn fetched_at(&self, i: usize) -> Option<i64> {
        self.dash.panels[i]
            .source
            .and_then(|s| self.sources[s].now.as_ref())
            .map(|f| f.at)
    }

    /// A heartbeat's age in seconds, or a countdown's time left.
    fn age(&self, i: usize, it: &Item) -> Option<f64> {
        let now = self.wall() as f64;
        let since_fetch = self.fetched_at(i).map_or(0.0, |at| now - at as f64);
        match (it.value, it.other) {
            (Some(at), _) => Some(now - at),
            (None, Some(age)) => Some(age + since_fetch),
            _ => None,
        }
    }

    fn left(&self, i: usize, it: &Item) -> Option<f64> {
        let now = self.wall() as f64;
        let since_fetch = self.fetched_at(i).map_or(0.0, |at| now - at as f64);
        match (it.value, it.other) {
            (Some(due), _) => Some(due - now),
            (None, Some(left)) => Some(left - since_fetch),
            _ => None,
        }
    }

    /// One item for the whole result (no rows, or rows reduced by `agg`).
    fn single(&self, i: usize) -> bool {
        let p = &self.dash.panels[i];
        p.rows.is_none()
            || (p.agg.is_some()
                && matches!(
                    p.kind,
                    Kind::Progress | Kind::Meter | Kind::Queue | Kind::Transfer
                ))
    }

    /// A reading's tone and word from the panel's `warn` and `bad`. When
    /// `warn` is above `bad`, low readings are the bad ones.
    pub(in crate::dash::ui) fn tone(&self, i: usize, v: f64) -> Option<(Color, &'static str)> {
        let p = &self.dash.panels[i];
        let pal = &self.palette;
        let low = matches!((p.warn, p.bad), (Some(w), Some(b)) if w > b);
        let past = |t: f64| if low { v <= t } else { v >= t };
        if p.bad.is_some_and(past) {
            Some((pal.bad, "bad"))
        } else if p.warn.is_some_and(past) {
            Some((pal.warn, "warn"))
        } else {
            None
        }
    }

    pub(super) fn motion_height(&self, i: usize) -> u16 {
        let n = self.len(i) as u16;
        let kind = self.dash.panels[i].kind;
        if self.single(i) && scrolls(kind) {
            return match kind {
                Kind::Status | Kind::Toggle => 3,
                Kind::Listening => 4,
                Kind::Countdown => 6,
                _ => 5,
            };
        }
        match kind {
            Kind::Level => 7,
            Kind::Tape => 3,
            Kind::Typewriter => 8,
            _ => (n + 2).clamp(3, 14),
        }
    }

    // -----------------------------------------------------------------------
    // Toasts
    // -----------------------------------------------------------------------

    pub(super) fn toast(&mut self, state: State, text: String) {
        let t = Toast {
            frame: self.tick().frame,
            at: self.wall(),
            state,
            text: crate::dash::command::visible(&crate::translate::truncate(&text)),
        };
        self.toasts.push(t);
        if self.toasts.len() > TOAST_LOG {
            self.toasts.remove(0);
        }
    }

    /// Items of panel `i` that just finished, failed or started waiting for
    /// the owner. Many at once make one toast.
    pub(super) fn toast_changes(&mut self, i: usize) {
        let kind = self.dash.panels[i].kind;
        if matches!(kind, Kind::Meter | Kind::Level | Kind::Kpi | Kind::StatCard | Kind::Odometer) || kind.is_charts2() {
            return self.toast_crossings(i);
        }
        if kind.is_card() {
            return self.card_toasts(i);
        }
        if kind == Kind::Calls {
            return self.tool_call_toasts(i);
        }
        if crate::dash::motion2::is_motion2(kind) {
            return self.motion2_toasts(i);
        }
        if !matches!(kind, Kind::Status | Kind::Steps | Kind::Progress) {
            return;
        }
        let Ok(PanelData::Motion(items)) = &self.panels[i].data else {
            return;
        };
        let mut news = vec![];
        for it in items {
            let Some(b) = self.before(i, &it.label) else {
                continue;
            };
            let (was, now) = (self.item_state(i, b), self.item_state(i, it));
            if was != now && matches!(now, State::Done | State::Error | State::Blocked) {
                let word = match kind {
                    Kind::Status => it.state.clone(),
                    _ => now.word().to_string(),
                };
                news.push((now, format!("{} {word}", it.label)));
            }
        }
        let title = self.dash.panels[i].title.clone();
        match news.len() {
            0 => {}
            1..=3 => {
                for (st, text) in news {
                    self.toast(st, format!("{title}: {text}"));
                }
            }
            n => {
                let worst = [State::Error, State::Blocked, State::Done]
                    .into_iter()
                    .find(|s| news.iter().any(|x| x.0 == *s))
                    .unwrap_or(State::Done);
                self.toast(worst, format!("{title}: {n} changed"));
            }
        }
    }

    /// The toasts younger than four seconds, newest on top, at the right:
    /// in the first rows under the page tabs and the number strip that hold
    /// no panel's first line (its title row, or a one-line panel). A full
    /// board has no such rows: there the newest toast is one row at the
    /// bottom, with how many more are live.
    pub(super) fn live_toasts(&self, area: Rect) -> Vec<&Toast> {
        if self.print || area.width < 12 || area.height < 3 {
            return vec![];
        }
        let tick = self.tick();
        self.toasts
            .iter()
            .rev()
            .filter(|t| tick.frame.saturating_sub(t.frame) < TOAST_FRAMES)
            .take((usize::from(area.height) - 2).min(3))
            .collect()
    }

    pub(super) fn draw_toasts(&self, f: &mut Frame, area: Rect, live: &[&Toast]) {
        if live.is_empty() {
            return;
        }
        // Drawn until each one's four seconds are up.
        self.moving();
        let pal = &self.palette;
        let inner_w = live.iter().map(|t| t.text.chars().count() + 2).max().unwrap_or(0).max(7);
        let w = (inner_w as u16 + 2).min(area.width);
        let h = live.len() as u16 + 2;
        let (kept, start) = {
            let hits = self.hits.borrow();
            let kept: Vec<u16> = hits
                .iter()
                .filter(|(_, h)| matches!(h, Hit::Title(_) | Hit::Tab(_) | Hit::Strip(_) | Hit::More(_)))
                .map(|(r, _)| r.y)
                .collect();
            let start = hits.iter().filter(|(_, h)| matches!(h, Hit::Panel(_))).map(|(r, _)| r.y).min();
            (kept, start.unwrap_or(area.y).max(area.y))
        };
        let tone = |s: State| match s {
            State::Done => pal.good,
            State::Error => pal.bad,
            State::Blocked => pal.warn,
            _ => pal.text,
        };
        let last = area.bottom().saturating_sub(h).max(start);
        let Some(y) = (start..=last).find(|&y| (y..y + h).all(|r| !kept.contains(&r))) else {
            // A full board: the newest toast takes one row at the bottom, so
            // it covers one line, not three.
            let t = live[0];
            let more = if live.len() > 1 { format!(" +{}", live.len() - 1) } else { String::new() };
            let line = Line::from(vec![
                Span::styled(format!(" {} ", t.state.glyph()), self.st(tone(t.state))),
                Span::styled(t.text.clone(), self.st(pal.text)),
                Span::styled(format!("{more}  @ log"), self.st(pal.muted)),
            ]);
            let w = (line.width() as u16).min(area.width);
            let r = Rect::new(area.right() - w, area.bottom() - 1, w, 1);
            f.render_widget(ratatui::widgets::Clear, r);
            f.render_widget(Paragraph::new(line), r);
            self.hit(r, Hit::Toast);
            return;
        };
        let r = Rect::new(area.right() - w, y, w, h.min(area.bottom().saturating_sub(y)));
        let lines: Vec<Line> = live
            .iter()
            .map(|t| {
                Line::from(vec![
                    Span::styled(format!("{} ", t.state.glyph()), self.st(tone(t.state))),
                    Span::styled(t.text.clone(), self.st(pal.text)),
                ])
            })
            .collect();
        f.render_widget(ratatui::widgets::Clear, r);
        f.render_widget(
            Paragraph::new(lines).block(
                ratatui::widgets::Block::bordered()
                    .border_type(ratatui::widgets::BorderType::Rounded)
                    .border_style(self.st(pal.line))
                    .title(Line::from(Span::styled(" @ log ", self.st(pal.muted))).right_aligned()),
            ),
            r,
        );
        // A toast draws data over whatever panel is under it: what it says
        // is its own, never that panel's.
        self.hit(r, Hit::Toast);
    }

    /// The log of every toast, newest first.
    pub(super) fn open_toasts(&mut self) {
        let lines = if self.toasts.is_empty() {
            vec!["no notifications yet".to_string()]
        } else {
            self.toasts
                .iter()
                .rev()
                .map(|t| {
                    let when = crate::dash::model::motion::utc(t.at as f64);
                    let time = when.get(11..19).unwrap_or(&when).to_string();
                    format!("{time}  {} {}", t.state.glyph(), t.text)
                })
                .collect()
        };
        self.popup = Some(super::Popup::Detail {
            title: format!("notifications · {} · times UTC", self.toasts.len()),
            lines,
            scroll: 0,
            panel: None,
        });
    }

    // -----------------------------------------------------------------------
    // Loading
    // -----------------------------------------------------------------------

    /// The panel's shape in shade glyphs, a scan sweeping across it, and the
    /// word "loading". Foreground only: the terminal's background shows.
    pub(super) fn draw_loading(&self, f: &mut Frame, i: usize, r: Rect) {
        let pal = &self.palette;
        let tick = self.tick();
        let w = r.width as usize;
        let t = if tick.still {
            0.4
        } else {
            self.moving();
            tick.t()
        };
        let sweep = m::scan(t, w, 1.6);
        if r.height < 3 {
            let line = Line::from(vec![
                Span::styled("loading ", self.st(pal.muted)),
                Span::styled(
                    m::scan_text(&m::scan(t, w.saturating_sub(8).min(24), 1.6)),
                    self.st(pal.muted),
                ),
            ]);
            f.render_widget(Paragraph::new(line), r);
            return;
        }
        if self.dash.panels[i].kind.is_charts2() {
            return self.draw_shape_loading(f, i, r, t);
        }
        let rows = r.height as usize - 1;
        let frac = |k: usize| [0.92, 0.7, 0.84, 0.55, 0.76, 0.4, 0.64][k % 7];
        let shape: Vec<(usize, usize)> = match self.dash.panels[i].kind {
            // Big digits in the middle.
            Kind::Kpi | Kind::Odometer | Kind::Gauge => {
                let bw = (w * 2 / 5).max(3);
                (0..rows.min(3)).map(|_| ((w - bw) / 2, bw)).collect()
            }
            // A header, then full rows.
            Kind::Table => (0..rows).map(|k| (0, if k == 0 { w * 3 / 5 } else { w })).collect(),
            // A chart: a rising floor of columns.
            Kind::Line | Kind::Sparkline | Kind::Level => (0..rows)
                .map(|k| {
                    let fill = w * (k + 1) / rows.max(1);
                    (w - fill, fill)
                })
                .collect(),
            Kind::Tape | Kind::Status | Kind::Countdown => (0..rows.min(1)).map(|_| (0, w)).collect(),
            k if k.is_card() => self.card_shape(i, w, rows),
            _ => (0..rows)
                .map(|k| (0, ((w as f64) * frac(k)).round() as usize))
                .collect(),
        };
        for (k, (x0, len)) in shape.iter().enumerate() {
            let s: String = (*x0..(x0 + len).min(w))
                .map(|x| match sweep[x] {
                    a if a > 0.0 => m::SHADES[(a * 4.0).round().clamp(2.0, 4.0) as usize],
                    _ => m::SHADES[1],
                })
                .collect();
            f.render_widget(
                Paragraph::new(Span::styled(s, self.st(pal.line))),
                Rect::new(r.x + *x0 as u16, r.y + k as u16, (*len as u16).min(r.width), 1),
            );
        }
        f.render_widget(
            Paragraph::new(Span::styled("loading", self.st(pal.muted))).alignment(Alignment::Right),
            Rect::new(r.x, r.bottom() - 1, r.width, 1),
        );
    }

    // -----------------------------------------------------------------------
    // Motion panels
    // -----------------------------------------------------------------------

    pub(super) fn draw_motion(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        items: &[Item],
        color: Color,
        hovered: Option<usize>,
    ) {
        let kind = self.dash.panels[i].kind;
        if items.is_empty() {
            return self.draw_empty(f, r);
        }
        let tick = self.tick();
        match kind {
            Kind::Level => self.draw_level(f, i, r, items, color, hovered, tick),
            Kind::Tape => self.draw_tape(f, i, r, items, color, hovered, tick),
            _ if self.single(i) => self.draw_single(f, i, r, &items[0], color, tick),
            _ if r.height == 1 && items.len() > 1 => {
                let line = self.summary(i, items, color, tick, r.width as usize);
                f.render_widget(Paragraph::new(line), r);
                self.hit(r, Hit::Item(i, self.panels[i].selected));
            }
            _ => self.draw_rows(f, i, r, items, color, hovered, tick),
        }
    }

    /// The glyph for a state. Rows never loop (one loop per panel, in its
    /// title); a check that just arrived draws itself in once.
    fn state_glyph(&self, i: usize, it: &Item, st: State, tick: Tick, color: Color) -> Span<'static> {
        let pal = &self.palette;
        let c = match st {
            State::Done => pal.good,
            State::Error => pal.bad,
            State::Working => color,
            State::Blocked => pal.warn,
            State::Idle | State::Unknown => pal.muted,
        };
        let fresh = st == State::Done
            && self
                .before(i, &it.label)
                .is_some_and(|b| self.item_state(i, b) != State::Done);
        let g = match self.since(i, tick) {
            Some(s) if fresh => m::check(s),
            _ => st.glyph(),
        };
        Span::styled(g, self.st(c))
    }

    /// The panel's one loop, for its title: a breathing shade and a count
    /// while anything in it waits for the owner.
    pub(super) fn blocked_mark(&self, i: usize) -> Option<String> {
        if let Ok(PanelData::Card(c)) = &self.panels[i].data {
            return self.card_mark(i, c);
        }
        let Ok(PanelData::Motion(items)) = &self.panels[i].data else {
            return None;
        };
        if !matches!(self.dash.panels[i].kind, Kind::Status | Kind::Steps) {
            return None;
        }
        let n = items.iter().filter(|x| self.item_state(i, x) == State::Blocked).count();
        (n > 0).then(|| format!("{} {n} blocked", self.breathe()))
    }

    /// What an item's state means: a word for status, a word or a 0-1
    /// fraction for steps, completion for progress.
    fn item_state(&self, i: usize, it: &Item) -> State {
        let kind = self.dash.panels[i].kind;
        match (kind, it.value) {
            (Kind::Steps, Some(v)) if !it.state.chars().any(char::is_alphabetic) => match v {
                v if v >= 1.0 => State::Done,
                v if v > 0.0 => State::Working,
                _ => State::Idle,
            },
            (Kind::Progress, Some(v)) => match it.max {
                Some(mx) if mx > 0.0 && v >= mx => State::Done,
                _ => State::Working,
            },
            _ => classify(&it.state),
        }
    }

    fn word_color(&self, st: State) -> Color {
        let pal = &self.palette;
        match st {
            State::Done => pal.good,
            State::Error => pal.bad,
            State::Working => pal.text,
            State::Blocked => pal.warn,
            State::Idle | State::Unknown => pal.muted,
        }
    }

    fn parts(&self, i: usize, it: &Item, tick: Tick, color: Color) -> Parts {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let mut parts = Parts {
            glyph: None,
            text: vec![],
            graphic: false,
            label: self.st(pal.text),
        };
        match p.kind {
            Kind::Progress => {
                let st = self.item_state(i, it);
                if st == State::Done {
                    // A finished line collapses to its check, name and time.
                    parts.glyph = Some(self.state_glyph(i, it, st, tick, color));
                    let t = it.other.map_or_else(|| "done".to_string(), took);
                    parts.text = vec![Span::styled(t, self.st(pal.muted))];
                    parts.label = self.st(pal.muted);
                } else {
                    parts.glyph = Some(Span::raw(" "));
                    parts.graphic = true;
                    parts.text = vec![Span::styled(self.pct_text(i, it, tick), self.st(pal.text))];
                    // Once there is a previous result, every row keeps room
                    // for its pace so bars never shift.
                    if p.source.is_some_and(|s| self.sources[s].prev.is_some()) {
                        parts.text.push(match self.pace(i, it) {
                            Some(pc @ pace::Pace::Stalled(_)) => Span::styled(format!(" {:>7}", pc.short()), self.st(pal.warn)),
                            Some(pc) => Span::styled(format!(" {:>7}", pc.short()), self.st(pal.muted)),
                            None => Span::raw("        "),
                        });
                    }
                }
            }
            Kind::Meter => {
                parts.graphic = true;
                let al = self.alarm(i, it.value, self.before(i, &it.label).and_then(|b| b.value), tick);
                let mut t = vec![Span::styled(self.pct_text(i, it, tick), self.st(pal.text).add_modifier(al))];
                let word = it.value.and_then(|v| self.tone(i, v));
                t.push(match word {
                    Some((c, w)) => Span::styled(format!(" {w:<4}"), self.st(c).add_modifier(al)),
                    None if p.warn.is_some() || p.bad.is_some() => Span::raw("     "),
                    None => Span::raw(""),
                });
                parts.text = t;
            }
            Kind::Steps | Kind::Status => {
                let st = self.item_state(i, it);
                parts.glyph = Some(match (p.kind, st, it.value) {
                    // A step part done shows how far as a moon (static).
                    (Kind::Steps, State::Working, Some(v))
                        if !it.state.chars().any(char::is_alphabetic) =>
                    {
                        Span::styled(m::moon_text(v), self.st(color))
                    }
                    // An agent at work with no progress to show thinks.
                    (Kind::Status, State::Working, None) => self.thinking(color),
                    _ => self.state_glyph(i, it, st, tick, color),
                });
                let word = match (p.kind, st, it.value) {
                    (Kind::Steps, State::Working, Some(v))
                        if !it.state.chars().any(char::is_alphabetic) =>
                    {
                        format!("{:.0}%", v * 100.0)
                    }
                    (Kind::Steps, State::Done, _) => it.other.map_or_else(|| "done".into(), took),
                    (Kind::Steps, State::Idle, Some(_)) => "pending".into(),
                    _ => it.state.clone(),
                };
                parts.text = vec![Span::styled(word, self.st(self.word_color(st)))];
                parts.label = match st {
                    State::Idle | State::Unknown => self.st(pal.muted),
                    State::Working if p.kind == Kind::Steps => {
                        self.st(pal.text).add_modifier(Modifier::BOLD)
                    }
                    _ => self.st(pal.text),
                };
            }
            Kind::Heartbeat => {
                // Rows hold still: a shade whose strength steps down with
                // age. Only a panel with one heartbeat pulses.
                let stale = p.stale_secs.unwrap_or(300) as f64;
                let (g, c) = match self.age(i, it) {
                    Some(a) if a < stale / 4.0 => ("█", color),
                    Some(a) if a < stale / 2.0 => ("▓", color),
                    Some(a) if a < stale => ("▒", color),
                    _ => ("░", pal.line),
                };
                parts.glyph = Some(Span::styled(g, self.st(c)));
                parts.text = vec![match self.age(i, it) {
                    Some(a) if a >= stale * 2.5 => {
                        Span::styled(format!("✕ stale {}", short(a)), self.st(pal.bad))
                    }
                    Some(a) if a >= stale => {
                        Span::styled(format!("○ stale {}", short(a)), self.st(pal.warn))
                    }
                    Some(a) => Span::styled(ago(a), self.st(pal.text)),
                    None => Span::styled("no time", self.st(pal.bad)),
                }];
            }
            Kind::Countdown => {
                let left = self.left(i, it);
                parts.glyph = Some(self.ring_glyph(i, it, left, color));
                parts.text = vec![match left {
                    Some(l) if l <= 0.0 => Span::styled(fmt_left(l), self.st(pal.bad)),
                    Some(l) => Span::styled(fmt_left(l), self.st(pal.text)),
                    None => Span::styled("no time", self.st(pal.bad)),
                }];
            }
            Kind::Queue => {
                parts.graphic = it.value.is_some_and(|n| n > 0.0);
                parts.text = vec![Span::styled(self.queue_text(it, false), self.st(pal.text))];
            }
            Kind::Transfer => {
                parts.graphic = true;
                let (u, d) = self.transfer_fracs(i, it, tick);
                parts.text = vec![Span::styled(
                    format!("↑{:>3.0}% ↓{:>3.0}%", u * 100.0, d * 100.0),
                    self.st(pal.text),
                )];
                if u >= 1.0 && d >= 1.0 {
                    parts.glyph = Some(Span::styled(m::CHECK, self.st(pal.good)));
                }
            }
            Kind::Toggle => {
                parts.glyph = Some(self.switch(i, it, tick, color));
                parts.text = vec![self.switch_word(it, color)];
                if it.value != Some(1.0) {
                    parts.label = self.st(pal.muted);
                }
            }
            Kind::Listening => {
                let mut words = self.listening_words(i, it, color);
                parts.glyph = Some(words.remove(0));
                parts.graphic = true;
                parts.text = words.split_off(1);
            }
            _ => {}
        }
        parts
    }

    /// "66%", from the settled value over its max.
    fn pct_text(&self, i: usize, it: &Item, tick: Tick) -> String {
        match (self.settled(i, it, tick, |x| x.value), it.max) {
            (Some(v), Some(mx)) if mx != 0.0 => format!("{:>3.0}%", (v / mx * 100.0).clamp(-999.0, 999.0)),
            _ => format!("{:>4}", it.state),
        }
    }

    fn frac(&self, i: usize, it: &Item, tick: Tick) -> f64 {
        match (self.settled(i, it, tick, |x| x.value), it.max) {
            (Some(v), Some(mx)) if mx > 0.0 => m::clamp01(v / mx),
            _ => 0.0,
        }
    }

    /// A bar's drawn fill: grown from the baseline while the panel draws in.
    /// Only shapes grow; the printed numbers use the true value.
    fn grown(&self, i: usize, fill: f64) -> f64 {
        fill * enter::grown(self.entrance(i))
    }

    fn transfer_fracs(&self, i: usize, it: &Item, tick: Tick) -> (f64, f64) {
        let up = self.settled(i, it, tick, |x| x.value).unwrap_or(0.0);
        let down = self.settled(i, it, tick, |x| x.other).unwrap_or(0.0);
        let scale = it.max.unwrap_or_else(|| {
            let hi = up.max(down);
            if hi <= 1.0 { 1.0 } else { hi }
        });
        if scale <= 0.0 {
            (0.0, 0.0)
        } else {
            (m::clamp01(up / scale), m::clamp01(down / scale))
        }
    }

    fn queue_text(&self, it: &Item, long: bool) -> String {
        let n = it.value.unwrap_or(0.0);
        let f = &NumFmt::default();
        if n <= 0.0 {
            return "✓ empty".into();
        }
        let count = if long {
            format!("{} queued", fmt_num(n, f))
        } else {
            fmt_num(n, f)
        };
        match it.other {
            Some(r) if r <= 0.0 => format!("{count} · stalled"),
            Some(r) if long => format!("{count} · {}/s · drains in ~{}", fmt_num(r, f), short(n / r)),
            Some(r) => format!("{count} · {}/s", fmt_num(r, f)),
            None => count,
        }
    }

    /// The countdown ring in two cells: twelve dots, one per twelfth of the
    /// span (an hour by default: a dot per five minutes).
    fn ring_glyph(&self, i: usize, it: &Item, left: Option<f64>, color: Color) -> Span<'static> {
        let pal = &self.palette;
        let span = it.max.unwrap_or(3600.0).max(1.0);
        let _ = i;
        match left {
            Some(l) if l <= 0.0 => Span::styled("✕ ", self.st(pal.bad)),
            Some(l) => {
                let frac = l / span;
                let c = if frac < 0.1 { pal.warn } else { color };
                Span::styled(m::braille(&m::ring(frac, 4, 4), 4, 4, 0.3), self.st(c))
            }
            None => Span::styled("  ", self.st(pal.muted)),
        }
    }

    /// The graphic between a row's label and its text, `w` cells wide.
    fn graphic(&self, i: usize, it: &Item, tick: Tick, w: usize, color: Color) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        match p.kind {
            Kind::Progress | Kind::Meter => {
                let (fill, track) = m::meter_text(self.grown(i, self.frac(i, it, tick)), w);
                let c = match p.kind {
                    Kind::Meter => it.value.and_then(|v| self.tone(i, v)).map_or(color, |t| t.0),
                    _ => color,
                };
                vec![Span::styled(fill, self.st(c)), Span::styled(track, self.st(pal.line))]
            }
            Kind::Heartbeat => {
                let stale = p.stale_secs.unwrap_or(300) as f64;
                let age = self.age(i, it).unwrap_or(stale);
                let cells = w.min(16);
                // A constant pace: the period grows with the line.
                let period = 1.6 * (cells as f64 + 3.0) / 11.0;
                let t = if tick.still {
                    // Rest with the pulse in the middle of the line.
                    period * (cells as f64 / 2.0 + 3.0) / (cells as f64 + 3.0)
                } else {
                    if age < stale {
                        self.moving();
                    }
                    tick.t()
                };
                let c = if age >= stale { pal.line } else { color };
                vec![
                    Span::styled(m::heartbeat_text(t, cells, period, age.max(0.0), stale), self.st(c)),
                    Span::raw(" ".repeat(w - cells)),
                ]
            }
            // Rows hold still; only a single queue swells (its one loop).
            Kind::Queue => self.queue_dots(it, Tick { still: true, ..tick }, w, color),
            Kind::Listening => {
                let n = w.min(16);
                vec![self.bars(it, tick, n, color), Span::raw(" ".repeat(w - n))]
            }
            Kind::Transfer => {
                let (u, d) = self.transfer_fracs(i, it, tick);
                let half = w.saturating_sub(1) / 2;
                let right = w.saturating_sub(half + 1);
                let (u, d) = (self.grown(i, u), self.grown(i, d));
                let (uf, ut) = m::meter_text(u, half);
                // Down fills from the right: whole cells, then the partial cell
                // as a left-eighth glyph in reverse video, so the colour sits
                // on its right (the cell's background stays the terminal's).
                let v = d * right as f64;
                let full = v.floor() as usize;
                let part = ((v - full as f64) * 8.0).round() as usize;
                let partial = (full < right && part > 0).then(|| m::EIGHTHS_H[8 - part]);
                let track = right - full - usize::from(partial.is_some());
                let mut out = vec![
                    Span::styled(uf, self.st(color)),
                    Span::styled(ut, self.st(pal.line)),
                    Span::raw(" "),
                    Span::styled(m::SHADES[1].repeat(track), self.st(pal.line)),
                ];
                if let Some(g) = partial {
                    out.push(Span::styled(g, self.st(color).add_modifier(Modifier::REVERSED)));
                }
                out.push(Span::styled("█".repeat(full), self.st(color)));
                out
            }
            _ => vec![],
        }
    }

    /// The queue: its head swells as it is processed (at the data's rate,
    /// never faster than 3 Hz), the rest wait as small dots, overflow as +N.
    fn queue_dots(&self, it: &Item, tick: Tick, w: usize, color: Color) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let n = it.value.unwrap_or(0.0).max(0.0).round() as usize;
        if n == 0 || w == 0 {
            return vec![Span::raw(" ".repeat(w))];
        }
        // What does not fit shows as +N at the end.
        let (shown, tail) = if n <= w {
            (n, String::new())
        } else {
            let room = w.saturating_sub(n.to_string().len() + 2).max(1);
            (room, format!(" +{}", n - room))
        };
        let head = match it.other {
            Some(r) if r > 0.0 && !tick.still => {
                self.moving();
                let q = m::queue(tick.t(), r.min(3.0));
                ["·", "∙", "•", "●"][(q * 3.0).round() as usize]
            }
            _ => "●",
        };
        vec![
            Span::styled(head, self.st(color)),
            Span::styled("∙".repeat(shown - 1), self.st(color)),
            Span::raw(" ".repeat(w.saturating_sub(shown + tail.chars().count()))),
            Span::styled(tail, self.st(pal.muted)),
        ]
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_rows(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        items: &[Item],
        color: Color,
        hovered: Option<usize>,
        tick: Tick,
    ) {
        let ps = &self.panels[i];
        let view = r.height as usize;
        let offset = ps.offset.min(items.len().saturating_sub(view));
        let shown: Vec<(usize, &Item)> = items.iter().enumerate().skip(offset).take(view).collect();
        let parts: Vec<Parts> = shown.iter().map(|(_, it)| self.parts(i, it, tick, color)).collect();
        let gw = parts
            .iter()
            .map(|x| x.glyph.as_ref().map_or(0, Span::width))
            .max()
            .unwrap_or(0);
        let tw = parts.iter().map(|x| width(&x.text)).max().unwrap_or(0);
        let longest = shown.iter().map(|(_, it)| it.label.chars().count()).max().unwrap_or(0);
        let w = r.width as usize;
        let fixed = gw + usize::from(gw > 0) + tw + usize::from(tw > 0);
        let any_graphic = parts.iter().any(|x| x.graphic);
        let mut lw = w.saturating_sub(fixed);
        let mut gr = 0;
        if any_graphic {
            let label = longest.min(lw / 3).min(24);
            if lw.saturating_sub(label + 1) >= 3 {
                gr = lw - label - 1;
                lw = label;
            }
        }
        let focused = self.picked(i);
        let arriving = self.arriving(i);
        for (row, ((k, it), part)) in shown.iter().zip(parts).enumerate() {
            let y = r.y + row as u16;
            if arriving.get(*k) == Some(&true) {
                continue;
            }
            let mut spans: Vec<Span> = vec![];
            if gw > 0 {
                let g = part.glyph.unwrap_or_else(|| Span::raw(""));
                let gpad = gw - g.width();
                spans.push(g);
                spans.push(Span::raw(" ".repeat(gpad + 1)));
            }
            let mut ls = part.label;
            if focused && *k == ps.selected {
                ls = ls.add_modifier(Modifier::REVERSED);
            }
            if hovered == Some(*k) {
                ls = ls.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
            }
            if gr > 0 && part.graphic {
                spans.push(Span::styled(pad(&it.label, lw), ls));
                spans.push(Span::raw(" "));
                spans.extend(self.graphic(i, it, tick, gr, color));
            } else {
                // No graphic on this row (a finished line): the label has
                // the graphic's room too.
                let room = if gr > 0 { lw + 1 + gr } else { lw };
                spans.push(Span::styled(pad(&it.label, room), ls));
            }
            if tw > 0 {
                spans.push(Span::raw(" ".repeat(1 + tw - width(&part.text))));
                spans.extend(part.text);
            }
            let row_r = Rect::new(r.x, y, r.width, 1);
            f.render_widget(Paragraph::new(Line::from(spans)), row_r);
            self.hit(row_r, Hit::Item(i, *k));
        }
    }

    /// One line for many items, when the panel has room for one.
    fn summary(&self, i: usize, items: &[Item], color: Color, tick: Tick, w: usize) -> Line<'static> {
        let pal = &self.palette;
        let kind = self.dash.panels[i].kind;
        let n = items.len();
        let count = |st: State| items.iter().filter(|x| self.item_state(i, x) == st).count();
        let text = |s: String| Span::styled(s, self.st(pal.text));
        match kind {
            Kind::Progress => {
                let avg = items.iter().map(|x| self.frac(i, x, tick)).sum::<f64>() / n as f64;
                let (fill, track) = m::meter_text(self.grown(i, avg), 8);
                Line::from(vec![
                    Span::styled(fill, self.st(color)),
                    Span::styled(track, self.st(pal.line)),
                    text(format!(" {:.0}% · {} of {n} done", avg * 100.0, count(State::Done))),
                ])
            }
            Kind::Steps => match items.iter().position(|x| self.item_state(i, x) != State::Done) {
                None => Line::from(vec![
                    Span::styled(m::CHECK, self.st(pal.good)),
                    text(format!(" all {n} steps done")),
                ]),
                Some(k) => {
                    let st = self.item_state(i, &items[k]);
                    let part = self.parts(i, &items[k], tick, color);
                    let mut spans = vec![part.glyph.unwrap_or_else(|| Span::raw(" "))];
                    spans.push(text(format!(" step {} of {n} · {} ", k + 1, items[k].label)));
                    spans.extend(part.text);
                    let _ = st;
                    Line::from(spans)
                }
            },
            Kind::Status => {
                let mut spans: Vec<Span<'static>> = vec![];
                // Herdr's roll-up order: what needs the owner first.
                for st in [
                    State::Error,
                    State::Blocked,
                    State::Working,
                    State::Done,
                    State::Idle,
                    State::Unknown,
                ] {
                    let word = st.word();
                    let c = count(st);
                    if c == 0 {
                        continue;
                    }
                    let probe = items.iter().find(|x| self.item_state(i, x) == st).expect("counted");
                    let mut next = vec![];
                    if !spans.is_empty() {
                        next.push(Span::styled(" · ", self.st(pal.muted)));
                    }
                    next.push(self.state_glyph(i, probe, st, tick, color));
                    next.push(Span::styled(format!(" {c} {word}"), self.st(self.word_color(st))));
                    // Most urgent first; what does not fit becomes "…".
                    if width(&spans) + width(&next) > w {
                        spans.push(Span::styled(" …", self.st(pal.muted)));
                        break;
                    }
                    spans.extend(next);
                }
                Line::from(spans)
            }
            Kind::Heartbeat => {
                let stale = self.dash.panels[i].stale_secs.unwrap_or(300) as f64;
                let old = items.iter().filter(|x| self.age(i, x).is_none_or(|a| a >= stale)).count();
                text(format!("{} fresh · {old} stale", n - old)).into()
            }
            Kind::Countdown => {
                let next = items
                    .iter()
                    .filter_map(|x| self.left(i, x).map(|l| (l, x)))
                    .filter(|(l, _)| *l > 0.0)
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                match next {
                    Some((l, x)) => Line::from(vec![
                        self.ring_glyph(i, x, Some(l), color),
                        text(format!(" next: {} · {}", x.label, fmt_left(l))),
                    ]),
                    None => Span::styled(format!("all {n} overdue"), self.st(pal.bad)).into(),
                }
            }
            Kind::Queue => {
                let total: f64 = items.iter().filter_map(|x| x.value).sum();
                text(format!("{} queued in {n} queues", fmt_num(total, &NumFmt::default()))).into()
            }
            Kind::Meter => {
                let top = items
                    .iter()
                    .max_by(|a, b| self.frac(i, a, tick).total_cmp(&self.frac(i, b, tick)))
                    .expect("not empty");
                let flagged = items.iter().filter(|x| x.value.and_then(|v| self.tone(i, v)).is_some()).count();
                text(format!(
                    "{n} meters · {flagged} past warn · top {} {}",
                    top.label,
                    self.pct_text(i, top, tick).trim()
                ))
                .into()
            }
            Kind::Toggle | Kind::Listening => self.switches_summary(kind, items, color),
            _ => text(format!("{n} items")).into(),
        }
    }

    /// One item for the whole result, centred, larger.
    fn draw_single(&self, f: &mut Frame, i: usize, r: Rect, it: &Item, color: Color, tick: Tick) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let w = r.width as usize;
        let mut lines: Vec<Line> = vec![];
        let bold = |c: Color| Style::default().fg(c).add_modifier(Modifier::BOLD);
        match p.kind {
            Kind::Progress | Kind::Meter => {
                let bw = w.saturating_sub(2).max(1);
                let (fill, track) = m::meter_text(self.grown(i, self.frac(i, it, tick)), bw);
                let tone = it.value.and_then(|v| self.tone(i, v));
                let c = tone.map_or(color, |t| t.0);
                let pct = self.pct_text(i, it, tick).trim().to_string();
                let done = p.kind == Kind::Progress && self.item_state(i, it) == State::Done;
                let value = match (it.value, p.max.is_some()) {
                    (Some(v), true) => format!(
                        "{} of {}",
                        fmt_num(self.settled(i, it, tick, |x| x.value).unwrap_or(v), &p.fmt),
                        fmt_num(it.max.unwrap_or(0.0), &p.fmt)
                    ),
                    _ => pct.clone(),
                };
                let mut tail = vec![];
                if done {
                    tail.push(Span::styled(format!("{} done", m::CHECK), self.st(pal.good)));
                    if let Some(t) = it.other {
                        tail.push(Span::styled(format!(" in {}", took(t)), self.st(pal.muted)));
                    }
                } else {
                    tail.push(Span::styled(pct.clone(), self.st(pal.muted)));
                    match self.pace(i, it).filter(|_| p.kind == Kind::Progress) {
                        Some(pc @ pace::Pace::Stalled(_)) => tail.push(Span::styled(format!(" · {}", pc.long()), self.st(pal.warn))),
                        Some(pc) => tail.push(Span::styled(format!(" · {}", pc.long()), self.st(pal.muted))),
                        None => {}
                    }
                }
                let al = self.alarm(i, it.value, self.before(i, &it.label).and_then(|b| b.value), tick);
                if let Some((tc, word)) = tone {
                    tail.push(Span::styled(format!(" {word}"), self.st(tc).add_modifier(al)));
                }
                let bar = Line::from(vec![Span::styled(fill, self.st(c)), Span::styled(track, self.st(pal.line))]);
                if r.height >= 3 {
                    lines.push(Line::from(Span::styled(value, bold(c))));
                    lines.push(bar);
                    lines.push(Line::from(tail));
                } else if r.height == 2 {
                    lines.push(Line::from(Span::styled(value, bold(c))));
                    lines.push(bar);
                } else {
                    let (fill, track) = m::meter_text(self.grown(i, self.frac(i, it, tick)), w.saturating_sub(6).max(1));
                    lines.push(Line::from(vec![
                        Span::styled(fill, self.st(c)),
                        Span::styled(track, self.st(pal.line)),
                        Span::styled(format!(" {pct:>4}"), self.st(pal.text)),
                    ]));
                }
            }
            Kind::Status => {
                let st = self.item_state(i, it);
                let glyph = match (st, it.value) {
                    (State::Working, None) => self.thinking(color),
                    _ => self.state_glyph(i, it, st, tick, color),
                };
                let mut spans = vec![glyph, Span::raw(" ")];
                spans.push(Span::styled(it.state.clone(), bold(self.word_color(st))));
                if it.label != p.title && r.height >= 2 {
                    lines.push(Line::from(Span::styled(it.label.clone(), self.st(pal.muted))));
                }
                lines.push(Line::from(spans));
            }
            Kind::Heartbeat => {
                let stale = p.stale_secs.unwrap_or(300) as f64;
                let cells = w.saturating_sub(2).clamp(1, 24);
                let pulse = self.graphic(i, it, tick, cells, color);
                let words = match self.age(i, it) {
                    Some(a) if a >= stale => Span::styled(
                        format!(
                            "{} stale · last ping {}",
                            if a >= stale * 2.5 { "✕" } else { "○" },
                            ago(a)
                        ),
                        self.st(if a >= stale * 2.5 { pal.bad } else { pal.warn }),
                    ),
                    Some(a) => Span::styled(
                        format!("last ping {}", ago(a)),
                        self.st(pal.text),
                    ),
                    None => Span::styled("no time to read", self.st(pal.bad)),
                };
                if r.height >= 2 {
                    lines.push(Line::from(pulse));
                    lines.push(Line::from(words));
                } else {
                    let mut l = pulse;
                    l.truncate(1);
                    l.push(Span::raw(" "));
                    l.push(words);
                    lines.push(Line::from(l));
                }
            }
            Kind::Countdown => {
                let left = self.left(i, it);
                let span = it.max.unwrap_or(3600.0).max(1.0);
                let text = left.map_or_else(|| "no time".to_string(), fmt_left);
                let c = match left {
                    Some(l) if l <= 0.0 => pal.bad,
                    Some(l) if l / span < 0.1 => pal.warn,
                    _ => color,
                };
                let digits = match left {
                    Some(l) if l > 0.0 && l < 600.0 => {
                        let s = l.ceil() as i64;
                        format!("{}:{:02}", s / 60, s % 60)
                    }
                    Some(l) if l > 0.0 => text.trim_end_matches(" left").replace(' ', ""),
                    _ => String::new(),
                };
                let big = big_text(&digits);
                let bw = big[0].chars().count();
                if r.height >= 4 && !digits.is_empty() && bw + 6 <= w {
                    // The ring at 8×8 dots beside the time in big digits.
                    let ring = m::braille(&m::ring(left.unwrap_or(0.0) / span, 8, 8), 8, 8, 0.3);
                    let ring: Vec<&str> = ring.lines().collect();
                    let x0 = r.x + (r.width - (bw as u16 + 6)) / 2;
                    let y0 = r.y + r.height.saturating_sub(4) / 2;
                    for (k, row) in big.iter().enumerate() {
                        let ring_part = match k {
                            0 | 1 => ring.get(k).copied().unwrap_or("    "),
                            _ => "    ",
                        };
                        f.render_widget(
                            Paragraph::new(Line::from(vec![
                                Span::styled(ring_part.to_string(), self.st(c)),
                                Span::raw("  "),
                                Span::styled(row.clone(), bold(c)),
                            ])),
                            Rect::new(x0, y0 + k as u16, bw as u16 + 6, 1),
                        );
                    }
                    let due = if text.starts_with("overdue") { text.clone() } else { "left".into() };
                    f.render_widget(
                        Paragraph::new(Span::styled(due, self.st(pal.muted))).alignment(Alignment::Center),
                        Rect::new(r.x, (y0 + 3).min(r.bottom() - 1), r.width, 1),
                    );
                    return;
                }
                lines.push(Line::from(vec![
                    self.ring_glyph(i, it, left, color),
                    Span::raw(" "),
                    Span::styled(text, bold(c)),
                ]));
            }
            Kind::Queue => {
                if r.height >= 2 && it.value.is_some_and(|n| n > 0.0) {
                    lines.push(Line::from(self.queue_dots(it, tick, w.saturating_sub(2).max(1), color)));
                }
                let stalled = it.other.is_some_and(|r| r <= 0.0) && it.value.is_some_and(|n| n > 0.0);
                let long = self.queue_text(it, true);
                lines.push(Line::from(Span::styled(
                    if long.chars().count() > w { self.queue_text(it, false) } else { long },
                    self.st(if stalled { pal.warn } else { pal.text }),
                )));
            }
            Kind::Transfer => {
                let (u, d) = self.transfer_fracs(i, it, tick);
                lines.push(Line::from(self.graphic(i, it, tick, w.saturating_sub(2).max(3), color)));
                if r.height >= 2 {
                    let of = |v: Option<f64>| {
                        let n = v.map_or("—".into(), |v| fmt_num(v, &p.fmt));
                        match it.max {
                            Some(mx) if p.max.is_some() => format!("{n} of {}", fmt_num(mx, &p.fmt)),
                            _ => n,
                        }
                    };
                    let mut left = format!("↑ {:.0}% {}", u * 100.0, of(it.value));
                    let mut right = format!("{} {:.0}% ↓", of(it.other), d * 100.0);
                    if left.chars().count() + right.chars().count() + 3 > w {
                        // Narrow: the percents only; the amounts are in the caption.
                        left = format!("↑ {:.0}%", u * 100.0);
                        right = format!("{:.0}% ↓", d * 100.0);
                    }
                    let gap = w.saturating_sub(left.chars().count() + right.chars().count() + 2).max(1);
                    lines.push(Line::from(vec![
                        Span::styled(left, self.st(pal.text)),
                        Span::raw(" ".repeat(gap)),
                        Span::styled(right, self.st(pal.text)),
                    ]));
                }
                if u >= 1.0 && d >= 1.0 && r.height >= 3 {
                    lines.push(Line::from(Span::styled(format!("{} both done", m::CHECK), self.st(pal.good))));
                }
            }
            Kind::Toggle => {
                if it.label != p.title && r.height >= 2 {
                    lines.push(Line::from(Span::styled(it.label.clone(), self.st(pal.muted))));
                }
                lines.push(Line::from(vec![self.switch(i, it, tick, color), Span::raw(" "), self.switch_word(it, color)]));
            }
            Kind::Listening => {
                let words = self.listening_words(i, it, color);
                if r.height >= 2 {
                    lines.push(Line::from(self.bars(it, tick, w.saturating_sub(2).clamp(1, 32), color)));
                    lines.push(Line::from(words));
                } else {
                    let mut l = vec![self.bars(it, tick, w.saturating_sub(18).clamp(1, 8), color), Span::raw(" ")];
                    l.extend(words);
                    lines.push(Line::from(l));
                }
            }
            _ => {}
        }
        let top = r.y + r.height.saturating_sub(lines.len() as u16) / 2;
        f.render_widget(
            Paragraph::new(lines).alignment(Alignment::Center),
            Rect::new(r.x, top, r.width, r.bottom() - top),
        );
        self.hit(r, Hit::Item(i, 0));
    }

    /// The latest samples as eighth-quantised columns, newest on the right;
    /// a new newest sample grows in from the floor in eighths.
    #[allow(clippy::too_many_arguments)]
    fn draw_level(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        items: &[Item],
        color: Color,
        hovered: Option<usize>,
        tick: Tick,
    ) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let last = items.last().expect("not empty");
        let newest = last.value.unwrap_or(0.0);
        let tone = self.tone(i, newest);
        let (now, was) = self.newest(i, items);
        let al = self.alarm(i, now, was, tick);
        // The number with its prefix and suffix; when that is wider than the
        // panel, the number alone, so decoration never pushes it out.
        let bare = NumFmt { prefix: Some(String::new()), suffix: Some(String::new()), ..p.fmt.clone() };
        let label = [&p.fmt, &bare]
            .map(|fmt| {
                let mut l = vec![Span::styled(
                    fmt_num(newest, fmt),
                    Style::default().fg(tone.map_or(color, |t| t.0)).add_modifier(Modifier::BOLD | al),
                )];
                if let Some((c, w)) = tone {
                    l.push(Span::styled(format!(" {w}"), self.st(c).add_modifier(al)));
                }
                l
            })
            .into_iter()
            .find(|l| width(l) < usize::from(r.width))
            .unwrap_or_default();
        let lw = width(&label) as u16 + 1;
        let cols = r.width.saturating_sub(lw).max(1) as usize;
        let n = items.len().min(cols);
        let start = items.len() - n;
        let k = (cols / n).clamp(1, 3);
        let bar_w = if k >= 2 { k - 1 } else { 1 };
        let hi = match &p.max {
            Some(_) => items.iter().filter_map(|x| x.max).fold(0.0, f64::max),
            None => 0.0,
        }
        .max(items[start..].iter().filter_map(|x| x.value).fold(0.0, f64::max))
        .max(f64::MIN_POSITIVE);
        let rows = r.height as usize;
        let focused = self.picked(i);
        let x0 = r.x + (cols - n * k) as u16;
        for (j, it) in items[start..].iter().enumerate() {
            let idx = start + j;
            let mut v = it.value.unwrap_or(0.0).max(0.0);
            if idx == items.len() - 1
                && let Some(s) = self.since(i, tick)
                && s < m::SETTLE
            {
                v = m::settle(0.0, v, s);
            }
            let eighths = ((v / hi) * (rows * 8) as f64).round() as usize;
            let c = if hovered == Some(idx) || (focused && idx == self.panels[i].selected) {
                pal.accent
            } else {
                self.tone(i, it.value.unwrap_or(0.0)).map_or(color, |t| t.0)
            };
            let x = x0 + (j * k) as u16;
            for row in 0..rows {
                let from_floor = rows - 1 - row;
                let cell = eighths.saturating_sub(from_floor * 8).min(8);
                // An empty column still shows its floor, as cell-motion does.
                let g = if cell == 0 && from_floor == 0 { m::EIGHTHS_V[1] } else { m::EIGHTHS_V[cell] };
                f.render_widget(
                    Paragraph::new(Span::styled(g.repeat(bar_w), self.st(c))),
                    Rect::new(x, r.y + row as u16, bar_w as u16, 1),
                );
            }
            self.hit(Rect::new(x, r.y, k as u16, r.height), Hit::Item(i, idx));
        }
        f.render_widget(
            Paragraph::new(Line::from(label)).alignment(Alignment::Right),
            Rect::new(r.right() - lw + 1, r.bottom() - 1, lw - 1, 1),
        );
    }

    /// A ticker tape: symbol, value and change, scrolling a cell every other
    /// frame when it does not fit. Hovering holds it still to read.
    #[allow(clippy::too_many_arguments)]
    fn draw_tape(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        items: &[Item],
        color: Color,
        hovered: Option<usize>,
        tick: Tick,
    ) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        // A refresh that changes over a quarter of the values flashes none.
        let moved = items
            .iter()
            .filter(|it| self.before(i, &it.label).is_some_and(|b| b.value != it.value))
            .count();
        let calm = moved * 4 > items.len();
        // One cell per entry: (symbol, style, item).
        let mut strip: Vec<(String, Style, Option<usize>)> = vec![];
        let mut push = |s: &str, st: Style, k: Option<usize>| {
            for c in s.chars() {
                strip.push((c.to_string(), st, k));
            }
        };
        for (k, it) in items.iter().enumerate() {
            let delta = it.other.or_else(|| {
                let b = self.before(i, &it.label)?.value?;
                Some(it.value? - b)
            });
            let mut ls = Style::default().fg(color).add_modifier(Modifier::BOLD);
            if hovered == Some(k) || (self.picked(i) && k == self.panels[i].selected) {
                ls = ls.add_modifier(Modifier::UNDERLINED);
            }
            push(&it.label, ls, Some(k));
            push(" ", Style::default(), Some(k));
            let value = it.value.map_or_else(|| it.state.clone(), |v| fmt_num(v, &p.fmt));
            let old = match self.before(i, &it.label).and_then(|b| b.value) {
                Some(b) if !calm => Some(fmt_num(b, &p.fmt)),
                _ => None,
            };
            for sp in self.flash(i, old.as_deref(), &value, self.st(pal.text)) {
                push(&sp.content, sp.style, Some(k));
            }
            match delta {
                Some(d) if d > 0.0 => push(&format!(" ▲{}", fmt_num(d, &p.fmt)), self.st(pal.good), Some(k)),
                Some(d) if d < 0.0 => push(&format!(" ▼{}", fmt_num(-d, &p.fmt)), self.st(pal.bad), Some(k)),
                Some(_) => push(" =", self.st(pal.muted), Some(k)),
                None => {}
            }
            push("  ·  ", self.st(pal.line), None);
        }
        // First data: the entries arrive left to right, each in its place.
        let landed = enter::arrived(items.len(), self.entrance(i));
        let mut of = None;
        for cell in strip.iter_mut() {
            of = cell.2.or(of);
            if of.is_some_and(|k| k >= landed) {
                (cell.0, cell.1) = (" ".into(), Style::default());
            }
        }
        let w = r.width as usize;
        let fits = strip.len() - 5 <= w;
        if fits {
            strip.truncate(strip.len() - 5);
        }
        let held = tick.still
            || fits
            || matches!(self.hover, Some(Hit::Item(h, _) | Hit::Panel(h)) if h == i);
        let offset = if held {
            0
        } else {
            self.moving();
            m::marquee(strip.len(), w, tick.frame)
        };
        let y = r.y + r.height.saturating_sub(1) / 2;
        let mut spans = vec![];
        let mut x = r.x;
        let mut run_start = r.x;
        let mut run_item: Option<usize> = None;
        for c in 0..w.min(if fits { strip.len() } else { w }) {
            let (s, st, k) = &strip[(offset + c) % strip.len()];
            if *k != run_item {
                if let Some(item) = run_item {
                    self.hit(Rect::new(run_start, y, x - run_start, 1), Hit::Item(i, item));
                }
                run_start = x;
                run_item = *k;
            }
            spans.push(Span::styled(s.clone(), *st));
            x += 1;
        }
        if let Some(item) = run_item {
            self.hit(Rect::new(run_start, y, x - run_start, 1), Hit::Item(i, item));
        }
        f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, y, r.width, 1));
    }

    /// A text panel whose new text types itself in, a calm chunk a frame, with
    /// a caret while it types. Appended text types only the new part.
    pub(super) fn draw_typewriter(&self, f: &mut Frame, i: usize, r: Rect, text: &str) {
        let tick = self.tick();
        let len = text.chars().count();
        let shown = match self.since(i, tick) {
            Some(s) => {
                let from = match &self.panels[i].before {
                    Some(PanelData::Text(b)) if text.starts_with(b.as_str()) => b.chars().count(),
                    _ => 0,
                };
                m::reveal(from, len, s)
            }
            None => len,
        };
        if shown >= len {
            return self.draw_text(f, i, r, text);
        }
        let mut t: String = text.chars().take(shown).collect();
        t.push('▌');
        self.draw_text(f, i, r, &t);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::dash::spec::Dashboard;
    use crate::dash::ui::{Fetched, SourceState};
    use crate::theme::{Palette, Preset};
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;

    /// The time gallery/data was frozen at: 2026-12-05 19:46:40 UTC.
    pub const NOW: i64 = 1_796_500_000;

    fn spec(path: &str) -> Dashboard {
        let text = std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        Dashboard::parse(&text).unwrap()
    }

    fn gallery() -> Dashboard {
        spec("gallery/motion.toml")
    }

    #[test]
    fn one_changed_value_flashes_and_most_changing_at_once_none_do() {
        use super::super::motion2::kit::{board, bold, draw, feed, text};
        let net = |rates: [u64; 3]| {
            json!({
                "places": [
                    {"name": "London", "lat": 51.5, "lon": -0.1},
                    {"name": "New York", "lat": 40.7, "lon": -74.0},
                    {"name": "Tokyo", "lat": 35.7, "lon": 139.7},
                ],
                "routes": [
                    {"from": "London", "to": "New York", "rate": rates[0], "count": 10},
                    {"from": "Tokyo", "to": "London", "rate": rates[1], "count": 10},
                    {"from": "New York", "to": "Tokyo", "rate": rates[2], "count": 10},
                ],
            })
        };
        let bold_digits = |b: &ratatui::buffer::Buffer| -> String {
            (0..b.area.height).map(|y| bold(b, y)).collect::<String>().chars().filter(char::is_ascii_digit).collect()
        };
        let mut d = board("kind = \"routes\"\nitems = \"routes\"\nsuffix = \"/s\"");
        feed(&mut d, 0, net([1200, 300, 800]));
        feed(&mut d, 100, net([1200, 350, 800]));
        let one = draw(&d, 100, 100, 30);
        assert_eq!(bold_digits(&one), "50", "the one changed rate flashes from its changed digit:\n{}", text(&one));
        assert_eq!(bold_digits(&draw(&d, 103, 100, 30)), "", "for 300 ms");
        feed(&mut d, 200, net([1500, 400, 900]));
        for f in [200, 201, 202] {
            let all = draw(&d, f, 100, 30);
            assert!(text(&all).contains("1.5k/s") && text(&all).contains("900/s"), "{}", text(&all));
            assert_eq!(bold_digits(&all), "", "every rate changed, none flash at frame {f}:\n{}", text(&all));
        }
        d.clock.set(Clock { still: true, ..d.clock.get() });
        feed(&mut d, 300, net([1500, 450, 900]));
        assert_eq!(bold_digits(&draw(&d, 300, 100, 30)), "", "reduced motion: no flash");
    }

    fn data(name: &str) -> Value {
        let path = format!("{}/gallery/data/{name}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(path).unwrap();
        json!({"content": [], "structuredContent": serde_json::from_str::<Value>(&text).unwrap()})
    }

    /// The motion gallery on the frozen sim feeds, at a pinned frame and time.
    pub fn sample(frame: u64) -> Dash {
        sample_of(frame, &[])
    }

    /// The same, with only the panels titled `keep` (all when empty).
    fn sample_of(frame: u64, keep: &[&str]) -> Dash {
        load("gallery/motion.toml", frame, keep)
    }

    /// A spec whose sources are files in gallery/data, at a pinned frame and
    /// time, with only the panels titled `keep` (all when empty).
    pub fn load(path: &str, frame: u64, keep: &[&str]) -> Dash {
        let mut dash = spec(path);
        if !keep.is_empty() {
            let kept: Vec<usize> =
                (0..dash.panels.len()).filter(|&k| keep.contains(&dash.panels[k].title.as_str())).collect();
            dash.panels.retain(|p| keep.contains(&p.title.as_str()));
            // Actions name panels by index: follow the ones kept.
            for a in &mut dash.actions {
                a.panel = a.panel.and_then(|p| kept.iter().position(|&k| k == p));
            }
        }
        let files: Vec<String> = dash
            .sources
            .iter()
            .map(|s| match &s.fetch {
                crate::dash::spec::Fetch::File(p) => p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                _ => String::new(),
            })
            .collect();
        let mut d = Dash::new(
            dash,
            Palette::preset(Preset::Terminal),
            files
                .iter()
                .map(|f| SourceState {
                    now: Some(Fetched {
                        at: NOW,
                        result: data(f),
                    }),
                    ..Default::default()
                })
                .collect(),
        );
        d.clock.set(Clock {
            pinned: Some(frame),
            now: Some(NOW),
            ..Clock::default()
        });
        // A panel kept alone is drawn in its box, as on the full board.
        d.keep_box = true;
        d
    }

    pub fn screen(d: &Dash, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        crate::dash::print_buffer(t.backend().buffer())
    }

    #[test]
    fn a_toast_and_its_log_show_one_escape_per_invisible_character() {
        use crate::dash::ui::links::tests::draw_at;
        let mut d = sample(100);
        let expected = r"X\u{200b}\u{202e}\u{1b}Y";
        let escaped = crate::dash::command::visible("X\u{200b}\u{202e}\u{1b}Y");
        assert_eq!(escaped, expected);
        assert_eq!(crate::dash::command::visible(&escaped), escaped);
        d.tell(format!("raw X\u{200b}\u{202e}\u{1b}Y already escaped {escaped}"));
        let message = format!("raw {expected} already escaped {expected}");
        let (rows, _) = draw_at(&d, 100, 20);
        assert!(rows.iter().any(|row| row.contains(&message)), "{rows:?}");
        d.open_toasts();
        d.toasts.clear();
        let (rows, _) = draw_at(&d, 120, 24);
        assert!(rows.iter().any(|row| row.contains(&message)), "{rows:?}");
    }

    /// Review M4: a toast sits below the page tabs and the number strip, and
    /// never over a panel's first line (its title row, or a one-line panel).
    /// A full board has no room for its box: there it is one row at the
    /// bottom, so it covers one line, not three.
    #[test]
    fn a_toast_covers_no_tabs_strip_or_first_line() {
        let mut full = 0;
        for (w, h) in [(40, 12), (80, 24), (120, 30)] {
            let plain = screen(&sample(100), w, h);
            let mut d = sample(100);
            d.toast(State::Done, "Health checks: web up".into());
            let shown = screen(&d, w, h);
            let rows: Vec<&str> = shown.lines().collect();
            let was: Vec<&str> = plain.lines().collect();
            let changed: Vec<usize> = (0..rows.len()).filter(|&y| rows[y] != was[y]).collect();
            let top = *changed.first().unwrap_or_else(|| panic!("{w}x{h}: no toast\n{shown}"));
            let kept: Vec<usize> = d
                .hits
                .borrow()
                .iter()
                .filter(|(_, h)| matches!(h, Hit::Title(_) | Hit::Tab(_) | Hit::Strip(_) | Hit::More(_)))
                .map(|(r, _)| r.y as usize)
                .collect();
            // Its room starts under the tabs and the strip, and ends above the footer.
            let start = d.hits.borrow().iter().filter(|(_, h)| matches!(h, Hit::Panel(_))).map(|(r, _)| r.y as usize).min().unwrap();
            let end = h as usize - 1;
            if (start..=end - 3).any(|y| (y..y + 3).all(|r| !kept.contains(&r))) {
                assert_eq!(changed.len(), 3, "{w}x{h}: a boxed toast is three rows\n{shown}");
                for &y in &changed {
                    assert!(!kept.contains(&y), "{w}x{h}: the toast covers row {y}\n{shown}");
                }
            } else {
                // A full board has no such room: one row at the bottom of the body.
                full += 1;
                assert_eq!(changed, [end - 1], "{w}x{h}: a full board's toast is the bottom row only\n{shown}");
                assert!(rows[end - 1].contains("✓ Health checks: web up"), "{w}x{h}\n{shown}");
            }
            assert!(top >= start, "{w}x{h}: the toast covers the tabs or the strip\n{shown}");
        }
        assert!(full > 0, "no size took the full-board case");
    }

    #[test]
    fn states_read_as_words() {
        assert_eq!(classify("In progress"), State::Working);
        assert_eq!(classify("needs-input"), State::Blocked);
        assert_eq!(classify("SUCCEEDED"), State::Done);
        assert_eq!(classify("timed out"), State::Error);
        assert_eq!(classify("queued"), State::Idle);
        assert_eq!(classify("frobnicating"), State::Unknown);
        assert_eq!(fmt_left(252.0), "4:12 left");
        assert_eq!(fmt_left(42.0 * 60.0), "42m left");
        assert_eq!(fmt_left(2.0 * 3600.0 + 600.0), "2h 10m left");
        assert_eq!(fmt_left(-180.0), "overdue 3m");
        assert_eq!(took(3.14), "3.1s");
        assert_eq!(took(125.0), "2m");
        assert_eq!((ago(2.0), ago(32.0), ago(200.0)), ("just now".into(), "32s ago".into(), "3m ago".into()));
    }

    #[test]
    fn every_motion_kind_draws_at_three_sizes() {
        let d = sample(37);
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = screen(&d, w, h);
            assert!(s.lines().count() == h as usize, "{w}x{h}");
        }
        let big = screen(&d, 160, 120);
        for want in [
            "✓ fetch sources", "20.0s", "◐ parse", "running", "pending", "1 of 6", "cdn", "warn",
            "32s ago", "○ stale 1m", "▲   research", "✕ ERROR", "28 · 3.5/s", "✓ empty", "stalled",
            "↑ 71%", "50% ↓", "ACME 176.83 ▼2.53", "8:20 left", "overdue 7m", "150.1 bad",
            "19:43:43 INFO", "⠶⢾ dark-mode", "⡷⠶ beta-search", "● recording 0:42",
        ] {
            assert!(big.contains(want), "{want:?} missing:\n{big}");
        }
    }

    #[test]
    fn states_are_rex_words_and_only_working_rows_think() {
        let keep = ["Agents", "Last activity", "Queues"];
        let (a, b) = (sample_of(3, &keep), sample_of(13, &keep));
        let (a, b) = (screen(&a, 160, 60), screen(&b, 160, 60));
        for want in [
            "▲   research", "●•· core", "○   review", " 2 blocked ╮", "▒ research", "▓ charts", "░ agents",
        ] {
            assert!(a.contains(want), "{want:?} missing:\n{a}");
        }
        assert!(b.contains("●·· core"), "Thinking rolls on:\n{b}");
        // Other rows hold still between frames; the title breathes.
        let calm = |s: &str| -> Vec<String> {
            s.lines().filter(|l| !l.contains("working") && !l.contains("blocked ╮")).map(String::from).collect()
        };
        assert_eq!(calm(&a), calm(&b));
        let still = sample_of(3, &keep);
        still.hold_still();
        let still = screen(&still, 160, 60);
        assert!(still.contains("◐ core") && still.contains("▲ research"), "{still}");
    }

    #[test]
    fn hover_click_and_keys_reach_motion_rows() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let mut d = sample_of(3, &["Agents"]);
        let at = |d: &Dash, needle: &str| -> (u16, u16) {
            let text = screen(d, 160, 120);
            let (y, line) = text.lines().enumerate().find(|(_, l)| l.contains(needle)).unwrap();
            let x = line[..line.find(needle).unwrap()].chars().count();
            (x as u16, y as u16)
        };
        let ev = |kind, (column, row): (u16, u16)| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        let i = 0;
        let p = at(&d, "core");
        d.mouse(ev(MouseEventKind::Moved, p));
        assert_eq!(d.hover, Some(Hit::Item(i, 1)));
        assert!(screen(&d, 160, 120).contains("core · working"), "the caption names it");
        d.mouse(ev(MouseEventKind::Down(MouseButton::Left), p));
        assert_eq!((d.focus, d.panels[i].selected), (i, 1));
        d.key(KeyEvent::from(KeyCode::Down));
        assert_eq!(d.panels[i].selected, 2);
        d.key(KeyEvent::from(KeyCode::Enter));
        assert!(matches!(&d.popup, Some(crate::dash::ui::Popup::Detail { title, lines, .. }) if title == "motion · blocked" && lines.contains(&"state: blocked".to_string())), "{:?}", d.popup);
    }

    #[test]
    fn reduced_motion_rests_on_still_frames_and_keeps_data() {
        let a = sample(3);
        let b = sample(17);
        a.hold_still();
        b.hold_still();
        let (sa, sb) = (screen(&a, 160, 120), screen(&b, 160, 120));
        assert_eq!(sa, sb, "nothing moves with reduced motion");
        for want in ["▓ 2 blocked", "1 of 6", "8:20 left"] {
            assert!(sa.contains(want), "{want:?} missing:\n{sa}");
        }
        assert_eq!(a.needle(), "⠒⠤");
        let moving = sample(3);
        assert_ne!(screen(&moving, 160, 120), screen(&sample(17), 160, 120), "motion is on by default");
    }

    #[test]
    fn every_size_draws_without_panicking() {
        let d = sample(9);
        for w in [1, 2, 5, 12, 20, 25, 39, 40, 59, 79, 80, 120] {
            for h in [1, 2, 3, 4, 6, 9, 14, 30] {
                screen(&d, w, h);
            }
        }
    }

    #[test]
    fn terminal_theme_leaves_every_background_at_reset() {
        for frame in [0, 3, 7, 11, 40] {
            let d = sample(frame);
            let mut t = Terminal::new(TestBackend::new(160, 120)).unwrap();
            t.draw(|f| d.draw(f)).unwrap();
            for cell in t.backend().buffer().content.iter() {
                assert_eq!(cell.bg, Color::Reset, "{:?}", cell.symbol());
                assert!(!matches!(cell.fg, Color::Rgb(..)), "{:?}", cell.symbol());
            }
        }
    }

    #[test]
    fn panels_degrade_to_one_line_summaries() {
        let mut dash = gallery();
        for p in &mut dash.panels {
            p.height = Some(3);
        }
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        d.clock.set(sample(5).clock.get());
        let s = sample(5);
        d.sources = s.sources.clone();
        d.recompute(None);
        let text = screen(&d, 100, 80);
        for want in ["1 of 6 done", "step 2 of 6 · parse", "2 blocked", "4 fresh · 3 stale", "next: Focus", "35 queued in"] {
            assert!(text.contains(want), "{want:?} missing:\n{text}");
        }
    }

    #[test]
    fn new_rows_cascade_in_top_down_and_old_rows_hold_their_place() {
        let mut d = load("gallery/gallery.toml", 100, &["list · health checks", "table · watchlist"]);
        let adds = [
            ("checks", "checks", [json!({"name": "billing", "status": "up"}), json!({"name": "ledger", "status": "down"})]),
            (
                "prices",
                "symbols",
                [
                    json!({"symbol": "NEWCO", "last": 12.5, "change_percent": 1.2}),
                    json!({"symbol": "ZETA", "last": 3.25, "change_percent": -0.4}),
                ],
            ),
        ];
        for (id, key, rows) in adds {
            let s = d.dash.sources.iter().position(|x| x.id == id).unwrap();
            let mut next = d.sources[s].now.clone().unwrap();
            let list = next.result["structuredContent"][key].as_array_mut().unwrap();
            // An old row whose value changed is not new: it stays drawn.
            if let Some(last) = list[0].get_mut("last") {
                *last = json!(999.5);
            }
            for (k, r) in rows.into_iter().enumerate() {
                list.insert(k, r);
            }
            d.set_fetched(s, next);
        }
        let row_of = |text: &str, needle: &str| text.lines().position(|l| l.contains(needle));
        let first = screen(&d, 160, 40);
        for want in ["billing", "NEWCO", "api", "999.5"] {
            assert!(first.contains(want), "{want:?} arrives first or stays:\n{first}");
        }
        for later in ["ledger", "ZETA"] {
            assert!(!first.contains(later), "{later:?} waits a frame:\n{first}");
        }
        d.clock.set(Clock { pinned: Some(101), ..d.clock.get() });
        let next = screen(&d, 160, 40);
        for want in ["billing", "ledger", "NEWCO", "ZETA"] {
            assert!(next.contains(want), "{want:?} has arrived:\n{next}");
        }
        for old in ["api", "999.5"] {
            assert_eq!(row_of(&first, old), row_of(&next, old), "{old} never moves");
        }
        // Reduced motion draws every row at once.
        d.clock.set(Clock { pinned: Some(100), ..d.clock.get() });
        d.hold_still();
        let still = screen(&d, 160, 40);
        assert!(still.contains("ledger") && still.contains("ZETA"), "{still}");
    }

    #[test]
    fn new_log_lines_cascade_in_at_the_bottom() {
        let mut d = load("gallery/gallery.toml", 100, &["log · follows the newest line"]);
        let s = d.dash.sources.iter().position(|x| x.id == "logs").unwrap();
        let mut next = d.sources[s].now.clone().unwrap();
        let lines = next.result["structuredContent"]["lines"].as_array_mut().unwrap();
        for m in ["first new line", "second new line", "third new line"] {
            lines.push(json!({"time": "2026-12-05T19:46:41Z", "level": "info", "source": "api", "message": m}));
        }
        d.set_fetched(s, next);
        let at = |d: &mut Dash, frame: u64| {
            d.clock.set(Clock { pinned: Some(frame), ..d.clock.get() });
            screen(d, 120, 30)
        };
        // Rows only: the caption on the border names the newest line at once.
        let shown = |t: &str| {
            ["first", "second", "third"]
                .map(|w| t.lines().any(|l| l.starts_with('│') && l.contains(&format!("{w} new line"))))
        };
        assert_eq!(shown(&at(&mut d, 100)), [true, false, false]);
        assert_eq!(shown(&at(&mut d, 101)), [true, true, false]);
        assert_eq!(shown(&at(&mut d, 102)), [true, true, true]);
        d.hold_still();
        assert_eq!(shown(&at(&mut d, 100)), [true, true, true], "reduced motion: all at once");
    }

    #[test]
    fn a_change_pings_settles_and_draws_its_check() {
        let mut d = sample(100);
        let i = d.dash.panels.iter().position(|p| p.kind == Kind::Progress && p.rows.is_some()).unwrap();
        let s = d.dash.panels[i].source.unwrap();
        let mut next = d.sources[s].now.clone().unwrap();
        let root = &mut next.result["structuredContent"];
        root["steps"][1]["seconds"] = json!(15);
        next.at = NOW;
        d.set_fetched(s, next);
        assert_eq!(d.panels[i].changed, Some(100));
        assert_eq!(d.ping(i), Some("·"));
        d.clock.set(Clock { pinned: Some(102), ..d.clock.get() });
        let mid = screen(&d, 160, 120);
        assert!(mid.contains("⢤ parse"), "the check draws itself:\n{mid}");
        assert!(
            d.toasts.iter().any(|t| t.text == "Build steps: parse done" && t.state == State::Done),
            "{:?}",
            d.toasts
        );
        let live = screen(&d, 160, 120);
        assert!(live.contains("✓ Build steps: parse done"), "a toast shows:\n{live}");
        d.clock.set(Clock { pinned: Some(120), ..d.clock.get() });
        assert_eq!(d.ping(i), None, "one-shot");
        let after = screen(&d, 160, 120);
        assert!(after.contains("✓ parse") && after.contains("15.0s"), "{after}");
        d.clock.set(Clock { pinned: Some(141), ..d.clock.get() });
        let gone = screen(&d, 160, 120);
        assert!(!gone.contains("Build steps: parse done"), "gone after 4 s:\n{gone}");
        d.key(crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char('@')));
        let log = screen(&d, 160, 120);
        assert!(log.contains("19:46:40  ✓ Build steps: parse done"), "kept in the log:\n{log}");
        // The same panel changing again soon after is a feed, not news.
        let mut again = d.sources[s].now.clone().unwrap();
        again.result["structuredContent"]["steps"][2]["seconds"] = json!(1);
        d.clock.set(Clock { pinned: Some(150), ..d.clock.get() });
        d.set_fetched(s, again);
        assert_eq!((d.panels[i].changed, d.panels[i].pinged), (Some(150), Some(100)));
        assert_eq!(d.ping(i), None);
        d.hold_still();
        assert_eq!(d.ping(i), None, "still: no ping");
    }
}
