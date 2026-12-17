//! The dashboard screen. Input (keys and mouse) changes state and returns an
//! `Effect` for the runtime to carry out; drawing records where every panel,
//! item and button sits, so the mouse can hit-test what it points at.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    symbols,
    text::{Line, Span},
    widgets::{
        canvas::{Canvas, Points},
        Axis, Block, BorderType, Chart, Clear, Dataset, GraphType,
        LineGauge, Paragraph, Sparkline, SparklineBar,
    },
};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use super::mapping::{NumFmt, data_root, display, fmt_num, to_number};
use super::model::{PanelData, detail_lines, evaluate};
use super::spec::{Dashboard, Kind, Via};
use crate::theme::Palette;

pub mod charts;
mod charts2;
mod agents;
mod blocks;
mod body;
mod cards;
mod chrome;
mod commands;
mod compact;
mod fresh;
mod inspect;
mod keys;
pub mod links;
mod reader;
mod markdown;
mod motion;
mod motion2;
mod table;
mod pages;
mod plots;
pub(crate) mod scroll;
pub(crate) mod states;
mod title;
#[cfg(test)]
mod once;
#[cfg(test)]
mod sweep;

#[cfg(test)]
pub use compact::SUMMARY_WIDTH;
pub use inspect::copy;
pub use motion::Frames;
pub use title::Title;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Fetched {
    pub at: i64,
    pub result: Value,
}

#[derive(Debug, Clone, Default)]
pub struct SourceState {
    pub now: Option<Fetched>,
    pub prev: Option<Fetched>,
    pub refreshing: bool,
    /// The fetch in flight is a live one: quiet, and it blocks nothing.
    pub live: bool,
    /// When the last fetch ended, for the live schedule.
    pub done_at: Option<Instant>,
    /// When the last fetch that worked ended, for the header's live dot.
    pub ok_at: Option<Instant>,
    pub error: Option<String>,
}

pub struct PanelState {
    pub data: Result<PanelData, String>,
    /// The KPI's number in the previous fetch, for the change line.
    pub prev_number: Option<f64>,
    pub selected: usize,
    /// A refresh replaced every item the selection could follow: focus
    /// stays where it was, but there is no picked row to act on until a
    /// key or click picks one.
    pub unpicked: bool,
    /// While a refresh failed, the last good data: the next good refresh
    /// follows the selection from it, as if the failure never came.
    pub held: Option<PanelData>,
    pub offset: usize,
    /// Collaboration panels: scroll, follow, filter and folding.
    pub collab: agents::View,
    /// The frame the data last changed in a fetch, for one-shot motion.
    pub changed: Option<u64>,
    /// The data shown before that change: what a number settles from.
    pub before: Option<PanelData>,
    /// The frame of the last change that came after ten quiet seconds: the
    /// ping marks only news, not a feed that changes every refresh.
    pub pinged: Option<u64>,
    /// New whenever `data` is set, never reused: drawing work kept for the
    /// panel holds until it changes.
    pub rev: u64,
}

#[cfg(test)]
thread_local! {
    /// How many times a text was wrapped to measure it, for the cost test.
    pub static TEXT_WRAPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A data revision no panel has had.
pub(super) fn next_rev() -> u64 {
    static REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Popup {
    Detail {
        title: String,
        lines: Vec<String>,
        scroll: usize,
        /// The panel whose row this is: the inspector. `None` for a plain
        /// list such as the toast log.
        panel: Option<usize>,
    },
    /// An action's y/N. `command` is what an exec action runs, or what starts
    /// an MCP action's server, resolved once; `review` is how much of the
    /// popup the owner has seen.
    Confirm {
        action: usize,
        args: Value,
        command: Option<super::command::Command>,
        /// Why an MCP action's server could not be prepared: its run fails
        /// with this reason.
        unprepared: Option<String>,
        scroll: usize,
        review: std::cell::Cell<super::command::Review>,
    },
    /// Every connector tool, command and command-started MCP server of the
    /// board the owner has not confirmed yet, one question for all; each
    /// command is its own lines. `y` answers only once every row has been on
    /// screen.
    ReadOnly {
        tools: Vec<String>,
        commands: Vec<Vec<String>>,
        /// The commands that start the board's MCP servers.
        servers: Vec<Vec<String>>,
        /// The board reads the owner's Claude Code and Codex sessions.
        sessions: bool,
        scroll: usize,
        review: std::cell::Cell<super::command::Review>,
    },
    /// An action's `input`: a line of text, typed before the confirm. `row`
    /// is the row selected when it opened, the one the answer goes to;
    /// `target` says which, for the popup.
    Input {
        action: usize,
        text: String,
        row: Option<Value>,
        target: String,
    },
    Result {
        title: String,
        lines: Vec<String>,
        error: bool,
        scroll: usize,
    },
    Help { scroll: Cell<usize> },
    /// A `.md` file read when it opened, drawn like a zoomed panel.
    Reader {
        title: String,
        path: std::path::PathBuf,
        text: String,
        /// The top row; a new width moves it to keep the same line.
        scroll: std::cell::Cell<usize>,
        /// The text drawn at the last width, kept between frames.
        drawn: std::cell::RefCell<Option<std::rc::Rc<reader::Drawn>>>,
    },
    /// The command palette: what was typed and the chosen match.
    Commands {
        query: String,
        selected: usize,
    },
}

/// A popup's title, border colour, body, buttons and scroll.
type PopupParts<'a> = (
    String,
    Color,
    Vec<Line<'a>>,
    Vec<(String, Hit, Color)>,
    usize,
);

/// A row's identity and which of the rows sharing it it is.
type Record = (String, usize);

/// What sits under a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Panel(usize),
    Item(usize, usize),
    /// A chart's legend entry (panel, series): a click hides or shows it.
    Series(usize, usize),
    /// A table's column header (panel, column): a click sorts by it.
    Column(usize, usize),
    /// A data table's facet chip (panel, chip): a click filters by it.
    Chip(usize, usize),
    Refresh,
    Action(usize),
    Help,
    /// A panel's title row (or a one-line panel): double-click zooms.
    Title(usize),
    /// A number in the strip.
    Strip(usize),
    /// A folded panel's name on the "more" line.
    More(usize),
    /// A footer hint: clicking it presses its key.
    Press(KeyCode),
    /// A match in the command palette.
    Command(usize),
    /// A page on the tab row (or its `← +N` and `+N →`).
    Tab(usize),
    /// A choice in a panel's own chrome (panel, choice): a range, a card,
    /// a tab of a group.
    Choice(usize, usize),
    /// A board filter's chip (or what stands for it): a click opens it.
    Filter(usize),
    /// An option in an open filter (filter, option).
    FilterOption(usize, usize),
    Yes,
    No,
    Close,
    /// Inside a popup but on no button.
    Popup,
    /// A live toast: drawn over the board like a popup, but no part of
    /// one, so a click on it closes an open filter menu.
    Toast,
    /// Behind an open popup.
    Outside,
}

/// What the runtime should do after an input.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Refresh(Vec<usize>),
    Run {
        action: usize,
        args: Value,
        command: Option<super::command::Command>,
        unprepared: Option<String>,
    },
    ReadOnly(bool),
    /// Put this text on the clipboard (OSC 52).
    Copy(String),
    Quit,
}

/// May an action run now? Only from a person at a terminal, never in
/// `--print`, never while a refresh or another action runs.
pub fn action_gate(interactive: bool, print: bool, busy: bool) -> Result<(), &'static str> {
    if print {
        Err("actions never run in --print")
    } else if !interactive {
        Err("actions need a person at a terminal to confirm them")
    } else if busy {
        Err("wait for the refresh to finish, then press the key again")
    } else {
        Ok(())
    }
}

/// Frames (100 ms) a selection stays drawn after the last key or click.
const SELECTION_HOLDS: u64 = 300;

type TextRowsKey = (usize, u16, bool);
type TextRowsMeasurement = (u64, usize);

pub struct Dash {
    pub dash: Dashboard,
    pub palette: Palette,
    pub sources: Vec<SourceState>,
    pub panels: Vec<PanelState>,
    pub focus: usize,
    pub hover: Option<Hit>,
    pointer: Option<Position>,
    pub popup: Option<Popup>,
    /// Footer message, and whether it is an error.
    pub status: Option<(String, bool)>,
    pub action_running: bool,
    pub interactive: bool,
    pub print: bool,
    /// The focused panel fills the body.
    pub zoom: bool,
    /// The animation clock (pinned in tests; still under reduced motion).
    pub clock: Cell<motion::Clock>,
    /// Every toast so far, newest last; the four-second ones are drawn.
    pub toasts: Vec<motion::Toast>,
    /// A failed cache save has been told to the owner (it is told once).
    pub cache_told: bool,
    /// The last click: when, what, and the row it was on (a double-click
    /// is two on the same record, not just the same cell).
    last_click: Option<(Instant, Hit, Option<Record>)>,
    /// The board's first row on show, in terminal rows.
    page: Cell<usize>,
    /// The wheel's gesture, and what each scroller last drew.
    wheel: scroll::Wheel,
    /// The page on show, and the pages of the last frame.
    tab: Cell<usize>,
    tabs: RefCell<Vec<pages::Tab>>,
    /// Rows a text panel draws, by (panel, inner width, label-only links): the
    /// data revision measured and the most rows it has drawn there.
    text_rows: RefCell<std::collections::HashMap<TextRowsKey, TextRowsMeasurement>>,
    changelog_layouts: RefCell<cards::ChangelogCache>,
    label_links: Cell<bool>,
    label_preview: Cell<bool>,
    /// The last automatic split into pages and what it was made from.
    tabs_memo: RefCell<Option<(pages::TabsKey, Vec<pages::Tab>)>>,
    follow_focus: Cell<bool>,
    more_below: Cell<bool>,
    hits: RefCell<Vec<(Rect, Hit)>>,
    /// Boxes in paint order. Their indexes identify draws, including page copies.
    link_boxes: RefCell<Vec<Rect>>,
    /// Web addresses and `.md` paths on screen in the last frame.
    links: RefCell<Vec<links::Link>>,
    /// The `.md` paths the last frame drew, for the palette, each with
    /// whether only the spec's own text names it.
    readable: RefCell<Vec<(String, bool)>>,
    /// The palette's matches as last drawn: what `Hit::Command(k)` runs.
    drawn_commands: RefCell<Vec<commands::Item>>,
    /// Each table or list row hit as last drawn, (panel, index) to its
    /// record: what `Hit::Item` selects, however the rows moved since.
    drawn_rows: RefCell<std::collections::HashMap<(usize, usize), Record>>,
    /// Each panel's records, by the data revision they were read from.
    records: RefCell<std::collections::HashMap<usize, (u64, std::rc::Rc<Vec<Record>>)>>,
    visible: RefCell<Vec<usize>>,
    pub charts: charts::ChartsState,
    /// Panels out of sight in the last frame: folded, or cut from the strip.
    hidden: RefCell<Vec<usize>>,
    /// The title column of stacked one-line panels, so they line up.
    line_title_w: Cell<u16>,
    /// The width tier of the last frame, so a dragged pane does not flap.
    last_mode: Cell<Option<super::layout::Mode>>,
    /// Range toggles, linked panels, filters and the rest of the blocks.
    pub blocks: blocks::State,
    /// What the motion2 kinds remember between frames, by panel.
    m2: RefCell<std::collections::HashMap<usize, motion2::Memory>>,
    /// The values each panel flashed or held still since its data changed.
    flashes: RefCell<std::collections::HashMap<usize, motion::Tally>>,
    /// Where each icicle is zoomed.
    icicle: std::collections::HashMap<usize, charts2::Zoom>,
    /// Focus, the hover and tap timers, and the frame's chrome cells.
    chrome: chrome::State,
    /// What reveals minimal chrome (settings.toml, `--reveal`).
    pub reveal: crate::dash::spec::Reveal,
    /// The frame that showed the selection. A key or a row click can show
    /// it for 30 s; a click can hide it while keeping the row's index.
    touched: Option<u64>,
    /// Tests of one kind in its box: keep the box on a one-panel board.
    #[cfg(test)]
    pub keep_box: bool,
}

impl Dash {
    pub fn new(dash: Dashboard, palette: Palette, cached: Vec<SourceState>) -> Dash {
        let n = dash.panels.len();
        let mut d = Dash {
            sources: cached,
            panels: (0..n)
                .map(|_| PanelState {
                    data: Err("no data yet".into()),
                    prev_number: None,
                    selected: 0,
                    unpicked: false,
                    held: None,
                    offset: 0,
                    collab: Default::default(),
                    changed: None,
                    before: None,
                    pinged: None,
                    rev: next_rev(),
                })
                .collect(),
            dash,
            palette,
            focus: 0,
            hover: None,
            pointer: None,
            popup: None,
            status: None,
            action_running: false,
            interactive: true,
            print: false,
            zoom: false,
            clock: Cell::new(motion::Clock::default()),
            toasts: vec![],
            cache_told: false,
            last_click: None,
            page: Cell::new(0),
            wheel: Default::default(),
            tab: Cell::new(0),
            tabs: RefCell::new(vec![]),
            text_rows: RefCell::new(Default::default()),
            changelog_layouts: RefCell::new(Default::default()),
            label_links: Cell::new(false),
            label_preview: Cell::new(false),
            tabs_memo: RefCell::new(None),
            follow_focus: Cell::new(false),
            more_below: Cell::new(false),
            hits: RefCell::new(vec![]),
            link_boxes: RefCell::new(vec![]),
            links: RefCell::new(vec![]),
            readable: RefCell::new(vec![]),
            drawn_commands: RefCell::new(vec![]),
            drawn_rows: RefCell::new(Default::default()),
            records: RefCell::new(Default::default()),
            visible: RefCell::new(vec![8; n]),
            charts: Default::default(),
            hidden: RefCell::new(vec![]),
            line_title_w: Cell::new(0),
            last_mode: Cell::new(None),
            blocks: Default::default(),
            m2: RefCell::new(Default::default()),
            flashes: RefCell::new(Default::default()),
            icicle: Default::default(),
            chrome: Default::default(),
            reveal: Default::default(),
            touched: None,
            #[cfg(test)]
            keep_box: false,
        };
        d.sources
            .resize(d.dash.sources.len(), SourceState::default());
        if !d.dash.motion || crate::motion::reduced_by_env() {
            d.hold_still();
        }
        d.recompute(None);
        d.focus = d.focus_for(0);
        d
    }

    fn recompute(&mut self, source: Option<usize>) {
        let frame = self.tick().frame;
        let mut news = vec![];
        for (i, p) in self.dash.panels.iter().enumerate() {
            if source.is_some() && p.source != source {
                continue;
            }
            let st = p.source.map(|s| &self.sources[s]);
            let now = st.and_then(|s| s.now.as_ref()).map(|f| &f.result);
            let prev = st.and_then(|s| s.prev.as_ref()).map(|f| &f.result);
            let ps = &mut self.panels[i];
            // The last different result: a KPI's change line and a card's
            // baseline (a stat card without compare, a leaderboard's moves).
            let earlier = prev.and_then(|r| evaluate(p, Some(r)).ok());
            let data = evaluate(p, now)
                .map(|d| table::arrange(&mut self.charts.arrange, i, p, d))
                .map(|d| crate::dash::cards::enrich_data(d, earlier.as_ref(), ps.data.as_ref().ok()));
            let old = std::mem::replace(&mut ps.data, data);
            // A failed refresh changes nothing about the selection: the last
            // good data waits for the next good one.
            match &ps.data {
                Err(_) => {
                    if let Ok(o) = &old {
                        ps.held = Some(o.clone());
                    }
                }
                Ok(new) => {
                    let held = ps.held.take();
                    match super::model::follow(held.as_ref().or(old.as_ref().ok()), Some(new), ps.selected, p.key.as_ref()) {
                        Some(k) => ps.selected = k,
                        None => ps.unpicked = true,
                    }
                }
            }
            ps.rev = next_rev();
            // A fetch that changed what the panel shows: motion marks it once.
            if source.is_some() && old != ps.data && ps.data.is_ok() {
                // The first data is not news; a change after a quiet spell is.
                if old.is_ok() && ps.changed.is_none_or(|c| frame.saturating_sub(c) >= 100) {
                    ps.pinged = Some(frame);
                }
                ps.changed = Some(frame);
                ps.before = old.ok();
                news.push(i);
            }
            ps.prev_number = earlier.and_then(|d| d.kpi_number());
            let len = ps.data.as_ref().map_or(0, PanelData::len);
            if ps.data.is_ok() {
                ps.selected = ps.selected.min(len.saturating_sub(1));
            }
            ps.offset = ps.offset.min(len.saturating_sub(1));
        }
        for i in 0..self.panels.len() {
            self.collab_settle(i);
        }
        for i in news {
            self.toast_changes(i);
            self.collab_toasts(i);
        }
        self.blocks_recomputed(source);
    }

    pub fn set_fetched(&mut self, s: usize, f: Fetched) {
        let Some(f) = self.choice_landed(s, f) else { return };
        let st = &mut self.sources[s];
        // The same data again (a live refetch) keeps the previous result, so
        // a KPI's change line holds until the data changes.
        if st.now.as_ref().is_none_or(|n| n.result != f.result) {
            st.prev = st.now.take();
        }
        st.now = Some(f);
        st.refreshing = false;
        st.live = false;
        st.done_at = Some(Instant::now());
        st.ok_at = st.done_at;
        st.error = None;
        self.recompute(Some(s));
    }

    pub fn set_failed(&mut self, s: usize, error: String) {
        if self.choice_failed(s, &error) {
            return;
        }
        let message = format!("{} refresh failed: {error}", self.dash.sources[s].id);
        let st = &mut self.sources[s];
        st.refreshing = false;
        st.live = false;
        st.done_at = Some(Instant::now());
        st.error = Some(error);
        self.toast(motion::State::Error, message);
    }

    /// An error line in the toasts and the `@` log.
    pub fn tell(&mut self, text: String) {
        self.toast(motion::State::Error, text);
    }

    pub fn start_refresh(&mut self, sources: &[usize]) {
        for s in sources {
            self.sources[*s].refreshing = true;
        }
    }

    /// A live (timer) fetch: no spinner, and keys and actions carry on.
    pub fn start_live(&mut self, sources: &[usize]) {
        for s in sources {
            self.sources[*s].refreshing = true;
            self.sources[*s].live = true;
        }
    }

    pub fn refreshing(&self) -> bool {
        self.sources.iter().any(|s| s.refreshing)
    }

    /// A refresh someone asked for, or an action, is running.
    pub fn busy(&self) -> bool {
        self.action_running || self.sources.iter().any(|s| s.refreshing && !s.live)
    }

