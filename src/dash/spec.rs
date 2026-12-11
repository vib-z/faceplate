//! A dashboard spec (`~/.config/faceplate/dashboards/NAME.toml`): parse,
//! validate, and compile paths and colours once, so drawing never re-parses.

use anyhow::{Result, bail};
use ratatui::style::Color;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;

use super::mapping::{Agg, Expr, Format, NumFmt, Path, Step};
use crate::mcp::Target;
use crate::theme::{ThemeSpec, parse_color};
use crate::views;

fn empty() -> Value {
    json!({})
}

fn default_stale() -> String {
    "30m".into()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub title: String,
    #[serde(default = "default_stale")]
    pub stale_after: String,
    /// Live: refetch every source this often (a source's own wins).
    pub refresh_every: Option<String>,
    #[serde(default, rename = "source")]
    pub sources: Vec<SourceSpec>,
    #[serde(default, rename = "panel")]
    pub panels: Vec<PanelSpec>,
    #[serde(default, rename = "action")]
    pub actions: Vec<ActionSpec>,
    #[serde(default, rename = "page")]
    pub pages: Vec<PageSpec>,
    #[serde(default, rename = "filter")]
    pub filters: Vec<super::blocks::FilterSpec>,
    #[serde(default)]
    pub theme: ThemeSpec,
    /// `motion = false` rests every animation on its still frame.
    pub motion: Option<bool>,
    /// `nav = "sidebar"`: the pages in a rail down the left, not a tab row.
    #[serde(default)]
    pub nav: super::blocks::Nav,
    /// `chrome = "minimal"`: header, footer, boxes and controls show only
    /// when revealed; `"none"` never shows them; `"always"` always does.
    pub chrome: Option<Chrome>,
    /// A bento grid, a letter a cell: `["abb", "acd"]`.
    #[serde(default)]
    pub layout: Vec<String>,
}

/// A page of panels, named by id or title; digits and a tab row switch pages.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageSpec {
    pub title: String,
    pub panels: Vec<String>,
    /// The sidebar's heading over this page and the ones after it.
    pub group: Option<String>,
    /// The page's mark in the sidebar, one narrow character.
    pub glyph: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSpec {
    pub id: String,
    pub connector: Option<String>,
    pub command: Option<Vec<String>>,
    pub url: Option<String>,
    pub tool: Option<String>,
    pub args: Option<Value>,
    /// A file read on every refresh, relative to the spec's folder.
    pub file: Option<String>,
    /// A command run without a shell, from the spec's folder; stdout is the data.
    pub exec: Option<Vec<String>>,
    /// `builtin = "agents"`: faceplate's own reader of local agent sessions.
    pub builtin: Option<String>,
    /// With `builtin = "agents"`: how far back a session may have changed.
    pub since: Option<String>,
    pub refresh_every: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Kpi,
    Bar,
    Line,
    Sparkline,
    Table,
    List,
    Text,
    Gauge,
    Pie,
    Histogram,
    Stacked,
    Grouped,
    Area,
    Heatmap,
    Calendar,
    Scatter,
    Candles,
    Bullet,
    Waffle,
    Funnel,
    Treemap,
    Scorecard,
    Multiples,
    Image,
    /// A month calendar beside the upcoming events.
    Agenda,
    /// Spans on one time axis: a waterfall, swimlanes or a Gantt chart.
    Timeline,
    /// Uptime bars: a cell per bucket and the share of time up.
    Uptime,
    /// A world map with labelled places.
    Map,
    /// A pipeline: steps in boxes, what each needs as routed edges.
    Flow,
    // The charts2 kinds, evaluated in charts2_model.rs, drawn in ui/charts2.rs.
    /// Vertical bars in eighths: months and days, grouped or stacked.
    #[serde(rename = "column_chart")]
    ColumnChart,
    /// Signed bars either side of a zero rule.
    #[serde(rename = "diverging_bar")]
    DivergingBar,
    /// Columns on a left axis and a line on a right axis.
    Combo,
    /// A bridge from a start total through signed steps to an end total.
    Waterfall,
    /// An order book's cumulative bids and asks either side of the mid.
    Depth,
    /// Flows between stages as bands as thick as their value.
    Sankey,
    /// Concentric rings, each one item against its max.
    Radial,
    /// Stacked bands that always fill the height: shares over time.
    #[serde(rename = "share_area")]
    ShareArea,
    /// Spokes and polygons: several scores per series.
    Radar,
    /// Where a value sits between a low and a high.
    #[serde(rename = "range_bar")]
    RangeBar,
    /// Ranks over time, rank 1 on top.
    Bump,
    /// Spread per group: whiskers, quartile box, median, outliers.
    Boxplot,
    /// A hierarchy as stacked rows of tiles, each as wide as its share.
    Icicle,
    Agents,
    Tasks,
    JobProgress,
    Log,
    Feed,
    Kanban,
    Approvals,
    Alert,
    Clock,
    Checks,
    Inspect,
    DiffStat,
    Thread,
    /// Blocked agents' questions, verbatim, with keys to answer or jump.
    Needs,
    /// Commands and tool calls with their exit and an output tail.
    Calls,
    /// Usage against a limit: context, tokens, spend, rate limits, with when
    /// each resets. `meter` is the general one: any number against a max.
    Quota,
    /// A unified diff with hunks and line numbers.
    Diff,
    // Motion kinds, drawn in ui/motion.rs.
    Progress,
    Steps,
    Meter,
    Heartbeat,
    Status,
    Queue,
    Transfer,
    Level,
    Tape,
    Countdown,
    Typewriter,
    Toggle,
    Listening,
    // Blocks, drawn in ui/blocks.rs.
    #[serde(rename = "metric_tabs")]
    MetricTabs,
    /// Panels in one box, one at a time, under a row of tabs.
    #[serde(rename = "tab_group")]
    TabGroup,
    // Cards: data display, evaluated in cards.rs and drawn in ui/cards.rs.
    /// A KPI as a card: the value, its change as a badge, a trend and a note.
    #[serde(rename = "stat_card", alias = "statcard")]
    StatCard,
    /// A context window as one bar of input, output, reasoning and cache
    /// tokens, with the cost under it; a row per agent with `label`.
    #[serde(rename = "token_meter", alias = "tokenmeter")]
    TokenMeter,
    /// Rows as a tree, from paths or id and parent: guides, folds, a state
    /// glyph per node, and a size bar with folder subtotals.
    Tree,
    /// Releases and incidents newest first along a rail: a header, notes in
    /// Markdown, an incident's stage.
    Changelog,
    /// Pills of a glyph, a word and a count, on lines that wrap.
    Badges,
    /// The UI its source describes, A2UI messages or any tool result
    /// translated, drawn by a2ui-tui inside the box.
    A2ui,
    // Things that move (motion2), drawn in ui/motion2.rs.
    /// An order book: asks over bids, a spread row between, depth bars.
    Orderbook,
    /// A KPI whose changed digits roll to the new value.
    Odometer,
    /// Notification cards, newest on top, with unread marks.
    Notifications,
    /// A model's reasoning: thinking while it streams, folded when done.
    Reasoning,
    /// Places on a turning globe, with arcs between them.
    Globe,
    /// Routes between places on a map, each with its rate.
    Routes,
    /// A time-and-sales tape: prints newest on top, side, size and price.
    Trades,
    /// Sources into a hub and the hub out to sinks, with a pulse per event.
    Beam,
    /// Steps on one line, joined by connectors that fill as a step goes.
    Stepper,
    /// One row of items that advances an item a refresh when they overflow.
    Marquee,
    /// One item at a time, a big value or a quote, with dots for the rest.
    Carousel,
    /// Satellites around a centre on braille rings, one ring per state.
    Orbit,
}