    /// Live sources whose interval has passed since their last fetch ended.
    pub fn due(&self, now: Instant) -> Vec<usize> {
        self.dash
            .sources
            .iter()
            .zip(&self.sources)
            .enumerate()
            .filter(|(_, (spec, st))| {
                spec.every.is_some_and(|e| {
                    !st.refreshing
                        && st.done_at.is_none_or(|t| {
                            now.saturating_duration_since(t) >= Duration::from_secs(e)
                        })
                })
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// The shortest live interval, when any source is live.
    pub fn live_every(&self) -> Option<u64> {
        self.dash.sources.iter().filter_map(|s| s.every).min()
    }

    /// When the oldest shown data was fetched.
    pub fn oldest(&self) -> Option<i64> {
        self.sources
            .iter()
            .filter_map(|s| s.now.as_ref().map(|f| f.at))
            .min()
    }

    /// Sources with no data or older than the spec's stale-after time (or
    /// their live interval, when shorter).
    pub fn stale(&self, now: i64) -> Vec<usize> {
        (0..self.sources.len())
            .filter(|i| {
                let after = self.dash.sources[*i]
                    .every
                    .map_or(self.dash.stale_after_secs, |e| {
                        e.min(self.dash.stale_after_secs)
                    });
                crate::views::is_stale(self.sources[*i].now.as_ref().map(|f| f.at), now, after)
            })
            .collect()
    }

    fn all_sources(&self) -> Vec<usize> {
        (0..self.sources.len()).collect()
    }

    fn len(&self, panel: usize) -> usize {
        self.panels[panel].data.as_ref().map_or(0, PanelData::len)
    }

    fn view(&self, panel: usize) -> usize {
        self.visible
            .borrow()
            .get(panel)
            .copied()
            .unwrap_or(8)
            .max(1)
    }

    /// Panel `i` has focus and its selection is still shown (inverse and
    /// in the caption). The index is kept when the highlight goes away.
    pub(super) fn picked(&self, i: usize) -> bool {
        i == self.focus && self.touched.is_some_and(|t| self.tick().frame.saturating_sub(t) < SELECTION_HOLDS)
    }

    /// Tests: the owner has interacted, so the focused panel shows its
    /// selection whatever frame is drawn.
    #[cfg(test)]
    pub fn touch(&mut self) {
        self.touched = Some(u64::MAX);
    }

    fn set_focus(&mut self, i: usize) {
        if i < self.panels.len() {
            self.focus = self.focus_for(i);
            self.follow_focus.set(true);
        }
    }

    pub fn set_zoom(&mut self, on: bool) {
        self.zoom = on && !self.panels.is_empty();
        self.follow_focus.set(true);
    }

    /// Tab and Shift-Tab: the next panel in view (zoomed, every panel).
    fn cycle(&mut self, step: i64) {
        if !self.zoom && !self.tabs().is_empty() {
            return self.cycle_tabs(step);
        }
        let n = self.panels.len() as i64;
        let hidden = if self.zoom { vec![] } else { self.hidden() };
        let from = self.slot(self.focus) as i64;
        let next = (1..=n)
            .map(|k| (from + step * k).rem_euclid(n.max(1)) as usize)
            .find(|&i| !hidden.contains(&i) && self.slot(i) == i);
        if let Some(i) = next {
            self.set_focus(i);
        }
    }

    /// Select an item and scroll it into view (keys and clicks; never the wheel).
    fn select(&mut self, panel: usize, item: usize) {
        let len = self.len(panel);
        if len == 0 {
            return;
        }
        let view = self.view(panel);
        let ps = &mut self.panels[panel];
        ps.selected = item.min(len - 1);
        ps.unpicked = false;
        if ps.selected < ps.offset {
            ps.offset = ps.selected;
        } else if ps.selected >= ps.offset + view {
            ps.offset = ps.selected + 1 - view;
        }
    }

    fn move_by(&mut self, d: i64) {
        let p = self.focus;
        if self
            .dash
            .panels
            .get(p)
            .is_some_and(|x| matches!(x.kind, Kind::Text | Kind::Typewriter))
        {
            self.scroll(p, d);
            return;
        }
        let cur = self.panels[p].selected as i64;
        self.select(p, (cur + d).max(0) as usize);
    }

    /// The wheel: move what is shown, not what is selected. False when it
    /// was already at its end.
    fn scroll(&mut self, panel: usize, d: i64) -> bool {
        let before = (self.panels[panel].offset, self.collab_extent(panel).1);
        let max = match self.dash.panels[panel].kind {
            k if k.is_collab() => {
                self.collab_scroll(panel, d);
                return self.collab_extent(panel).1 != before.1;
            }
            Kind::Text | Kind::Typewriter | Kind::A2ui => {
                let lines = self.wheel.lines.borrow().get(&panel).copied();
                lines.map_or(10_000, |n| n.saturating_sub(self.view(panel)))
            }
            Kind::Bar | Kind::Pie | Kind::Table | Kind::List => {
                self.len(panel).saturating_sub(self.view(panel))
            }
            k if charts::scrolls(k) => self.len(panel).saturating_sub(self.view(panel)),
            k if motion::scrolls(k) => self.len(panel).saturating_sub(self.view(panel)),
            k if cards::scrolls(k) => {
                self.card_scroll(panel, d);
                return self.panels[panel].offset != before.0;
            }
            _ => 0,
        };
        let ps = &mut self.panels[panel];
        ps.offset = (ps.offset.min(max) as i64 + d).clamp(0, max as i64) as usize;
        ps.offset != before.0
    }

    fn selected_row(&self, panel: usize) -> Option<Value> {
        let ps = &self.panels[panel];
        ps.data.as_ref().ok().filter(|_| !ps.unpicked)?.row(ps.selected)
    }

    pub fn open_detail(&mut self, panel: usize) {
        if self.changelog_enter(panel) {
            return;
        }
        let p = &self.dash.panels[panel];
        let ps = &self.panels[panel];
        let detail = |row: &Value| {
            if self.is_a2ui(panel) {
                super::model::detail_lines_with(row, super::command::visible)
            } else {
                detail_lines(row)
            }
        };
        let (title, lines) = match &ps.data {
            Ok(d) if d.len() > 0 => (
                d.caption(ps.selected, &p.fmt)
                    .unwrap_or_else(|| p.title.clone()),
                d.row(ps.selected)
                    .map(|r| detail(&r))
                    .unwrap_or_default(),
            ),
            _ => {
                let data = p
                    .source
                    .and_then(|s| self.sources[s].now.as_ref())
                    .map(|f| data_root(&f.result));
                let mut lines = match &ps.data {
                    Err(e) => vec![format!("✕ {e}"), String::new()],
                    Ok(_) => vec![],
                };
                if let Some(s) = p.source.and_then(|s| self.sources[s].error.clone()) {
                    lines.extend([format!("✕ last refresh failed: {s}"), String::new()]);
                }
                lines.extend(
                    data.map(|d| match d {
                        Value::String(s) => s.lines().map(str::to_string).collect(),
                        other => detail(&other),
                    })
                    .unwrap_or_default(),
                );
                (p.title.clone(), lines)
            }
        };
        let mut lines = lines;
        lines.extend(self.related_lines(panel));
        let title = if self.is_a2ui(panel) {
            use super::command::visible;
            for line in &mut lines {
                *line = format!("│ {}", visible(line));
            }
            format!("Panel data · {}", visible(&title))
        } else {
            title
        };
        self.popup = Some(Popup::Detail {
            title,
            lines,
            scroll: 0,
            panel: Some(panel),
        });
    }

    /// An action key or button: the gate, then the y/N confirm with the exact
    /// tool and final arguments.
    pub fn request_action(&mut self, a: usize) {
        if let Err(why) = action_gate(self.interactive, self.print, self.busy()) {
            self.status = Some((why.into(), true));
            return;
        }
        let action = &self.dash.actions[a];
        if let (Some(name), Some(p)) = (action.on.clone(), action.panel)
            && let Err(why) = self.a2ui_select(p, &name)
        {
            self.status = Some((format!("{}: {why}", self.dash.actions[a].label), true));
            return;
        }
        let action = &self.dash.actions[a];
        if action.panel.is_some_and(|p| self.panels[p].unpicked) {
            self.status = Some(("the rows were replaced: pick a row first".into(), true));
            return;
        }
        let row = action.panel.and_then(|p| self.selected_row(p));
        if action.input.is_some() {
            let target = match (action.panel, &row) {
                (Some(p), Some(r)) => {
                    let ps = &self.panels[p];
                    use super::command::{ascii, quoted};
                    let caption = ps.data.as_ref()
                        .ok()
                        .and_then(|d| d.caption(ps.selected, &self.dash.panels[p].fmt))
                        .map(|caption| quoted(&caption));
                    let targets = super::command::target(&action.args, r);
                    let ids = targets.iter().map(|(k, v)| {
                        let value = match action.via {
                            Via::Exec => quoted(&super::exec_arg(v)),
                            _ => ascii(&v.to_string()),
                        };
                        format!("{}: {value}", quoted(k))
                    });
                    caption.into_iter().chain(ids).collect::<Vec<_>>().join(" | ")
                }
                _ => String::new(),
            };
            self.popup = Some(Popup::Input {
                action: a,
                text: String::new(),
                row,
                target,
            });
            return;
        }
        self.confirm_action(a, None, row);
    }

    /// Fill the action from `row` (and the typed input), then ask y/N with
    /// the exact call.
    fn confirm_action(&mut self, a: usize, input: Option<String>, mut row: Option<Value>) {
        let action = &self.dash.actions[a];
        if let Some(text) = input {
            // On an A2UI button, what was typed is its value too.
            let value = action.on.is_some().then(|| text.clone());
            match &mut row {
                Some(Value::Object(m)) => {
                    m.insert("input".into(), Value::String(text));
                }
                _ => row = Some(serde_json::json!({ "input": text })),
            }
            if let (Some(v), Some(Value::Object(m))) = (value, &mut row) {
                m.insert("value".into(), Value::String(v));
            }
        }
        let filled = super::spec::fill(&action.args, row.as_ref()).and_then(|args| {
            super::spec::check_filled(&action.label, &action.via, &action.args, &args)?;
            let (command, unprepared) = match &action.via {
                Via::Exec => (Some(super::command::Command::new(&action.args, row.as_ref(), &self.dash.dir)?), None),
                // A server that cannot be prepared starts nothing: its run
                // fails with that reason.
                Via::Mcp(crate::mcp::Target::Stdio { command }) => {
                    match super::command::Command::resolve(command, &self.dash.dir) {
                        Ok(c) => (Some(c), None),
                        Err(e) => (None, Some(format!("{e:#}"))),
                    }
                }
                _ => (None, None),
            };
            Ok((args, command, unprepared))
        });
        match filled {
            Ok((args, command, unprepared)) => {
                self.popup = Some(Popup::Confirm {
                    action: a,
                    args,
                    command,
                    unprepared,
                    scroll: 0,
                    review: Default::default(),
                })
            }
            Err(e) => self.status = Some((format!("{}: {e:#}", action.label), true)),
        }
    }

    fn refresh_all(&mut self) -> Option<Effect> {
        if self.busy() {
            self.status = Some(("already busy; wait for it to finish".into(), false));
            return None;
        }
        Some(Effect::Refresh(self.all_sources()))
    }

    fn open_help(&mut self) {
        self.wheel.popup.set((0, 0, 0));
        self.popup = Some(Popup::Help { scroll: Cell::new(0) });
    }

    fn popup_key(&mut self, code: KeyCode) -> Option<Effect> {
        if let Some(Popup::Detail { panel: Some(i), .. }) = self.popup
            && let Some(effect) = self.inspector_key(i, code)
        {
            return effect;
        }
        let popup = self.popup.as_mut()?;
        match popup {
            Popup::Reader { .. } => {
                self.reader_key(code);
                None
            }
            Popup::Commands { .. } => self.commands_key(code),
            Popup::Confirm {
                action,
                args,
                command,
                unprepared,
                scroll,
                review,
            } => match code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    if let Some(why) = review.get().too_soon().or(review.get().why_not()) {
                        self.status = Some((why.into(), true));
                        return None;
                    }
                    let effect = Effect::Run {
                        action: *action,
                        args: args.clone(),
                        command: command.clone(),
                        unprepared: unprepared.clone(),
                    };
                    self.popup = None;
                    // The gate again: a refresh may have started since the confirm opened.
                    if let Err(why) = action_gate(self.interactive, self.print, self.busy()) {
                        self.status = Some((why.into(), true));
                        return None;
                    }
                    Some(effect)
                }
                // An answer waits until the confirm has been seen; Esc and
                // q always back out.
                KeyCode::Char('n') | KeyCode::Char('N') if review.get().too_soon().is_some() => None,
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Char('q') => {
                    self.popup = None;
                    self.status = Some(("cancelled; nothing was sent".into(), false));
                    None
                }
                _ => {
                    review_scroll(code, scroll, review.get());
                    None
                }
            },
            Popup::ReadOnly { scroll, review, .. } => match code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    if let Some(why) = review.get().too_soon().or(review.get().why_not()) {
                        self.status = Some((why.into(), true));
                        return None;
                    }
                    self.popup = None;
                    Some(Effect::ReadOnly(true))
                }
                KeyCode::Char('n') | KeyCode::Char('N') if review.get().too_soon().is_some() => None,
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Char('q') => {
                    self.popup = None;
                    Some(Effect::ReadOnly(false))
                }
                _ => {
                    review_scroll(code, scroll, review.get());
                    None
                }
            },
            Popup::Detail { scroll, lines, .. } | Popup::Result { scroll, lines, .. } => {
                let max = lines.len().saturating_sub(1);
                match code {
                    KeyCode::Down | KeyCode::Char('j') => *scroll = (*scroll + 1).min(max),
                    KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
                    KeyCode::PageDown | KeyCode::Char(' ') => *scroll = (*scroll + 10).min(max),
                    KeyCode::PageUp => *scroll = scroll.saturating_sub(10),
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => self.popup = None,
                    _ => {}
                }
                None
            }
            Popup::Help { scroll } => {
                if matches!(
                    code,
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter | KeyCode::Char('?')
                ) {
                    self.popup = None;
                } else {
                    let (rows, _, page) = self.wheel.popup.get();
                    let max = rows.saturating_sub(page);
                    let top = scroll.get();
                    scroll.set(match code {
                        KeyCode::Down | KeyCode::Char('j') => (top + 1).min(max),
                        KeyCode::Up | KeyCode::Char('k') => top.saturating_sub(1),
                        KeyCode::PageDown | KeyCode::Char(' ') => (top + page).min(max),
                        KeyCode::PageUp => top.saturating_sub(page),
                        KeyCode::Home => 0,
                        KeyCode::End => max,
                        _ => top,
                    });
                }
                None
            }
            Popup::Input { action, text, row, .. } => {
                match code {
                    KeyCode::Char(c) => text.push(c),
                    KeyCode::Backspace => {
                        text.pop();
                    }
                    KeyCode::Enter if text.trim().is_empty() => {
                        self.status = Some(("type something first, or Esc".into(), true));
                    }
                    KeyCode::Enter => {
                        let (a, text, row) = (*action, std::mem::take(text), row.take());
                        self.popup = None;
                        // The row the popup opened on, if a refresh kept it.
                        let action = &self.dash.actions[a];
                        if let (Some(p), Some(r)) = (action.panel, &row) {
                            let want = super::command::target(&action.args, r);
                            let kept = self.panels[p].data.as_ref().ok().is_some_and(|d| {
                                (0..d.len()).filter_map(|j| d.row(j)).any(|x| super::command::target(&action.args, &x) == want)
                            });
                            if !kept {
                                let what = want.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(" · ");
                                self.status = Some((
                                    format!("nothing was sent. {}: {what} is gone since the popup opened", action.label),
                                    true,
                                ));
                                return None;
                            }
                        }
                        self.confirm_action(a, Some(text), row);
                    }
                    KeyCode::Esc => {
                        self.popup = None;
                        self.status = Some(("cancelled; nothing was sent".into(), false));
                    }
                    _ => {}
                }
                None
            }
        }
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Effect> {
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            return Some(Effect::Quit);
        }
        self.touched = Some(self.tick().frame);
        self.press_key(k)
    }

    /// Dispatch a key, including a click on a hint that names a key.
    fn press_key(&mut self, k: KeyEvent) -> Option<Effect> {
        self.chrome_key();
        if k.modifiers.contains(KeyModifiers::CONTROL)
            && k.code == KeyCode::Char('p')
            && matches!(self.popup, None | Some(Popup::Help { .. }))
        {
            self.open_commands();
            return None;
        }
        if matches!(self.popup, Some(Popup::Commands { .. })) {
            return self.commands_key(k.code);
        }
        if self.popup.is_some() {
            return self.popup_key(k.code);
        }
        if let Some(i) = self.charts.typing
            && self.filter_key(i, k)
        {
            return None;
        }
        if let KeyCode::Char(c @ ('g' | 'G')) = k.code
            && !self.panels.get(self.focus).is_some_and(|p| p.collab.editing)
            && let Some(action) = self.dash.actions.iter().position(|a| a.key == c)
        {
            self.request_action(action);
            return None;
        }
        if let Some(effect) = self.blocks_key(k) {
            return effect;
        }
        if let Some(effect) = self.collab_key(k) {
            return effect;
        }
        if let Some(effect) = self.motion_key(k) {
            return effect;
        }
        if let Some(effect) = self.card_key(k) {
            return effect;
        }
        if let Some(effect) = self.icicle_key(k) {
            return effect;
        }
        match k.code {
            KeyCode::Esc if self.has_filter(self.focus) => self.clear_filter(self.focus),
            KeyCode::Esc if self.zoom => self.set_zoom(false),
            // Esc only backs out (popup, filter, zoom, above); q and Ctrl-C quit.
            KeyCode::Esc => {}
            KeyCode::Char('q') => return Some(Effect::Quit),
            KeyCode::Tab => self.cycle(1),
            KeyCode::BackTab => self.cycle(-1),
            KeyCode::Char('z') => self.set_zoom(!self.zoom),
            // Digits pick a page; a spec action on the digit wins.
            KeyCode::Char(c @ '1'..='9')
                if !self.tabs().is_empty() && !self.dash.actions.iter().any(|a| a.key == c) =>
            {
                self.go_tab(c as usize - '1' as usize)
            }
            KeyCode::Char(':') => self.open_commands(),
            // `m` is not reserved: a spec action on `m` wins.
            KeyCode::Char('m') if !self.dash.actions.iter().any(|a| a.key == 'm') => {
                match self.next_hidden() {
                    Some(i) => {
                        self.set_focus(i);
                        self.set_zoom(true);
                    }
                    None => self.status = Some(("every panel is in view".into(), false)),
                }
            }
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Right | KeyCode::Char('l')
                if self.grid_stride(self.focus).is_some() =>
            {
                self.grid_move(matches!(k.code, KeyCode::Right | KeyCode::Char('l')))
            }
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Right | KeyCode::Char('l') => {
                self.move_by(1)
            }
            KeyCode::Up | KeyCode::Char('k') | KeyCode::Left | KeyCode::Char('h') => {
                self.move_by(-1)
            }
            KeyCode::PageDown => self.move_by(self.view(self.focus) as i64),
            KeyCode::PageUp => self.move_by(-(self.view(self.focus) as i64)),
            KeyCode::Home | KeyCode::Char('g') => self.select(self.focus, 0),
            KeyCode::End | KeyCode::Char('G') => self.select(self.focus, usize::MAX),
            KeyCode::Enter => {
                if !self.collab_enter(self.focus) && !self.badges_enter(self.focus) {
                    self.open_detail(self.focus);
                }
            }
            KeyCode::Char('?') => self.open_help(),
            KeyCode::Char('@') => self.open_toasts(),
            KeyCode::Char('r') => return self.refresh_all(),
            KeyCode::Char('R') => {
                if self.busy() {
                    self.status = Some(("already busy; wait for it to finish".into(), false));
                } else if let Some(s) = self.dash.panels.get(self.focus).and_then(|p| p.source) {
                    return Some(Effect::Refresh(vec![s]));
                }
            }
            KeyCode::Char(c) => {
                if let Some(a) = self.dash.actions.iter().position(|a| a.key == c) {
                    self.request_action(a);
                } else if let Some(d) = c.to_digit(10) {
                    self.toggle_series_key(d as usize);
                } else if c == 's' {
                    self.sort_next(self.focus);
                } else if c == '/' {
                    self.start_filter(self.focus);
                }
            }
            _ => {}
        }
        None
    }

    pub fn mouse(&mut self, m: MouseEvent) -> Option<Effect> {
        self.pointer = Some(Position::new(m.column, m.row));
        let hit = self.hit_at(m.column, m.row);
        // A press on a `.md` link acts at once, even when it also reveals
        // hidden chrome.
        let md = if m.kind == MouseEventKind::Down(MouseButton::Left) { self.md_at(m.column, m.row) } else { None };
        if self.chrome_mouse(m.kind, hit) && md.is_none() {
            return None;
        }
        match m.kind {
            MouseEventKind::Moved | MouseEventKind::Drag(_) => {
                self.hover = hit;
                None
            }
            MouseEventKind::Down(MouseButton::Left) => {
                // A `.md` path opens the reader: from the board, after the
                // click has selected its row, from the reader, or from inside
                // the inspector.
                let here = match self.popup {
                    None | Some(Popup::Reader { .. }) => true,
                    Some(Popup::Detail { .. }) => hit == Some(Hit::Popup),
                    _ => false,
                };
                if here && let Some(path) = md {
                    let button = matches!(hit, Some(Hit::Item(i, _)) if self.is_a2ui(i));
                    let out = if self.popup.is_none() && !button { self.click(hit) } else { None };
                    self.open_reader(&path);
                    return out;
                }
                self.click(hit)
            }
            MouseEventKind::ScrollDown
            | MouseEventKind::ScrollUp
            | MouseEventKind::ScrollLeft
            | MouseEventKind::ScrollRight => {
                self.wheel_tick(m, Instant::now());
                self.wheel_flush();
                None
            }
            _ => None,
        }
    }

    fn click(&mut self, hit: Option<Hit>) -> Option<Effect> {
        let record = match hit {
            Some(Hit::Item(i, j)) => self.drawn_rows.borrow().get(&(i, j)).cloned(),
            _ => None,
        };
        let double = matches!((&self.last_click, hit), (Some((t, h, r)), Some(now)) if *h == now && *r == record && t.elapsed() < Duration::from_millis(400));
        self.last_click = hit.map(|h| (Instant::now(), h, record));
        if self.popup.is_some() {
            return match hit {
                Some(Hit::Command(k)) if matches!(self.popup, Some(Popup::Commands { .. })) => {
                    // The row that was on screen, whatever was typed since.
                    let item = *self.drawn_commands.borrow().get(k)?;
                    self.run_command(item)
                }
                Some(Hit::Yes) => self.popup_key(KeyCode::Char('y')),
                Some(Hit::No) => self.popup_key(KeyCode::Char('n')),
                Some(Hit::Close | Hit::Outside)
                    if !matches!(
                        self.popup,
                        Some(Popup::Confirm { .. } | Popup::ReadOnly { .. } | Popup::Input { .. })
                    ) =>
                {
                    self.popup = None;
                    None
                }
                _ => None,
            };
        }
        let picked = (self.picked(self.focus) && !self.panels[self.focus].unpicked)
            .then(|| (self.focus, self.panels[self.focus].selected));
        self.touched = None;
        if let Some(effect) = self.chips_click(hit) {
            return effect;
        }
        match hit? {
            Hit::Panel(i) => {
                self.set_focus(i);
                if self.is_a2ui(i) {
                    self.panels[i].unpicked = true;
                }
            }
            Hit::Title(i) | Hit::Strip(i) => {
                self.set_focus(i);
                if double {
                    self.set_zoom(!self.zoom);
                }
            }
            Hit::More(i) => {
                self.set_focus(i);
                self.set_zoom(true);
            }
            Hit::Tab(t) => self.go_tab(t),
            Hit::Choice(i, k) => self.choose(i, k),
            Hit::Item(i, j) if self.is_a2ui(i) => {
                self.set_focus(i);
                let Some(j) = self.drawn_row(i, j) else {
                    self.status = Some(("that button changed since it was drawn; nothing was sent".into(), true));
                    return None;
                };
                if self.a2ui_bound(i, j) {
                    self.touched = Some(self.tick().frame);
                    self.a2ui_press(i, j);
                } else if double || picked != Some((i, j)) {
                    self.a2ui_pick(i, j);
                    self.touched = Some(self.tick().frame);
                    if double {
                        self.open_detail(i);
                    } else {
                        self.a2ui_press(i, j);
                    }
                } else {
                    self.panels[i].unpicked = true;
                    self.hover = None;
                }
            }
            Hit::Item(i, j) => {
                let j = self.drawn_row(i, j)?;
                self.set_focus(i);
                if double || picked != Some((i, j)) {
                    self.select(i, j);
                    self.touched = Some(self.tick().frame);
                    if double && !self.collab_enter(i) {
                        self.open_detail(i);
                    }
                } else {
                    self.hover = None;
                }
            }
            Hit::Refresh => return self.refresh_all(),
            Hit::Action(a) => self.request_action(a),
            Hit::Help => self.open_help(),
            Hit::Series(i, s) => {
                self.set_focus(i);
                self.toggle_series(i, s);
            }
            Hit::Column(i, j) => {
                self.set_focus(i);
                self.sort_column(i, j);
            }
            Hit::Press(k) => return self.press_key(KeyEvent::from(k)),
            Hit::Chip(i, k) => self.chip_click(i, k),
            _ => {}
        }
        None
    }

    /// How much of the open confirm has been seen, for the frame writer.
    pub(crate) fn review(&self) -> Option<super::command::Review> {
        match &self.popup {
            Some(Popup::Confirm { review, .. } | Popup::ReadOnly { review, .. }) => Some(review.get()),
            _ => None,
        }
    }

    /// A frame holding the open confirm reached the terminal: its guard
    /// starts now, if it has not already.
    pub(crate) fn confirm_written(&self) {
        if let Some(Popup::Confirm { review, .. } | Popup::ReadOnly { review, .. }) = &self.popup {
            let mut r = review.get();
            // Only a frame that drew its preview and buttons: the too-small
            // hint shows nothing to answer.
            if r.page == 0 {
                return;
            }
            r.shown.get_or_insert_with(Instant::now);
            review.set(r);
        }
    }

    /// A frame that failed to reach the terminal was never seen: take its
    /// review back to `before`.
    pub(crate) fn unsee(&self, before: Option<super::command::Review>) {
        if let (Some(r), Some(Popup::Confirm { review, .. } | Popup::ReadOnly { review, .. })) = (before, &self.popup) {
            review.set(r);
        }
    }

    /// Tests: the open confirm has been on screen for the guard already.
    #[cfg(test)]
    pub(crate) fn a_moment_later(&self) {
        if let Some(Popup::Confirm { review, .. } | Popup::ReadOnly { review, .. }) = &self.popup {
            let mut r = review.get();
            r.shown = Some(r.shown.unwrap_or_else(Instant::now) - super::command::GUARD);
            review.set(r);
        }
    }

    /// The topmost thing drawn at a cell in the last frame.
    pub fn hit_at(&self, x: u16, y: u16) -> Option<Hit> {
        let pos = ratatui::layout::Position { x, y };
        self.hits
            .borrow()
            .iter()
            .rev()
            .find(|(r, _)| r.contains(pos))
            .map(|(_, h)| *h)
    }

    fn hit(&self, r: Rect, h: Hit) {
        if matches!(h, Hit::Panel(_) | Hit::Popup | Hit::Toast) {
            self.link_boxes.borrow_mut().push(r);
        }
        if let Hit::Item(i, j) = h
            && matches!(self.dash.panels[i].kind, Kind::Table | Kind::List | Kind::A2ui)
        {
            let ps = &self.panels[i];
            let cached = self.records.borrow().get(&i).filter(|(rev, _)| *rev == ps.rev).map(|(_, r)| r.clone());
            let all = cached.unwrap_or_else(|| {
                let all = std::rc::Rc::new(self.read_records(i));
                self.records.borrow_mut().insert(i, (ps.rev, all.clone()));
                all
            });
            if let Some(rec) = all.get(j) {
                self.drawn_rows.borrow_mut().insert((i, j), rec.clone());
            }
        }
        self.hits.borrow_mut().push((r, h));
    }

    /// Panel `i`'s rows as records: each row's identity (its `id`, else
    /// the panel's `key` when no other row shares it, else the whole row;
    /// an A2UI button's component, action and context)
    /// and which of the rows with that identity it is.
    fn read_records(&self, i: usize) -> Vec<Record> {
        let Ok(d) = &self.panels[i].data else { return vec![] };
        let key = self.dash.panels[i].key.as_ref();
        let a2ui = self.is_a2ui(i);
        let ids: Vec<String> = (0..d.len())
            .map(|k| {
                let id = d.identity(k, key).unwrap_or_default();
                // A drawn A2UI button is also the context its action reads:
                // after a refresh that changed it, it is not the button drawn.
                if a2ui { format!("{id} {}", d.row(k).unwrap_or_default()) } else { id }
            })
            .collect();
        let mut count: std::collections::HashMap<&str, usize> = Default::default();
        for id in &ids {
            *count.entry(id).or_default() += 1;
        }
        let mut seen: std::collections::HashMap<String, usize> = Default::default();
        (0..d.len())
            .map(|k| {
                // A key two rows share tells neither apart: the row itself does.
                let id = match &ids[k] {
                    id if id.starts_with("key ") && count[id.as_str()] > 1 => {
                        d.row(k).map(|r| format!("row {r}")).unwrap_or_else(|| id.clone())
                    }
                    id => id.clone(),
                };
                let n = seen.entry(id.clone()).or_default();
                *n += 1;
                (id, *n - 1)
            })
            .collect()
    }

    /// Where the row drawn at `j` of panel `i` is now: a refresh or sort
    /// since the draw may have moved it, or taken it away (`None`).
    fn drawn_row(&self, i: usize, j: usize) -> Option<usize> {
        let Some(rec) = self.drawn_rows.borrow().get(&(i, j)).cloned() else { return Some(j) };
        // Read now, not from the cache: the rows may have changed in place.
        self.read_records(i).iter().position(|r| *r == rec)
    }

    // -----------------------------------------------------------------------
    // Drawing
    // -----------------------------------------------------------------------

    fn spinner(&self) -> String {
        self.needle()
    }

    /// Blank an area to the palette's background (the terminal's own by default).
    /// Clears a popup's box and one cell around it, so no sliver of a
    /// panel border runs along its edge.
    fn float(&self, f: &mut Frame, r: Rect) {
        let m = Rect::new(r.x.saturating_sub(1), r.y.saturating_sub(1), r.width + 2, r.height + 2);
        self.clear(f, m.intersection(f.area()));
    }

    fn clear(&self, f: &mut Frame, r: Rect) {
        f.render_widget(Clear, r);
        if self.palette.background != Color::Reset {
            f.render_widget(
                Block::default().style(Style::default().bg(self.palette.background)),
                r,
            );
        }
    }

    fn st(&self, fg: Color) -> Style {
        Style::default().fg(fg)
    }

    /// A value line cut by character so no space hides at a row's end.
    /// The cut is never wider than the popup can be.
    fn exact(&self, line: Line<'static>, area: Rect) -> Vec<Line<'static>> {
        super::command::hard_wrap(line, area.width.saturating_sub(2).min(90).saturating_sub(4) as usize)
    }

    /// Commands in the read-only question, each its own block of lines.
    fn command_rows(&self, commands: &[Vec<String>], area: Rect) -> Vec<Line<'static>> {
        let mut l = vec![];
        for c in commands {
            l.push(Line::from(""));
            for s in c {
                l.extend(self.exact(Line::from(Span::styled(s.clone(), self.st(self.palette.text))), area));
            }
        }
        l.push(Line::from(""));
        l
    }

    fn button(&self, label: &str, hovered: bool, color: Color) -> Span<'static> {
        let fg = if hovered { self.palette.accent } else { color };
        Span::styled(
            format!(" {label} "),
            Style::default()
                .fg(fg)
                .add_modifier(Modifier::REVERSED | Modifier::BOLD),
        )
    }

    pub fn draw(&self, f: &mut Frame) {
        self.draw_with_links(f, self.interactive && !self.print && links::links_on());
    }

    pub(super) fn draw_snapshot(&self, f: &mut Frame) {
        self.draw_with_links(f, false);
    }

    fn draw_with_links(&self, f: &mut Frame, label_links: bool) {
        let area = f.area();
        let hover_cells = usize::from(area.width) * usize::from(area.height.saturating_sub(1));
        // Keep room for the longest eligible address and a footer status.
        self.label_links
            .set(label_links && area.height >= 3 && hover_cells >= markdown::MAX_HIDDEN_ADDRESS);
        let tab = self.tab.get();
        markdown::take();
        markdown::take_labels();
        markdown::take_web();
        let mut covered = self.draw_frame(f, true);
        let redraw = |f: &mut Frame, allow_preview| {
            f.buffer_mut().reset();
            markdown::take_labels();
            markdown::take_web();
            self.draw_frame(f, allow_preview)
        };
        // A panel whose values mostly changed at once flashed some of them
        // before its count was in, so the frame is drawn again without them.
        // So is one whose page in view changed under the wheel, so the rail
        // drawn before the board names it.
        if self.counted_flashes() || self.tab.get() != tab {
            covered = redraw(f, true);
        }
        // These overlays depend on geometry and hits from the board draw.
        // The draw itself decides whether one is visible.
        if covered {
            redraw(f, false);
        }
        self.frame_links(f.buffer_mut());
        self.draw_link_destination(f);
        self.label_links.set(false);
        self.label_preview.set(false);
    }

    fn draw_frame(&self, f: &mut Frame, allow_preview: bool) -> bool {
        self.hits.borrow_mut().clear();
        self.link_boxes.borrow_mut().clear();
        self.drawn_rows.borrow_mut().clear();
        self.chrome_start();
        let area = f.area();
        if self.palette.background != Color::Reset {
            f.render_widget(
                Block::default().style(Style::default().bg(self.palette.background)),
                area,
            );
        }
        // Under three rows the footer goes first, then the body.
        let bars = area.height.min(3).saturating_sub(1);
        let [head, body, foot] = Layout::vertical([
            Constraint::Length(1.min(area.height)),
            Constraint::Min(0),
            Constraint::Length(u16::from(bars >= 2)),
        ])
        .areas(area);
        let toasts = self.live_toasts(body);
        self.label_preview
            .set(allow_preview && self.popup.is_none() && toasts.is_empty());
        self.blocks_frame(body.width, body.height);
        self.draw_header(f, head);
        self.draw_body(f, body);
        self.draw_footer(f, foot);
        self.chrome_row(head);
        self.chrome_row(foot);
        self.draw_chrome(f);
        self.draw_toasts(f, body, &toasts);
        let menu = self.draw_menu(f, area);
        let tip = self.draw_rail_tip(f, area);
        // Board and panel bars under a popup; a popup's own over it.
        let scrollbar = self.draw_scrollbar(f, false);
        if let Some(p) = &self.popup {
            self.hit(area, Hit::Outside);
            match p {
                Popup::Reader { title, text, scroll, drawn, .. } => self.draw_reader(f, body, title, text, scroll, drawn),
                _ => self.draw_popup(f, area, p),
            }
            self.draw_scrollbar(f, true);
        }
        self.label_links.get() && self.label_preview.get() && (menu || tip || scrollbar)
    }

    fn draw_header(&self, f: &mut Frame, r: Rect) {
        let p = &self.palette;
        let glyph = if self.busy() {
            Span::styled(format!(" {} ", self.spinner()), self.st(p.accent))
        } else if self.sources.iter().any(|s| s.error.is_some()) {
            Span::styled(" ✕ ", self.st(p.bad))
        } else {
            Span::styled(" ◆ ", self.st(p.accent))
        };
        let ago = self
            .oldest()
            .map(|t| crate::views::ago(crate::views::now().saturating_sub(t)));
        let label = if self.busy() && !self.action_running {
            "⟳ refreshing"
        } else {
            "⟳ refresh"
        };
        let mut button = self.button(label, self.hover == Some(Hit::Refresh), p.text);
        if button.width() as u16 + 4 > r.width {
            // Too narrow for the word: the glyph alone, never a cut word.
            button = self.button("⟳", self.hover == Some(Hit::Refresh), p.text);
        }
        let bw = button.width() as u16;
        // A quiet pulse: for a second after live data lands, the dot fills
        // (● in the good role, else ○). A failed fetch never fills it.
        let live = self.live_every().map(|every| {
            let landed = self.sources.iter().filter_map(|s| s.ok_at).max();
            let lit = landed.is_some_and(|t| t.elapsed() < Duration::from_secs(1));
            (
                every,
                if lit {
                    ("● ", self.st(p.good))
                } else {
                    ("○ ", self.st(p.muted))
                },
            )
        });
        let muted = |t: String| Span::styled(t, self.st(p.muted));
        // Richest first. The title shortens before the age does, and the
        // refresh button always stays; the filters word goes last but one.
        let word = self.filters_word();
        let lead = || word.iter().flat_map(|w| [w.clone(), Span::raw("  ")]).collect::<Vec<_>>();
        let mut candidates: Vec<Vec<Span>> = vec![];
        for (long, age) in [
            (
                true,
                ago.as_ref()
                    .map_or("never updated".into(), |a| format!("updated {a}")),
            ),
            (false, ago.clone().unwrap_or_else(|| "never".into())),
        ] {
            let mut c = lead();
            if let Some((every, (dot, style))) = live {
                c.push(Span::styled(dot, style));
                if long {
                    c.push(muted(format!("live · {}  ", fmt_every(every))));
                }
            }
            c.extend([muted(age), Span::raw("  ")]);
            candidates.push(c);
        }
        candidates.push(lead());
        candidates.push(vec![]);
        let full = self
            .nav_name()
            .unwrap_or_else(|| display(&Value::String(self.dash.title.clone()), &NumFmt::default()));
        let keep = full.chars().count().min(12) as u16 + glyph.width() as u16 + 1;
        let width = |c: &[Span]| c.iter().map(|s| s.width() as u16).sum::<u16>() + bw + 1;
        let mut spans = candidates
            .into_iter()
            .find(|c| keep + width(c) <= r.width)
            .unwrap_or_default();
        let word_w = word.as_ref().filter(|w| spans.first().is_some_and(|s| s.content == w.content)).map(|w| w.width() as u16);
        spans.extend([button, Span::raw(" ")]);
        let line = Line::from(spans);
        let w = (line.width() as u16).min(r.width);
        let right = Rect::new(r.right().saturating_sub(w), r.y, w, 1);
        f.render_widget(Paragraph::new(line).right_aligned(), right);
        if let Some(ww) = word_w {
            self.hit(Rect::new(right.x, r.y, ww, 1), Hit::Filter(0));
        }
        // The title takes what is left, shortened with … when it runs out.
        let room = r.width.saturating_sub(w + 1 + glyph.width() as u16) as usize;
        let shown = if full.chars().count() > room {
            let mut t: String = full.chars().take(room.saturating_sub(1)).collect();
            t.push('…');
            t
        } else {
            full
        };
        let at = Rect::new(r.x + glyph.width() as u16, r.y, room as u16, 1);
        let title = self
            .nav_title(at)
            .unwrap_or_else(|| vec![Span::styled(shown, Style::default().fg(p.text).add_modifier(Modifier::BOLD))]);
        f.render_widget(
            Paragraph::new(Line::from([vec![glyph], title].concat())),
            Rect::new(r.x, r.y, r.width.saturating_sub(w), 1),
        );
        self.hit(
            Rect::new(right.right().saturating_sub(bw + 1), r.y, bw, 1),
            Hit::Refresh,
        );
    }

    fn draw_link_destination(&self, f: &mut Frame) {
        let Some(pointer) = self.pointer else {
            return;
        };
        let mut links = self.links.borrow_mut();
        let Some(link) = links
            .iter()
            .find(|l| l.label_only && l.area.contains(pointer))
        else {
            return;
        };
        let area = f.area();
        let bottom = area.bottom() - u16::from(self.status.is_some());
        let address = super::command::visible(&link.target);
        let text = Span::styled(address, self.st(self.palette.muted));
        let rows = super::command::hard_wrap(Line::from(text), usize::from(area.width));
        let Ok(height) = u16::try_from(rows.len()) else {
            return;
        };
        let Some(y) = bottom.checked_sub(height) else {
            return;
        };
        let overlay = Rect::new(area.x, y, area.width, height);
        // If the preview covers the hovered label, the painted cells
        // under that pointer still open the address on display.
        let covered_wraps: std::collections::HashSet<_> = links
            .iter()
            .filter(|link| overlay.intersects(link.area))
            .filter_map(|link| link.wrap_start)
            .collect();
        links.retain(|link| {
            link.label_only && link.area.contains(pointer)
                || (!overlay.intersects(link.area)
                    && !link
                        .wrap_start
                        .is_some_and(|start| covered_wraps.contains(&start)))
        });
        self.hits.borrow_mut().retain_mut(|(r, _)| {
            if overlay.intersects(*r) {
                r.height = overlay.y.saturating_sub(r.y);
            }
            !r.is_empty()
        });
        self.clear(f, overlay);
        f.render_widget(Paragraph::new(rows), overlay);
    }

    fn draw_footer(&self, f: &mut Frame, r: Rect) {
        let p = &self.palette;
        // Hints: going back from a zoom, or the folded panels, then the table's.
        let mut hints: Vec<(&str, u8, Option<Hit>)> = vec![];
        if self.interactive && !self.print && self.popup.is_none() && self.charts.typing.is_none()
            && self.stock_inbox(self.focus) && self.len(self.focus) > 0
        {
            hints.push(("Enter details", 3, Some(Hit::Press(KeyCode::Enter))));
        }
        if self.zoom {
            hints.push(("Esc back", 0, Some(Hit::Press(KeyCode::Esc))));
        } else if !self.hidden().is_empty() && !self.dash.actions.iter().any(|a| a.key == 'm') {
            hints.push(("m more", 3, Some(Hit::Press(KeyCode::Char('m')))));
        }
        // Pages say so themselves, and the wheel runs through them too.
        if (self.more_below.get() || self.page.get() > 0) && self.tabs().is_empty() {
            hints.push(("↕ wheel for more", 5, None));
        }
        let pages = match self.tabs().len() {
            0 => String::new(),
            n => format!("1-{} pages", n.min(9)),
        };
        if !pages.is_empty() && !self.zoom {
            hints.push((&pages, 3, None));
        }
        for b in keys::BINDINGS {
            if let (Some((hint, rank)), Some(k)) = (b.hint, b.press) {
                let hit = if k == KeyCode::Char('?') {
                    Hit::Help
                } else {
                    Hit::Press(k)
                };
                hints.push((hint, rank, Some(hit)));
            }
        }
        let len = |s: &str| s.chars().count() as u16;
        let width = |hs: &[(&str, u8, Option<Hit>)]| -> u16 {
            hs.iter()
                .map(|h| len(h.0) + 2)
                .sum::<u16>()
                .saturating_sub(1)
        };
        // Measure the words as drawn: an escape takes more cells than the
        // character it stands for.
        let status = self.status.as_ref().map(|(msg, err)| {
            let msg = super::command::visible(msg);
            Span::styled(format!(" {msg}"), self.st(if *err { p.bad } else { p.muted }))
        });
        let status_width = status.as_ref().map_or(0, Span::width);
        let actions = |short: bool| -> u16 {
            self.dash
                .actions
                .iter()
                .map(|a| if short { 4 } else { len(&a.label) + 5 })
                .sum()
        };
        // Action buttons shrink to their keys before help and quit go.
        let core: Vec<_> = hints.iter().filter(|h| h.1 <= 2).copied().collect();
        let short = 2 + usize::from(actions(false)) + status_width + usize::from(width(&core))
            > usize::from(r.width);

        let mut spans = vec![Span::raw(" ")];
        let mut x = r.x + 1;
        for (i, a) in self.dash.actions.iter().enumerate() {
            let label = if short {
                a.key.to_string()
            } else {
                format!("{} {}", a.key, a.label)
            };
            let b = self.button(&label, self.hover == Some(Hit::Action(i)), p.text);
            let w = b.width() as u16;
            self.hit(
                Rect::new(x, r.y, w.min(r.right().saturating_sub(x)), 1),
                Hit::Action(i),
            );
            x += w + 1;
            spans.push(b);
            spans.push(Span::raw(" "));
        }
        spans.extend(status);
        let left = Line::from(spans);
        let used = left.width().min(usize::from(r.width)) as u16;
        f.render_widget(Paragraph::new(left), r);

        // The status wins: the hints with the highest rank go first.
        let room = r.width.saturating_sub(used).saturating_sub(1);
        while width(&hints) > room {
            let Some((worst, _)) = hints
                .iter()
                .enumerate()
                .filter(|(_, h)| h.1 > 2)
                .max_by_key(|(_, h)| h.1)
            else {
                break;
            };
            hints.remove(worst);
        }
        if width(&hints) > room {
            hints = vec![
                ("?", 1, Some(Hit::Help)),
                ("q", 2, Some(Hit::Press(KeyCode::Char('q')))),
            ];
        }
        if hints.is_empty() || width(&hints) > room {
            return;
        }
        let w = width(&hints) + 1;
        let right = Rect::new(r.right() - w, r.y, w, 1);
        self.clear(f, right);
        let mut x = right.x;
        let mut spans = vec![];
        for (k, (text, _, hit)) in hints.iter().enumerate() {
            if k > 0 {
                spans.push(Span::raw("  "));
                x += 2;
            }
            let mut st = self.st(p.muted);
            if hit.is_some() && self.hover == *hit {
                st = self.st(p.accent).add_modifier(Modifier::UNDERLINED);
            }
            spans.push(Span::styled(*text, st));
            if let Some(h) = hit {
                self.hit(Rect::new(x, r.y, len(text), 1), *h);
            }
            x += len(text);
        }
        f.render_widget(Paragraph::new(Line::from(spans)), right);
    }

    fn natural_height(&self, i: usize) -> u16 {
        let p = &self.dash.panels[i];
        if let Some(h) = p.height {
            return h.max(3);
        }
        let n = self.len(i) as u16;
        match p.kind {
            Kind::Kpi | Kind::Odometer => 6,
            // The line of steps and the current step's detail.
            Kind::Stepper => 4,
            // One row; `--print` lists every item.
            Kind::Marquee if self.print => n.min(20) + 2,
            Kind::Marquee => 3,
            Kind::Gauge if p.chart.dial => 10,
            Kind::Gauge => 6,
            Kind::Sparkline => 6,
            Kind::Line => 12,
            Kind::Bar if super::charts_model::is_multi(p) => self.chart_height(i),
            Kind::Bar => (n + 2).clamp(5, 14),
            Kind::Pie => (n + 2).clamp(9, 12),
            // A compare table.
            Kind::Table if matches!(self.panels[i].data, Ok(PanelData::Card(_))) => self.card_height(i),
            Kind::Table => (n + 3).clamp(6, 16) + self.data_rows(i),
            Kind::List => (n + 2).clamp(5, 16),
            Kind::Text => 8,
            Kind::Histogram
            | Kind::Stacked
            | Kind::Grouped
            | Kind::Area
            | Kind::Heatmap
            | Kind::Calendar
            | Kind::Scatter
            | Kind::Candles
            | Kind::Bullet
            | Kind::Waffle
            | Kind::Funnel
            | Kind::Treemap
            | Kind::Scorecard
            | Kind::Multiples
            | Kind::Image
            | Kind::Agenda
            | Kind::Timeline
            | Kind::Uptime
            | Kind::Map
            | Kind::Flow => self.chart_height(i),
            Kind::ColumnChart
            | Kind::DivergingBar
            | Kind::Combo
            | Kind::Waterfall
            | Kind::Depth
            | Kind::Sankey
            | Kind::Radial
            | Kind::ShareArea
            | Kind::Radar
            | Kind::RangeBar
            | Kind::Bump
            | Kind::Boxplot
            | Kind::Icicle => self.charts2_height(i),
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
            | Kind::Diff => self.collab_height(i),
            Kind::Progress
            | Kind::Steps
            | Kind::Meter
            | Kind::Heartbeat
            | Kind::Status
            | Kind::Queue
            | Kind::Transfer
            | Kind::Level
            | Kind::Tape
            | Kind::Countdown
            | Kind::Typewriter
            | Kind::Toggle
            | Kind::Listening => self.motion_height(i),
            Kind::MetricTabs => 5,
            Kind::TabGroup => 1,
            Kind::StatCard | Kind::TokenMeter | Kind::Tree | Kind::Changelog | Kind::Badges | Kind::A2ui => self.card_height(i),
            Kind::Orderbook | Kind::Notifications | Kind::Reasoning | Kind::Globe | Kind::Routes | Kind::Trades | Kind::Beam | Kind::Carousel | Kind::Orbit => self.motion2_height(i),
        }
    }

    /// Header, every panel `--print` draws at its natural height, footer:
    /// `--print` draws this tall.
    pub fn screen_height(&self, width: u16) -> u16 {
        let mode = super::layout::Mode::of_width(width);
        let ids = self.places(self.board_order());
        2 + super::layout::natural_height(&self.needs_of(&ids, width, mode), mode)
    }

    fn panel_color(&self, i: usize) -> Color {
        self.dash.panels[i]
            .color
            .unwrap_or_else(|| self.palette.series(i))
    }

    fn draw_panel(&self, f: &mut Frame, i: usize, r: Rect) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let ps = &self.panels[i];
        let focused = self.picked(i);
        let src = p.source.map(|s| &self.sources[s]);
        if r.height <= 2 || r.width < 12 {
            return self.draw_line_form(f, i, r);
        }
        if let Some(c) = self.shown_child(i) {
            self.draw_panel(f, c, r);
            return self.after_panel(f, c, r);
        }
        self.hit(r, Hit::Panel(i));
        self.hit(Rect::new(r.x, r.y, r.width, 1), Hit::Title(i));

        let fresh = self.freshness(i);
        let title_w = p.title.chars().count() as u16;
        let marks = self.corner_marks(i, fresh.as_ref(), r.width, title_w);
        // Ratatui draws the marks over the title, a cell apart, so the title
        // is cut to the room they leave: corners, marks, gaps and its spaces.
        let taken: usize = marks.iter().map(|(t, _)| t.chars().count() + 3).sum::<usize>().saturating_sub(1);
        let room = (r.width as usize).saturating_sub(taken + 4);
        let title = if same_words(&p.title, &self.dash.title) {
            String::new()
        } else if let Some(title) = self.inbox_title(i, room) {
            title
        } else {
            let title = display(&Value::String(p.title.clone()), &NumFmt::default());
            if marks.is_empty() { title } else { charts::trunc(&title, room) }
        };
        let hovered = match self.hover {
            Some(Hit::Item(h, j)) if h == i => Some(j),
            _ => None,
        };
        let caption = self.caption_sized(i, r.width, r.height).map(|(c, color)| {
            let max = r.width.saturating_sub(4) as usize;
            (compact::cut_words(&c, max.saturating_sub(2)), color)
        });
        let inner = {
            self.chrome_box(i, r, &title, &marks);
            let mut block = Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(self.st(if focused { pal.accent } else { pal.line }));
            // The board's only panel has no box: its border cells stay blank
            // and its title is a dim label.
            let lone = self.lone();
            if lone {
                self.chrome_lone(r);
            }
            if !title.is_empty() {
                let style = if lone {
                    Style::default().fg(pal.text).add_modifier(Modifier::DIM)
                } else {
                    Style::default()
                        .fg(if focused { pal.accent } else { pal.text })
                        .add_modifier(Modifier::BOLD)
                };
                block = block.title(Line::from(Span::styled(format!(" {title} "), style)));
            }
            for (text, color) in marks {
                block = block.title(
                    Line::from(Span::styled(format!(" {text} "), self.st(color))).right_aligned(),
                );
            }
            if let Some((c, color)) = caption {
                block = block.title_bottom(Line::from(Span::styled(format!(" {c} "), self.st(color))));
            }
            let inner = block.inner(r);
            f.render_widget(block, r);
            inner
        };
        if inner.width == 0 || inner.height == 0 {
            return;
        }
        if fresh.as_ref().is_some_and(|fr| fr.dim) {
            // Stale values dim; what draws over them keeps the dim.
            f.buffer_mut()
                .set_style(inner, Style::default().add_modifier(Modifier::DIM));
        }
        let inner = self.filter_bar(f, i, inner);
        let data = match &ps.data {
            Ok(d) => d,
            Err(e) => {
                if src.is_some_and(|s| s.refreshing) && e == "no data yet" {
                    return self.draw_loading(f, i, inner);
                }
                // A crafted state: what happened, why, and the key that helps.
                if let Some(err) = src.and_then(|s| s.error.as_ref()) {
                    self.draw_state(f, inner, "✕ refresh failed", pal.bad, Some(err), &[("R", "retry"), ("r", "all")]);
                } else if e == "no data yet" {
                    self.draw_state(f, inner, "○ no data yet", pal.muted, None, &[("r", "refresh")]);
                } else {
                    self.draw_state(f, inner, "✕ can't draw this panel", pal.bad, Some(e), &[]);
                }
                return;
            }
        };
        self.visible.borrow_mut()[i] = inner.height as usize;
        if !self.full_form_fits(i, r.height) {
            return self.draw_compact_inner(f, i, inner);
        }
        let color = self.panel_color(i);
        if p.kind.is_charts2() {
            return self.draw_charts2(f, i, inner, data, hovered);
        }
        match data {
            // Its digits roll instead of the number settling.
            PanelData::Kpi(v) if p.kind == Kind::Odometer => self.draw_odometer(f, i, inner, v, color),
            PanelData::Motion(items) if p.kind == Kind::Stepper => self.draw_stepper(f, i, inner, items, color, hovered),
            PanelData::Motion(items) if p.kind == Kind::Marquee => self.draw_marquee(f, i, inner, items, color, hovered),
            PanelData::Kpi(v) => self.draw_kpi(f, i, inner, &self.settling(i, v), color),
            PanelData::Gauge { value, max } if p.kind == Kind::Waffle => {
                self.draw_waffle_ratio(f, i, inner, *value, *max, color)
            }
            PanelData::Gauge { value, max } => self.draw_gauge(f, i, inner, *value, *max, color),
            PanelData::Series(pts) => match p.kind {
                Kind::Bar => self.draw_bars(f, i, inner, pts, color, hovered),
                // Under five rows a donut cannot be read: a composition bar.
                Kind::Pie if inner.height < 5 => self.draw_parts(f, i, inner, pts, hovered),
                Kind::Pie => self.draw_pie(f, i, inner, pts, hovered),
                Kind::Line => self.draw_line(f, i, inner, pts, color),
                Kind::Calendar => self.draw_calendar(f, i, inner, pts, color, hovered),
                Kind::Funnel => self.draw_funnel(f, i, inner, pts, color, hovered),
                Kind::Treemap => self.draw_treemap(f, i, inner, pts, hovered),
                Kind::Waffle => self.draw_waffle(f, i, inner, pts, hovered),
                _ => self.draw_sparkline(f, i, inner, pts, color),
            },
            PanelData::Table {
                headers,
                right,
                cells,
                rows,
            } => self.draw_table(f, i, inner, headers, right, cells, rows, hovered),
            PanelData::List(items) => self.draw_list(f, i, inner, items, color, hovered),
            PanelData::Text(t) if p.kind == Kind::Typewriter => {
                self.draw_typewriter(f, i, inner, t)
            }
            PanelData::Text(t) => self.draw_text(f, i, inner, t),
            PanelData::Matrix(_) if p.kind == Kind::MetricTabs => self.draw_metric_tabs(f, i, inner),
            d @ (PanelData::Matrix(_)
            | PanelData::Histogram { .. }
            | PanelData::Scatter(_)
            | PanelData::Candles(_)
            | PanelData::Bullets(_)
            | PanelData::Scorecard(_)
            | PanelData::Image { .. }
            | PanelData::Agenda { .. }
            | PanelData::Plot(_)) => self.draw_chart(f, i, inner, d, color, hovered),
            PanelData::Collab(c) => self.draw_collab(f, i, inner, c, color, hovered),
            PanelData::Motion(items) => self.draw_motion(f, i, inner, items, color, hovered),
            PanelData::Card(c) => self.draw_card(f, i, inner, c, color, hovered),
            PanelData::Motion2(d) => self.draw_motion2(f, i, inner, d, color, hovered),
            PanelData::Charts2(_) => {}
        }
    }

    /// The panel's bottom line in a box `width` wide: the hovered item's exact
    /// value, a KPI's exact number when its big digits had to shorten, a failed
    /// refresh, or the focused panel's selected item.
    fn caption(&self, i: usize, width: u16) -> Option<(String, Color)> {
        self.caption_sized(i, width, u16::MAX)
    }

    /// The caption for a box `width` by `height`: a KPI gives its exact value
    /// only when its big digits show a shorter form.
    fn caption_sized(&self, i: usize, width: u16, height: u16) -> Option<(String, Color)> {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let ps = &self.panels[i];
        let hovered = match self.hover {
            Some(Hit::Item(h, j)) if h == i => Some(j),
            _ => None,
        };
        let kpi_exact = match &ps.data {
            Ok(PanelData::Kpi(v)) => {
                let (rows, exact) = self.kpi_text(i, v, width.saturating_sub(2));
                exact.filter(|_| self.kpi_big(i, rows.len(), height.saturating_sub(2)))
            }
            _ => None,
        };
        let error = p.source.and_then(|s| self.sources[s].error.as_ref());
        if let Some(Hit::Series(h, s)) = self.hover
            && h == i
        {
            return self.legend_caption(i, s);
        }
        if let Some(Hit::Choice(h, k)) = self.hover
            && (h == i || self.tab_group_of(i) == Some(h))
        {
            return self.choice_caption(h, k, width);
        }
        match (&ps.data, error) {
            (Ok(d), _) if hovered.is_some() => self.data_caption(i, d, hovered.unwrap_or(0)).map(|c| (c, pal.text)),
            (Ok(_), None) if kpi_exact.is_some() => kpi_exact.map(|e| (e, pal.muted)),
            (Ok(_), Some(e)) => Some((format!("✕ refresh failed: {}", super::command::visible(e)), pal.bad)),
            // A block's own words: a range's window, a metric tab.
            (Ok(_), None) if self.block_caption_wins(i) => {
                self.block_caption(i, width).map(|c| (c, pal.muted))
            }
            (Ok(d), None) if self.picked(i) => self.data_caption(i, d, ps.selected).map(|c| (c, pal.muted)),
            _ => None,
        }
    }

    /// The caption as text, for `--json`.
    pub fn caption_text(&self, i: usize) -> Option<String> {
        self.caption(i, u16::MAX).map(|(c, _)| c)
    }

    /// The KPI's text: exact when its big digits fit, else compact (the exact
    /// value then goes in the caption), else plain.
    fn kpi_text(&self, i: usize, v: &Value, width: u16) -> (Vec<String>, Option<String>) {
        let p = &self.dash.panels[i];
        let exact = match (to_number(v), v) {
            (Some(n), _) => fmt_num(n, &p.fmt),
            (None, Value::Null) => "—".into(),
            (None, other) => display(other, &p.fmt),
        };
        // Big digits are for numbers; a word ("ERROR") reads as plain text.
        if to_number(v).is_none() && !v.is_null() {
            return (vec![exact], None);
        }
        let fits = |t: &str| big_text(t)[0].chars().count() as u16 <= width;
        if fits(&exact) {
            return (self.big_rows(i, &exact, &|n| fmt_num(n, &p.fmt)), None);
        }
        if let Some(n) = to_number(v) {
            let money = p.fmt.format == super::mapping::Format::Money;
            let whole_fmt = NumFmt {
                format: super::mapping::Format::Int,
                prefix: p
                    .fmt
                    .prefix
                    .clone()
                    .or_else(|| money.then(|| "$".to_string())),
                suffix: p.fmt.suffix.clone(),
            };
            let whole = fmt_num(n.round(), &whole_fmt);
            if whole != exact && fits(&whole) {
                return (self.big_rows(i, &whole, &|n| fmt_num(n.round(), &whole_fmt)), Some(exact));
            }
            let compact = NumFmt {
                format: super::mapping::Format::Compact,
                prefix: p
                    .fmt
                    .prefix
                    .clone()
                    .or_else(|| money.then(|| "$".to_string())),
                suffix: p.fmt.suffix.clone(),
            };
            let short = fmt_num(n, &compact);
            if fits(&short) {
                return (self.big_rows(i, &short, &|n| fmt_num(n, &compact)), Some(exact));
            }
        }
        (vec![exact], None)
    }

    /// "▲ +12 (+8.1%) since last change", shortened to fit.
    fn change_line(&self, i: usize, n: Option<f64>, width: u16) -> Line<'static> {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let (Some(now), Some(prev)) = (n, self.panels[i].prev_number) else {
            return Line::from("");
        };
        let d = now - prev;
        if d.abs() <= f64::EPSILON {
            return Line::from(Span::styled("= no change", self.st(pal.muted)));
        }
        let (arrow, c) = if d > 0.0 {
            ("▲", pal.good)
        } else {
            ("▼", pal.bad)
        };
        let delta = format!(
            "{arrow} {}{}",
            if d > 0.0 { "+" } else { "" },
            fmt_num(d, fmt)
        );
        let pct = if prev.abs() > f64::EPSILON {
            format!(" ({:+.1}%)", d / prev.abs() * 100.0)
        } else {
            String::new()
        };
        let tail = " since last change";
        let w = |s: &str| s.chars().count() as u16;
        let mut spans = vec![Span::styled(delta.clone(), self.st(c))];
        if w(&delta) + w(&pct) <= width {
            spans.push(Span::styled(pct.clone(), self.st(c)));
            if w(&delta) + w(&pct) + w(tail) <= width {
                spans.push(Span::styled(tail, self.st(pal.muted)));
            }
        }
        Line::from(spans)
    }

    /// Big digits draw in `h` rows when they fit with the change line, or
    /// fill the rows exactly when there is no alarm word to show.
    fn kpi_big(&self, i: usize, rows: usize, h: u16) -> bool {
        let h = usize::from(h);
        rows > 1 && (h > rows || (h == rows && self.kpi_alarm(i).is_none()))
    }

    fn draw_kpi(&self, f: &mut Frame, i: usize, r: Rect, v: &Value, color: Color) {
        // Past `warn` or `bad`: that tone and word; a crossing pulses (motion).
        let alarm = self.kpi_alarm(i);
        let style = Style::default()
            .fg(alarm.map_or(color, |a| a.0))
            .add_modifier(Modifier::BOLD | alarm.map_or(Modifier::empty(), |a| a.2));
        let (rows, _) = self.kpi_text(i, v, r.width);
        let big = self.kpi_big(i, rows.len(), r.height);
        let mut lines: Vec<Line> = if big || rows.len() == 1 {
            rows.iter()
                .map(|l| Line::from(Span::styled(l.clone(), style)))
                .collect()
        } else {
            vec![Line::from(Span::styled(
                display(v, &self.dash.panels[i].fmt),
                style,
            ))]
        };
        // Big digits that fill the box go without the change line.
        if !big || usize::from(r.height) > rows.len() {
            // The change line comes once the digits have rolled in or over.
            // Reserve the alarm word before adding optional change details.
            let room = r.width.saturating_sub(alarm.map_or(0, |(_, word, _)| word.len() as u16 + 2));
            let mut change = if self.rolling(i) || self.entrance(i).is_some() { Line::from("") } else { self.change_line(i, to_number(v), room) };
            if let Some((c, word, m)) = alarm {
                if change.width() > usize::from(room) {
                    change.spans.clear();
                }
                let gap = if change.width() == 0 { "" } else { "  " };
                change.spans.push(Span::styled(
                    format!("{gap}{word}"),
                    self.st(c).add_modifier(m),
                ));
            }
            lines.push(change);
        }
        let top = r.y + r.height.saturating_sub(lines.len() as u16) / 2;
        let area = Rect::new(r.x, top, r.width, r.bottom() - top);
        f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), area);
    }

    fn draw_gauge(&self, f: &mut Frame, i: usize, r: Rect, value: f64, max: f64, color: Color) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        // The share says what it is, even past the end of the bar (120%).
        // With no share to draw (∞ of ∞) there is no bar, and it reads —.
        let share = if max > 0.0 { value / max * 100.0 } else { 0.0 };
        let ratio = (!share.is_nan()).then(|| (share / 100.0).clamp(0.0, 1.0));
        let top = r.y + r.height.saturating_sub(3) / 2;
        let v = fmt_num(value, fmt);
        let of = format!(" of {}", fmt_num(max, fmt));
        let pct = match ratio {
            None => "—".to_string(),
            Some(_) if share.abs() < 1e15 => format!("{share:.0}%"),
            Some(_) => format!("{}%", fmt_num(share, &NumFmt::default())),
        };
        let mut label = vec![Span::styled(
            v.clone(),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )];
        if (v.chars().count() + of.chars().count()) as u16 <= r.width {
            label.push(Span::styled(of, self.st(pal.muted)));
        }
        f.render_widget(
            Paragraph::new(Line::from(label)).alignment(Alignment::Center),
            Rect::new(r.x, top, r.width, 1),
        );
        if let Some(ratio) = ratio.filter(|_| top + 1 < r.bottom()) {
            // Entrance: the bar grows from its baseline; the numbers are final.
            let g = LineGauge::default()
                .ratio(self.settle_ratio(i, ratio) * motion::enter::grown(self.entrance(i)))
                .label("")
                // Thick fill on a thin track: the fill reads without colour.
                .filled_symbol(symbols::line::THICK.horizontal)
                .unfilled_symbol(symbols::line::NORMAL.horizontal)
                .filled_style(self.st(color))
                .unfilled_style(self.st(pal.line));
            f.render_widget(g, Rect::new(r.x + 1, top + 1, r.width.saturating_sub(2), 1));
        }
        if top + 2 < r.bottom() {
            f.render_widget(
                Paragraph::new(Span::styled(pct, self.st(pal.muted))).alignment(Alignment::Center),
                Rect::new(r.x, top + 2, r.width, 1),
            );
        }
    }

    fn draw_bars(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        pts: &[super::model::Point],
        color: Color,
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let ps = &self.panels[i];
        if pts.is_empty() {
            return self.draw_empty(f, r);
        }
        let (offset, view) = self.cut_items(f, i, r, pts.len());
        let shown = &pts[offset..(offset + view).min(pts.len())];
        let values: Vec<String> = pts.iter().map(|x| fmt_num(x.value, &p.fmt)).collect();
        let vw = values.iter().map(|v| v.chars().count()).max().unwrap_or(1) as u16;
        let longest = pts.iter().map(|x| x.label.chars().count()).max().unwrap_or(1);
        let label_w = longest.clamp(1, (r.width / 3).clamp(4, 24) as usize);
        let max = pts.iter().map(|x| x.value).fold(0.0_f64, f64::max);
        let focused = self.picked(i);
        let chart_w = r.width.saturating_sub(vw + 1);
        // Bars in eighths of a cell; a value above zero always shows a sliver.
        let bar_w = chart_w.saturating_sub(label_w as u16 + 1);
        // First data: the bars grow from the baseline one after another.
        // A change: each settles from its value before, a new one grows in.
        // The printed values are the new ones throughout.
        let motion = self.chart_motion(i);
        let before = match motion {
            motion::grow::Motion::Settle(PanelData::Series(b), _) => Some(b),
            _ => None,
        };
        for (j, x) in shown.iter().enumerate() {
            let idx = offset + j;
            let y = r.y + j as u16;
            let mut ls = self.st(pal.text);
            if focused && idx == ps.selected {
                ls = ls.add_modifier(Modifier::REVERSED);
            }
            if hovered == Some(idx) {
                ls = ls.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
            }
            let label = charts::trunc(&x.label, label_w);
            let picked = hovered == Some(idx) || (focused && idx == ps.selected);
            let was = before.and_then(|b| b.iter().find(|q| q.label == x.label)).map(|q| q.value);
            let v = motion.settle(was, x.value) * motion::grow::wave(motion.entering(), j, shown.len());
            let cells = if max > 0.0 { v.max(0.0) / max * f64::from(bar_w) } else { 0.0 };
            let mut bar = charts::hbar(cells);
            if bar.is_empty() && v > 0.0 && bar_w > 0 {
                bar.push('▏');
            }
            let buf = f.buffer_mut();
            buf.set_stringn(r.x, y, format!("{label:<label_w$}"), chart_w as usize, ls);
            buf.set_stringn(r.x + label_w as u16 + 1, y, bar, bar_w as usize, self.st(if picked { pal.accent } else { color }));
        }
        for (j, _) in shown.iter().enumerate() {
            let idx = offset + j;
            let y = r.y + j as u16;
            let v = Paragraph::new(Span::styled(
                &values[idx],
                self.st(pal.text).add_modifier(if hovered == Some(idx) {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
            ))
            .alignment(Alignment::Right);
            f.render_widget(v, Rect::new(r.x + chart_w, y, vw + 1, 1));
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, idx));
        }
    }

    /// A donut in braille dots (foreground only, so the terminal's own
    /// background shows through), with a legend that selects like bars do.
    fn draw_pie(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        pts: &[super::model::Point],
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let ps = &self.panels[i];
        let total: f64 = pts.iter().map(|x| x.value.max(0.0)).sum();
        if pts.is_empty() || total <= 0.0 {
            return self.draw_empty(f, r);
        }
        let focused = self.picked(i);
        let picked = hovered.or(focused.then_some(ps.selected));
        let slice_color = |j: usize| {
            if pts[j].label == "Other" && j + 1 == pts.len() {
                pal.muted
            } else {
                pal.series(j)
            }
        };
        // Update: the slices settle from their shares before the change.
        let shape: Vec<f64> = pts.iter().map(|x| self.settle_point(i, &x.label, x.value).max(0.0)).collect();
        let shape_total = shape.iter().sum::<f64>().max(f64::EPSILON);
        let mut ends = vec![0.0];
        for v in &shape {
            ends.push(ends.last().copied().unwrap_or(0.0) + v / shape_total);
        }

        // A cell is about twice as tall as wide: two columns per row is round.
        let disc_h = r.height;
        let mut disc_w = (disc_h * 2).min(r.width / 2).max(2);
        // Legend rows: "● label value pct". When narrow, the percent goes
        // first, then the donut, so the words stay readable.
        let values: Vec<String> = pts.iter().map(|x| fmt_num(x.value, &p.fmt)).collect();
        let vw = values.iter().map(|v| v.chars().count()).max().unwrap_or(1);
        let want = pts.iter().map(|x| x.label.chars().count().max(6)).max().unwrap_or(6).min(10);
        let room = |disc: u16, pct: bool| {
            (r.width.saturating_sub(if disc > 0 { disc + 1 } else { 0 }) as usize)
                .saturating_sub(3 + vw + if pct { 5 } else { 0 })
        };
        let show_pct = room(disc_w, true) >= want;
        if room(disc_w, show_pct) < want {
            disc_w = 0;
        }
        let disc = Rect::new(r.x, r.y, disc_w, disc_h);
        let (w, h) = (f64::from(disc_w) * 2.0, f64::from(disc_h) * 4.0);
        let (cx, cy) = (w / 2.0, h / 2.0);
        let rad = cx.min(cy) - 0.5;
        let hole = rad * 0.55;
        // Entrance: the slices sweep clockwise from twelve o'clock.
        let sweep = motion::enter::swept(self.entrance(i));
        let canvas = Canvas::default()
            .marker(symbols::Marker::Braille)
            .x_bounds([0.0, w])
            .y_bounds([0.0, h])
            .paint(|ctx| {
                for j in 0..pts.len() {
                    let outer = if picked == Some(j) { rad } else { rad * 0.9 };
                    let mut coords = vec![];
                    for yy in 0..h as usize {
                        for xx in 0..w as usize {
                            let (x, y) = (xx as f64 + 0.5, yy as f64 + 0.5);
                            let (dx, dy) = (x - cx, y - cy);
                            let d = dx.hypot(dy);
                            if d > outer || d < hole {
                                continue;
                            }
                            // Clockwise from twelve o'clock, 0..1.
                            let t = (dx.atan2(dy) / std::f64::consts::TAU).rem_euclid(1.0);
                            if t >= ends[j] && t < ends[j + 1] && t < sweep {
                                coords.push((x, y));
                            }
                        }
                    }
                    ctx.draw(&Points {
                        coords: &coords,
                        color: slice_color(j),
                    });
                }
            });
        if disc_w > 0 {
            f.render_widget(canvas, disc);
        }
        // The hole holds the total, or the picked slice's share.
        let centre = match picked {
            Some(j) if j < pts.len() => super::charts_model::share_text(pts[j].value, total),
            _ => fmt_num(total, &p.fmt),
        };
        let cw = centre.chars().count() as u16;
        if disc_w > 0 && disc_h >= 5 && cw + 2 <= (hole as u16) {
            f.render_widget(
                Paragraph::new(Span::styled(
                    centre,
                    self.st(pal.text).add_modifier(Modifier::BOLD),
                ))
                .alignment(Alignment::Center),
                Rect::new(disc.x, disc.y + disc_h / 2, disc_w, 1),
            );
        }

        let gap = if disc_w > 0 { disc_w + 1 } else { 0 };
        let legend = Rect::new(r.x + gap, r.y, r.width.saturating_sub(gap), r.height);
        let view = legend.height as usize;
        let offset = ps.offset.min(pts.len().saturating_sub(view));
        // Rows sit in the middle of the legend when they all fit.
        let top = legend.y + (legend.height.saturating_sub(pts.len() as u16)) / 2;
        for (k, x) in pts.iter().enumerate().skip(offset).take(view) {
            let y = top + (k - offset) as u16;
            let pct = if show_pct { format!(" {:>4}", super::charts_model::share_text(x.value, total)) } else { String::new() };
            let label_w = (legend.width as usize).saturating_sub(vw + pct.len() + 3);
            let label = charts::trunc(if x.label.is_empty() { "(none)" } else { &x.label }, label_w);
            let mut ls = self.st(pal.text);
            if focused && k == ps.selected {
                ls = ls.add_modifier(Modifier::REVERSED);
            }
            if hovered == Some(k) {
                ls = ls.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
            }
            let line = Line::from(vec![
                Span::styled("● ", self.st(slice_color(k))),
                Span::styled(format!("{label:<label_w$}"), ls),
                Span::styled(format!(" {:>vw$}", values[k]), self.st(pal.text)),
                Span::styled(pct, self.st(pal.muted)),
            ]);
            let row = Rect::new(legend.x, y, legend.width, 1);
            f.render_widget(Paragraph::new(line), row);
            self.hit(row, Hit::Item(i, k));
        }
    }

    /// The graph area Chart uses for these labels (its own layout rule).
    fn chart_graph(r: Rect, y_label_w: u16) -> Rect {
        let left = y_label_w.min(r.width / 3) + 1;
        let bottom_reserved = 2.min(r.height.saturating_sub(1));
        Rect::new(
            r.x + left,
            r.y,
            r.width.saturating_sub(left),
            r.height - bottom_reserved,
        )
    }

    fn draw_line(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        pts: &[super::model::Point],
        color: Color,
    ) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let ps = &self.panels[i];
        if pts.is_empty() {
            return self.draw_empty(f, r);
        }
        let data: Vec<(f64, f64)> = pts
            .iter()
            .enumerate()
            .map(|(j, x)| (j as f64, x.value))
            .collect();
        let (lo, hi) = nice_bounds(pts.iter().map(|x| x.value));
        if !plottable(lo, hi) {
            let y = r.y + r.height.saturating_sub(1) / 2;
            return f.render_widget(Paragraph::new(self.compact_line(i, r.width)), Rect::new(r.x, y, r.width, 1.min(r.height)));
        }
        let n = pts.len();
        let xmax = (n.max(2) - 1) as f64;
        // Entrance: the line traces left to right on its fixed axes.
        let data = match self.entrance(i) {
            Some(u) => motion::enter::traced(&data, u * xmax),
            None => data,
        };
        let ylabels = [
            fmt_num(lo, &p.fmt),
            fmt_num((lo + hi) / 2.0, &p.fmt),
            fmt_num(hi, &p.fmt),
        ];
        let yw = ylabels.iter().map(|l| l.chars().count()).max().unwrap_or(1) as u16;
        let sel = match self.hover {
            Some(Hit::Item(h, j)) if h == i => Some(j),
            _ if self.picked(i) => Some(ps.selected),
            _ => None,
        };
        let guide: Vec<(f64, f64)> = sel
            .map(|s| vec![(s as f64, lo), (s as f64, hi)])
            .unwrap_or_default();
        let dot: Vec<(f64, f64)> = sel.and_then(|s| data.get(s).copied()).into_iter().collect();
        let datasets = vec![
            Dataset::default()
                .marker(symbols::Marker::Braille)
                .graph_type(GraphType::Line)
                .style(self.st(pal.line))
                .data(&guide),
            Dataset::default()
                .marker(symbols::Marker::Braille)
                .graph_type(GraphType::Line)
                .style(self.st(color))
                .data(&data),
            Dataset::default()
                .marker(symbols::Marker::Dot)
                .graph_type(GraphType::Scatter)
                .style(self.st(pal.accent))
                .data(&dot),
        ];
        let first = pts[0].label.chars().take(12).collect::<String>();
        let last = pts[n - 1].label.chars().take(12).collect::<String>();
        let chart = Chart::new(datasets)
            .x_axis(
                Axis::default()
                    .bounds([0.0, xmax])
                    .style(self.st(pal.line))
                    .labels_alignment(Alignment::Right)
                    .labels([
                        Span::styled(first, self.st(pal.muted)),
                        Span::styled(last, self.st(pal.muted)),
                    ]),
            )
            .y_axis(
                Axis::default()
                    .bounds([lo, hi])
                    .style(self.st(pal.line))
                    .labels(
                        ylabels
                            .into_iter()
                            .map(|l| Span::styled(l, self.st(pal.muted))),
                    ),
            );
        f.render_widget(chart, r);
        let g = Self::chart_graph(r, yw);
        self.point_hits(i, g, n);
    }

    /// One hit column per point across `g`.
    fn point_hits(&self, i: usize, g: Rect, n: usize) {
        if g.width == 0 || n == 0 {
            return;
        }
        for x in 0..g.width {
            let j = if n == 1 || g.width == 1 {
                0
            } else {
                ((f64::from(x) / f64::from(g.width - 1)) * (n - 1) as f64).round() as usize
            };
            self.hit(
                Rect::new(g.x + x, g.y, 1, g.height),
                Hit::Item(i, j.min(n - 1)),
            );
        }
    }

    fn draw_sparkline(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        pts: &[super::model::Point],
        color: Color,
    ) {
        let pal = &self.palette;
        let ps = &self.panels[i];
        if pts.is_empty() || r.width == 0 {
            return;
        }
        let start = pts.len().saturating_sub(r.width as usize);
        let shown = &pts[start..];
        // Few points: each takes several columns, up to six.
        let k = (r.width as usize / shown.len()).clamp(1, 6);
        let sel = match self.hover {
            Some(Hit::Item(h, j)) if h == i => Some(j),
            _ if self.picked(i) => Some(ps.selected),
            _ => None,
        };
        let min = shown
            .iter()
            .map(|x| x.value)
            .fold(f64::MAX, f64::min)
            .min(0.0);
        let bars: Vec<SparklineBar> = shown
            .iter()
            .enumerate()
            .flat_map(|(j, x)| {
                let b = SparklineBar::from(((x.value - min) * 100.0).round().max(0.0) as u64);
                let b = if sel == Some(start + j) {
                    b.style(Some(self.st(pal.accent)))
                } else {
                    b
                };
                std::iter::repeat_n(b, k)
            })
            .collect();
        f.render_widget(Sparkline::default().data(bars).style(self.st(color)), r);
        // Entrance: the bars arrive left to right, oldest first.
        let used = ((shown.len() * k) as u16).min(r.width);
        self.unveil(f, i, Rect::new(r.x, r.y, used, r.height));
        for j in 0..shown.len() {
            let x = r.x + (j * k) as u16;
            self.hit(
                Rect::new(
                    x,
                    r.y,
                    (k as u16).min(r.right().saturating_sub(x)),
                    r.height,
                ),
                Hit::Item(i, start + j),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// Where `n` items start in `r` and how many show. When they do not all
    /// fit, the last row says what is left out: "+2 more", "+3 above".
    fn cut_items(&self, f: &mut Frame, i: usize, r: Rect, n: usize) -> (usize, usize) {
        let view = match r.height as usize {
            h if h >= 2 && n > h => h - 1,
            h => h,
        };
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(n.saturating_sub(view));
        let shown = view.min(n - offset);
        let (above, below) = (offset, n - offset - shown);
        if above + below > 0 && view < r.height as usize {
            let more = match (above, below) {
                (0, b) => format!("+{b} more"),
                (a, 0) => format!("+{a} above"),
                (a, b) => format!("+{a} above · +{b} more"),
            };
            f.buffer_mut().set_stringn(
                r.x,
                r.bottom() - 1,
                more,
                r.width as usize,
                self.st(self.palette.muted),
            );
        }
        (offset, view)
    }

    fn draw_list(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        items: &[(String, String, Value)],
        color: Color,
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let ps = &self.panels[i];
        let (offset, view) = self.cut_items(f, i, r, items.len());
        let focused = self.picked(i);
        let arriving = self.arriving(i);
        for (k, (label, detail, _)) in items.iter().skip(offset).take(view).enumerate() {
            let idx = offset + k;
            let y = r.y + k as u16;
            if arriving.get(idx) == Some(&true) {
                continue;
            }
            let mut ls = self.st(pal.text);
            if focused && idx == ps.selected {
                ls = ls.add_modifier(Modifier::REVERSED);
            }
            if hovered == Some(idx) {
                ls = ls.add_modifier(Modifier::BOLD);
            }
            let dw = detail.chars().count() as u16;
            let lw = r.width.saturating_sub(if dw > 0 { dw + 3 } else { 2 }) as usize;
            let label: String = label.chars().take(lw).collect();
            let line = Line::from(vec![
                Span::styled("• ", self.st(color)),
                Span::styled(format!("{label:<lw$}"), ls),
            ]);
            f.render_widget(Paragraph::new(line), Rect::new(r.x, y, r.width, 1));
            if dw > 0 {
                let d = Paragraph::new(Span::styled(detail.clone(), self.st(pal.muted)))
                    .alignment(Alignment::Right);
                f.render_widget(d, Rect::new(r.x, y, r.width, 1));
            }
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, idx));
        }
    }

    /// Rows panel `i`'s text draws `inner` columns wide, wrapped as
    /// `draw_text` wraps it; none when it holds no text. Kept per panel and
    /// width until its data changes, so a frame measures without wrapping.
    /// A width's count only grows while the board runs: a source whose text
    /// grows and shrinks between refreshes keeps its box, so the panels
    /// under it do not jump every refresh.
    pub(super) fn text_rows(&self, i: usize, inner: u16) -> Option<usize> {
        let ps = &self.panels[i];
        let Ok(PanelData::Text(t)) = &ps.data else { return None };
        let inner = inner.max(1);
        let mut memo = self.text_rows.borrow_mut();
        let key = (i, inner, self.hide_web_addresses(i));
        let seen = memo.get(&key).copied();
        if let Some((rev, rows)) = seen
            && rev == ps.rev
        {
            return Some(rows);
        }
        #[cfg(test)]
        TEXT_WRAPS.with(|n| n.set(n.get() + 1));
        let lines = self.text_panel_lines(
            i,
            t,
            inner,
            &mut vec![],
            &mut a2ui_tui::wrap::web::Layout::untracked(),
        );
        let rows = reader::wrap(lines, inner, false)
            .rows
            .len()
            .max(seen.map_or(0, |s| s.1));
        // ponytail: forgets every width at once past a few per panel; a
        // resize after that measures each text once more.
        if memo.len() >= 8 * self.panels.len() {
            memo.clear();
        }
        memo.insert(key, (ps.rev, rows));
        Some(rows)
    }

    fn hide_web_addresses(&self, i: usize) -> bool {
        let panel = &self.dash.panels[i];
        self.label_links.get() && panel.kind == Kind::Text && panel.source.is_none()
    }

    fn text_panel_lines(
        &self,
        i: usize,
        text: &str,
        width: u16,
        targets: &mut Vec<String>,
        layout: &mut a2ui_tui::wrap::web::Layout,
    ) -> Vec<Line<'static>> {
        if self.hide_web_addresses(i) {
            let text = crate::translate::truncate(text);
            let labels = if self.label_preview.get() {
                markdown::Labels::Linked(targets)
            } else {
                markdown::Labels::Plain
            };
            markdown::render_labels(&text, &self.palette, width, labels, layout)
        } else {
            let text = crate::translate::clean(text);
            markdown::render_for_layout(&text, &self.palette, width, layout)
        }
    }

    fn web_layout(&self) -> a2ui_tui::wrap::web::Layout {
        if self.print {
            a2ui_tui::wrap::web::Layout::untracked()
        } else {
            a2ui_tui::wrap::web::Layout::default()
        }
    }

    fn draw_text(&self, f: &mut Frame, i: usize, r: Rect, text: &str) {
        let mut targets = vec![];
        let mut layout = self.web_layout();
        let lines = self.text_panel_lines(i, text, r.width, &mut targets, &mut layout);
        let (wrapped, addresses) = markdown::wrap(lines, r.width, &layout);
        let all = wrapped.rows.len();
        // Rewrapped wider, an old offset can pass the end: keep the last lines.
        let scroll = self.panels[i].offset.min(all.saturating_sub(r.height as usize));
        self.wheel.lines.borrow_mut().insert(i, all);
        self.visible.borrow_mut()[i] = r.height as usize;
        let mut shown: Vec<Line> = wrapped
            .rows
            .into_iter()
            .skip(scroll)
            .take(usize::from(r.height))
            .collect();
        let painted = Rect::new(r.x, r.y, r.width, shown.len() as u16);
        let view = self.unveiled(i, painted);
        let owner = self.link_box();
        for address in addresses
            .iter()
            .filter_map(|address| address.visible(scroll, view))
        {
            markdown::note_web(owner, address);
        }
        if !targets.is_empty() {
            for (y, row) in shown.iter_mut().enumerate() {
                let note = owner.filter(|_| y < usize::from(view.height));
                let row_area = Rect::new(r.x, r.y.saturating_add(y as u16), r.width, 1);
                markdown::note_labels(row, note, row_area, &targets);
            }
        }
        f.render_widget(Paragraph::new(shown), r);
        // On first data the lines arrive top down.
        self.unveil_rows(f, i, painted);
    }

    fn draw_popup(&self, f: &mut Frame, area: Rect, popup: &Popup) {
        if let Popup::Commands { query, selected } = popup {
            return self.draw_commands(f, area, query, *selected);
        }
        if let Popup::Detail {
            panel: Some(i),
            title,
            lines,
            scroll,
        } = popup
        {
            return self.draw_inspector(f, area, *i, title, lines, *scroll);
        }
        let pal = &self.palette;
        let words = match popup {
            Popup::Confirm { action, .. } => Some(self.dash.actions[*action].confirm.as_str()),
            Popup::Input { action, .. } => self.dash.actions[*action].input.as_deref(),
            _ => None,
        }
        .map(|text| {
            Span::styled(
                super::command::visible(text),
                self.st(pal.text).add_modifier(Modifier::BOLD),
            )
        });
        let (title, color, lines, buttons, scroll): PopupParts = match popup {
            Popup::Commands { .. } => unreachable!("drawn by draw_commands above"),
            Popup::Reader { .. } => unreachable!("drawn by draw_reader over the body"),
            Popup::Detail {
                title,
                lines,
                scroll,
                ..
            } => (
                title.clone(),
                pal.accent,
                lines
                    .iter()
                    .map(|l| Line::from(Span::styled(l.clone(), self.st(pal.text))))
                    .collect(),
                vec![],
                *scroll,
            ),
            Popup::Result {
                title,
                lines,
                error,
                scroll,
            } => (
                title.clone(),
                if *error { pal.bad } else { pal.good },
                lines
                    .iter()
                    .map(|l| Line::from(Span::styled(l.clone(), self.st(pal.text))))
                    .collect(),
                vec![],
                *scroll,
            ),
            Popup::Help { scroll } => {
                // A description wraps under its own column, not back under
                // the keys.
                let width = area.width.saturating_sub(2).min(90).saturating_sub(4) as usize;
                let row = |k: &str, what: &str| -> Vec<Line<'static>> {
                    if width < 20 + 29 {
                        let mut lines = vec![Line::from(Span::styled(k.to_owned(), self.st(pal.accent)))];
                        lines.extend(states::wrap(what, width.max(1)).into_iter()
                            .map(|part| Line::from(Span::styled(part, self.st(pal.text)))));
                        return lines;
                    }
                    states::wrap(what, width - 20)
                        .into_iter()
                        .enumerate()
                        .map(|(n, part)| {
                            let key = if n == 0 { format!("{k:<20}") } else { " ".repeat(20) };
                            Line::from(vec![
                                Span::styled(key, self.st(pal.accent)),
                                Span::styled(part, self.st(pal.text)),
                            ])
                        })
                        .collect()
                };
                let head = |t: String| {
                    Line::from(Span::styled(
                        t,
                        Style::default().fg(pal.muted).add_modifier(Modifier::BOLD),
                    ))
                };
                let mut l: Vec<Line> = keys::BINDINGS.iter().flat_map(|b| row(b.keys, b.what)).collect();
                let local = self.local_keys(self.focus);
                if !local.is_empty() {
                    let title = &self.dash.panels[self.focus].title;
                    l.extend([Line::from(""), head(format!("In {title}"))]);
                    l.extend(local.iter().flat_map(|(k, what)| row(k, what)));
                }
                let own = self.collab_help();
                if !own.is_empty() {
                    l.push(Line::from(""));
                    l.extend(own.into_iter().map(|s| Line::from(Span::styled(s, self.st(pal.text)))));
                }
                if !self.dash.actions.is_empty() {
                    l.extend([Line::from(""), head("Actions (each asks first)".into())]);
                    for a in &self.dash.actions {
                        l.extend(row(&a.key.to_string(), &a.label));
                    }
                }
                ("keys".into(), pal.accent, l, vec![], scroll.get())
            }
            Popup::Input {
                action,
                text,
                target,
                ..
            } => {
                let a = &self.dash.actions[*action];
                let mut l = vec![];
                if !target.is_empty() {
                    l.extend(self.exact(
                        Line::from(vec![
                            Span::styled("for  ", self.st(pal.muted)),
                            Span::styled(target.clone(), self.st(pal.accent)),
                        ]),
                        area,
                    ));
                }
                l.extend([
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("› ", self.st(pal.accent)),
                        Span::styled(crate::translate::clean(text), self.st(pal.text)),
                        Span::styled("▏", self.st(pal.accent)),
                    ]),
                    Line::from(""),
                    Line::from(Span::styled(
                        "Enter  show what will run · Esc  cancel",
                        self.st(pal.muted),
                    )),
                ]);
                (super::command::visible(&a.label), pal.accent, l, vec![], 0)
            }
            Popup::Confirm {
                action,
                command: Some(c),
                scroll,
                ..
            } if matches!(self.dash.actions[*action].via, Via::Exec) => {
                let a = &self.dash.actions[*action];
                let mut l = vec![
                    Line::from(""),
                    Line::from(Span::styled(
                        "runs, without a shell, each argument as written:",
                        self.st(pal.muted),
                    )),
                ];
                l.extend(c.lines().into_iter().map(|s| Line::from(Span::styled(s, self.st(pal.text)))));
                (
                    super::command::visible(&a.label),
                    pal.warn,
                    l,
                    vec![
                        ("y  Yes, run it".into(), Hit::Yes, pal.warn),
                        ("n  No".into(), Hit::No, pal.text),
                    ],
                    *scroll,
                )
            }
            Popup::Confirm {
                action,
                args,
                command,
                scroll,
                ..
            } => {
                let a = &self.dash.actions[*action];
                let mut l = vec![
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("tool  ", self.st(pal.muted)),
                        Span::styled(a.via.shown(&a.tool), self.st(pal.text)),
                    ]),
                    Line::from(Span::styled("args", self.st(pal.muted))),
                ];
                for s in serde_json::to_string_pretty(args)
                    .unwrap_or_default()
                    .lines()
                {
                    l.push(Line::from(Span::styled(
                        format!("  {}", super::command::ascii(s)),
                        self.st(pal.text),
                    )));
                }
                if let Via::Connector(_) = a.via {
                    l.push(Line::from(""));
                    l.push(Line::from(Span::styled(
                        "Runs claude -p with only this tool allowed.",
                        self.st(pal.muted),
                    )));
                }
                if let Some(c) = command {
                    l.push(Line::from(""));
                    l.push(Line::from(Span::styled(
                        "starts this MCP server, without a shell, each argument as written:",
                        self.st(pal.muted),
                    )));
                    l.extend(c.lines().into_iter().map(|s| Line::from(Span::styled(s, self.st(pal.text)))));
                }
                (
                    format!("{} {}", self.breathe(), super::command::visible(&a.label)),
                    pal.warn,
                    l,
                    vec![
                        ("y  Yes, run it".into(), Hit::Yes, pal.warn),
                        ("n  No".into(), Hit::No, pal.text),
                    ],
                    *scroll,
                )
            }
            Popup::ReadOnly {
                tools,
                commands,
                servers,
                sessions,
                scroll,
                ..
            } => {
                let mut l = vec![];
                if *sessions {
                    l.push(Line::from(Span::styled(
                        "This board reads your Claude Code and Codex sessions.",
                        self.st(pal.text),
                    )));
                    // Lossless: `spec_is_utf8` refuses such a board whose path is not UTF-8.
                    l.extend(self.exact(
                        Line::from(vec![
                            Span::styled("board  ", self.st(pal.muted)),
                            Span::styled(super::command::quoted(&self.dash.spec.to_string_lossy()), self.st(pal.text)),
                        ]),
                        area,
                    ));
                    l.push(Line::from(""));
                }
                if !tools.is_empty() {
                    l.push(Line::from(Span::styled(
                        "Refreshing calls these claude.ai connector tools through claude -p. \
                         Claude cannot see whether they only read.",
                        self.st(pal.text),
                    )));
                    l.push(Line::from(""));
                    for t in tools {
                        l.extend(self.exact(
                            Line::from(vec![
                                Span::styled("• ", self.st(pal.accent)),
                                Span::styled(t.clone(), self.st(pal.text)),
                            ]),
                            area,
                        ));
                    }
                    l.push(Line::from(""));
                }
                if !commands.is_empty() {
                    let these = match commands.len() {
                        1 => "this command".to_string(),
                        n => format!("these {n} commands"),
                    };
                    l.push(Line::from(Span::styled(
                        format!("Refreshing runs {these} on this computer, as you, with no shell. Each value is in quotes."),
                        self.st(pal.text),
                    )));
                    l.extend(self.command_rows(commands, area));
                }
                if !servers.is_empty() {
                    let these = match servers.len() {
                        1 => "this MCP server".to_string(),
                        n => format!("these {n} MCP servers"),
                    };
                    l.push(Line::from(Span::styled(
                        format!("Refreshing starts {these} on this computer, as you, with no shell. Each value is in quotes."),
                        self.st(pal.text),
                    )));
                    l.extend(self.command_rows(servers, area));
                }
                let only_sessions = tools.is_empty() && commands.is_empty() && servers.is_empty();
                l.push(Line::from(Span::styled(
                    if only_sessions {
                        "Let this board show them?"
                    } else {
                        "Do they only read (never write, send or delete)?"
                    },
                    Style::default().fg(pal.text).add_modifier(Modifier::BOLD),
                )));
                (
                    format!("{} check the sources", self.breathe()),
                    pal.warn,
                    l,
                    vec![
                        (
                            if only_sessions { "y  Yes, show them" } else { "y  Yes, they only read" }.into(),
                            Hit::Yes,
                            pal.good,
                        ),
                        ("n  No".into(), Hit::No, pal.text),
                    ],
                    *scroll,
                )
            }
        };
        // Sizes count in usize until they are known to fit a u16.
        let widest = lines
            .iter()
            .map(|l| l.width())
            .max()
            .unwrap_or(20)
            .max(words.as_ref().map_or(0, |s| s.width() + 2))
            .max(title.chars().count() + 6);
        let w = (widest + 4)
            .clamp(30, 90)
            .min(area.width.saturating_sub(2) as usize) as u16;
        // Long lines wrap: the confirm shows the whole tool and every
        // argument, cut by character so no space hides at a row's end.
        // The read-only question and Input popup cut their value lines above.
        let body_width = w.saturating_sub(4) as usize;
        let lines: Vec<Line> = match popup {
            Popup::Confirm { .. } => lines
                .into_iter()
                .flat_map(|l| super::command::hard_wrap(l, body_width))
                .collect(),
            _ => lines,
        };
        // Mark every row of the author's words, even after a wrap. A row
        // that cannot fit with its mark is left out and keeps y from working.
        let mut words_fit = true;
        let mut marked = vec![];
        if let Some(words) = words {
            let room = body_width.saturating_sub(2);
            let gutter = Span::styled(symbols::line::VERTICAL, self.st(pal.muted));
            for mut row in super::command::hard_wrap(Line::from(words), room) {
                if body_width < 2 || row.width() > room {
                    words_fit = false;
                    continue;
                }
                row.spans.splice(..0, [gutter.clone(), Span::raw(" ")]);
                marked.push(row);
            }
        }
        marked.extend(lines);
        // Ratatui leaves out a character wider than the body, so `y` waits
        // for a body every character fits.
        let fits = {
            use ratatui::buffer::CellWidth;
            let most = w.saturating_sub(4);
            words_fit
                && marked.iter()
                    .flat_map(|l| l.styled_graphemes(Style::default()))
                    .all(|g| g.symbol.cell_width() <= most)
        };
        let wrapped = reader::wrap(marked, w.saturating_sub(4), false);
        // Cut short, it counts as past the most rows, so y never takes it.
        let rows = if wrapped.cut { super::command::MOST_ROWS + 1 } else { wrapped.rows.len() };
        let body = wrapped.rows;
        let extra = if buttons.is_empty() { 2 } else { 4 };
        let h = (rows + extra).min(area.height.saturating_sub(2) as usize) as u16;
        let body_h = h.saturating_sub(extra as u16);
        let max_scroll = rows.saturating_sub(body_h as usize);
        let top = scroll.min(max_scroll);
        self.wheel.popup.set((rows, top, body_h as usize));
        if let Popup::Help { scroll } = popup {
            scroll.set(top);
        }
        // A confirm answers y only once every row of it has been on screen.
        let waiting = match popup {
            Popup::Confirm { review, .. } | Popup::ReadOnly { review, .. } => {
                let seen = review
                    .get()
                    .saw(w.saturating_sub(4), body_h as usize, rows, top, fits);
                review.set(seen);
                seen.why_not()
            }
            _ => None,
        };
        if body_h == 0 {
            // No room for any of it: one short line that fits, never a cut one.
            let hint = [
                "make the pane bigger · Esc cancels",
                "too small · Esc cancels",
                "too small · Esc",
                "Esc",
            ]
            .into_iter()
            .find(|t| Span::raw(*t).width() <= area.width as usize)
            .unwrap_or("");
            let row = Rect::new(
                area.x,
                area.y + area.height / 2,
                area.width,
                area.height.min(1),
            );
            self.clear(f, row);
            f.render_widget(
                Paragraph::new(Span::styled(hint, self.st(pal.warn)))
                    .alignment(ratatui::layout::Alignment::Center),
                row,
            );
            self.hit(row, Hit::Popup);
            return;
        }
        let r = Rect::new(
            area.x + (area.width - w) / 2,
            area.y + (area.height.saturating_sub(h)) / 2,
            w,
            h,
        );
        self.float(f, r);
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(self.st(color))
            .title(Line::from(Span::styled(
                format!(" {title} "),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            )))
            .title(Line::from(Span::styled(" ✕ ", self.st(pal.muted))).right_aligned());
        let block = if matches!(popup, Popup::Help { .. }) {
            let hint = match (max_scroll, w) {
                (0, _) => " Esc close ",
                (_, 44..) => " ↑↓ scroll · PgUp/PgDn · Esc close ",
                (_, 26..) => " ↑↓ scroll · Esc close ",
                _ => " ↑↓ Esc ",
            };
            block.title_bottom(Span::styled(hint, self.st(pal.muted)))
        } else {
            block
        };
        let inner = block.inner(r);
        f.render_widget(block, r);
        self.hit(r, Hit::Popup);
        self.hit(
            Rect::new(r.right().saturating_sub(4), r.y, 3, 1),
            Hit::Close,
        );
        f.render_widget(
            Paragraph::new(body.into_iter().skip(top).take(body_h as usize).collect::<Vec<_>>()),
            Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), body_h),
        );
        if let (Some(why), false) = (waiting, inner.is_empty()) {
            f.render_widget(
                Paragraph::new(Span::styled(why, self.st(pal.warn))).alignment(ratatui::layout::Alignment::Center),
                Rect::new(inner.x, inner.bottom() - 1, inner.width, 1),
            );
        } else if !buttons.is_empty() && !inner.is_empty() {
            let y = inner.bottom() - 1;
            let spans: Vec<Span> = buttons
                .iter()
                .flat_map(|(label, hit, c)| {
                    [
                        self.button(label, self.hover == Some(*hit), *c),
                        Span::raw("   "),
                    ]
                })
                .collect();
            let total: u16 = spans
                .iter()
                .map(|s| s.width() as u16)
                .sum::<u16>()
                .saturating_sub(3);
            let mut x = inner.x + inner.width.saturating_sub(total) / 2;
            for (label, hit, _) in &buttons {
                let bw = label.chars().count() as u16 + 2;
                self.hit(Rect::new(x, y, bw, 1), *hit);
                x += bw + 3;
            }
            f.render_widget(
                Paragraph::new(Line::from(spans)),
                Rect::new(
                    inner.x + inner.width.saturating_sub(total) / 2,
                    y,
                    total.min(inner.width),
                    1,
                ),
            );
        }
    }
}

/// "5s", "2m", "1h": an interval as the spec would write it.
/// Two titles say the same thing: the same words, case and punctuation aside.
pub fn same_words(a: &str, b: &str) -> bool {
    let words = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    words(a) == words(b)
}

pub fn fmt_every(secs: u64) -> String {
    match secs {
        s if s >= 3600 && s % 3600 == 0 => format!("{}h", s / 3600),
        s if s >= 60 && s % 60 == 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

/// Round axis bounds around the data: whole steps of a power of ten.
pub fn nice_bounds(values: impl Iterator<Item = f64>) -> (f64, f64) {
    let (lo, hi) = values.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    if lo > hi {
        return (0.0, 1.0);
    }
    if hi == lo {
        return (lo - 1.0, hi + 1.0);
    }
    // A span too wide to subtract keeps its own ends; so does an end that
    // rounding out would carry past what a number holds.
    if !(hi - lo).is_finite() {
        return (lo, hi);
    }
    let step = 10f64.powf((hi - lo).log10().floor());
    let (a, b) = ((lo / step).floor() * step, (hi / step).ceil() * step);
    (if a.is_finite() { a } else { lo }, if b.is_finite() { b } else { hi })
}

/// Whether ratatui's canvas can place points between `lo` and `hi`. It
/// multiplies by its resolution before it divides, so a span near f64's
/// limit overflows: the point lands at usize::MAX and its line is walked out
/// to it, one dot at a time. A chart past this says its values in words.
pub fn plottable(lo: f64, hi: f64) -> bool {
    (hi - lo).abs() < 1e300
}

/// A number three rows tall in half blocks; other characters sit small in the
/// middle row. Every row has the same width.
pub fn big_text(s: &str) -> [String; 3] {
    fn glyph(c: char) -> Option<[&'static str; 3]> {
        Some(match c {
            '0' => ["█▀█", "█ █", "▀▀▀"],
            '1' => ["▀█ ", " █ ", "▀▀▀"],
            '2' => ["▀▀█", "█▀▀", "▀▀▀"],
            '3' => ["▀▀█", " ▀█", "▀▀▀"],
            '4' => ["█ █", "▀▀█", "  ▀"],
            '5' => ["█▀▀", "▀▀█", "▀▀▀"],
            '6' => ["█▀▀", "█▀█", "▀▀▀"],
            '7' => ["▀▀█", "  █", "  ▀"],
            '8' => ["█▀█", "█▀█", "▀▀▀"],
            '9' => ["█▀█", "▀▀█", "▀▀▀"],
            '.' | ',' => [" ", " ", "▀"],
            '-' => ["  ", "▀▀", "  "],
            '+' => [" ▄ ", "▀█▀", "   "],
            ' ' => [" ", " ", " "],
            _ => return None,
        })
    }
    let mut rows = [String::new(), String::new(), String::new()];
    for (k, c) in s.chars().enumerate() {
        if k > 0 {
            rows.iter_mut().for_each(|r| r.push(' '));
        }
        match glyph(c) {
            Some(g) => {
                for (r, part) in rows.iter_mut().zip(g) {
                    r.push_str(part);
                }
            }
            None => {
                rows[0].push(' ');
                rows[1].push(c);
                rows[2].push(' ');
            }
        }
    }
    rows
}

/// Up, down, a page and either end move a confirm within its rows.
fn review_scroll(code: KeyCode, scroll: &mut usize, r: super::command::Review) {
    let (max, page) = (r.rows.saturating_sub(r.page), r.page.max(1));
    *scroll = match code {
        KeyCode::Down | KeyCode::Char('j') => *scroll + 1,
        KeyCode::Up | KeyCode::Char('k') => scroll.saturating_sub(1),
        KeyCode::PageDown | KeyCode::Char(' ') => *scroll + page,
        KeyCode::PageUp => scroll.saturating_sub(page),
        KeyCode::Home | KeyCode::Char('g') => 0,
        KeyCode::End | KeyCode::Char('G') => max,
        _ => *scroll,
    }
    .min(max);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Preset;
    use crossterm::event::{KeyEventState, MouseEvent};
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;

    fn spec() -> Dashboard {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/dash_sales.toml"
        ))
        .unwrap();
        Dashboard::parse(&text).unwrap()
    }

    fn charge(name: &str, plan: &str, amount: f64) -> Value {
        let email = format!(
            "{}@example.com",
            name.split(' ').next().unwrap().to_lowercase()
        );
        json!({"customer": {"name": name, "email": email}, "plan": plan, "amount": amount})
    }

    fn text_result(v: Value) -> Value {
        json!({"content": [{"type": "text", "text": v.to_string()}]})
    }

    /// The made-up dashboard, fetched twice so KPIs show a change.
    pub fn sample() -> Dash {
        let mut d = Dash::new(spec(), Palette::preset(Preset::Terminal), vec![]);
        let charges = |extra: bool| {
            let mut data = vec![
                charge("Ana Lima", "Pro", 49.0),
                charge("Raj Patel", "Team", 199.0),
                charge("Sam Okafor", "Pro", 49.0),
                charge("Mei Chen", "Enterprise", 899.0),
                charge("Leo Rossi", "Team", 199.0),
                charge("Ines Silva", "Pro", 49.0),
                charge("Tom Berg", "Pro", 49.0),
            ];
            if extra {
                data.push(charge("Zoe Adams", "Team", 199.0));
            }
            text_result(json!({"data": data, "failures": [
                {"customer": "Kai Moreau", "reason": "card expired"},
                {"customer": "Noa Levi", "reason": "insufficient funds"}
            ]}))
        };
        let now = crate::views::now();
        d.set_fetched(
            0,
            Fetched {
                at: now - 7200,
                result: charges(false),
            },
        );
        d.set_fetched(
            0,
            Fetched {
                at: now,
                result: charges(true),
            },
        );
        let users = [1210, 1302, 1288, 1405, 1530, 990, 940];
        let series: Vec<Value> = users
            .iter()
            .enumerate()
            .map(|(i, u)| json!({"date": format!("2026-11-{:02}", 30 + i).replace("2026-11-31", "2026-12-01").replace("2026-11-32", "2026-12-02").replace("2026-11-33", "2026-12-03").replace("2026-11-34", "2026-12-04").replace("2026-11-35", "2026-12-05").replace("2026-11-36", "2026-12-06"), "users": u}))
            .collect();
        d.set_fetched(
            1,
            Fetched {
                at: now,
                result: json!({"content": [], "structuredContent": {"series": series}}),
            },
        );
        let signups = [
            ("Mon", 12),
            ("Tue", 18),
            ("Wed", 9),
            ("Thu", 22),
            ("Fri", 30),
            ("Sat", 7),
            ("Sun", 5),
        ];
        let rows: Vec<Value> = signups
            .iter()
            .map(|(d, c)| json!({"day": d, "count": c}))
            .collect();
        d.set_fetched(
            2,
            Fetched {
                at: now - 7200,
                result: text_result(json!({"rows": rows})),
            },
        );
        d
    }

    fn render(d: &Dash, w: u16, h: u16) -> Terminal<TestBackend> {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        t
    }

    #[test]
    fn a_popup_with_no_room_for_its_body_says_so_in_one_whole_line() {
        let mut d = sample();
        let question = || Popup::ReadOnly {
            tools: vec![],
            commands: vec![vec!["program  \"/bin/echo\"".into()]],
            servers: vec![],
            sessions: false,
            scroll: 0,
            review: Default::default(),
        };
        let screen = |t: &Terminal<TestBackend>| {
            let buf = t.backend().buffer();
            (0..buf.area.height)
                .map(|y| {
                    (0..buf.area.width)
                        .map(|x| buf[(x, y)].symbol())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        for (w, h, hint) in [
            (20, 3, "too small · Esc"),
            (40, 6, "make the pane bigger · Esc cancels"),
        ] {
            d.popup = Some(question());
            let s = screen(&render(&d, w, h));
            assert!(s.contains(hint), "{w}x{h}:\n{s}");
            assert!(
                d.key(KeyEvent::from(KeyCode::Char('y'))).is_none(),
                "{w}x{h}: y with nothing shown"
            );
        }
        // Sizes count in usize: a line wider than u16 holds does not wrap round.
        d.popup = Some(Popup::Result {
            title: "ran".into(),
            lines: vec!["x".repeat(65_533)],
            error: false,
            scroll: 0,
        });
        render(&d, 80, 24);
    }

    fn find(t: &Terminal<TestBackend>, needle: &str) -> (u16, u16) {
        let buf = t.backend().buffer();
        for y in 0..buf.area.height {
            let cells: Vec<String> = (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect();
            let line: String = cells.concat();
            if let Some(byte) = line.find(needle) {
                let mut x = 0;
                let mut acc = 0;
                while acc < byte {
                    acc += cells[x].len();
                    x += 1;
                }
                return (x as u16, y);
            }
        }
        panic!(
            "{needle:?} not on screen:\n{}",
            crate::dash::print_buffer(buf)
        );
    }

    fn mouse(kind: MouseEventKind, (x, y): (u16, u16)) -> MouseEvent {
        MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn click(d: &mut Dash, at: (u16, u16)) -> Option<Effect> {
        d.mouse(mouse(MouseEventKind::Down(MouseButton::Left), at))
    }

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent {
            code: c,
            modifiers: KeyModifiers::NONE,
            kind: crossterm::event::KeyEventKind::Press,
            state: KeyEventState::NONE,
        }
    }

    #[test]
    fn snapshot_of_every_panel_kind() {
        let d = sample();
        let text = crate::dash::print(&d, 100);
        for want in [
            "Revenue",
            "$1,692.00",
            "▲ +$199.00 (+13.3%)",
            "Enterprise",
            "Mei Chen",
            "card expired",
            "On call",
            "updated 2h ago",
            "⟳ refresh",
            "e Email receipt",
        ] {
            assert!(text.contains(want), "{want:?} missing:\n{text}");
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/dashboard.txt");
        if std::env::var_os("UPDATE_SNAPSHOTS").is_some() || !std::path::Path::new(path).exists() {
            std::fs::write(path, &text).unwrap();
        }
        assert_eq!(
            text,
            std::fs::read_to_string(path).unwrap(),
            "UPDATE_SNAPSHOTS=1 to accept"
        );
    }

    #[test]
    fn terminal_theme_leaves_every_background_at_reset() {
        let mut d = sample();
        d.focus = 6;
        d.request_action(0);
        assert!(matches!(d.popup, Some(Popup::Confirm { .. })));
        let t = render(&d, 100, 50);
        for cell in t.backend().buffer().content.iter() {
            assert_eq!(cell.bg, Color::Reset, "{:?}", cell.symbol());
            assert!(!matches!(cell.fg, Color::Rgb(..)), "{:?}", cell.symbol());
        }
        let float = Dash::new(spec(), Palette::resolve(None, &[], true).unwrap(), vec![]);
        let t = render(&float, 80, 30);
        assert!(
            t.backend()
                .buffer()
                .content
                .iter()
                .all(|c| c.bg == Color::Black),
            "a floating layer paints ANSI black"
        );
    }

    #[test]
    fn hit_testing_finds_panels_rows_bars_and_buttons() {
        let d = sample();
        let t = render(&d, 100, 50);
        assert_eq!(d.hit_at(find(&t, "⟳ refresh").0, 0), Some(Hit::Refresh));
        let (x, y) = find(&t, "e Email receipt");
        assert_eq!(d.hit_at(x, y), Some(Hit::Action(0)));
        assert_eq!(d.hit_at(x + 3, y), Some(Hit::Action(0)));
        assert_eq!(
            d.hit_at(find(&t, "Mei Chen").0, find(&t, "Mei Chen").1),
            Some(Hit::Item(6, 3))
        );
        let (x, y) = find(&t, "Enterprise");
        assert_eq!(
            d.hit_at(x, y),
            Some(Hit::Item(4, 0)),
            "the biggest bar is first (sort = desc)"
        );
        let (x, y) = find(&t, "Revenue by plan");
        assert_eq!(
            d.hit_at(x, y),
            Some(Hit::Title(4)),
            "the title row is the panel's handle: double-click zooms"
        );
        assert_eq!(
            d.hit_at(x - 2, y + 1),
            Some(Hit::Panel(4)),
            "a border belongs to its panel"
        );
        let (x, y) = find(&t, "Kai Moreau");
        assert_eq!(d.hit_at(x, y), Some(Hit::Item(8, 0)));
        assert_eq!(
            d.hit_at(find(&t, "? help").0, find(&t, "? help").1),
            Some(Hit::Help)
        );
    }

    #[test]
    fn hover_shows_the_exact_value_in_the_caption() {
        let mut d = sample();
        let t = render(&d, 100, 50);
        let at = find(&t, "Team");
        d.mouse(mouse(MouseEventKind::Moved, at));
        assert_eq!(d.hover, Some(Hit::Item(4, 1)));
        let t = render(&d, 100, 50);
        find(&t, "Team · $597.00 (3 rows)");
        let (x, y) = find(&t, "Daily active users");
        let t2 = render(&d, 100, 50);
        let below = (x + 30, y + 3);
        d.mouse(mouse(MouseEventKind::Moved, below));
        let Some(Hit::Item(5, j)) = d.hover else {
            panic!("{:?}", d.hover)
        };
        drop(t2);
        let t = render(&d, 100, 50);
        let caption = d.panels[5]
            .data
            .as_ref()
            .unwrap()
            .caption(j, &NumFmt::default())
            .unwrap();
        find(&t, &caption);
    }

    #[test]
    fn click_selects_double_click_opens_details_and_wheel_only_scrolls() {
        let mut d = sample();
        let t = render(&d, 100, 50);
        let raj = find(&t, "Raj Patel");
        assert_eq!(click(&mut d, raj), None);
        assert_eq!((d.focus, d.panels[6].selected), (6, 1));
        click(&mut d, raj);
        assert!(
            matches!(&d.popup, Some(Popup::Detail { lines, .. }) if lines.contains(&"customer.email: raj@example.com".to_string()))
        );
        d.key(key(KeyCode::Esc));
        assert!(d.popup.is_none());
        let before = d.panels[6].selected;
        // A short table: a row a notch.
        for _ in 0..6 {
            d.mouse(mouse(MouseEventKind::ScrollDown, raj));
        }
        assert_eq!(
            d.panels[6].selected, before,
            "the wheel never moves the selection"
        );
        assert!(
            d.panels[6].offset > 0,
            "it scrolls the table under the pointer"
        );
        let t = render(&d, 100, 50);
        let zoe = find(&t, "Zoe Adams");
        assert_eq!(d.hit_at(zoe.0, zoe.1), Some(Hit::Item(6, 7)));
    }

    pub(super) fn board_hit(d: &Dash, t: &Terminal<TestBackend>, hit: Hit) -> (u16, u16) {
        let area = t.backend().buffer().area;
        (0..area.height)
            .flat_map(|y| (0..area.width).map(move |x| (x, y)))
            .find(|&(x, y)| d.hit_at(x, y) == Some(hit))
            .unwrap_or_else(|| panic!("{hit:?} is not on the board"))
    }

    #[test]
    fn clicking_the_lit_row_after_replacement_picks_it_for_the_action() {
        let mut d = sample();
        d.hold_still();
        let t = render(&d, 100, 50);
        click(&mut d, find(&t, "Raj Patel"));
        assert_eq!((d.focus, d.panels[6].selected), (6, 1));

        d.set_fetched(0, Fetched {
            at: crate::views::now(),
            result: text_result(json!({"data": [
                charge("Uma Shah", "Pro", 49.0),
                charge("Gia Park", "Team", 199.0),
            ]})),
        });
        let action = key(KeyCode::Char('e'));
        assert_eq!(d.key(action), None);
        assert!(d.popup.is_none());
        assert_eq!(
            d.status.as_ref().map(|(text, _)| text.as_str()),
            Some("the rows were replaced: pick a row first")
        );
        let lit = render(&d, 100, 50);
        let row = find(&lit, "Gia Park");
        assert_eq!(d.hit_at(row.0, row.1), Some(Hit::Item(6, 1)));
        assert!(lit.backend().buffer()[row].modifier.contains(Modifier::REVERSED));
        click(&mut d, row);
        assert_eq!(d.key(action), None);
        assert!(
            matches!(&d.popup, Some(Popup::Confirm { action: 0, args, .. })
                if *args == json!({"to": "gia@example.com", "amount": 199.0})),
            "one click should pick the replacement for confirmation; status: {:?}",
            d.status
        );
    }

    #[test]
    fn unselecting_a_hovered_item_restores_the_rendered_board() {
        let mut still_hovered = Vec::new();
        for (kind, label) in [("bar", "group_by"), ("level", "label"), ("tape", "label")] {
            let spec = Dashboard::parse(&format!(
                r#"
title = "Plan usage"
chrome = "always"
[[source]]
id = "usage"
file = "usage.json"
[[panel]]
title = "Weekly usage"
source = "usage"
kind = "{kind}"
{label} = "rows[].plan"
value = "rows[].usage"
color = "yellow"
"#
            ))
            .unwrap();
            let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
            d.set_fetched(0, Fetched {
                at: crate::views::now(),
                result: text_result(json!({"rows": [
                    {"plan": "Claude week", "usage": 60},
                    {"plan": "Codex week", "usage": 30},
                ]})),
            });
            d.hold_still();
            let rest = render(&d, 100, 30);
            let rest_buffer = rest.backend().buffer();
            let row = board_hit(&d, &rest, Hit::Item(0, 1));
            let caption = "Codex week · 30";
            d.mouse(mouse(MouseEventKind::Moved, row));
            let hovered = render(&d, 100, 30);
            find(&hovered, caption);
            assert_ne!(hovered.backend().buffer()[row], rest_buffer[row], "{kind}: hover style");

            click(&mut d, row);
            assert!(d.picked(0), "{kind}: the first click selects");
            find(&render(&d, 100, 30), caption);
            d.last_click.as_mut().unwrap().0 = Instant::now() - Duration::from_secs(1);
            click(&mut d, row);
            let cleared = render(&d, 100, 30);
            let buffer = cleared.backend().buffer();
            // The refresh button uses inverse styling even at rest.
            let width = usize::from(buffer.area.width);
            let body = &buffer.content()[width..buffer.content().len() - width];
            assert!(
                !body.iter().any(|c| c.modifier.contains(Modifier::REVERSED)),
                "{kind}: inverse cells remain after unselecting"
            );
            let caption_remains = crate::dash::print_buffer(buffer).contains(caption);
            if caption_remains || buffer != rest_buffer {
                still_hovered.push((kind, caption_remains, buffer[row] != rest_buffer[row]));
            }

            d.mouse(mouse(MouseEventKind::Moved, row));
            assert!(!d.picked(0), "{kind}: mouse movement only hovers");
            find(&render(&d, 100, 30), caption);
        }
        assert!(
            still_hovered.is_empty(),
            "board differs from rest (kind, caption remains, item style differs): {still_hovered:?}"
        );
    }

    #[test]
    fn a_bar_click_picks_again_after_unselect_and_a_double_click_opens_details() {
        let spec = Dashboard::parse(r#"
title = "Plan usage"
chrome = "none"
[[source]]
id = "usage"
file = "usage.json"
[[panel]]
title = "Weekly usage"
source = "usage"
kind = "bar"
group_by = "rows[].plan"
value = "rows[].usage"
"#).unwrap();
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        d.set_fetched(0, Fetched {
            at: crate::views::now(),
            result: text_result(json!({"rows": [
                {"plan": "Claude week", "usage": 60},
                {"plan": "Codex week", "usage": 30},
            ]})),
        });
        d.hold_still();
        let draw = |d: &Dash| render(d, 120, 50);
        let picked_cells = |t: &Terminal<TestBackend>| {
            t.backend().buffer().content().iter()
                .filter(|c| c.modifier.contains(Modifier::REVERSED))
                .count()
        };
        let rest = draw(&d);
        assert_eq!(picked_cells(&rest), 0);
        let row = board_hit(&d, &rest, Hit::Item(0, 1));
        click(&mut d, row);
        assert!(picked_cells(&draw(&d)) > 0);
        assert_eq!((d.focus, d.panels[0].selected), (0, 1));

        // Let the double-click interval pass without waiting in real time.
        d.last_click.as_mut().unwrap().0 = Instant::now() - Duration::from_secs(1);
        click(&mut d, row);
        assert_eq!(picked_cells(&draw(&d)), 0, "the second single click clears the highlight");
        assert_eq!((d.focus, d.panels[0].selected), (0, 1));
        assert!(d.popup.is_none());
        assert!(!d.panels[0].unpicked);

        d.last_click.as_mut().unwrap().0 = Instant::now() - Duration::from_secs(1);
        click(&mut d, row);
        assert!(picked_cells(&draw(&d)) > 0, "a single click picks the bar again");
        d.last_click.as_mut().unwrap().0 = Instant::now() - Duration::from_secs(1);
        click(&mut d, row);
        assert_eq!(picked_cells(&draw(&d)), 0);

        d.key(key(KeyCode::Up));
        assert_eq!(d.panels[0].selected, 0, "arrows start at the last picked bar");
        assert!(picked_cells(&draw(&d)) > 0);
        // Double-click from rest, and then while the bar is already picked.
        for already_picked in [false, true] {
            if !already_picked {
                d.touched = None;
            }
            d.last_click = None;
            let row = board_hit(&d, &draw(&d), Hit::Item(0, 0));
            click(&mut d, row);
            click(&mut d, row);
            assert!(matches!(d.popup, Some(Popup::Detail { panel: Some(0), .. })));
            assert_eq!(d.panels[0].selected, 0);
            assert!(d.picked(0), "the double-click leaves the bar picked");
            d.popup = None;
        }
    }

    #[test]
    fn a_click_off_the_rows_clears_the_pick_without_losing_focus_or_title_zoom() {
        for target in [Hit::Panel(4), Hit::Title(4)] {
            let mut d = sample();
            d.dash.chrome = crate::dash::spec::Chrome::Always;
            let t = render(&d, 120, 50);
            let row = board_hit(&d, &t, Hit::Item(4, 1));
            click(&mut d, row);
            let target_cell = board_hit(&d, &render(&d, 120, 50), target);
            click(&mut d, target_cell);
            assert_eq!(d.focus, 4);
            assert_eq!(d.panels[4].selected, 1);
            assert!(!d.picked(4), "{target:?} draws no row selection");
            assert!(!d.zoom);
            if target == Hit::Title(4) {
                click(&mut d, target_cell);
                assert!(d.zoom);
                assert!(!d.picked(4));
            }
        }
    }

    #[test]
    fn a_click_on_a_strip_number_focuses_it_without_showing_a_pick() {
        let mut d = body::tests::board();
        d.dash.chrome = crate::dash::spec::Chrome::Always;
        d.hold_still();
        d.touch();
        let t = render(&d, 80, 24);
        let number = board_hit(&d, &t, Hit::Strip(3));
        click(&mut d, number);
        assert_eq!(d.focus, 3);
        assert!(!d.picked(3), "a strip number has no row to pick");
        assert!(!d.zoom);
    }

    #[test]
    fn facet_mouse_clicks_toggle_the_filter_without_picking_a_row() {
        let mut d = sample();
        d.dash.chrome = crate::dash::spec::Chrome::Always;
        d.dash.panels[6].facets = vec![1];
        d.recompute(None);
        d.set_focus(6);
        d.set_zoom(true);
        let draw = |d: &Dash| render(d, 120, 50);
        let row = board_hit(&d, &draw(&d), Hit::Item(6, 1));
        click(&mut d, row);
        let total = d.len(6);
        let chip = board_hit(&d, &draw(&d), Hit::Chip(6, 0));
        click(&mut d, chip);
        assert!(d.len(6) < total);
        assert!(!d.picked(6), "clicking a facet leaves the row highlight off");
        let chip = board_hit(&d, &draw(&d), Hit::Chip(6, 0));
        click(&mut d, chip);
        assert_eq!(d.len(6), total);
        assert!(!d.picked(6));
        d.key(key(KeyCode::Char('f')));
        assert!(d.len(6) < total);
        d.key(key(KeyCode::Esc));
        assert_eq!(d.len(6), total);
    }

    #[test]
    fn author_words_stay_marked_when_the_confirm_wraps() {
        let mut d = sample();
        let a = &mut d.dash.actions[0];
        a.label = "\u{301}Receipt\u{202e}界".into();
        a.confirm = format!("{}tool  \"example\"\n\u{200b}\t界 Cafe\u{301}", "x".repeat(22));
        d.request_action(0);
        let narrow = render(&d, 30, 80);
        find(&narrow, "│ │ tool  \"example\"");
        let wide = render(&d, 120, 40);
        find(&wide, "\\u{301}Receipt\\u{202e}界");
        find(&wide, "\\u{a}\\u{200b}\\u{9}界");
        find(&wide, "Cafe\u{301}");
        find(&wide, "tool  \"send_receipt\"");
    }

    #[test]
    fn input_target_draws_the_same_escaped_value_as_the_confirm() {
        let mut d = Dash::new(spec(), Palette::preset(Preset::Terminal), vec![]);
        let a = &mut d.dash.actions[0];
        a.args = json!({"chosen": "{customer.email}", "message": "{input}"});
        a.input = Some("Message?".into());
        let value = "Alpha Beta    Gamma Delta 界\u{200b}\n";
        let mut row = charge("Ana Lima", "Pro", 49.0);
        row["customer"]["email"] = json!(value);
        d.set_fetched(0, Fetched {
            at: crate::views::now(),
            result: text_result(json!({"data": [row]})),
        });
        d.request_action(0);
        assert!(matches!(d.popup, Some(Popup::Input { .. })));
        let escaped = r#""Alpha Beta    Gamma Delta \u{754c}\u{200b}\n""#;
        let narrow = render(&d, 30, 80);
        let (x, y) = find(&narrow, "for  ");
        let buf = narrow.backend().buffer();
        let target: String = (y..y + 6)
            .flat_map(|y| (x..x + 24).map(move |x| buf[(x, y)].symbol()))
            .collect();
        assert!(target.contains(escaped), "{target:?}");
        d.key(key(KeyCode::Char('x')));
        d.key(key(KeyCode::Enter));
        assert!(matches!(d.popup, Some(Popup::Confirm { .. })));
        let wide = render(&d, 120, 40);
        find(&wide, &format!("\"chosen\": {escaped}"));
    }

    #[test]
    fn vanished_table_input_target_is_escaped_in_the_footer() {
        let mut d = Dash::new(spec(), Palette::preset(Preset::Terminal), vec![]);
        d.dash.actions[0].args = json!({"chosen": "{customer.email}", "message": "{input}"});
        d.dash.actions[0].input = Some("Message?".into());
        let mut row = charge("Ana Lima", "Pro", 49.0);
        row["customer"]["email"] = json!("X\u{200b}Y");
        d.set_fetched(0, Fetched {
            at: 1,
            result: text_result(json!({"data": [row]})),
        });
        d.request_action(0);
        assert!(matches!(d.popup, Some(Popup::Input { .. })));
        d.key(key(KeyCode::Char('x')));
        d.set_fetched(0, Fetched { at: 2, result: text_result(json!({"data": []})) });
        assert!(d.key(key(KeyCode::Enter)).is_none());
        assert!(d.popup.is_none());
        let (rows, _) = links::tests::draw_at(&d, 120, 20);
        let footer = rows.last().unwrap();
        assert!(footer.contains(r#"customer.email "X\u{200b}Y""#), "{footer:?}");
    }

    #[test]
    fn click_to_confirm_an_action() {
        let mut d = sample();
        let t = render(&d, 100, 50);
        let mei = find(&t, "Mei Chen");
        click(&mut d, mei);
        let button = find(&t, "e Email receipt");
        assert_eq!(
            click(&mut d, button),
            None,
            "a click only opens the confirm"
        );
        let want = json!({"to": "mei@example.com", "amount": 899.0});
        assert!(matches!(&d.popup, Some(Popup::Confirm { action: 0, args, .. }) if *args == want));
        let t = render(&d, 100, 50);
        find(&t, "\"send_receipt\" on \"mail-mcp\"");
        find(&t, "mei@example.com");
        let behind = find(&t, "Revenue by plan");
        assert_eq!(
            click(&mut d, behind),
            None,
            "a click outside does not answer"
        );
        assert!(d.popup.is_some());
        d.a_moment_later();
        assert_eq!(click(&mut d, find(&t, "n  No")), None);
        assert!(d.popup.is_none());
        assert_eq!(d.status.as_ref().unwrap().0, "cancelled; nothing was sent");
        render(&d, 100, 50);
        click(&mut d, button);
        let t = render(&d, 100, 50);
        d.a_moment_later();
        assert_eq!(
            click(&mut d, find(&t, "y  Yes, run it")),
            Some(Effect::Run {
                action: 0,
                args: want,
                command: None,
                unprepared: Some("\"mail-mcp\" is not on PATH".into()),
            })
        );
    }

    #[test]
    fn action_gate_refuses_without_a_tty_in_print_and_while_refreshing() {
        assert!(action_gate(false, false, false).is_err());
        assert!(action_gate(true, true, false).is_err());
        assert!(action_gate(true, false, true).is_err());
        assert!(action_gate(true, false, false).is_ok());

        let mut d = sample();
        d.interactive = false;
        assert_eq!(d.key(key(KeyCode::Char('e'))), None);
        assert!(
            d.popup.is_none(),
            "no confirm without a person at a terminal"
        );
        let mut d = sample();
        d.print = true;
        d.key(key(KeyCode::Char('e')));
        assert!(d.popup.is_none(), "never in --print");
        let mut d = sample();
        d.start_refresh(&[0]);
        d.key(key(KeyCode::Char('e')));
        assert!(d.popup.is_none(), "never during a refresh");

        let mut d = sample();
        assert_eq!(d.key(key(KeyCode::Char('e'))), None);
        assert!(matches!(d.popup, Some(Popup::Confirm { .. })));
        assert_eq!(d.key(key(KeyCode::Char('x'))), None);
        assert_eq!(d.key(key(KeyCode::Enter)), None, "only y runs it");
        assert!(matches!(d.popup, Some(Popup::Confirm { .. })));
        assert_eq!(d.key(key(KeyCode::Char('y'))), None, "not before it was drawn");
        render(&d, 100, 50);
        d.a_moment_later();
        let run = d.key(key(KeyCode::Char('y')));
        assert!(matches!(run, Some(Effect::Run { action: 0, .. })));
        d.key(key(KeyCode::Char('e')));
        render(&d, 100, 50);
        d.start_refresh(&[1]);
        assert_eq!(
            d.key(key(KeyCode::Char('y'))),
            None,
            "a refresh that started meanwhile blocks it"
        );
    }

    #[test]
    fn keys_move_focus_select_and_refresh() {
        let mut d = sample();
        d.key(key(KeyCode::Tab));
        assert_eq!(d.focus, 1);
        d.key(key(KeyCode::BackTab));
        d.key(key(KeyCode::BackTab));
        assert_eq!(d.focus, d.panels.len() - 1);
        d.focus = 4;
        d.key(key(KeyCode::Down));
        assert_eq!(d.panels[4].selected, 1);
        assert_eq!(
            d.key(key(KeyCode::Char('r'))),
            Some(Effect::Refresh(vec![0, 1, 2]))
        );
        assert_eq!(
            d.key(key(KeyCode::Char('R'))),
            Some(Effect::Refresh(vec![0]))
        );
        d.set_failed(2, "401 unauthorized".into());
        let t = render(&d, 100, 50);
        find(&t, "✕ refresh failed: 401 unauthorized");
        d.status = Some(("cancelled; nothing was sent".into(), false));
        let narrow = render(&d, 50, 30);
        find(&narrow, "cancelled; nothing was sent");
        assert_eq!(d.key(key(KeyCode::Esc)), None, "Esc at the top never quits");
        assert_eq!(d.key(key(KeyCode::Char('q'))), Some(Effect::Quit));
    }

    #[test]
    fn live_sources_refetch_on_their_interval_without_stacking_or_blocking() {
        let mut dash = spec();
        dash.sources[0].every = Some(5);
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        let t0 = Instant::now();
        assert_eq!(d.due(t0), vec![0], "never fetched: due at once");
        d.start_live(&[0]);
        assert!(
            d.due(t0 + Duration::from_secs(60)).is_empty(),
            "in flight: never stacks"
        );
        assert!(!d.busy(), "a live fetch blocks no key or action");
        assert_eq!(
            d.key(key(KeyCode::Char('r'))),
            Some(Effect::Refresh(vec![0, 1, 2]))
        );
        d.set_failed(0, "timeout".into());
        let done = d.sources[0].done_at.unwrap();
        assert!(d.due(done + Duration::from_secs(4)).is_empty());
        assert_eq!(
            d.due(done + Duration::from_secs(5)),
            vec![0],
            "a failure retries on schedule"
        );
        d.start_refresh(&[1]);
        assert!(d.busy(), "a refresh someone asked for still blocks actions");
        assert_eq!(d.live_every(), Some(5));
        assert_eq!(d.stale(crate::views::now()), vec![0, 1, 2]);
        let t = render(&d, 100, 30);
        find(&t, "live · 5s");
        assert_eq!(fmt_every(300), "5m");
        assert_eq!(fmt_every(90), "90s");
        assert_eq!(fmt_every(7200), "2h");
    }

    #[test]
    fn axis_bounds_are_round() {
        assert_eq!(nice_bounds([940.0, 1530.0].into_iter()), (900.0, 1600.0));
        assert_eq!(nice_bounds([3.0, 5.0, 4.0].into_iter()), (3.0, 5.0));
        assert_eq!(nice_bounds([7.0].into_iter()), (6.0, 8.0));
    }

    #[test]
    fn big_digits_line_up() {
        let rows = big_text("$1,204");
        assert!(
            rows.iter()
                .all(|r| r.chars().count() == rows[0].chars().count())
        );
        assert_eq!(rows[1].chars().next(), Some('$'));
    }
}