impl Kind {
    /// The name a spec writes (`column_chart`), for `--json` and the gallery.
    pub fn name(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    Small,
    Medium,
    Large,
    Full,
}

impl Size {
    /// Width in twelfths of the screen.
    pub fn span(self) -> u16 {
        match self {
            Size::Small => 3,
            Size::Medium => 4,
            Size::Large => 6,
            Size::Full => 12,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    Desc,
    Asc,
    Label,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ColumnSpec {
    Path(String),
    Full {
        path: String,
        title: Option<String>,
        format: Option<Format>,
        prefix: Option<String>,
        suffix: Option<String>,
        /// Narrow tables hide higher numbers first (default: the position).
        priority: Option<usize>,
        /// Draw a bar beside the number, scaled to the column's largest.
        meter: Option<bool>,
        /// A series per row (`rows[].history`), drawn after the number as a
        /// sparkline on the row's own low to high.
        spark: Option<String>,
        /// The number is a change: `▲ +2.4%` in the good or bad role.
        delta: Option<bool>,
        /// Where the number sits in its row's series (or else the column):
        /// a small `├─●─┤`.
        range: Option<bool>,
        /// A compare table: the subheading this feature sits under.
        group: Option<String>,
        /// A compare table: "down" when the lowest number is best.
        good: Option<String>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum MaxSpec {
    Number(f64),
    Path(String),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelSpec {
    pub id: Option<String>,
    pub title: String,
    pub source: Option<String>,
    pub kind: Kind,
    pub value: Option<String>,
    pub label: Option<String>,
    pub group_by: Option<String>,
    pub agg: Option<Agg>,
    #[serde(default)]
    pub columns: Vec<ColumnSpec>,
    pub max: Option<MaxSpec>,
    pub text: Option<String>,
    pub format: Option<Format>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub sort: Option<Sort>,
    pub limit: Option<usize>,
    pub size: Option<Size>,
    pub height: Option<u16>,
    pub color: Option<String>,
    // Chart fields, compiled by charts_model::compile.
    /// Several numbers per row or label: paths, or `{ path, title }`.
    #[serde(default)]
    pub series: Vec<ColumnSpec>,
    /// With `group_by`: one series per distinct value of this path.
    pub split_by: Option<String>,
    /// Histogram bins (default: Sturges' rule).
    pub bins: Option<usize>,
    pub x: Option<String>,
    pub y: Option<String>,
    pub open: Option<String>,
    pub high: Option<String>,
    pub low: Option<String>,
    pub close: Option<String>,
    /// A number or a path (bullet, scorecard).
    pub target: Option<MaxSpec>,
    /// A number or a path the value is compared with (scorecard).
    pub compare: Option<MaxSpec>,
    /// Qualitative band edges, ascending (bullet).
    #[serde(default)]
    pub bands: Vec<f64>,
    /// A picture: a file path, an http(s) URL or a data: URI (image).
    pub src: Option<String>,
    /// Gauge: draw a dial instead of a bar.
    pub dial: Option<bool>,
    /// 1 always shown, 2 the default, 3 first to fold when space runs out.
    pub priority: Option<u8>,
    /// Collaboration panels: the rows (default: the first list in the result).
    pub items: Option<String>,
    /// Collaboration panels: a path per role (`{ state = "status" }`).
    #[serde(default)]
    pub fields: std::collections::BTreeMap<String, String>,
    /// Kanban: lane order.
    #[serde(default)]
    pub lanes: Vec<String>,
    /// Clock: time zones ("local", "UTC", "America/New_York").
    #[serde(default)]
    pub zones: Vec<String>,
    /// Clock: count down to this time.
    pub until: Option<String>,
    /// Clock: count up from this time.
    pub since: Option<String>,
    /// Log: wrap long lines instead of cutting them.
    pub wrap: Option<bool>,
    /// Meter and level: a reading at or past `warn` (or `bad`) takes that tone.
    pub warn: Option<f64>,
    pub bad: Option<f64>,
    /// Heartbeat: how old the last ping may be before it is stale ("5m").
    pub stale: Option<String>,
    /// Tape: each item's change.
    pub delta: Option<String>,
    /// Queue: items processed a second.
    pub rate: Option<String>,
    /// Transfer: the two directions.
    pub up: Option<String>,
    pub down: Option<String>,
    /// Progress and steps: seconds taken; a finished line shows it.
    pub elapsed: Option<String>,
    // Blocks (src/dash/blocks.rs).
    /// A range toggle in the top border: `ranges = ["7d", "30d", "90d"]`.
    #[serde(default)]
    pub ranges: Vec<String>,
    /// The time each row is at, for `ranges` (`days[].date`).
    pub range_by: Option<String>,
    /// The range shown first (default: the last of `ranges`).
    pub range: Option<String>,
    /// Metric tabs: the chart whose series the cards choose.
    pub drives: Option<String>,
    /// Metric tabs: the cards, when not one per series summed.
    #[serde(default)]
    pub cards: Vec<super::blocks::CardSpec>,
    /// Tab group: the panels it holds, by id or title, one tab each.
    #[serde(default)]
    pub panels: Vec<String>,
    /// Detail drawer: each row's history, a list of numbers (`rows[].trend`).
    pub history: Option<String>,
    /// Detail drawer: a panel whose rows share a key with the row open.
    pub related: Option<String>,
    /// Detail drawer: the key, as this panel's path then the related
    /// panel's (`["services[].name", "audits[].service"]`).
    pub related_by: Option<Vec<String>>,
    /// Stat card: what `compare` is ("last month"); the delta says "vs last month".
    pub period: Option<String>,
    /// Stat card: a muted line under the trend ("Visitors for the last 6 months").
    pub note: Option<String>,
    /// Which way is good: "up" (the default) or "down", for costs and errors.
    pub good: Option<String>,
    /// A data table: columns (by title or path) whose values show as
    /// chips with counts in a toolbar; `f` or a click filters by one.
    #[serde(default)]
    pub facets: Vec<String>,
    /// A data table: space ticks rows, the footer counts them.
    pub select: Option<bool>,
    /// The field that tells one row from another across refreshes, when
    /// rows have no `id`: a selection stays on its row by it.
    pub key: Option<String>,
    /// Order book: bucket prices to this step (0.5 groups 62,874.3 into 62,874.0).
    pub group: Option<f64>,
    /// Routes: draw the land as a lattice of dots.
    pub dots: Option<bool>,
    /// Trades: a print at least this size is large (bold, with ★).
    pub large: Option<f64>,
    /// Trades: a print at least this size posts a toast.
    pub alert: Option<f64>,
    /// Bar: rank the rows as a leaderboard, with moves and initials.
    pub rank: Option<bool>,
    /// Tree: draw a value bar and number on each node (default true).
    pub bars: Option<bool>,
    /// Heatmap: read rows as cohorts and columns as periods, each cell a
    /// share of the cohort's first period.
    pub cohort: Option<bool>,
    /// Calendar: draw the latest month as a grid of days with week totals.
    pub month: Option<bool>,
    /// Table: a compare table, options across (a row each) and features
    /// down (a column each), the first column naming the options.
    pub versus: Option<bool>,
    /// Compare table: the option to star.
    pub recommend: Option<String>,
    /// A2UI: where the UI is in the source's data (default: all of it).
    pub path: Option<String>,
    // charts2 options.
    /// Column chart: stack the series instead of grouping them.
    pub stack: Option<bool>,
    /// Range bar: every row on one shared axis instead of its own low to high.
    pub shared: Option<bool>,
    /// Radar: the grid as "polygon" (default), "circle" or "none".
    pub grid: Option<String>,
    /// Depth: the x range as a percent either side of the mid.
    pub window: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionSpec {
    pub key: String,
    pub label: String,
    pub connector: Option<String>,
    pub command: Option<Vec<String>>,
    pub url: Option<String>,
    /// Reuse a source's server (connector, command or URL).
    pub source: Option<String>,
    #[serde(default)]
    pub tool: String,
    #[serde(default = "empty")]
    pub args: Value,
    /// The panel whose selected row fills `{path}` templates in `args`.
    pub panel: Option<String>,
    pub confirm: Option<String>,
    /// Run a command instead of a tool: argv, no shell, `{path}` templates.
    pub exec: Option<Vec<String>>,
    /// Ask for a line of text first; `{input}` in `exec` or `args` is it.
    pub input: Option<String>,
    /// With `panel` naming an a2ui panel: the A2UI action name of the
    /// button that runs this action.
    pub on: Option<String>,
}

// ---------------------------------------------------------------------------
// Compiled
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Via {
    Connector(String),
    Mcp(Target),
    /// An action's `exec`: the filled argv is its args.
    Exec,
}

impl Via {
    pub fn describe(&self, tool: &str) -> String {
        match self {
            Via::Connector(server) => {
                format!("{server} {tool} (claude.ai connector, via claude -p)")
            }
            Via::Mcp(Target::Stdio { command }) => format!("{tool} on {}", command.join(" ")),
            Via::Mcp(Target::Http { url }) => format!("{tool} on {url}"),
            Via::Exec => "a command".into(),
        }
    }

    /// `describe` as a confirm shows it: every name and value `quoted`.
    pub fn shown(&self, tool: &str) -> String {
        use super::command::quoted;
        match self {
            Via::Connector(server) => {
                format!("{} {} (claude.ai connector, via claude -p)", quoted(server), quoted(tool))
            }
            Via::Mcp(Target::Stdio { command }) => {
                format!("{} on {}", quoted(tool), command.iter().map(|a| quoted(a)).collect::<Vec<_>>().join(" "))
            }
            Via::Mcp(Target::Http { url }) => format!("{} on {}", quoted(tool), quoted(url)),
            Via::Exec => "a command".into(),
        }
    }
}

/// Where a source's data comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Fetch {
    /// A read-only MCP tool call.
    Tool { via: Via, tool: String, args: Value },
    /// A file read on every refresh: JSON, or text (pipe tables become rows).
    File(PathBuf),
    /// A command run without a shell; its stdout is read like a file.
    Exec(Vec<String>),
    /// Claude Code and Codex sessions on this machine, read in-process from
    /// their own folders. It takes no path, so a spec cannot aim it elsewhere.
    Agents(crate::agents::Reader),
}

impl Fetch {
    pub fn describe(&self) -> String {
        match self {
            Fetch::Tool { via, tool, args } => format!("{} {args}", via.describe(tool)),
            Fetch::File(p) => format!("file {}", p.display()),
            Fetch::Exec(argv) => format!("exec {}", argv.join(" ")),
            Fetch::Agents(r) => r.describe(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Source {
    pub id: String,
    pub fetch: Fetch,
    /// Live refresh interval in seconds: the source's, else the dashboard's;
    /// connector sources never faster than `CONNECTOR_FLOOR_SECS`.
    pub every: Option<u64>,
    /// An exec source's command, resolved once when the spec loads, or why
    /// it could not be. `None` until then, and a command never runs without it.
    pub run: Option<Result<super::command::Command, String>>,
    /// Its fetch is filled from a board filter, so a file it reads must be
    /// inside the board's folder.
    pub filled: bool,
}

/// A connector refresh is a `claude -p` run that costs money: a typo like
/// "5s" must not run one every five seconds.
pub const CONNECTOR_FLOOR_SECS: u64 = 300;

#[derive(Debug, Clone)]
pub struct Column {
    pub expr: Expr,
    pub title: String,
    pub fmt: NumFmt,
    pub priority: Option<usize>,
    pub meter: bool,
    pub spark: Option<Expr>,
    pub delta: bool,
    pub range: bool,
    /// A compare table's subheading for this feature.
    pub group: Option<String>,
    /// A compare table: the lowest number is best.
    pub good_down: bool,
}

#[derive(Debug, Clone)]
pub enum Max {
    Number(f64),
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub struct Panel {
    pub id: Option<String>,
    pub title: String,
    pub source: Option<usize>,
    pub kind: Kind,
    pub value: Option<Expr>,
    pub label: Option<Expr>,
    pub group_by: Option<Expr>,
    pub agg: Option<Agg>,
    pub columns: Vec<Column>,
    pub max: Option<Max>,
    pub text: Option<String>,
    pub fmt: NumFmt,
    pub sort: Option<Sort>,
    pub limit: Option<usize>,
    pub size: Size,
    pub height: Option<u16>,
    pub color: Option<Color>,
    /// 1 always shown, 2 the default, 3 first to fold.
    pub priority: u8,
    /// The rows every path of this panel walks (up to the first `[]`).
    pub rows: Option<Vec<Step>>,
    pub chart: super::charts_model::Chart,
    /// Collaboration panels (agents, tasks, log...): rows, roles and options.
    pub collab: Option<super::collab::Config>,
    /// Things that move (orderbook, ...): rows, roles and options.
    pub motion2: Option<super::motion2::Config>,
    pub warn: Option<f64>,
    pub bad: Option<f64>,
    pub stale_secs: Option<u64>,
    pub delta: Option<Expr>,
    pub rate: Option<Expr>,
    pub up: Option<Expr>,
    pub down: Option<Expr>,
    pub elapsed: Option<Expr>,
    /// Range toggles, linked panels and the drawer's history.
    pub blocks: super::blocks::PanelCfg,
    /// Card kinds (stat_card, tree, cohort...): roles and options.
    pub cards: Option<super::cards::Config>,
    /// A data table's facet columns and whether rows tick.
    pub facets: Vec<usize>,
    pub select: bool,
    /// What tells rows apart across refreshes, when they have no `id`.
    pub key: Option<Expr>,
}

#[derive(Debug, Clone)]
pub struct Action {
    pub key: char,
    pub label: String,
    pub via: Via,
    pub tool: String,
    pub args: Value,
    pub panel: Option<usize>,
    pub confirm: String,
    /// Asked for before the confirm; fills `{input}`.
    pub input: Option<String>,
    /// The A2UI button (by action name) on `panel` that runs it.
    pub on: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Dashboard {
    pub title: String,
    /// The spec file's folder: `file` paths and `exec` commands start here.
    pub dir: PathBuf,
    /// The spec file, canonical, once loaded from one (the cache's key).
    pub spec: PathBuf,
    pub stale_after_secs: u64,
    pub sources: Vec<Source>,
    pub panels: Vec<Panel>,
    pub actions: Vec<Action>,
    /// The spec's own pages; empty when it has none.
    pub pages: Vec<Page>,
    pub theme: ThemeSpec,
    /// False rests every animation on its still frame (`motion = false`).
    pub motion: bool,
    /// When the header, footer, panel boxes and controls show: the board's
    /// own `chrome =` (always when it says none) until `open` settles it.
    pub chrome: Chrome,
    /// The board said `chrome =`: it wins over the owner's settings.
    pub chrome_given: bool,
    /// `[[filter]]`: choices the sources take as `{filter.<id>}`.
    pub filters: super::blocks::Filters,
    /// How the pages are named: a tab row, or the sidebar.
    pub nav: super::blocks::Nav,
    /// The bento grid of `layout`, when it has one.
    pub bento: Option<super::blocks::Bento>,
}

#[derive(Debug, Clone)]
pub struct Page {
    pub title: String,
    pub panels: Vec<usize>,
    pub group: Option<String>,
    pub glyph: char,
}

/// `chrome`: when the controls and frames around the content show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Chrome {
    /// Always (the old look).
    #[default]
    Always,
    /// Content at rest; the chrome shows as `Reveal` says. `hover` was its
    /// first name and still reads.
    #[serde(alias = "hover")]
    Minimal,
    /// Never: only the trouble markers.
    None,
}

impl Chrome {
    pub fn from_word(w: &str) -> Option<Chrome> {
        match w {
            "always" => Some(Chrome::Always),
            "minimal" | "hover" => Some(Chrome::Minimal),
            "none" => Some(Chrome::None),
            _ => None,
        }
    }
}

/// What shows minimal chrome: a click or tap (and focus), the mouse moving,
/// or both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reveal {
    #[default]
    Click,
    Hover,
    Both,
}

impl Reveal {
    pub fn from_word(w: &str) -> Option<Reveal> {
        match w {
            "click" => Some(Reveal::Click),
            "hover" => Some(Reveal::Hover),
            "both" => Some(Reveal::Both),
            _ => None,
        }
    }
}

/// Keys the dashboard uses itself; actions may not take them.
pub const RESERVED_KEYS: &str = "qrR?jkhlz:/@";

fn via(
    what: &str,
    connector: &Option<String>,
    command: &Option<Vec<String>>,
    url: &Option<String>,
) -> Result<Via> {
    Ok(match (connector, command, url) {
        (Some(c), None, None) => Via::Connector(c.clone()),
        (None, Some(cmd), None) if !cmd.is_empty() => Via::Mcp(Target::Stdio {
            command: cmd.clone(),
        }),
        (None, None, Some(u)) => Via::Mcp(Target::Http { url: u.clone() }),
        _ => bail!("{what}: give exactly one of connector, command or url"),
    })
}

/// The call's arguments and target never hold a secret. The refusal names
/// where it is, never the value: a filled one may be the secret itself.
fn no_secrets(what: &str, via: &Via, args: &Value) -> Result<()> {
    let mut found = match via {
        Via::Exec => secret_in(args, String::new()).map(|at| match at.strip_prefix('[').and_then(|a| a.strip_suffix(']')?.parse::<usize>().ok()) {
            Some(k) => format!("argument {}", k + 1),
            None => "an argument".into(),
        }),
        // Only the top field is named: the spec wrote it. Keys and values
        // below it may come from a row, and may be the secret.
        _ => secret_in(args, String::new()).map(|_| {
            let top = args.as_object().and_then(|o| o.iter().find(|(k, v)| views::looks_secret(k) || secret_in(v, String::new()).is_some()));
            match top {
                Some((k, _)) if !views::looks_secret(k) => format!("the argument {k}"),
                _ => "an argument".into(),
            }
        }),
    };
    if found.is_none() && views::looks_secret(&args.to_string()) {
        found = Some("its arguments".into());
    }
    match via {
        Via::Connector(s) if views::looks_secret(s) => found = found.or(Some("the connector".into())),
        Via::Mcp(Target::Stdio { command }) => {
            if let Some(k) = command.iter().position(|c| views::looks_secret(c)) {
                found = found.or(Some(format!("word {} of the command", k + 1)));
            }
        }
        Via::Mcp(Target::Http { url }) => {
            if views::url_has_userinfo(url) {
                bail!("{what}: the URL has credentials in it; spec files never hold secrets");
            }
            if views::looks_secret(url) {
                found = found.or(Some("the URL".into()));
            }
        }
        _ => {}
    }
    if let Some(at) = found {
        bail!("{what}: {at} looks like it holds a secret, and spec files never hold secrets");
    }
    Ok(())
}

/// Where in `v` a key or string looks like a secret, as a path from `at`.
fn secret_in(v: &Value, at: String) -> Option<String> {
    match v {
        Value::String(s) => views::looks_secret(s).then_some(at),
        Value::Array(a) => a.iter().enumerate().find_map(|(k, x)| secret_in(x, format!("{at}[{k}]"))),
        Value::Object(o) => o.iter().find_map(|(k, x)| {
            let here = format!("{at}.{k}");
            if views::looks_secret(k) { Some(here) } else { secret_in(x, here) }
        }),
        _ => None,
    }
}

/// `{path}` templates in a string, as (start, end, path) byte ranges.
fn templates(s: &str) -> Result<Vec<(usize, usize, Path)>> {
    let mut out = vec![];
    let mut i = 0;
    while let Some(open) = s[i..].find('{') {
        let open = i + open;
        let close = s[open..]
            .find('}')
            .map(|c| open + c)
            .ok_or_else(|| anyhow::anyhow!("unclosed {{ in {s:?}"))?;
        out.push((open, close + 1, Path::parse(&s[open + 1..close])?));
        i = close + 1;
    }
    Ok(out)
}

fn walk_templates(v: &Value, f: &mut impl FnMut(&str) -> Result<()>) -> Result<()> {
    match v {
        Value::String(s) => f(s),
        Value::Array(a) => a.iter().try_for_each(|x| walk_templates(x, f)),
        Value::Object(o) => o.values().try_for_each(|x| walk_templates(x, f)),
        _ => Ok(()),
    }
}

/// An action's arguments with `{path}` filled from `row`. A string that is one
/// template keeps the value's own type; inside text, values are displayed.
pub fn fill(args: &Value, row: Option<&Value>) -> Result<Value> {
    Ok(match args {
        Value::String(s) => {
            let ts = templates(s)?;
            if ts.is_empty() {
                return Ok(args.clone());
            }
            let row = row.ok_or_else(|| anyhow::anyhow!("select a row first"))?;
            let get = |p: &Path| {
                let mut out = vec![];
                super::mapping::walk(&p.steps, row, &mut out);
                out.first()
                    .filter(|v| !v.is_null())
                    .map(|v| (*v).clone())
                    .ok_or_else(|| anyhow::anyhow!("the selected row has no {}", s))
            };
            if ts.len() == 1 && ts[0].0 == 0 && ts[0].1 == s.len() {
                get(&ts[0].2)?
            } else {
                let mut out = String::new();
                let mut last = 0;
                for (a, b, p) in &ts {
                    out.push_str(&s[last..*a]);
                    out.push_str(&super::mapping::display(&get(p)?, &NumFmt::default()));
                    last = *b;
                }
                out.push_str(&s[last..]);
                Value::String(out)
            }
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| fill(x, row)).collect::<Result<_>>()?),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| Ok((k.clone(), fill(x, row)?)))
                .collect::<Result<_>>()?,
        ),
        other => other.clone(),
    })
}

impl Dashboard {
    /// Parse and validate a spec; every problem is listed, not just the first.
    pub fn parse(text: &str) -> Result<Dashboard> {
        let spec: Spec =
            toml::from_str(text).map_err(|e| anyhow::anyhow!("not a valid spec: {e}"))?;
        let mut problems: Vec<String> = vec![];
        let mut note = |r: Result<()>| {
            if let Err(e) = r {
                problems.push(format!("{e:#}"));
            }
        };

        if spec.title.trim().is_empty() {
            note(Err(anyhow::anyhow!("title is empty")));
        }
        let stale_after_secs = views::parse_duration(&spec.stale_after).unwrap_or_else(|e| {
            note(Err(e));
            1800
        });
        if let Err(e) = crate::theme::Palette::resolve(None, &[&spec.theme], false) {
            note(Err(e.context("[theme]")));
        }

        let every_default = spec.refresh_every.as_deref().map(|e| {
            interval(e).unwrap_or_else(|err| {
                note(Err(err.context("refresh_every")));
                60
            })
        });
        let mut sources: Vec<Source> = vec![];
        for s in &spec.sources {
            let what = format!("source {:?}", s.id);
            let r = (|| {
                if !views::valid_name(&s.id) {
                    bail!("{what}: id must be 1-64 letters, digits, - or _");
                }
                if sources.iter().any(|o| o.id == s.id) {
                    bail!("{what}: the id is used twice");
                }
                let fetch = compile_fetch(&what, s)?;
                let every = match &s.refresh_every {
                    Some(e) => Some(interval(e).map_err(|err| err.context(what.clone()))?),
                    None => every_default,
                };
                let connector = matches!(
                    &fetch,
                    Fetch::Tool {
                        via: Via::Connector(_),
                        ..
                    }
                );
                sources.push(Source {
                    id: s.id.clone(),
                    run: None,
                    filled: false,
                    fetch,
                    every: every.map(|e| {
                        if connector {
                            e.max(CONNECTOR_FLOOR_SECS)
                        } else {
                            e
                        }
                    }),
                });
                Ok(())
            })();
            note(r);
        }

        let filters = super::blocks::filters(&spec.filters, &mut sources, &mut note);

        let mut panels: Vec<Panel> = vec![];
        for (i, p) in spec.panels.iter().enumerate() {
            match compile_panel(i, p, &sources, &panels) {
                Ok(panel) => panels.push(panel),
                Err(e) => note(Err(e)),
            }
        }
        if panels.len() == spec.panels.len() {
            note(super::blocks::link(&spec.panels, &mut panels));
        }

        let mut pages: Vec<Page> = vec![];
        for (k, pg) in spec.pages.iter().enumerate() {
            let what = format!("page {} ({:?})", k + 1, pg.title);
            let r = (|| {
                if pg.title.trim().is_empty() {
                    bail!("{what}: give it a title");
                }
                if pg.panels.is_empty() {
                    bail!("{what}: list its panels by id or title");
                }
                let mut on = vec![];
                for name in &pg.panels {
                    let i = spec
                        .panels
                        .iter()
                        .position(|p| p.id.as_deref() == Some(name.as_str()) || p.title == *name)
                        .ok_or_else(|| {
                            anyhow::anyhow!("{what}: no panel with id or title {name:?}")
                        })?;
                    if on.contains(&i) {
                        bail!("{what}: {name:?} is listed twice");
                    }
                    on.push(i);
                }
                if spec.nav != super::blocks::Nav::Sidebar && (pg.group.is_some() || pg.glyph.is_some()) {
                    bail!("{what}: group and glyph show in the sidebar; set nav = \"sidebar\"");
                }
                if let Some(g) = &pg.group
                    && spec.pages[..k].iter().any(|p| p.group.as_ref() == Some(g))
                    && spec.pages[k - 1].group.as_ref() != Some(g)
                {
                    bail!("{what}: the group {g:?} is split; keep a group's pages together");
                }
                let glyph = super::blocks::glyph(&pg.title, pg.glyph.as_deref()).map_err(|e| anyhow::anyhow!("{what}: {e}"))?;
                pages.push(Page {
                    title: pg.title.clone(),
                    panels: on,
                    group: pg.group.clone(),
                    glyph,
                });
                Ok(())
            })();
            note(r);
        }
        let titles: Vec<String> = spec.panels.iter().map(|p| p.title.clone()).collect();
        let held: Vec<Option<String>> = (0..panels.len())
            .map(|i| panels.iter().find(|g| g.blocks.group.as_ref().is_some_and(|g| g.children.contains(&i))).map(|g| g.title.clone()))
            .collect();
        let bento = super::blocks::bento(&spec.layout, &titles, &held, !spec.pages.is_empty()).unwrap_or_else(|e| {
            note(Err(e));
            None
        });
        if spec.nav == super::blocks::Nav::Sidebar && spec.pages.is_empty() {
            note(Err(anyhow::anyhow!("nav = \"sidebar\" lists the board's pages: add [[page]] blocks")));
        }
        if !spec.pages.is_empty() && pages.len() == spec.pages.len() {
            // A tab group's panels are on the pages the group is on.
            let named = |n: &String| spec.panels.iter().position(|p| p.id.as_deref() == Some(n.as_str()) || p.title == *n);
            let placed: Vec<usize> = pages
                .iter()
                .flat_map(|pg| &pg.panels)
                .flat_map(|&i| std::iter::once(i).chain(spec.panels[i].panels.iter().filter_map(named)))
                .collect();
            for (i, p) in spec.panels.iter().enumerate() {
                if !placed.contains(&i) {
                    note(Err(anyhow::anyhow!(
                        "panel {:?} is on no page: add it to a [[page]]",
                        p.title
                    )));
                }
            }
        }

        let mut actions: Vec<Action> = vec![];
        for a in &spec.actions {
            let what = format!("action {:?}", a.label);
            let r = (|| {
                let mut chars = a.key.chars();
                let key = match (chars.next(), chars.next()) {
                    (Some(c), None) if !c.is_whitespace() && !c.is_control() => c,
                    _ => bail!("{what}: key must be one character"),
                };
                if RESERVED_KEYS.contains(key) {
                    let own: Vec<String> = RESERVED_KEYS.chars().map(String::from).collect();
                    bail!("{what}: key {key:?} is taken ({} are the dashboard's own)", own.join(" "));
                }
                if actions.iter().any(|o| o.key == key) {
                    bail!("{what}: key {key:?} is used twice");
                }
                if let Some(argv) = &a.exec {
                    let alone = a.connector.is_none()
                        && a.command.is_none()
                        && a.url.is_none()
                        && a.source.is_none()
                        && a.tool.is_empty()
                        && a.args.as_object().is_some_and(|o| o.is_empty());
                    if !alone {
                        bail!("{what}: exec runs a command, so give no connector, command, url, source, tool or args");
                    }
                    if argv.is_empty() || argv[0].is_empty() {
                        bail!("{what}: exec needs a program");
                    }
                    if argv[0].contains('{') {
                        bail!("{what}: exec's program cannot be a {{template}}: a row never chooses what runs");
                    }
                } else if a.tool.is_empty() {
                    bail!("{what}: give a tool, or exec to run a command");
                }
                let args = match &a.exec {
                    Some(argv) => Value::from(argv.clone()),
                    None => a.args.clone(),
                };
                let v = match &a.source {
                    _ if a.exec.is_some() => Via::Exec,
                    Some(id) if a.connector.is_none() && a.command.is_none() && a.url.is_none() => {
                        match sources.iter().find(|s| &s.id == id).map(|s| &s.fetch) {
                            Some(Fetch::Tool { via, .. }) => via.clone(),
                            Some(_) => bail!(
                                "{what}: source {id:?} is a file or command; an action needs an MCP server"
                            ),
                            None => bail!("{what}: no source {id:?}"),
                        }
                    }
                    Some(_) => bail!("{what}: give one of connector, command, url or source"),
                    None => via(&what, &a.connector, &a.command, &a.url)?,
                };
                if !args.is_object() && a.exec.is_none() {
                    bail!("{what}: args must be a table");
                }
                no_secrets(&what, &v, &args)?;
                let (mut uses_row, mut uses_input) = (false, false);
                walk_templates(&args, &mut |s| {
                    for (start, end, _) in templates(s)? {
                        match &s[start + 1..end - 1] {
                            "input" => uses_input = true,
                            _ => uses_row = true,
                        }
                    }
                    Ok(())
                })?;
                if uses_input && a.input.is_none() {
                    bail!("{what}: {{input}} needs input = \"what to ask\"");
                }
                let panel = match &a.panel {
                    Some(id) => Some(
                        panels
                            .iter()
                            .position(|p| p.id.as_deref() == Some(id))
                            .ok_or_else(|| anyhow::anyhow!("{what}: no panel with id {id:?}"))?,
                    ),
                    None if uses_row => {
                        bail!("{what}: args use {{fields}}, so name the panel whose row fills them")
                    }
                    None => None,
                };
                if let Some(name) = &a.on {
                    if !panel.is_some_and(|p| panels[p].kind == Kind::A2ui) {
                        bail!("{what}: on names an A2UI button, so panel must name an a2ui panel");
                    }
                    if name.trim().is_empty() || name.chars().any(char::is_control) {
                        bail!("{what}: on must be an A2UI action name");
                    }
                    if actions.iter().any(|o| o.panel == panel && o.on.as_ref() == Some(name)) {
                        bail!("{what}: another action is already on {name:?} in that panel");
                    }
                }
                actions.push(Action {
                    key,
                    label: a.label.clone(),
                    via: v,
                    tool: a.tool.clone(),
                    args,
                    panel,
                    confirm: a
                        .confirm
                        .clone()
                        .unwrap_or_else(|| format!("Run {}?", a.label)),
                    input: a.input.clone(),
                    on: a.on.clone(),
                });
                Ok(())
            })();
            note(r);
        }

        if !problems.is_empty() {
            bail!(
                "{} problem{} in the spec:\n- {}",
                problems.len(),
                if problems.len() == 1 { "" } else { "s" },
                problems.join("\n- ")
            );
        }
        Ok(Dashboard {
            title: spec.title,
            dir: PathBuf::from("."),
            spec: PathBuf::new(),
            stale_after_secs,
            sources,
            panels,
            actions,
            pages,
            theme: spec.theme,
            motion: spec.motion.unwrap_or(true),
            chrome: spec.chrome.unwrap_or_default(),
            chrome_given: spec.chrome.is_some(),
            filters,
            nav: spec.nav,
            bento,
        })
    }
}

/// A live refresh interval: at least a second.
fn interval(s: &str) -> Result<u64> {
    match views::parse_duration(s)? {
        0 => bail!("refresh_every must be at least 1s"),
        n => Ok(n),
    }
}

/// Programs that change things; an `exec` source never runs them.
const WRITER_PROGRAMS: &[&str] = &[
    "rm", "rmdir", "unlink", "mv", "cp", "dd", "tee", "touch", "mkdir", "ln", "chmod", "chown",
    "chgrp", "truncate", "shred", "kill", "killall", "pkill", "sudo", "doas", "su", "mkfs",
    "mount", "umount", "install", "rsync", "scp", "shutdown", "reboot", "halt", "crontab",
];

/// Subcommands that change things (`git push`, `kubectl delete`), beyond the
/// tool-name verbs every source already refuses.
const WRITER_WORDS: &[&str] = &[
    "push",
    "commit",
    "rm",
    "kill",
    "install",
    "uninstall",
    "deploy",
    "destroy",
    "drop",
    "reset",
    "restart",
    "stop",
    "start",
    "put",
    "patch",
    "scale",
    "rollout",
    "checkout",
    "pull",
    "rebase",
    "revert",
    "init",
    "clean",
    "prune",
    "purge",
    "insert",
    "exec",
];

/// The word that makes `argv` look like a command that writes, if any.
/// What an argument could say: itself, or for a flag each value it could
/// carry. The command's option grammar is unknown, so in a group of short
/// flags any letter may take the rest as its value (-sXPOST: XPOST, POST),
/// a value can follow = (--method=POST, -X=POST), and an argument with a
/// space holds its later words as values (-sX POST).
fn flag_values(a: &str) -> Vec<String> {
    let flag = match (a.strip_prefix("--"), a.strip_prefix('-')) {
        (Some(long), _) => Some((long, false)),
        (None, Some(short)) => Some((short, true)),
        (None, None) => None,
    };
    let Some((rest, short)) = flag else { return vec![a.to_ascii_lowercase()] };
    let mut words = rest.split_whitespace();
    let head = words.next().unwrap_or("");
    let mut out: Vec<String> = words.map(str::to_ascii_lowercase).collect();
    let (name, value) = head.split_once('=').map_or((head, None), |(n, v)| (n, Some(v)));
    out.extend(value.map(str::to_ascii_lowercase));
    if short {
        out.extend(name.char_indices().skip(1).map(|(k, _)| name[k..].to_ascii_lowercase()));
    }
    out.retain(|w| !w.is_empty());
    out
}

pub fn writer_word(argv: &[String]) -> Option<String> {
    let program = argv
        .first()
        .map(|p| p.rsplit('/').next().unwrap_or(p).to_ascii_lowercase())?;
    if WRITER_PROGRAMS.contains(&program.as_str()) {
        return Some(program);
    }
    std::iter::once(program)
        .chain(
            argv.iter()
                .skip(1)
                .flat_map(|a| flag_values(a)),
        )
        .find(|w| views::write_verb(w) || WRITER_WORDS.contains(&w.as_str()))
}

pub(crate) fn expand_home(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => {
            PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(rest)
        }
        None => PathBuf::from(p),
    }
}

/// An exec program written `~/…`, with HOME in front. The program's path
/// is part of the yes, so a HOME that is unset or not UTF-8 is refused here,
/// never read lossily or as ".".
fn home_program(p: &str, home: Option<std::ffi::OsString>) -> Result<String> {
    let Some(rest) = p.strip_prefix("~/") else { return Ok(p.to_string()) };
    let home = PathBuf::from(home.ok_or_else(|| anyhow::anyhow!("{p:?} needs HOME set"))?);
    let home = super::command::utf8(&home, "HOME")?;
    Ok(std::path::Path::new(home).join(rest).to_str().expect("two UTF-8 parts").to_string())
}

fn compile_fetch(what: &str, s: &SourceSpec) -> Result<Fetch> {
    if let Some(b) = &s.builtin {
        let other = s.connector.is_some() || s.command.is_some() || s.url.is_some() || s.tool.is_some()
            || s.args.is_some() || s.file.is_some() || s.exec.is_some();
        if b != "agents" {
            bail!("{what}: the builtin source is \"agents\"");
        }
        if other {
            bail!("{what}: a builtin source takes since and refresh_every and nothing else");
        }
        let since = s.since.as_deref().map(views::parse_duration).transpose()?;
        return Ok(Fetch::Agents(crate::agents::Reader::new(since)));
    }
    if s.since.is_some() {
        bail!("{what}: since belongs to builtin = \"agents\"");
    }
    let mcp = s.connector.is_some() || s.command.is_some() || s.url.is_some();
    let tool_parts = mcp || s.tool.is_some() || s.args.is_some();
    match (&s.file, &s.exec) {
        (Some(_), Some(_)) => bail!("{what}: give one of file or exec"),
        (Some(_), None) | (None, Some(_)) if tool_parts => {
            bail!("{what}: a file or exec source takes no connector, command, url, tool or args")
        }
        (Some(f), None) => {
            if f.trim().is_empty() {
                bail!("{what}: file is empty");
            }
            check_fetch(what, &Fetch::File(f.into()))?;
            Ok(Fetch::File(expand_home(f)))
        }
        (None, Some(argv)) => {
            if argv.first().is_none_or(|p| p.trim().is_empty()) {
                bail!("{what}: exec needs a program, e.g. exec = [\"gh\", \"pr\", \"list\"]");
            }
            check_fetch(what, &Fetch::Exec(argv.clone()))?;
            let mut argv = argv.clone();
            argv[0] = home_program(&argv[0], std::env::var_os("HOME"))?;
            Ok(Fetch::Exec(argv))
        }
        (None, None) => {
            let tool = s
                .tool
                .clone()
                .ok_or_else(|| anyhow::anyhow!("{what}: give a tool (or file, or exec)"))?;
            if views::write_verb(&tool) {
                bail!(
                    "{what}: {tool} looks like a tool that writes or sends; sources only read (use an [[action]])"
                );
            }
            let args = s.args.clone().unwrap_or_else(empty);
            if !args.is_object() {
                bail!("{what}: args must be a table");
            }
            let via = via(what, &s.connector, &s.command, &s.url)?;
            let fetch = Fetch::Tool { via, tool, args };
            check_fetch(what, &fetch)?;
            Ok(fetch)
        }
    }
}

/// A source only reads and names no secret: checked on the spec as written,
/// and again on every value a board filter fills in.
/// An action as filled from its row and typed input, checked before its
/// confirm opens. The spec's own words passed at load; what filling put in
/// never names a secret, and never makes an exec action say a write word in
/// an argument the spec left to a template. A write the spec spells out is
/// the action's own, and the confirm shows it.
pub(crate) fn check_filled(what: &str, via: &Via, spec: &Value, filled: &Value) -> Result<()> {
    no_secrets(what, via, filled)?;
    if *via == Via::Exec {
        let argv = super::exec_argv(filled);
        let raw = spec.as_array().into_iter().flatten().filter_map(Value::as_str);
        for (_, v) in raw.zip(&argv).filter(|(r, _)| r.contains('{')) {
            if let Some(w) = writer_word(&["value".into(), v.clone()]) {
                bail!("{what}: {w:?} looks like it writes or changes something, and a value filled in never changes what an action does");
            }
        }
    }
    Ok(())
}

pub(crate) fn check_fetch(what: &str, fetch: &Fetch) -> Result<()> {
    match fetch {
        Fetch::File(p) => {
            let f = p.to_string_lossy();
            if views::looks_secret(&f) {
                bail!("{what}: the file path looks like it holds a secret, and dashboards never read secrets");
            }
        }
        Fetch::Exec(argv) => {
            if let Some(w) = writer_word(argv) {
                bail!("{what}: {w:?} looks like it writes or changes something; exec sources only read");
            }
            if let Some(k) = argv.iter().position(|a| views::looks_secret(a)) {
                bail!("{what}: argument {} looks like it holds a secret, and spec files never hold secrets", k + 1);
            }
        }
        Fetch::Tool { via, tool, args } => {
            if views::write_verb(tool) {
                bail!("{what}: {tool} looks like a tool that writes or sends; sources only read (use an [[action]])");
            }
            no_secrets(what, via, args)?;
        }
        Fetch::Agents(_) => {}
    }
    Ok(())
}

fn compile_panel(i: usize, p: &PanelSpec, sources: &[Source], earlier: &[Panel]) -> Result<Panel> {
    let what = format!("panel {} {:?}", i + 1, p.title);
    let expr = |s: &Option<String>| -> Result<Option<Expr>> {
        s.as_deref()
            .map(Expr::parse)
            .transpose()
            .map_err(|e| e.context(what.clone()))
    };
    if let Some(id) = &p.id {
        if !views::valid_name(id) {
            bail!("{what}: id must be 1-64 letters, digits, - or _");
        }
        if earlier.iter().any(|o| o.id.as_deref() == Some(id)) {
            bail!("{what}: id {id:?} is used twice");
        }
    }
    let source = match &p.source {
        Some(id) => Some(
            sources
                .iter()
                .position(|s| &s.id == id)
                .ok_or_else(|| anyhow::anyhow!("{what}: no source {id:?}"))?,
        ),
        None if p.kind == Kind::Text && p.text.is_some() => None,
        None if p.kind == Kind::Image && p.src.is_some() => None,
        None if p.kind == Kind::Clock => None,
        None if p.kind == Kind::Typewriter && p.text.is_some() => None,
        None if matches!(p.kind, Kind::MetricTabs | Kind::TabGroup) => None,
        None => bail!("{what}: needs a source"),
    };
    let value = expr(&p.value)?;
    let label = expr(&p.label)?;
    let group_by = expr(&p.group_by)?;
    let delta = expr(&p.delta)?;
    let rate = expr(&p.rate)?;
    let up = expr(&p.up)?;
    let down = expr(&p.down)?;
    let elapsed = expr(&p.elapsed)?;
    let stale_secs = p
        .stale
        .as_deref()
        .map(views::parse_duration)
        .transpose()
        .map_err(|e| e.context(what.clone()))?;
    let fmt = NumFmt {
        format: p.format.unwrap_or_default(),
        prefix: p.prefix.clone(),
        suffix: p.suffix.clone(),
    };
    let columns = p
        .columns
        .iter()
        .map(|c| {
            let (path, title, format, prefix, suffix, priority, meter, extras, cmp) = match c {
                ColumnSpec::Path(path) => (path, None, None, None, None, None, false, (None, false, false), (None, None)),
                ColumnSpec::Full {
                    path,
                    title,
                    format,
                    prefix,
                    suffix,
                    priority,
                    meter,
                    spark,
                    delta,
                    range,
                    group,
                    good,
                } => (
                    path,
                    title.clone(),
                    *format,
                    prefix.clone(),
                    suffix.clone(),
                    *priority,
                    meter.unwrap_or(false),
                    (spark.clone(), delta.unwrap_or(false), range.unwrap_or(false)),
                    (group.clone(), good.clone()),
                ),
            };
            let (group, good) = cmp;
            let good_down = match good.as_deref().map(str::trim) {
                None | Some("up") => false,
                Some("down") => true,
                Some(other) => bail!("{what}: a column's good is \"up\" or \"down\", not {other:?}"),
            };
            let (spark, delta, range) = extras;
            let spark = spark.as_deref().map(Expr::parse).transpose().map_err(|e| e.context(what.clone()))?;
            let e = Expr::parse(path).map_err(|e| e.context(what.clone()))?;
            let title = title.unwrap_or_else(|| match e.alts[0].steps.last() {
                Some(Step::Key(k)) => k.clone(),
                _ => path.clone(),
            });
            Ok(Column {
                expr: e,
                title,
                fmt: NumFmt {
                    format: format.unwrap_or(fmt.format),
                    prefix: prefix.or_else(|| fmt.prefix.clone()),
                    suffix: suffix.or_else(|| fmt.suffix.clone()),
                },
                priority,
                meter,
                spark,
                delta,
                range,
                group: group.map(|g| g.trim().to_string()).filter(|g| !g.is_empty()),
                good_down,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let max = match &p.max {
        None => None,
        Some(MaxSpec::Number(n)) => Some(Max::Number(*n)),
        // A countdown's whole span may be written as a duration: max = "25m".
        Some(MaxSpec::Path(s))
            if p.kind == Kind::Countdown && views::parse_duration(s).is_ok() =>
        {
            views::parse_duration(s).ok().map(|n| Max::Number(n as f64))
        }
        Some(MaxSpec::Path(s)) => Some(Max::Expr(
            Expr::parse(s).map_err(|e| e.context(what.clone()))?,
        )),
    };
    let chart = super::charts_model::compile(&what, p, &fmt)?;
    let blocks = super::blocks::compile(&what, p)?;

    let need = |ok: bool, msg: &str| {
        if ok {
            Ok(())
        } else {
            Err(anyhow::anyhow!("{what}: {msg}"))
        }
    };
    match p.kind {
        Kind::Kpi => need(value.is_some(), "a kpi needs value")?,
        Kind::Odometer => need(value.is_some(), "an odometer needs value")?,
        Kind::Gauge => need(
            value.is_some() && max.is_some(),
            "a gauge needs value and max",
        )?,
        Kind::Bar | Kind::Line | Kind::Sparkline | Kind::Pie => need(
            value.is_some() || group_by.is_some() || !p.series.is_empty(),
            "needs value (one bar or point per row) or group_by",
        )?,
        Kind::Table => need(!columns.is_empty(), "a table needs columns")?,
        Kind::List => need(label.is_some(), "a list needs label")?,
        Kind::Text => need(
            p.text.is_some() || value.is_some() || p.source.is_some(),
            "a text panel needs text, value or a source (its whole text)",
        )?,
        // Checked by charts_model::compile.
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
        | Kind::Flow => {}
        // Checked by charts2_model::compile.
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
        | Kind::Icicle => {}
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
        | Kind::Diff => {}
        Kind::Typewriter => need(
            p.text.is_some() || value.is_some() || p.source.is_some(),
            "a typewriter needs text, value or a source (its whole text)",
        )?,
        Kind::Steps => need(
            value.is_some() && label.is_some(),
            "steps need label (each step's name) and value (its state or 0-1 progress)",
        )?,
        Kind::Stepper => need(
            value.is_some() && label.is_some(),
            "a stepper needs label (each step's name) and value (its state or 0-1 progress)",
        )?,
        Kind::Transfer => need(
            up.is_some() && down.is_some(),
            "a transfer needs up and down",
        )?,
        Kind::Progress
        | Kind::Meter
        | Kind::Heartbeat
        | Kind::Status
        | Kind::Queue
        | Kind::Level
        | Kind::Tape
        | Kind::Marquee
        | Kind::Countdown
        | Kind::Toggle
        | Kind::Listening => need(value.is_some(), "needs value")?,
        // Checked by blocks::compile and blocks::link.
        Kind::MetricTabs | Kind::TabGroup => {}
        Kind::StatCard => need(value.is_some(), "a stat card needs value")?,
        Kind::TokenMeter | Kind::Changelog | Kind::Badges | Kind::A2ui => {}
        Kind::Tree => need(label.is_some(), "a tree needs label: a path such as files[].path, or a name with fields.parent")?,
        // Checked by motion2::compile.
        Kind::Orderbook | Kind::Notifications | Kind::Reasoning | Kind::Globe | Kind::Routes | Kind::Trades | Kind::Beam | Kind::Carousel | Kind::Orbit => {}
    }
    let cards = super::cards::compile(p).map_err(|e| e.context(what.clone()))?;
    let facets = super::cards::facets(p, &columns).map_err(|e| e.context(what.clone()))?;
    let collab = if p.kind.is_collab() {
        Some(super::collab::compile(p).map_err(|e| e.context(what.clone()))?)
    } else {
        None
    };
    if p.agg.is_some()
        && !matches!(
            p.kind,
            Kind::Kpi
                | Kind::StatCard
                | Kind::Odometer
                | Kind::Gauge
                | Kind::Bar
                | Kind::Line
                | Kind::Sparkline
                | Kind::Pie
                | Kind::Progress
                | Kind::Meter
                | Kind::Queue
                | Kind::Transfer
        )
        && !super::charts_model::takes_agg(p.kind)
        && !(p.kind == Kind::Table && p.group_by.is_some())
    {
        bail!(
            "{what}: agg works on kpi, stat_card, gauge, bar, line, sparkline, pie, progress, meter, queue and transfer panels, and on a table with group_by"
        );
    }

    let mut all: Vec<&Expr> = [&value, &label, &group_by].into_iter().flatten().collect();
    all.extend(columns.iter().map(|c| &c.expr));
    all.extend(chart.exprs());
    all.extend([&delta, &rate, &up, &down, &elapsed].into_iter().flatten());
    all.extend(blocks.exprs());
    if let Some(Max::Expr(e)) = &max {
        all.push(e);
    }
    let rows = all.first().and_then(|e| e.prefix());
    if let Some(e) = all.iter().find(|e| e.prefix() != rows) {
        bail!(
            "{what}: every path in a panel walks the same rows; {:?} does not match {:?}",
            e.src,
            all[0].src
        );
    }
    if (group_by.is_some()
        || matches!(
            p.kind,
            Kind::Table | Kind::List | Kind::Steps | Kind::Level | Kind::Tape | Kind::Stepper | Kind::Marquee | Kind::Tree
        ))
        && rows.is_none()
    {
        bail!("{what}: needs rows: put [] in the paths, e.g. issues[].status");
    }
    if super::charts_model::needs_rows(p.kind, &chart) && rows.is_none() {
        bail!("{what}: needs rows: put [] in the paths, e.g. prices[].close");
    }
    let color = p
        .color
        .as_deref()
        .map(parse_color)
        .transpose()
        .map_err(|e| e.context(what.clone()))?;
    let priority = p.priority.unwrap_or(2);
    if !(1..=3).contains(&priority) {
        bail!("{what}: priority is 1 (always shown), 2 (the default) or 3 (first to fold)");
    }
    let size = p.size.unwrap_or(match p.kind {
        Kind::Kpi | Kind::Odometer | Kind::Gauge => Size::Small,
        k if k.is_card() => super::cards::default_size(k),
        Kind::Sparkline | Kind::Pie => Size::Medium,
        Kind::Scorecard | Kind::Waffle | Kind::Image => Size::Medium,
        Kind::Agenda | Kind::Timeline | Kind::Uptime | Kind::Map | Kind::Flow => Size::Large,
        Kind::Orderbook | Kind::Notifications | Kind::Reasoning | Kind::Trades | Kind::Beam | Kind::Stepper | Kind::Carousel | Kind::Orbit => Size::Medium,
        Kind::Globe | Kind::Routes => Size::Large,
        k if k.is_charts2() => super::charts2_model::default_size(k),
        k if k.is_collab() => super::collab::default_size(k),
        Kind::Tape | Kind::Marquee => Size::Full,
        Kind::Steps | Kind::Level | Kind::Transfer => Size::Medium,
        Kind::Progress
        | Kind::Meter
        | Kind::Heartbeat
        | Kind::Status
        | Kind::Queue
        | Kind::Countdown
        | Kind::Toggle
        | Kind::Listening => {
            if rows.is_some() {
                Size::Medium
            } else {
                Size::Small
            }
        }
        _ => Size::Large,
    });
    let panel = Panel {
        id: p.id.clone(),
        title: p.title.clone(),
        source,
        kind: p.kind,
        value,
        label,
        group_by,
        agg: p.agg,
        columns,
        max,
        text: p.text.clone(),
        fmt,
        // Pies read largest slice first unless the spec says otherwise.
        sort: p.sort.or((p.kind == Kind::Pie).then_some(Sort::Desc)),
        limit: p.limit,
        size,
        height: p.height,
        color,
        priority,
        rows,
        chart,
        collab,
        motion2: super::motion2::compile(p).map_err(|e| e.context(what.clone()))?,
        warn: p.warn,
        bad: p.bad,
        stale_secs,
        delta,
        rate,
        up,
        down,
        elapsed,
        blocks,
        cards,
        facets,
        select: p.select.unwrap_or(false),
        key: p.key.as_deref().map(Expr::parse).transpose().map_err(|e| e.context(what.clone()))?,
    };
    if panel.blocks.range.is_some() && !super::model::takes_ranges(&panel) {
        bail!(
            "{what}: a {} panel cannot window its rows; ranges work on charts, tables and numbers whose rows sum to a total",
            p.kind.name()
        );
    }
    Ok(panel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_is_a_tree_only_boolean() {
        let spec = |kind, bars| format!(
            "title = \"Board\"\n[[source]]\nid = \"s\"\nfile = \"rows.json\"\n[[panel]]\nsource = \"s\"\ntitle = \"Rows\"\nkind = \"{kind}\"\nlabel = \"rows[].name\"\nvalue = \"rows[].value\"\nbars = {bars}\n",
        );
        assert!(Dashboard::parse(&spec("tree", "false")).is_ok());
        assert!(Dashboard::parse(&spec("tree", "\"false\"")).is_err());
        let Err(err) = Dashboard::parse(&spec("bar", "false")) else {
            panic!("a bar panel accepted the tree's bars option");
        };
        assert!(format!("{err:#}").contains("bars works on tree panels"), "{err:#}");
    }

    #[test]
    fn a_program_under_home_names_home_exactly_or_never_runs() {
        use std::os::unix::ffi::OsStringExt;
        let home = |b: &[u8]| Some(std::ffi::OsString::from_vec(b.to_vec()));
        assert_eq!(home_program("~/bin/x", home(b"/h/me")).unwrap(), "/h/me/bin/x");
        assert_eq!(home_program("/bin/x", None).unwrap(), "/bin/x");
        // Not UTF-8, or unset: refused, never made lossy or relative.
        let e = home_program("~/bin/x", home(b"/h/\xff")).unwrap_err().to_string();
        assert!(e.contains("not a UTF-8 path"), "{e}");
        assert!(home_program("~/bin/x", None).is_err());
    }

    pub const SAMPLE: &str = r##"
title = "Sales"
stale_after = "2h"

[[source]]
id = "stripe"
command = ["stripe-mcp"]
tool = "list_charges"
args = { limit = 50 }

[[source]]
id = "mail"
connector = "Gmail"
tool = "search_threads"
args = { query = "is:unread" }

[[panel]]
title = "Revenue"
source = "stripe"
kind = "kpi"
value = "data[].amount"
format = "money"

[[panel]]
id = "charges"
title = "Charges"
source = "stripe"
kind = "table"
columns = ["data[].customer.name", { path = "data[].amount", title = "Amount", format = "money" }]

[[panel]]
title = "Notes"
kind = "text"
text = "# Hello"

[[action]]
key = "e"
label = "Email receipt"
connector = "Gmail"
tool = "send_message"
panel = "charges"
args = { to = "{customer.email}", subject = "Receipt for {amount}" }
"##;

    #[test]
    fn parses_a_spec() {
        let d = Dashboard::parse(SAMPLE).unwrap();
        assert_eq!(d.stale_after_secs, 7200);
        assert!(
            matches!(&d.sources[1].fetch, Fetch::Tool { via: Via::Connector(c), .. } if c == "Gmail")
        );
        assert_eq!(d.panels[0].size, Size::Small);
        assert_eq!(d.panels[1].columns[0].title, "name");
        assert_eq!(d.panels[1].columns[1].fmt.format, Format::Money);
        assert_eq!(d.panels[1].rows.as_ref().unwrap().len(), 2);
        assert_eq!(d.panels[2].source, None);
        assert_eq!(d.actions[0].key, 'e');
        assert_eq!(d.actions[0].panel, Some(1));
        assert_eq!(d.actions[0].confirm, "Run Email receipt?");
    }

    #[test]
    fn chrome_parses_and_hover_is_minimal() {
        let d = Dashboard::parse(SAMPLE).unwrap();
        assert!(!d.chrome_given, "unsaid: the owner's settings decide");
        for (word, want) in [("always", Chrome::Always), ("minimal", Chrome::Minimal), ("hover", Chrome::Minimal), ("none", Chrome::None)] {
            let text = format!("chrome = \"{word}\"\n{SAMPLE}");
            let d = Dashboard::parse(&text).unwrap();
            assert_eq!((d.chrome, d.chrome_given), (want, true), "{word}");
        }
        assert!(Dashboard::parse(&format!("chrome = \"sometimes\"\n{SAMPLE}")).is_err());
    }

    #[test]
    fn lists_every_problem() {
        let bad = r#"
title = ""
stale_after = "3w"

[[source]]
id = "a"
connector = "Gmail"
tool = "send_message"

[[source]]
id = "b"
url = "https://user:pw@example.com/mcp"
tool = "list"

[[source]]
id = "c"
command = ["srv"]
tool = "list"

[[source]]
id = "d"
command = ["srv", "--api-key", "x"]
tool = "list"

[[panel]]
title = "Mixed"
source = "c"
kind = "table"
columns = ["a[].x", "b[].y"]

[[panel]]
title = "Nowhere"
source = "zzz"
kind = "kpi"
value = "x"

[[panel]]
title = "No rows"
source = "c"
kind = "bar"
group_by = "status"

[[action]]
key = "q"
label = "Quit?"
connector = "Gmail"
tool = "x"

[[action]]
key = "x"
label = "Needs a row"
connector = "Gmail"
tool = "create_draft"
args = { to = "{sender}" }

[[panel]]
title = "Loud"
kind = "text"
text = "hi"
priority = 4

[[action]]
key = "z"
label = "Zap"
connector = "Gmail"
tool = "x"
"#;
        let err = Dashboard::parse(bad).unwrap_err().to_string();
        for want in [
            "title is empty",
            "bad duration unit",
            "looks like a tool that writes",
            "credentials",
            "looks like it holds a secret",
            "walks the same rows",
            "no source \"zzz\"",
            "needs rows",
            "key 'q' is taken",
            "key 'z' is taken",
            "name the panel",
            "priority is 1 (always shown)",
        ] {
            assert!(err.contains(want), "missing {want:?} in:\n{err}");
        }
        assert!(
            Dashboard::parse("title = \"x\"\nbogus = 1")
                .unwrap_err()
                .to_string()
                .contains("bogus")
        );
    }

    #[test]
    fn pages_name_panels_by_id_or_title() {
        let spec = |pages: &str| {
            format!(
                r#"
title = "Pages"
[[source]]
id = "s"
file = "s.json"
[[panel]]
title = "One"
source = "s"
kind = "kpi"
value = "a"
[[panel]]
id = "two"
title = "Two"
source = "s"
kind = "kpi"
value = "b"
{pages}"#
            )
        };
        let d = Dashboard::parse(&spec(
            "[[page]]\ntitle = \"A\"\npanels = [\"One\", \"two\"]\n[[page]]\ntitle = \"B\"\npanels = [\"two\"]",
        ))
        .unwrap();
        assert_eq!(d.pages[0].panels, vec![0, 1]);
        assert_eq!(d.pages[1].panels, vec![1], "a panel may be on two pages");
        assert!(Dashboard::parse(&spec("")).unwrap().pages.is_empty());

        let err = |pages: &str| Dashboard::parse(&spec(pages)).unwrap_err().to_string();
        assert!(
            err("[[page]]\ntitle = \"A\"\npanels = [\"two\"]")
                .contains("panel \"One\" is on no page")
        );
        let e = err("[[page]]\ntitle = \"A\"\npanels = [\"One\", \"One\", \"Six\"]");
        assert!(e.contains("\"One\" is listed twice"), "{e}");
        let e = err("[[page]]\ntitle = \"\"\npanels = []");
        assert!(e.contains("give it a title"), "{e}");
        let e = err("[[page]]\ntitle = \"A\"\npanels = [\"Six\", \"One\", \"two\"]");
        assert!(e.contains("no panel with id or title \"Six\""), "{e}");
    }

    #[test]
    fn file_and_exec_sources_refresh_live() {
        let d = Dashboard::parse(
            r#"
title = "Local"
refresh_every = "5s"
[[source]]
id = "orders"
file = "~/data/orders.json"
[[source]]
id = "prs"
exec = ["gh", "pr", "list", "--json", "title"]
refresh_every = "1m"
[[source]]
id = "mail"
connector = "Gmail"
tool = "search_threads"
"#,
        )
        .unwrap();
        let home = std::env::var("HOME").unwrap();
        assert_eq!(
            d.sources[0].fetch,
            Fetch::File(PathBuf::from(home).join("data/orders.json"))
        );
        assert_eq!(d.sources[0].every, Some(5), "the dashboard's interval");
        assert_eq!(d.sources[1].every, Some(60), "a source's own wins");
        assert_eq!(
            d.sources[2].every,
            Some(CONNECTOR_FLOOR_SECS),
            "a connector never refreshes faster than the floor"
        );
        assert_eq!(
            d.sources[1].fetch.describe(),
            "exec gh pr list --json title"
        );

        let refused = |body: &str| {
            Dashboard::parse(&format!("title = \"x\"\n[[source]]\nid = \"s\"\n{body}"))
                .unwrap_err()
                .to_string()
        };
        assert!(refused("exec = [\"rm\", \"-rf\", \"x\"]").contains("only read"));
        assert!(refused("exec = [\"git\", \"-C\", \"repo\", \"push\"]").contains("\"push\""));
        assert!(refused("exec = [\"gh\", \"api\", \"--method=POST\", \"x\"]").contains("post"));
        assert!(refused("exec = [\"kubectl\", \"delete\", \"pod\"]").contains("only read"));
        assert!(refused("exec = []").contains("needs a program"));
        assert!(refused("exec = [\"curl\", \"--token\", \"x\"]").contains("secret"));
        assert!(refused("file = \"~/.env\"").contains("secret"));
        assert!(refused("file = \"a.json\"\ntool = \"list\"").contains("takes no"));
        assert!(refused("file = \"a.json\"\nexec = [\"ls\"]").contains("one of file or exec"));
        assert!(refused("command = [\"srv\"]").contains("give a tool"));
        assert!(refused("file = \"a.json\"\nrefresh_every = \"0s\"").contains("at least 1s"));
        assert!(
            refused("file = \"a.json\"\n[[action]]\nkey = \"x\"\nlabel = \"X\"\nsource = \"s\"\ntool = \"t\"")
                .contains("needs an MCP server")
        );
        assert_eq!(writer_word(&["git".into(), "log".into()]), None);
        assert_eq!(writer_word(&["/bin/cat".into(), "a.json".into()]), None);
    }

    #[test]
    fn fills_action_templates_from_the_row() {
        let row = json!({"customer": {"email": "ana@example.com"}, "amount": 12.5, "tags": ["x"]});
        let args = json!({"to": "{customer.email}", "subject": "Receipt for {amount}", "tags": "{tags}", "n": 3});
        let filled = fill(&args, Some(&row)).unwrap();
        assert_eq!(
            filled,
            json!({"to": "ana@example.com", "subject": "Receipt for 12.5", "tags": ["x"], "n": 3})
        );
        assert!(fill(&args, None).is_err(), "templates need a selected row");
        assert!(fill(&json!({"x": "{missing}"}), Some(&row)).is_err());
        assert_eq!(
            fill(&json!({"x": "plain"}), None).unwrap(),
            json!({"x": "plain"})
        );
    }
}
