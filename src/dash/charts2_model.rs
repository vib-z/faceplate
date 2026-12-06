//! The charts2 kinds: column chart, diverging bar, combo, waterfall, depth,
//! sankey, radial, share area, radar, range bar, bump, boxplot and icicle.
//! What each needs from a spec, and how a tool result becomes the data they
//! draw (ui/charts2.rs). Pure.
//!
//! Kinds that extend bar, area and grouped read paths like them (`label`,
//! `value`, `series`, `group_by`, `split_by`) and keep a `Matrix` or a
//! series, so legends, hiding a series and `--json` work as there. Kinds
//! whose rows are records (waterfall, depth, sankey, icicle) read them by
//! role, like timeline and flow: `items` names the rows and `fields` maps a
//! role to a path, with common key names as defaults.

use std::collections::{BTreeMap, HashMap};

use anyhow::{Result, bail};
use serde_json::{Value, json};

use super::charts_model::{self as cm, Chart, Matrix, Pick};
use super::mapping::{Expr, NumFmt, display, fmt_num, to_number};
use super::model::{PanelData, Point, series};
use super::spec::{ColumnSpec, Kind, Max, Panel, PanelSpec, Size, Sort};

impl Kind {
    /// The kinds this module evaluates and `ui::charts2` draws.
    pub fn is_charts2(self) -> bool {
        matches!(
            self,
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
                | Kind::Icicle
        )
    }
}

pub fn default_size(k: Kind) -> Size {
    match k {
        Kind::Radial | Kind::Radar | Kind::DivergingBar | Kind::Boxplot => Size::Medium,
        _ => Size::Large,
    }
}

/// Kinds that read `agg` (to merge rows that share a label).
pub fn takes_agg(k: Kind) -> bool {
    matches!(
        k,
        Kind::ColumnChart | Kind::DivergingBar | Kind::Combo | Kind::ShareArea | Kind::Radar | Kind::Bump | Kind::Radial
    )
}

/// Kinds whose paths must walk rows: one label per row.
pub fn needs_rows(k: Kind) -> bool {
    matches!(k, Kind::Combo | Kind::ShareArea | Kind::Bump | Kind::Radar)
}

/// Kinds that read whole rows by role, and each role's default paths.
fn roles(k: Kind) -> &'static [(&'static str, &'static str)] {
    match k {
        Kind::Waterfall => &[
            ("label", "name ?? label ?? step ?? title ?? category"),
            ("value", "value ?? amount ?? delta ?? change"),
            ("total", "total ?? is_total ?? subtotal ?? type ?? kind"),
        ],
        Kind::Depth => &[
            ("bids", "bids ?? buy ?? buys"),
            ("asks", "asks ?? sell ?? sells"),
            ("price", "price ?? px ?? p ?? [0]"),
            ("size", "size ?? qty ?? quantity ?? amount ?? volume ?? q ?? [1]"),
        ],
        Kind::Sankey => &[
            ("from", "source ?? from ?? src"),
            ("to", "target ?? to ?? dst ?? dest"),
            ("value", "value ?? count ?? amount ?? weight ?? flow"),
            ("nodes", "nodes"),
            ("name", "name ?? label ?? id"),
        ],
        Kind::Icicle => &[
            ("path", "path ?? file ?? key"),
            ("id", "id"),
            ("parent", "parent ?? parent_id ?? parentId"),
            ("label", "name ?? label ?? title"),
            ("value", "value ?? size ?? bytes ?? amount ?? count"),
        ],
        _ => &[],
    }
}

/// A radar's grid.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Grid {
    #[default]
    Polygon,
    Circle,
    None,
}

/// A charts2 panel's own options, compiled.
#[derive(Debug, Clone, Default)]
pub struct Config {
    pub stack: bool,
    pub shared: bool,
    pub grid: Grid,
    /// Depth: the x range, a percent either side of the mid.
    pub window: Option<f64>,
    /// Combo: each series' number format, the columns' first.
    pub fmts: Vec<NumFmt>,
    /// Range bar: the low, the high and a marker (`open`, else `close`).
    pub low: Option<Expr>,
    pub high: Option<Expr>,
    pub mark: Option<Expr>,
    /// Kinds read by role: the rows, and a path per role.
    pub items: Option<Expr>,
    pub fields: BTreeMap<&'static str, Expr>,
}

impl Config {
    /// Paths read per row, for the panel's same-rows check.
    pub fn exprs(&self) -> Vec<&Expr> {
        [&self.low, &self.high, &self.mark].into_iter().flatten().collect()
    }
}

/// Check the fields a charts2 kind reads, and compile its options.
pub fn compile(what: &str, p: &PanelSpec, chart: &Chart) -> Result<Config> {
    let k = p.kind;
    let name = k.name();
    let say = |msg: String| anyhow::anyhow!("{what}: {msg}");
    let expr = |s: &Option<String>| s.as_deref().map(Expr::parse).transpose().map_err(|e| e.context(what.to_string()));
    let has_rows = !chart.series.is_empty() || chart.split_by.is_some() || p.value.is_some() || p.group_by.is_some();

    // Fields each kind reads beyond the panel's own.
    let reads: &[&str] = match k {
        Kind::ColumnChart => &["series", "split_by", "stack"],
        Kind::DivergingBar => &[],
        Kind::Combo => &["series", "target"],
        Kind::ShareArea | Kind::Bump => &["series", "split_by"],
        Kind::Radar => &["series", "split_by", "max", "grid"],
        Kind::Radial => &["max"],
        Kind::RangeBar => &["low", "high", "open", "close", "bands", "shared"],
        Kind::Boxplot => &[],
        Kind::Waterfall | Kind::Sankey | Kind::Icicle => &["items", "fields"],
        Kind::Depth => &["items", "fields", "window"],
        _ => &[],
    };
    let given: [(&str, bool); 18] = [
        ("series", !p.series.is_empty()),
        ("split_by", p.split_by.is_some()),
        ("stack", p.stack.is_some()),
        ("target", p.target.is_some()),
        ("max", p.max.is_some()),
        ("grid", p.grid.is_some()),
        ("low", p.low.is_some()),
        ("high", p.high.is_some()),
        ("open", p.open.is_some()),
        ("close", p.close.is_some()),
        ("bands", !p.bands.is_empty()),
        ("shared", p.shared.is_some()),
        ("items", p.items.is_some()),
        ("fields", !p.fields.is_empty()),
        ("window", p.window.is_some()),
        ("bins", p.bins.is_some()),
        ("x and y", p.x.is_some() || p.y.is_some()),
        ("compare", p.compare.is_some() || p.dial.is_some() || p.src.is_some()),
    ];
    if let Some((field, _)) = given.iter().find(|(f, set)| *set && !reads.contains(f)) {
        bail!("{what}: a {name} panel does not read {field}");
    }

    let by_role = !roles(k).is_empty();
    if by_role {
        if let Some(f) = [("value", &p.value), ("label", &p.label), ("group_by", &p.group_by)]
            .into_iter()
            .find_map(|(n, v)| v.as_ref().map(|_| n))
        {
            bail!(
                "{what}: a {name} panel reads its rows by role, not {f}: use items = \"...\" for the rows and fields = {{ {} = \"...\" }} for a column whose name differs",
                roles(k).iter().map(|(r, _)| *r).collect::<Vec<_>>().join(" = \"...\", ")
            );
        }
        let known = roles(k);
        if let Some(bad) = p.fields.keys().find(|f| !known.iter().any(|(r, _)| r == f)) {
            let names: Vec<&str> = known.iter().map(|(r, _)| *r).collect();
            bail!("{what}: fields: {bad:?} is not a role of a {name} panel (roles: {})", names.join(", "));
        }
    }
    let need = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(say(msg.to_string())) };
    match k {
        Kind::ColumnChart | Kind::ShareArea | Kind::Bump | Kind::Radar => need(
            has_rows,
            "needs value (a number per row) or series = [paths], or group_by and split_by",
        )?,
        Kind::DivergingBar => need(p.value.is_some(), "a diverging bar needs value: a signed number per row")?,
        Kind::Combo => need(
            p.series.len() >= 2,
            "a combo needs series = [columns, line]: the first path draws columns on the left axis, the next a line on the right",
        )?,
        Kind::Radial => need(p.value.is_some(), "a radial needs value, and max (a number or a path per row) for the full ring")?,
        Kind::RangeBar => need(
            p.value.is_some() && p.low.is_some() && p.high.is_some(),
            "a range bar needs value, low and high (open or close marks the previous price)",
        )?,
        Kind::Boxplot => need(p.value.is_some(), "a boxplot needs value: the samples, with group_by or label for the groups")?,
        _ => {}
    }
    if chart.split_by.is_some() {
        need(p.group_by.is_some() || p.label.is_some(), "split_by needs group_by (or label) for the other axis")?;
        need(chart.series.is_empty(), "give series or split_by, not both")?;
    }
    if p.stack == Some(true) && chart.series.len() + usize::from(chart.split_by.is_some()) == 0 {
        bail!("{what}: stack needs several series: series = [paths], or split_by");
    }
    if let Some(w) = p.window
        && !(w > 0.0 && w <= 100.0)
    {
        bail!("{what}: window is a percent either side of the mid, above 0 and at most 100");
    }
    let grid = match p.grid.as_deref() {
        None | Some("polygon") => Grid::Polygon,
        Some("circle") => Grid::Circle,
        Some("none") => Grid::None,
        Some(other) => bail!("{what}: grid is \"polygon\", \"circle\" or \"none\", not {other:?}"),
    };
    let fmts = p
        .series
        .iter()
        .map(|c| match c {
            ColumnSpec::Path(_) => NumFmt { format: p.format.unwrap_or_default(), prefix: p.prefix.clone(), suffix: p.suffix.clone() },
            ColumnSpec::Full { format, prefix, suffix, .. } => NumFmt {
                format: format.or(p.format).unwrap_or_default(),
                prefix: prefix.clone().or_else(|| p.prefix.clone()),
                suffix: suffix.clone().or_else(|| p.suffix.clone()),
            },
        })
        .collect();
    let mut fields = BTreeMap::new();
    for (role, default) in roles(k) {
        let path = p.fields.get(*role).map_or(*default, String::as_str);
        fields.insert(*role, Expr::parse(path).map_err(|e| e.context(format!("{what}: fields.{role}")))?);
    }
    Ok(Config {
        stack: p.stack.unwrap_or(false),
        shared: p.shared.unwrap_or(false),
        grid,
        window: p.window,
        fmts,
        low: expr(&p.low)?,
        high: expr(&p.high)?,
        mark: match expr(&p.open)? {
            Some(e) => Some(e),
            None => expr(&p.close)?,
        },
        items: if by_role { expr(&p.items)? } else { None },
        fields,
    })
}

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

/// The charts2 kinds that need more than a series or a matrix.
#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    Combo(Combo),
    Waterfall(Waterfall),
    Depth(Book),
    Sankey(Sankey),
    Rings(Vec<Ring>),
    Ranges(Vec<Range>),
    Bump(Bump),
    Boxes(Vec<Box5>),
    Icicle(Tree),
}

/// Columns on the left axis (series 0) and lines on the right (the rest),
/// each series in its own number format.
#[derive(Debug, Clone, PartialEq)]
pub struct Combo {
    pub m: Matrix,
    pub fmts: Vec<NumFmt>,
    /// A threshold on the line axis.
    pub target: Option<f64>,
}

impl Combo {
    pub fn fmt(&self, s: usize) -> &NumFmt {
        static PLAIN: std::sync::OnceLock<NumFmt> = std::sync::OnceLock::new();
        self.fmts.get(s).unwrap_or_else(|| PLAIN.get_or_init(NumFmt::default))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub label: String,
    /// Where the bar floats: a step from the running total before it to the
    /// one after; a total from zero.
    pub from: f64,
    pub to: f64,
    /// The change the data gave: a step's own value, a total's level.
    pub change: f64,
    pub total: bool,
    /// An end total the data did not give, added so the bridge closes.
    pub computed: bool,
    pub row: Value,
}

impl Step {
    pub fn delta(&self) -> f64 {
        self.change
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Waterfall {
    pub steps: Vec<Step>,
    /// A total the steps before it do not add up to: (step, sum, stated).
    pub mismatch: Option<(usize, f64, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    pub price: f64,
    pub size: f64,
    /// Size at this price and every better one.
    pub cum: f64,
    pub row: Value,
}

/// An order book: bids best (highest) first, asks best (lowest) first.
#[derive(Debug, Clone, PartialEq)]
pub struct Book {
    pub bids: Vec<Level>,
    pub asks: Vec<Level>,
    pub window: Option<f64>,
}

impl Book {
    pub fn mid(&self) -> Option<f64> {
        match (self.bids.first(), self.asks.first()) {
            (Some(b), Some(a)) => Some((b.price + a.price) / 2.0),
            (Some(b), None) => Some(b.price),
            (None, Some(a)) => Some(a.price),
            _ => None,
        }
    }

    /// Ask minus bid; negative when the book is crossed.
    pub fn spread(&self) -> Option<f64> {
        Some(self.asks.first()?.price - self.bids.first()?.price)
    }

    /// Half the window's width in price: `window` percent of the mid, or
    /// out to the farthest level. The one window every view and the JSON use.
    pub fn half(&self) -> Option<f64> {
        let mid = self.mid()?;
        let far = self.bids.last().map_or(0.0, |l| mid - l.price).max(self.asks.last().map_or(0.0, |l| l.price - mid));
        let half = match self.window {
            Some(w) => mid.abs() * w / 100.0,
            None => far,
        };
        (half > 0.0 && half.is_finite()).then_some(half)
    }

    /// Size on each side within the window; the whole book without one.
    pub fn within(&self) -> (f64, f64) {
        let (Some(mid), Some(half)) = (self.mid(), self.half()) else {
            return (self.bid_total(), self.ask_total());
        };
        let bids = self.bids.iter().filter(|l| l.price >= mid - half).map(|l| l.size).sum();
        let asks = self.asks.iter().filter(|l| l.price <= mid + half).map(|l| l.size).sum();
        (bids, asks)
    }

    /// The window leaves some of the book out.
    pub fn windowed(&self) -> bool {
        self.within() != (self.bid_total(), self.ask_total())
    }

    /// Size on the whole bid side.
    pub fn bid_total(&self) -> f64 {
        self.bids.last().map_or(0.0, |l| l.cum)
    }

    pub fn ask_total(&self) -> f64 {
        self.asks.last().map_or(0.0, |l| l.cum)
    }

    /// Item `i`: bids first, then asks.
    pub fn level(&self, i: usize) -> Option<(bool, &Level)> {
        match self.bids.get(i) {
            Some(l) => Some((true, l)),
            None => self.asks.get(i - self.bids.len()).map(|l| (false, l)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub name: String,
    /// Its position in the data's `nodes` when links name it by index, so
    /// two nodes with one name stay two; None when links name it by name.
    pub index: Option<usize>,
    pub stage: usize,
    pub inflow: f64,
    pub outflow: f64,
    /// A node flows both in and out, and sends out other than it takes in.
    pub unbalanced: bool,
}

impl Node {
    /// Who the node is: its index when it has one, else its name.
    pub fn id(&self) -> Value {
        self.index.map_or_else(|| json!(self.name), |k| json!(k))
    }

    /// The same node as `other`, in another fetch.
    pub fn same(&self, other: &Node) -> bool {
        self.index == other.index && (self.index.is_some() || self.name == other.name)
    }

    pub fn value(&self) -> f64 {
        self.inflow.max(self.outflow)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub from: usize,
    pub to: usize,
    pub value: f64,
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sankey {
    pub nodes: Vec<Node>,
    /// In the data's order; loops and links back to an earlier stage are left out.
    pub links: Vec<Link>,
    /// Links left out because they close a loop.
    pub cut: usize,
}

impl Sankey {
    pub fn stages(&self) -> usize {
        self.nodes.iter().map(|n| n.stage + 1).max().unwrap_or(0)
    }

    /// What enters the flow: the first stage's throughput.
    pub fn inflow(&self) -> f64 {
        self.nodes.iter().filter(|n| n.stage == 0).map(Node::value).sum()
    }

    /// "Google → Signup 1,240 · 31% of Google".
    pub fn link_words(&self, k: usize, fmt: &NumFmt) -> Option<String> {
        let l = self.links.get(k)?;
        let (a, b) = (&self.nodes[l.from], &self.nodes[l.to]);
        Some(format!("{} → {} {} · {} of {}", a.name, b.name, fmt_num(l.value, fmt), cm::share_text(l.value, a.outflow), a.name))
    }

    /// "Signup · in 7.9k from 2 flows · out 7.1k to Free": what a node takes
    /// in and sends out, naming the other end when there is one.
    pub fn node_words(&self, n: usize, fmt: &NumFmt) -> Option<String> {
        let x = self.nodes.get(n)?;
        let ends = |other: Vec<usize>| match other.as_slice() {
            [one] => self.nodes[*one].name.clone(),
            many => format!("{} flows", many.len()),
        };
        let ins: Vec<usize> = self.links.iter().filter(|l| l.to == n).map(|l| l.from).collect();
        let outs: Vec<usize> = self.links.iter().filter(|l| l.from == n).map(|l| l.to).collect();
        let mut parts = vec![x.name.clone()];
        if !ins.is_empty() {
            parts.push(format!("in {} from {}", fmt_num(x.inflow, fmt), ends(ins)));
        }
        if !outs.is_empty() {
            parts.push(format!("out {} to {}", fmt_num(x.outflow, fmt), ends(outs)));
        }
        Some(parts.join(" · "))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    pub label: String,
    pub value: f64,
    pub max: f64,
    pub row: Value,
}

impl Ring {
    /// The share of the ring filled, 0 to 1 (a value past its max fills it).
    /// How far round the ring fills: the ratio, stopped at full. Geometry only.
    pub fn frac(&self) -> f64 {
        self.ratio().clamp(0.0, 1.0)
    }

    /// The value against its max, uncapped: what the text and the alarms read.
    pub fn ratio(&self) -> f64 {
        if self.max > 0.0 && self.value.is_finite() { self.value / self.max } else { 0.0 }
    }

    /// The percent, cut rather than rounded up: 99.6% of the way says 99%.
    pub fn pct(&self) -> String {
        pct_cut(self.value, self.max)
    }
}

/// `v` of `max` as a whole percent, cut: never 100% short of the max, and
/// `<1%` for a part above nothing. "—" without a max.
pub fn pct_cut(v: f64, max: f64) -> String {
    if !(max > 0.0) || !v.is_finite() {
        return "—".into();
    }
    match v / max * 100.0 {
        // 1e308 of 1e-308 is a percent past what a number holds: no
        // number for it, and the value and max stay as given.
        p if !p.is_finite() => "out of range".into(),
        p if p <= 0.0 => format!("{:.0}%", p.ceil()),
        p if p < 1.0 => "<1%".into(),
        // Short of the max is never 100%, however close.
        p if v < max => format!("{:.0}%", (p + 1e-9).floor().min(99.0)),
        p => format!("{:.0}%", (p + 1e-9).floor()),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Range {
    pub label: String,
    pub value: f64,
    pub low: f64,
    pub high: f64,
    /// The previous close or the open, when given.
    pub mark: Option<f64>,
    pub row: Value,
}

impl Range {
    /// Where the value sits from low (0) to high (1); past either end is
    /// outside 0..1.
    pub fn at(&self) -> f64 {
        if self.high > self.low { along(self.value, self.low, self.high) } else { 0.5 }
    }

    /// "61% of range", "above range", "below range".
    pub fn place(&self) -> String {
        match self.at() {
            a if a > 1.0 => "above range".into(),
            a if a < 0.0 => "below range".into(),
            _ if self.high <= self.low => "flat range".into(),
            a => format!("{}% of range", ((a * 100.0) + 1e-9).floor()),
        }
    }
}

/// Where `v` sits from `a` (0) to `b` (1). Each is first taken against the
/// largest of the three, so a span such as -1e308 to 1e308, too wide to
/// subtract, still places its middle at a half.
pub fn along(v: f64, a: f64, b: f64) -> f64 {
    let s = v.abs().max(a.abs()).max(b.abs());
    let s = if s > 0.0 && s.is_finite() { s } else { 1.0 };
    let (v, a, b) = (v / s, a / s, b / s);
    if b > a { (v - a) / (b - a) } else { 0.5 }
}

/// Items ranked per period: rank 1 is the highest value, or the lowest with
/// `sort = "asc"` (for data that are already positions).
#[derive(Debug, Clone, PartialEq)]
pub struct Bump {
    pub m: Matrix,
    /// `ranks[period][item]`, from 1; None where the item has no value.
    pub ranks: Vec<Vec<Option<usize>>>,
}

impl Bump {
    /// The item's rank in its last period with one, and that period.
    pub fn last(&self, s: usize) -> Option<(usize, usize)> {
        (0..self.ranks.len()).rev().find_map(|l| self.ranks[l][s].map(|r| (l, r)))
    }

    /// The rank before its last change: (rank before, rank after, period).
    pub fn last_move(&self, s: usize) -> Option<(usize, usize, usize)> {
        let seen: Vec<(usize, usize)> = (0..self.ranks.len()).filter_map(|l| self.ranks[l][s].map(|r| (l, r))).collect();
        seen.windows(2).rev().find(|w| w[0].1 != w[1].1).map(|w| (w[0].1, w[1].1, w[1].0))
    }

    /// Items as they stand now: those ranked in the latest period, by that
    /// rank; then those it left out, by when they last ranked, latest first,
    /// and their rank then.
    pub fn standing(&self) -> Vec<usize> {
        let mut s: Vec<usize> = (0..self.m.series.len()).filter(|&s| self.last(s).is_some()).collect();
        s.sort_by_key(|&s| self.last(s).map_or((std::cmp::Reverse(0), usize::MAX), |(l, r)| (std::cmp::Reverse(l), r)));
        s
    }

    /// The item ranks in the latest period: its standing is current.
    pub fn current(&self, s: usize) -> bool {
        self.ranks.last().is_some_and(|r| r[s].is_some())
    }
}

/// One group's spread, every number a value from the sample (nearest rank).
#[derive(Debug, Clone, PartialEq)]
pub struct Box5 {
    pub label: String,
    pub n: usize,
    pub min: f64,
    pub q1: f64,
    pub median: f64,
    pub q3: f64,
    pub max: f64,
    /// The furthest values within 1.5 IQR of the box.
    pub lo: f64,
    pub hi: f64,
    pub mean: f64,
    pub outliers: Vec<f64>,
    pub rows: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TNode {
    pub name: String,
    /// Who the node is, unique in the tree: its path, or its id (or row)
    /// when rows hang by parent. Two tiles with one name keep two keys.
    pub key: String,
    pub parent: Option<usize>,
    pub depth: usize,
    pub value: f64,
    pub children: Vec<usize>,
    pub row: Value,
}

/// A hierarchy: node 0 is the root ("all"); items are in breadth-first
/// order, a depth's tiles left to right, so arrows move across a row.
#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    pub nodes: Vec<TNode>,
    pub order: Vec<usize>,
}

impl Tree {
    /// "all › eng › infra".
    pub fn path(&self, n: usize) -> String {
        let mut names = vec![];
        let mut at = Some(n);
        while let Some(k) = at {
            names.push(self.nodes[k].name.as_str());
            at = self.nodes[k].parent;
        }
        names.reverse();
        names.join(" › ")
    }

    pub fn depth(&self) -> usize {
        self.nodes.iter().map(|n| n.depth).max().unwrap_or(0)
    }

    /// The share of its parent, and of the root.
    pub fn shares(&self, n: usize) -> (String, String) {
        let t = &self.nodes[n];
        let parent = t.parent.map_or(t.value, |p| self.nodes[p].value);
        (cm::share_text(t.value, parent), cm::share_text(t.value, self.nodes[0].value))
    }
}

impl Data {
    pub fn len(&self) -> usize {
        match self {
            Data::Combo(c) => c.m.labels.len(),
            Data::Waterfall(w) => w.steps.len(),
            Data::Depth(b) => b.bids.len() + b.asks.len(),
            // The flows, then the nodes: each can be picked.
            Data::Sankey(s) => s.links.len() + s.nodes.len(),
            Data::Rings(r) => r.len(),
            Data::Ranges(r) => r.len(),
            // No periods, nothing ranked.
            Data::Bump(b) if b.m.labels.is_empty() => 0,
            Data::Icicle(t) if t.nodes.len() == 1 => 0,
            Data::Bump(b) => b.m.series.len(),
            Data::Boxes(b) => b.len(),
            Data::Icicle(t) => t.order.len(),
        }
    }

    pub fn row(&self, i: usize) -> Option<Value> {
        match self {
            Data::Combo(c) => c.m.rows.get(i).map(|rs| match rs.as_slice() {
                [one] => one.clone(),
                many => json!({"key": c.m.labels[i], "count": many.len()}),
            }),
            Data::Waterfall(w) => w.steps.get(i).map(|s| s.row.clone()),
            Data::Depth(b) => b.level(i).map(|(_, l)| l.row.clone()),
            Data::Sankey(s) => s.links.get(i).map(|l| l.row.clone()),
            Data::Rings(r) => r.get(i).map(|x| x.row.clone()),
            Data::Ranges(r) => r.get(i).map(|x| x.row.clone()),
            Data::Bump(b) => b.m.series.get(i).map(|name| {
                json!({"name": name, "ranks": b.ranks.iter().map(|r| r[i]).collect::<Vec<_>>(), "periods": b.m.labels})
            }),
            Data::Boxes(b) => b.get(i).map(|x| json!({"group": x.label, "n": x.n, "p25": x.q1, "p50": x.median, "p75": x.q3, "min": x.min, "max": x.max})),
            Data::Icicle(t) => t.order.get(i).map(|&n| t.nodes[n].row.clone()),
        }
    }

    /// The item and its exact numbers, for the caption and the inspector.
    pub fn caption(&self, i: usize, fmt: &NumFmt) -> Option<String> {
        let n = |v: f64| fmt_num(v, fmt);
        match self {
            Data::Combo(c) => {
                let l = i.min(c.m.labels.len().checked_sub(1)?);
                let mut parts = vec![c.m.labels[l].clone()];
                for (s, name) in c.m.series.iter().enumerate() {
                    parts.push(format!("{name} {}", c.m.values[l][s].map_or("—".into(), |v| fmt_num(v, c.fmt(s)))));
                }
                Some(parts.join(" · "))
            }
            Data::Waterfall(w) => {
                let s = w.steps.get(i)?;
                Some(if s.total {
                    format!("{} {}{}", s.label, n(s.to), if s.computed { " (the steps' sum)" } else { "" })
                } else {
                    format!("{} {} · running {}", signed(s.delta(), fmt), s.label, n(s.to))
                })
            }
            Data::Depth(b) => {
                let (bid, l) = b.level(i)?;
                let side = if bid { "bid" } else { "ask" };
                let away = b.mid().map(|m| format!(" · {} from mid", n((l.price - m).abs()))).unwrap_or_default();
                Some(format!("{side} {} · size {} · {} to here {}{away}", n(l.price), plain(l.size), if bid { "bids" } else { "asks" }, plain(l.cum)))
            }
            Data::Sankey(s) => s.link_words(i, fmt).or_else(|| s.node_words(i.checked_sub(s.links.len())?, fmt)),
            Data::Rings(r) => r.get(i).map(|x| format!("{} {} / {} · {}", x.label, n(x.value), n(x.max), x.pct())),
            Data::Ranges(r) => r.get(i).map(|x| {
                let mark = x.mark.map(|m| format!(" · prev {}", n(m))).unwrap_or_default();
                format!("{} {} · {} · low {} · high {}{mark}", x.label, n(x.value), x.place(), n(x.low), n(x.high))
            }),
            Data::Bump(b) => {
                let name = b.m.series.get(i)?;
                let (l, r) = b.last(i)?;
                let latest = b.m.labels.last()?;
                Some(match b.last_move(i) {
                    _ if !b.current(i) => format!("{name} · #{r} in {}, none in {latest} · {} {}", b.m.labels[l], b.m.labels[l], n(b.m.get(l, i))),
                    Some((from, to, at)) => format!("{name} · #{from} → #{to} in {} · {} {}", b.m.labels[at], b.m.labels[l], n(b.m.get(l, i))),
                    None => format!("{name} · #{r} throughout · {} {}", b.m.labels[l], n(b.m.get(l, i))),
                })
            }
            Data::Boxes(b) => b.get(i).map(|x| {
                format!(
                    "{} · n {} · p50 {} · IQR {}–{} · whiskers {}–{} · mean {} · {}",
                    x.label,
                    x.n,
                    n(x.median),
                    n(x.q1),
                    n(x.q3),
                    n(x.lo),
                    n(x.hi),
                    n(x.mean),
                    outliers(x.outliers.len())
                )
            }),
            Data::Icicle(t) => t.order.get(i).map(|&k| {
                let (of_parent, of_all) = t.shares(k);
                let node = &t.nodes[k];
                match node.parent {
                    Some(p) if p != 0 => format!("{} · {} · {of_parent} of {} · {of_all} of all", t.path(k), n(node.value), t.nodes[p].name),
                    Some(_) => format!("{} · {} · {of_all} of all", t.path(k), n(node.value)),
                    None => format!("{} · {}", node.name, n(node.value)),
                }
            }),
        }
    }

    pub fn json(&self, fmt: &NumFmt) -> Value {
        let text: Vec<String> = (0..self.len()).filter_map(|i| self.caption(i, fmt)).collect();
        let mut v = match self {
            Data::Combo(c) => json!({
                "labels": c.m.labels,
                "series": c.m.series.iter().enumerate().map(|(s, name)| json!({
                    "name": name,
                    "axis": if s == 0 { "left" } else { "right" },
                    "drawn": if s == 0 { "columns" } else { "line" },
                    "values": (0..c.m.labels.len()).map(|l| c.m.values[l][s]).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                "target": c.target,
            }),
            Data::Waterfall(w) => {
                let said = |k: usize, sum, stated| {
                    let (a, b) = apart(sum, stated, fmt);
                    format!("the steps add up to {a}, {} says {b}", w.steps[k].label)
                };
                json!({
                "steps": w.steps.iter().map(|s| json!({
                    "label": s.label, "total": s.total, "computed": s.computed,
                    "delta": if s.total { Value::Null } else { json!(s.delta()) },
                    "from": s.from, "to": s.to,
                })).collect::<Vec<_>>(),
                "start": w.steps.first().map(|s| s.to - if s.total { 0.0 } else { s.delta() }),
                "end": w.steps.last().map(|s| s.to),
                "mismatch": w.mismatch.map(|(k, sum, stated)| json!({"step": w.steps[k].label, "sum": sum, "stated": stated, "text": said(k, sum, stated)})),
                })
            }
            Data::Depth(b) => json!({
                "mid": b.mid(), "spread": b.spread(),
                "spread_bp": b.spread().zip(b.mid()).map(|(s, m)| s / m * 1e4),
                "bids_total": b.bid_total(), "asks_total": b.ask_total(),
                "window": b.window, "bids_within": b.within().0, "asks_within": b.within().1,
                "bids": b.bids.iter().map(|l| json!({"price": l.price, "size": l.size, "cum": l.cum})).collect::<Vec<_>>(),
                "asks": b.asks.iter().map(|l| json!({"price": l.price, "size": l.size, "cum": l.cum})).collect::<Vec<_>>(),
            }),
            Data::Sankey(s) => json!({
                "nodes": s.nodes.iter().map(|x| json!({"id": x.id(), "name": x.name, "stage": x.stage, "in": x.inflow, "out": x.outflow, "unbalanced": x.unbalanced})).collect::<Vec<_>>(),
                "links": s.links.iter().map(|l| json!({"from": s.nodes[l.from].id(), "to": s.nodes[l.to].id(), "value": l.value})).collect::<Vec<_>>(),
                "left_out": s.cut,
            }),
            Data::Rings(r) => json!({"rings": r.iter().map(|x| json!({
                "label": x.label, "value": x.value, "max": x.max, "share": x.frac(), "pct": x.pct(),
            })).collect::<Vec<_>>()}),
            Data::Ranges(r) => json!({"rows": r.iter().map(|x| json!({
                "label": x.label, "value": x.value, "low": x.low, "high": x.high, "mark": x.mark, "at": x.at(), "place": x.place(),
            })).collect::<Vec<_>>()}),
            Data::Bump(b) => json!({
                "periods": b.m.labels,
                "items": b.m.series.iter().enumerate().map(|(s, name)| json!({
                    "name": name,
                    "ranks": b.ranks.iter().map(|r| r[s]).collect::<Vec<_>>(),
                    "values": (0..b.m.labels.len()).map(|l| b.m.values[l][s]).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            }),
            Data::Boxes(b) => json!({"groups": b.iter().map(|x| json!({
                "label": x.label, "n": x.n, "min": x.min, "p25": x.q1, "p50": x.median, "p75": x.q3, "max": x.max,
                "whisker_low": x.lo, "whisker_high": x.hi, "mean": x.mean, "outliers": x.outliers,
            })).collect::<Vec<_>>()}),
            Data::Icicle(t) => json!({"nodes": t.order.iter().map(|&k| json!({
                "path": t.path(k), "depth": t.nodes[k].depth, "value": t.nodes[k].value, "share_of_all": t.shares(k).1,
            })).collect::<Vec<_>>(), "total": t.nodes[0].value}),
        };
        v["text"] = json!(text);
        v
    }

    /// One line for `dash check`.
    pub fn summary(&self, fmt: &NumFmt) -> String {
        let n = |v: f64| fmt_num(v, fmt);
        match self {
            Data::Combo(c) => format!("shows {} over {} labels", c.m.series.join(" and "), c.m.labels.len()),
            Data::Waterfall(w) => match (w.steps.first(), w.steps.last()) {
                (Some(a), Some(b)) => format!("bridges {} to {} in {} steps", n(if a.total { a.to } else { a.from }), n(b.to), w.steps.len()),
                _ => "shows no steps".into(),
            },
            Data::Depth(b) => format!("shows {} bids and {} asks around {}", b.bids.len(), b.asks.len(), b.mid().map_or("—".into(), n)),
            Data::Sankey(s) => format!("shows {} flows between {} nodes in {} stages", s.links.len(), s.nodes.len(), s.stages()),
            Data::Rings(r) => r.iter().map(|x| format!("{} {}", x.label, x.pct())).collect::<Vec<_>>().join(", "),
            Data::Ranges(r) => r.iter().map(|x| format!("{} {}", x.label, x.place())).collect::<Vec<_>>().join(", "),
            Data::Bump(b) => format!("ranks {} items over {} periods", b.m.series.len(), b.m.labels.len()),
            Data::Boxes(b) => b.iter().map(|x| format!("{} p50 {}", x.label, n(x.median))).collect::<Vec<_>>().join(", "),
            Data::Icicle(t) => format!("shows {} nodes {} deep, {} in all", t.nodes.len() - 1, t.depth(), n(t.nodes[0].value)),
        }
    }
}

/// "+12.1k" or "−3.9k": a sign on both sides of zero, the true minus.
pub fn signed(v: f64, fmt: &NumFmt) -> String {
    let body = fmt_num(v.abs(), fmt);
    if v > 0.0 && body.chars().any(|c| c.is_ascii_digit() && c != '0') {
        format!("+{body}")
    } else if v < 0.0 && body.chars().any(|c| c.is_ascii_digit() && c != '0') {
        format!("−{body}")
    } else {
        body
    }
}

fn plain(v: f64) -> String {
    fmt_num(v, &NumFmt::default())
}

fn outliers(n: usize) -> String {
    match n {
        0 => "no outliers".into(),
        1 => "1 outlier".into(),
        n => format!("{n} outliers"),
    }
}

// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

/// Evaluate a charts2 kind against the panel's rows (`root` is the whole result).
pub fn evaluate(panel: &Panel, root: &Value, rows: &[&Value], skip: usize) -> Result<PanelData, String> {
    let Some(cfg) = panel.chart.c2.as_ref() else {
        return Err(format!("{} is not compiled", panel.kind.name()));
    };
    let name = panel.kind.name();
    let n = |v: f64| fmt_num(v, &panel.fmt);
    // The matrix as bar and area read it, without the spec's sort when the
    // kind uses sort for something else.
    let matrix = |pick: Pick| {
        if panel.kind == Kind::Bump {
            let mut p = panel.clone();
            p.sort = None;
            cm::matrix(&p, rows, skip, pick)
        } else {
            cm::matrix(panel, rows, skip, pick)
        }
    };
    let finite = |m: &Matrix| -> Result<(), String> {
        for (l, row) in m.values.iter().enumerate() {
            if let Some((s, v)) = row.iter().enumerate().find_map(|(s, v)| v.filter(|v| !v.is_finite()).map(|v| (s, v))) {
                return Err(format!("{} at {} is {v}, not a number a chart can draw", m.series[s], m.labels[l]));
            }
        }
        unreadable(panel, m, skip)
    };
    let no_negatives = |m: &Matrix, why: &str| -> Result<(), String> {
        for (l, row) in m.values.iter().enumerate() {
            if let Some((s, v)) = row.iter().enumerate().find_map(|(s, v)| v.filter(|v| *v < 0.0).map(|v| (s, v))) {
                return Err(format!("a {name} {why}, so none can be negative: {} is {} at {}", m.series[s], n(v), m.labels[l]));
            }
        }
        Ok(())
    };
    Ok(match panel.kind {
        Kind::ColumnChart => {
            let mut m = matrix(Pick::Label);
            finite(&m)?;
            if cfg.stack {
                no_negatives(&m, "with stack = true adds its parts")?;
            }
            if panel.sort.is_none() {
                time_order(&mut m);
            }
            PanelData::Matrix(m)
        }
        Kind::ShareArea => {
            let mut m = matrix(Pick::Label);
            finite(&m)?;
            no_negatives(&m, "shows each part's share of the whole")?;
            if panel.sort.is_none() {
                time_order(&mut m);
            }
            PanelData::Matrix(m)
        }
        Kind::Radar => {
            let m = matrix(Pick::Label);
            finite(&m)?;
            no_negatives(&m, "measures from its centre")?;
            PanelData::Matrix(m)
        }
        Kind::Combo => {
            let mut m = matrix(Pick::Label);
            finite(&m)?;
            if panel.sort.is_none() {
                time_order(&mut m);
            }
            let target = match &panel.chart.target {
                Some(Max::Number(t)) => Some(*t),
                Some(Max::Expr(e)) => to_number(&e.at(root, 0)).or_else(|| rows.first().and_then(|r| to_number(&e.at(r, skip)))),
                None => None,
            };
            PanelData::Charts2(Data::Combo(Combo { m, fmts: cfg.fmts.clone(), target }))
        }
        Kind::Bump => {
            let mut m = matrix(Pick::Series);
            finite(&m)?;
            time_order(&mut m);
            let exact = rankable(panel, &mut m, skip)?;
            let asc = panel.sort == Some(Sort::Asc);
            let ranks = (0..m.labels.len())
                .map(|l| {
                    let mut have: Vec<usize> = (0..m.series.len()).filter(|&s| m.values[l][s].is_some()).collect();
                    // By the exact totals when every cell has one, so 0.3 ties 0.1 + 0.2.
                    let whole = have.iter().all(|&s| exact[l][s].is_some());
                    let ord = |a: usize, b: usize| match exact[l][a].zip(exact[l][b]).and_then(|(x, y)| aligned(x, y)).filter(|_| whole) {
                        Some((x, y, _)) => x.cmp(&y),
                        // Adding 0 makes -0 a plain 0, so the two tie.
                        None => (m.get(l, a) + 0.0).total_cmp(&(m.get(l, b) + 0.0)),
                    };
                    have.sort_by(|&a, &b| if asc { ord(a, b) } else { ord(b, a) });
                    // Equal totals tie: exactly, or within a billionth where a
                    // float had to stand in (an average, 1e-1 as text). A tie
                    // keeps the source order.
                    let tie = |a: usize, b: usize| {
                        let (x, y) = (m.get(l, a), m.get(l, b));
                        if whole { ord(a, b).is_eq() } else { (x - y).abs() <= 1e-9 * x.abs().max(y.abs()) }
                    };
                    let mut k = 0;
                    while k < have.len() {
                        let end = (k + 1..have.len()).find(|&e| !tie(have[k], have[e])).unwrap_or(have.len());
                        have[k..end].sort_unstable();
                        k = end;
                    }
                    let mut r = vec![None; m.series.len()];
                    for (k, s) in have.into_iter().enumerate() {
                        r[s] = Some(k + 1);
                    }
                    r
                })
                .collect();
            PanelData::Charts2(Data::Bump(Bump { m, ranks }))
        }
        Kind::DivergingBar => {
            let mut pts = series(panel, rows, skip);
            if let Some(p) = pts.iter().find(|p| !p.value.is_finite()) {
                return Err(format!("{} is {}, not a number a bar can draw", p.label, p.value));
            }
            if panel.sort.is_none() {
                pts.sort_by(|a, b| b.value.total_cmp(&a.value));
            }
            if let Some(l) = panel.limit {
                pts.truncate(l);
            }
            PanelData::Series(pts)
        }
        Kind::Radial => PanelData::Charts2(Data::Rings(rings(panel, root, rows, skip)?)),
        Kind::RangeBar => PanelData::Charts2(Data::Ranges(ranges(panel, cfg, rows, skip)?)),
        Kind::Boxplot => PanelData::Charts2(Data::Boxes(boxes(panel, rows, skip)?)),
        Kind::Waterfall => PanelData::Charts2(Data::Waterfall(waterfall(cfg, root, &panel.fmt)?)),
        Kind::Depth => PanelData::Charts2(Data::Depth(book(cfg, root)?)),
        Kind::Sankey => PanelData::Charts2(Data::Sankey(sankey(cfg, root)?)),
        Kind::Icicle => PanelData::Charts2(Data::Icicle(tree(cfg, root)?)),
        other => return Err(format!("{} is not a charts2 kind", other.name())),
    })
}

/// Labels that are all clock times read left to right in time, whatever
/// order the feed sent them in (newest-first feeds, offsets).
fn time_order(m: &mut Matrix) {
    let times: Option<Vec<f64>> = m
        .labels
        .iter()
        .map(|l| super::plots::instant(&Value::String(l.clone())).filter(|t| t.1).map(|t| t.0))
        .collect();
    let Some(times) = times else { return };
    let mut order: Vec<usize> = (0..m.labels.len()).collect();
    order.sort_by(|a, b| times[*a].total_cmp(&times[*b]));
    if order.iter().enumerate().all(|(k, o)| k == *o) {
        return;
    }
    m.labels = order.iter().map(|&k| m.labels[k].clone()).collect();
    m.values = order.iter().map(|&k| m.values[k].clone()).collect();
    m.counts = order.iter().map(|&k| m.counts[k].clone()).collect();
    m.rows = order.iter().map(|&k| m.rows[k].clone()).collect();
}

/// The rows a role-read kind draws: `items`, else the first list in the
/// result (or the result itself, for a depth's book).
fn items(cfg: &Config, root: &Value, first_list: bool) -> Value {
    if let Some(e) = &cfg.items {
        return e.at(root, 0);
    }
    match root {
        Value::Object(o) if first_list => o.values().find(|v| v.is_array()).cloned().unwrap_or_else(|| root.clone()),
        other => other.clone(),
    }
}

fn list(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a,
        Value::Null => vec![],
        other => vec![other],
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        other => display(other, &NumFmt::default()).replace(['\n', '\t'], " ").trim().to_string(),
    }
}

fn role<'a>(cfg: &'a Config, r: &str) -> &'a Expr {
    &cfg.fields[r]
}

/// A number a role gives: None when missing, an error when it is there but
/// not a finite number.
fn number(cfg: &Config, r: &str, row: &Value, at: &str) -> Result<Option<f64>, String> {
    match role(cfg, r).at(row, 0) {
        Value::Null => Ok(None),
        v => match to_number(&v) {
            Some(x) if x.is_finite() => Ok(Some(x)),
            _ => Err(format!("{at}: {r} {} is not a number", text(&v))),
        },
    }
}

/// Decimal places in a number as the data wrote it, read from the shortest
/// form that gives the same number back: 0.25 has 2, 1e16 has none.
fn decimals(v: f64) -> usize {
    let s = format!("{v}");
    s.split_once('.').map_or(0, |(_, frac)| frac.len())
}

/// A number as the data wrote it, in whole units of its last decimal
/// place: `0.25` is (25, 2). None past what an i128 holds.
fn decimal(v: f64) -> Option<(i128, u32)> {
    let s = format!("{v}");
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    Some((format!("{int}{frac}").parse().ok()?, frac.len() as u32))
}

/// Two decimals at the finer of their places, for exact sums and
/// comparisons; None past what an i128 holds.
fn aligned((a, da): (i128, u32), (b, db): (i128, u32)) -> Option<(i128, i128, u32)> {
    let d = da.max(db);
    Some((a.checked_mul(10i128.checked_pow(d - da)?)?, b.checked_mul(10i128.checked_pow(d - db)?)?, d))
}

/// What a matrix kind's rows give that it cannot draw, said before the
/// shared aggregate leaves it as a gap: a value there but not a finite
/// number, or a cell whose rows add up past what a number holds.
fn unreadable(panel: &Panel, m: &Matrix, skip: usize) -> Result<(), String> {
    let agg = panel.agg.unwrap_or(super::mapping::Agg::Sum);
    if agg == super::mapping::Agg::Count {
        return Ok(());
    }
    samples(panel, m, skip, |l, s, vals| {
        let mut sum = 0.0f64;
        for v in vals {
            match to_number(v).filter(|x| x.is_finite()) {
                Some(x) => sum += x,
                None => return Err(format!("{} at {} is {}, not a number a chart can draw", m.series[s], m.labels[l], text(v))),
            }
        }
        if !sum.is_finite() && matches!(agg, super::mapping::Agg::Sum | super::mapping::Agg::Avg) {
            return Err(format!("{} at {} adds up past what a number holds", m.series[s], m.labels[l]));
        }
        Ok(())
    })
}

/// Each cell's samples as its series reads them from its rows, nulls left
/// out: what a check of the data can trust, never a field the chart does
/// not read.
fn samples(panel: &Panel, m: &Matrix, skip: usize, mut each: impl FnMut(usize, usize, &[Value]) -> Result<(), String>) -> Result<(), String> {
    let c = &panel.chart;
    let plain = NumFmt::default();
    for (l, rows) in m.rows.iter().enumerate() {
        for (s, name) in m.series.iter().enumerate() {
            let e = if c.split_by.is_none() && !c.series.is_empty() { c.series.get(s).map(|x| &x.0) } else { panel.value.as_ref() };
            let Some(e) = e else { continue };
            let vals: Vec<Value> = rows
                .iter()
                .filter(|r| c.split_by.as_ref().is_none_or(|k| display(&k.at(r, skip), &plain) == *name))
                .map(|r| e.at(r, skip))
                .filter(|v| !v.is_null())
                .collect();
            each(l, s, &vals)?;
        }
    }
    Ok(())
}

/// A sample given as a whole number, kept whole: a float may not hold it.
fn whole(v: &Value) -> Option<i128> {
    match v {
        Value::Number(n) => n.as_i64().map(i128::from).or_else(|| n.as_u64().map(i128::from)),
        Value::String(s) => s.trim().replace(',', "").parse::<i128>().ok(),
        _ => None,
    }
}

/// A sample as the data wrote it, in whole units of its last decimal
/// place: `"0.30"` is (30, 2), a JSON number by its shortest text. None
/// for anything else, or past what an i128 holds.
fn exact_of(v: &Value) -> Option<(i128, u32)> {
    match v {
        Value::Number(n) => n.as_i64().map(i128::from).or_else(|| n.as_u64().map(i128::from)).map(|i| (i, 0)).or_else(|| decimal(n.as_f64()?)),
        Value::String(s) => {
            let t = s.trim().replace(',', "");
            let (int, frac) = t.split_once('.').unwrap_or((&t, ""));
            let digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
            let body = int.strip_prefix(['-', '+']).unwrap_or(int);
            if body.len() + frac.len() == 0 || !digits(body) || !digits(frac) {
                return None;
            }
            Some((format!("{int}{frac}").parse().ok()?, frac.len() as u32))
        }
        _ => None,
    }
}

/// An exact decimal written out: (30, 2) is `0.30`.
fn decimal_text((i, d): (i128, u32)) -> String {
    let d = d as usize;
    let s = format!("{:0>w$}", i.unsigned_abs(), w = d + 1);
    let (a, b) = s.split_at(s.len() - d);
    format!("{}{a}{}{b}", if i < 0 { "-" } else { "" }, if d > 0 { "." } else { "" })
}

/// Ranks need every value exact: a number past 2^53 lands on its float
/// neighbour, where two that differ read equal. Each whole sample a cell
/// reads is checked. A sum or an average is added once, in the data's own
/// decimals, and that one total is what the cell holds, what ranks it and
/// what the export shows; a total no number holds exactly is said. Returns
/// each summed cell's exact total, for the ranks.
fn rankable(panel: &Panel, m: &mut Matrix, skip: usize) -> Result<Vec<Vec<Option<(i128, u32)>>>, String> {
    use super::mapping::Agg;
    let agg = panel.agg.unwrap_or(Agg::Sum);
    let mut exact = vec![vec![None; m.series.len()]; m.labels.len()];
    if agg == Agg::Count {
        return Ok(exact);
    }
    let fits = |i: i128| (i as f64) as i128 == i;
    let past = "past the 2^53 a number holds exactly, so it cannot be ranked against values near it";
    let mut totals = vec![];
    samples(panel, m, skip, |l, s, vals| {
        let (name, at) = (&m.series[s], &m.labels[l]);
        if let Some(i) = vals.iter().filter_map(whole).find(|i| !fits(*i)) {
            return Err(format!("{name} at {at} is {i}, {past}"));
        }
        if !matches!(agg, Agg::Sum | Agg::Avg) || vals.is_empty() {
            return Ok(());
        }
        // A sample not written as a decimal leaves the shared aggregate as it is.
        let Some(parts) = vals.iter().map(exact_of).collect::<Option<Vec<_>>>() else { return Ok(()) };
        let total = parts
            .into_iter()
            .try_fold((0i128, 0u32), |t, p| aligned(t, p).and_then(|(a, b, d)| Some((a.checked_add(b)?, d))))
            .ok_or_else(|| format!("{name} at {at} adds up past what can be added exactly, so it cannot be ranked against values near it"))?;
        let f: f64 = decimal_text(total).parse().unwrap_or(f64::NAN);
        if decimal(f).and_then(|g| aligned(g, total)).is_none_or(|(a, b, _)| a != b) {
            let why = if total.1 == 0 { past } else { "more digits than a number holds exactly, so it cannot be ranked against values near it" };
            return Err(format!("{name} at {at} adds up to {}, {why}", decimal_text(total)));
        }
        totals.push((l, s, total, if agg == Agg::Avg { f / vals.len() as f64 } else { f }));
        Ok(())
    })?;
    for (l, s, t, v) in totals {
        m.values[l][s] = Some(v);
        if agg == Agg::Sum {
            exact[l][s] = Some(t);
        }
    }
    Ok(exact)
}

/// Two totals that differ, as text that shows they differ: the panel's
/// format, or where it reads both the same (1e16 and 1e16 + 2 are both
/// 1.0e16), every digit.
pub fn apart(a: f64, b: f64, fmt: &NumFmt) -> (String, String) {
    match (fmt_num(a, fmt), fmt_num(b, fmt)) {
        (x, y) if x == y => (format!("{a}"), format!("{b}")),
        pair => pair,
    }
}

/// A row marked as a total: `true`, or a word such as "total" or "subtotal".
fn is_total(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => matches!(
            s.trim().to_lowercase().as_str(),
            "true" | "yes" | "total" | "subtotal" | "sum" | "start" | "end" | "opening" | "closing" | "balance"
        ),
        _ => false,
    }
}

fn waterfall(cfg: &Config, root: &Value, fmt: &NumFmt) -> Result<Waterfall, String> {
    let rows = list(items(cfg, root, true));
    let mut steps: Vec<Step> = vec![];
    let mut running = 0.0f64;
    let mut mismatch = None;
    // Half a unit of the finest decimal place the data uses: two sums closer
    // than that are the same number to the data, farther apart they differ.
    let mut half = 0.5f64;
    let mut peak = 0.0f64;
    // The running total in the data's own decimals, so a close is checked
    // exactly at any size; None once its digits pass an i128, and the float
    // check with its slack for binary rounding takes over.
    let mut exact: Option<(i128, u32)> = Some((0, 0));
    for (k, r) in rows.into_iter().enumerate() {
        let label = match text(&role(cfg, "label").at(&r, 0)) {
            s if s.is_empty() => (k + 1).to_string(),
            s => s,
        };
        let at = format!("row {} ({label})", k + 1);
        let v = number(cfg, "value", &r, &at)?;
        if let Some(v) = v {
            half = half.min(0.5 * 10f64.powi(-(decimals(v) as i32)));
            peak = peak.max(v.abs());
        }
        // Binary rounding the sums may carry, so 0.1 + 0.2 still closes on 0.3.
        let tol = half.max(f64::EPSILON * (steps.len() + 1) as f64 * peak.max(running.abs()));
        if is_total(&role(cfg, "total").at(&r, 0)) {
            if let Some(v) = v {
                let given = decimal(v);
                let differs = match exact.zip(given).and_then(|(a, b)| aligned(a, b)) {
                    Some((a, b, _)) => a != b,
                    None => (v - running).abs() > tol,
                };
                if !steps.is_empty() && differs && mismatch.is_none() {
                    mismatch = Some((steps.len(), running, v));
                }
                running = v;
                exact = given;
            }
            steps.push(Step { label, from: 0.0, to: running, change: running, total: true, computed: false, row: r });
        } else {
            let v = v.ok_or_else(|| format!("{at}: a step needs a value (fields.value)"))?;
            // Each end from the exact total, so the bars meet the close the
            // check reconciled, not a float that drifts a cent a step.
            let next = exact.zip(decimal(v)).and_then(|(a, b)| aligned(a, b)).and_then(|(a, b, d)| Some((a.checked_add(b)?, d)));
            let to = next.and_then(|e| decimal_text(e).parse().ok()).unwrap_or(running + v);
            // A step too small to move a total this big would be drawn as no change.
            if ((to - running) - v).abs() > half {
                return Err(format!(
                    "{at}: {} + {} cannot be added exactly at this size, so the bridge would lose the step",
                    fmt_num(running, fmt),
                    fmt_num(v, fmt)
                ));
            }
            steps.push(Step { label, from: running, to, change: v, total: false, computed: false, row: r });
            running = to;
            exact = next;
            peak = peak.max(running.abs());
        }
        if !running.is_finite() {
            return Err(format!("{at}: the running total is {running}, too big to draw"));
        }
    }
    if steps.last().is_some_and(|s| !s.total) {
        steps.push(Step {
            label: "end".into(),
            from: 0.0,
            to: running,
            change: running,
            total: true,
            computed: true,
            row: json!({"label": "end", "value": running, "text": fmt_num(running, fmt)}),
        });
    }
    Ok(Waterfall { steps, mismatch })
}

fn book(cfg: &Config, root: &Value) -> Result<Book, String> {
    let book = items(cfg, root, false);
    let side = |r: &str| -> Result<Vec<Level>, String> {
        let mut out = vec![];
        for (k, lvl) in list(role(cfg, r).at(&book, 0)).into_iter().enumerate() {
            let at = format!("{r} row {}", k + 1);
            let (Some(price), Some(size)) = (number(cfg, "price", &lvl, &at)?, number(cfg, "size", &lvl, &at)?) else {
                return Err(format!("{at}: needs a price and a size (fields.price, fields.size)"));
            };
            if size < 0.0 {
                return Err(format!("{at}: size {size} is negative"));
            }
            out.push(Level { price, size, cum: 0.0, row: lvl });
        }
        Ok(out)
    };
    let (mut bids, mut asks) = (side("bids")?, side("asks")?);
    bids.sort_by(|a, b| b.price.total_cmp(&a.price));
    asks.sort_by(|a, b| a.price.total_cmp(&b.price));
    for (name, s) in [("bids", &mut bids), ("asks", &mut asks)] {
        let mut cum = 0.0;
        for l in s.iter_mut() {
            cum += l.size;
            l.cum = cum;
        }
        if !cum.is_finite() {
            return Err(format!("the {name}' sizes add up past what a number holds"));
        }
    }
    Ok(Book { bids, asks, window: cfg.window })
}

/// More flows than a panel lays out says nothing more.
pub const MAX_LINKS: usize = 600;

fn sankey(cfg: &Config, root: &Value) -> Result<Sankey, String> {
    let rows = match &cfg.items {
        Some(e) => list(e.at(root, 0)),
        None => match root.get("links").or_else(|| root.get("flows")).or_else(|| root.get("edges")) {
            Some(v) => list(v.clone()),
            None => list(items(cfg, root, true)),
        },
    };
    if rows.len() > MAX_LINKS {
        return Err(format!("a sankey of {} flows is more than a panel lays out: at most {MAX_LINKS}", rows.len()));
    }
    // Recharts sends nodes by index: links' source and target are positions in `nodes`.
    let named: Vec<String> = list(role(cfg, "nodes").at(root, 0)).iter().map(|n| text(&role(cfg, "name").at(n, 0))).collect();
    // A node is who the link names: a position in `nodes` (shown by its
    // name there), or a name. Two positions with one name are two nodes.
    let node_of = |v: &Value| -> (Option<usize>, String) {
        match v.as_u64().map(|k| k as usize) {
            Some(k) if k < named.len() && !named[k].is_empty() => (Some(k), named[k].clone()),
            _ => (None, text(v)),
        }
    };
    let mut nodes: Vec<Node> = vec![];
    let mut seen: HashMap<(Option<usize>, String), usize> = HashMap::new();
    let mut id = |(index, name): (Option<usize>, String), nodes: &mut Vec<Node>| -> usize {
        *seen.entry((index, if index.is_some() { String::new() } else { name.clone() })).or_insert_with(|| {
            nodes.push(Node { name, index, stage: 0, inflow: 0.0, outflow: 0.0, unbalanced: false });
            nodes.len() - 1
        })
    };
    let mut links = vec![];
    for (k, r) in rows.into_iter().enumerate() {
        let at = format!("flow {}", k + 1);
        let (na, nb) = (node_of(&role(cfg, "from").at(&r, 0)), node_of(&role(cfg, "to").at(&r, 0)));
        let (a, b) = (na.1.clone(), nb.1.clone());
        if a.is_empty() || b.is_empty() {
            return Err(format!("{at}: needs a source and a target (fields.from, fields.to)"));
        }
        let v = number(cfg, "value", &r, &at)?.ok_or_else(|| format!("{at}: {a} → {b} needs a value (fields.value)"))?;
        if v < 0.0 {
            return Err(format!("{at}: {a} → {b} is {v}; a flow cannot be negative"));
        }
        let (from, to) = (id(na, &mut nodes), id(nb, &mut nodes));
        links.push(Link { from, to, value: v, row: r });
    }
    // Stages by the longest chain of flows into each node; a flow that
    // closes a loop is left out (and counted), never drawn backwards.
    let mut cut = 0;
    let order = topo(nodes.len(), &links);
    let rank: Vec<usize> = {
        let mut r = vec![0; nodes.len()];
        for (k, &n) in order.iter().enumerate() {
            r[n] = k;
        }
        r
    };
    links.retain(|l| {
        let keep = l.from != l.to && rank[l.from] < rank[l.to];
        cut += usize::from(!keep);
        keep
    });
    for &n in &order {
        let stage = links.iter().filter(|l| l.to == n).map(|l| nodes[l.from].stage + 1).max().unwrap_or(0);
        nodes[n].stage = stage;
    }
    let (mut ins, mut outs) = (vec![false; nodes.len()], vec![false; nodes.len()]);
    for l in &links {
        nodes[l.from].outflow += l.value;
        nodes[l.to].inflow += l.value;
        (outs[l.from], ins[l.to]) = (true, true);
    }
    // In and out differ when they are farther apart than half a unit of the
    // finest decimal the flows use, past the binary rounding of their sums.
    let half = links.iter().map(|l| 0.5 * 10f64.powi(-(decimals(l.value) as i32))).fold(0.5, f64::min);
    for (n, x) in nodes.iter_mut().enumerate() {
        let noise = f64::EPSILON * links.len() as f64 * x.inflow.max(x.outflow);
        x.unbalanced = ins[n] && outs[n] && (x.inflow - x.outflow).abs() > half.max(noise);
    }
    Ok(Sankey { nodes, links, cut })
}

/// Nodes in an order where every kept link goes forward: Kahn's sort, and
/// when only loops are left, the first node left in data order goes next.
fn topo(n: usize, links: &[Link]) -> Vec<usize> {
    let mut indeg = vec![0usize; n];
    for l in links {
        if l.from != l.to {
            indeg[l.to] += 1;
        }
    }
    let mut done = vec![false; n];
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let next = (0..n).find(|&k| !done[k] && indeg[k] == 0).or_else(|| (0..n).find(|&k| !done[k]));
        let Some(k) = next else { break };
        done[k] = true;
        out.push(k);
        for l in links.iter().filter(|l| l.from == k && l.to != k && !done[l.to]) {
            indeg[l.to] = indeg[l.to].saturating_sub(1);
        }
    }
    out
}

fn rings(panel: &Panel, root: &Value, rows: &[&Value], skip: usize) -> Result<Vec<Ring>, String> {
    let pts = if panel.group_by.is_some() || panel.label.is_some() {
        series(panel, rows, skip)
    } else {
        {
            let v = to_number(&super::model::reduce(panel, panel.value.as_ref().expect("validated"), rows, skip))
                .ok_or("the value is not a number")?;
            vec![Point { label: String::new(), value: v, rows: rows.iter().map(|r| (*r).clone()).collect() }]
        }
    };
    if let Some(p) = pts.iter().find(|p| !p.value.is_finite() || p.value < 0.0) {
        return Err(format!("a radial fills a ring with an amount, so {} cannot be {}", if p.label.is_empty() { "the value" } else { &p.label }, p.value));
    }
    let largest = pts.iter().map(|p| p.value).fold(0.0, f64::max);
    let mut out = vec![];
    for p in pts {
        let row = p.rows.first().cloned().unwrap_or(Value::Null);
        let max = match &panel.max {
            Some(Max::Number(m)) => *m,
            Some(Max::Expr(e)) if e.prefix().is_none() => to_number(&e.at(root, 0)).ok_or_else(|| format!("max {} is not a number", e.src))?,
            Some(Max::Expr(e)) => to_number(&e.at(&row, skip)).ok_or_else(|| format!("{}: max {} is not a number", p.label, e.src))?,
            None => largest,
        };
        if !max.is_finite() || max < 0.0 {
            return Err(format!("{}: max {max} is not a size a ring can have", p.label));
        }
        out.push(Ring { label: p.label, value: p.value, max, row });
    }
    if let Some(l) = panel.limit {
        out.truncate(l);
    }
    Ok(out)
}

fn ranges(panel: &Panel, cfg: &Config, rows: &[&Value], skip: usize) -> Result<Vec<Range>, String> {
    let mut out = vec![];
    for (k, r) in rows.iter().enumerate() {
        let label = panel.label.as_ref().map_or_else(|| (k + 1).to_string(), |l| text(&l.at(r, skip)));
        let at = format!("row {} ({label})", k + 1);
        let get = |e: Option<&Expr>, what: &str| -> Result<Option<f64>, String> {
            let Some(e) = e else { return Ok(None) };
            match e.at(r, skip) {
                Value::Null => Ok(None),
                v => match to_number(&v) {
                    Some(x) if x.is_finite() => Ok(Some(x)),
                    _ => Err(format!("{at}: {what} {} is not a number", text(&v))),
                },
            }
        };
        let (Some(value), Some(low), Some(high)) =
            (get(panel.value.as_ref(), "value")?, get(cfg.low.as_ref(), "low")?, get(cfg.high.as_ref(), "high")?)
        else {
            continue;
        };
        if low > high {
            return Err(format!("{at}: low {low} is above high {high}"));
        }
        out.push(Range { label, value, low, high, mark: get(cfg.mark.as_ref(), "the mark")?, row: (*r).clone() });
    }
    match panel.sort {
        Some(Sort::Desc) => out.sort_by(|a, b| b.at().total_cmp(&a.at())),
        Some(Sort::Asc) => out.sort_by(|a, b| a.at().total_cmp(&b.at())),
        Some(Sort::Label) => out.sort_by(|a, b| a.label.cmp(&b.label)),
        None => {}
    }
    if let Some(l) = panel.limit {
        out.truncate(l);
    }
    Ok(out)
}

/// The value at quantile `p` by nearest rank: always one of the samples.
fn rank(sorted: &[f64], p: f64) -> f64 {
    sorted[((p * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len()) - 1]
}

fn boxes(panel: &Panel, rows: &[&Value], skip: usize) -> Result<Vec<Box5>, String> {
    let e = panel.value.as_ref().expect("validated");
    let key = panel.group_by.as_ref().or(panel.label.as_ref());
    let mut groups: Vec<(String, Vec<f64>, Vec<Value>)> = vec![];
    for r in rows {
        let label = key.map_or_else(|| "all".to_string(), |k| text(&k.at(r, skip)));
        let vals: Vec<f64> = match e.at(r, skip) {
            Value::Array(a) => a.iter().filter_map(to_number).collect(),
            v => to_number(&v).into_iter().collect(),
        };
        let g = match groups.iter().position(|g| g.0 == label) {
            Some(g) => g,
            None => {
                groups.push((label, vec![], vec![]));
                groups.len() - 1
            }
        };
        groups[g].1.extend(vals);
        groups[g].2.push((*r).clone());
    }
    // A word is skipped, but a number that is NaN or infinite is a sample
    // the box cannot place: dropping it would change n and every quartile.
    for (label, vals, _) in &groups {
        match vals.iter().filter(|v| !v.is_finite()).count() {
            0 => {}
            1 => return Err(format!("{label}: 1 sample is NaN or infinite, not a number a box can place")),
            k => return Err(format!("{label}: {k} samples are NaN or infinite, not numbers a box can place")),
        }
    }
    let mut out: Vec<Box5> = groups
        .into_iter()
        .filter(|g| !g.1.is_empty())
        .map(|(label, mut v, rows)| {
            v.sort_by(f64::total_cmp);
            let (q1, median, q3) = (rank(&v, 0.25), rank(&v, 0.5), rank(&v, 0.75));
            let reach = 1.5 * (q3 - q1);
            let inside: Vec<f64> = v.iter().copied().filter(|x| *x >= q1 - reach && *x <= q3 + reach).collect();
            let lo = inside.first().copied().unwrap_or(q1);
            let hi = inside.last().copied().unwrap_or(q3);
            Box5 {
                n: v.len(),
                min: v[0],
                max: v[v.len() - 1],
                q1,
                median,
                q3,
                lo,
                hi,
                mean: v.iter().sum::<f64>() / v.len() as f64,
                outliers: v.iter().copied().filter(|x| *x < lo || *x > hi).collect(),
                label,
                rows,
            }
        })
        .collect();
    if out.iter().any(|b| !(b.max - b.min).is_finite() || !b.mean.is_finite()) {
        return Err("the samples run too far apart to draw on one axis".into());
    }
    match panel.sort {
        Some(Sort::Desc) => out.sort_by(|a, b| b.median.total_cmp(&a.median)),
        Some(Sort::Asc) => out.sort_by(|a, b| a.median.total_cmp(&b.median)),
        Some(Sort::Label) => out.sort_by(|a, b| a.label.cmp(&b.label)),
        None => {}
    }
    if let Some(l) = panel.limit {
        out.truncate(l);
    }
    Ok(out)
}

/// More nodes than a panel shows says nothing more.
pub const MAX_NODES: usize = 5000;

fn tree(cfg: &Config, root: &Value) -> Result<Tree, String> {
    let rows = list(items(cfg, root, true));
    if rows.len() > MAX_NODES {
        return Err(format!("a hierarchy of {} rows is more than a panel shows: at most {MAX_NODES}", rows.len()));
    }
    let mut nodes = vec![TNode { name: "all".into(), key: String::new(), parent: None, depth: 0, value: 0.0, children: vec![], row: Value::Null }];
    // Own values; a parent's value is the most of its own and its children's sum.
    let mut own: Vec<Option<f64>> = vec![None];
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut child = |nodes: &mut Vec<TNode>, own: &mut Vec<Option<f64>>, parent: usize, key: String, name: String| -> usize {
        if let Some(&k) = by_key.get(&key) {
            return k;
        }
        nodes.push(TNode { name, key: key.clone(), parent: Some(parent), depth: nodes[parent].depth + 1, value: 0.0, children: vec![], row: Value::Null });
        own.push(None);
        let k = nodes.len() - 1;
        nodes[parent].children.push(k);
        by_key.insert(key, k);
        k
    };
    // Each row's own value, checked before any are summed, so a negative
    // row cannot hide inside a positive total.
    let value_of = |r: &Value, at: &str| -> Result<Option<f64>, String> {
        match number(cfg, "value", r, at)? {
            Some(v) if v < 0.0 => Err(format!("{at}: {v} is negative; a part of a whole cannot be negative")),
            v => Ok(v),
        }
    };
    let by_path = rows.iter().any(|r| !role(cfg, "path").at(r, 0).is_null());
    if by_path {
        for (k, r) in rows.iter().enumerate() {
            let path = text(&role(cfg, "path").at(r, 0));
            let parts: Vec<&str> = path.split(['/', '>', '›']).map(str::trim).filter(|s| !s.is_empty()).collect();
            // Rows place themselves one way: a row without a path among rows
            // with one would be dropped, so it is the panel's error.
            if parts.is_empty() {
                return Err(format!(
                    "row {}: {} among rows with paths; give every row a path (fields.path), or every row an id and parent",
                    k + 1,
                    if path.trim().is_empty() { "no path".to_string() } else { format!("path {path:?} names nothing") }
                ));
            }
            let mut at = 0;
            for (d, part) in parts.iter().enumerate() {
                at = child(&mut nodes, &mut own, at, parts[..=d].join("/"), (*part).to_string());
            }
            if let Some(v) = value_of(r, &format!("row {} ({path})", k + 1))? {
                *own[at].get_or_insert(0.0) += v;
            }
            nodes[at].row = r.clone();
        }
    } else {
        // id and parent: parents may come after their children.
        let ids: Vec<String> = rows.iter().map(|r| text(&role(cfg, "id").at(r, 0))).collect();
        let parents: Vec<String> = rows.iter().map(|r| text(&role(cfg, "parent").at(r, 0))).collect();
        let at_id: HashMap<&str, usize> = ids.iter().enumerate().filter(|(_, s)| !s.is_empty()).map(|(k, s)| (s.as_str(), k)).collect();
        let mut placed: Vec<Option<usize>> = vec![None; rows.len()];
        // Iterative: walk up the parent chain, then create top down.
        for k in 0..rows.len() {
            let mut chain = vec![k];
            let mut cur = k;
            while placed[cur].is_none() {
                match at_id.get(parents[cur].as_str()) {
                    Some(&p) if !chain.contains(&p) && placed[p].is_none() => {
                        chain.push(p);
                        cur = p;
                    }
                    _ => break,
                }
            }
            for &c in chain.iter().rev() {
                if placed[c].is_some() {
                    continue;
                }
                let parent = at_id.get(parents[c].as_str()).and_then(|&p| placed[p]).unwrap_or(0);
                let name = match text(&role(cfg, "label").at(&rows[c], 0)) {
                    s if s.is_empty() => ids[c].clone(),
                    s => s,
                };
                let key = if ids[c].is_empty() { format!("#row{c}") } else { format!("#id{}", ids[c]) };
                let n = child(&mut nodes, &mut own, parent, key, name);
                nodes[n].row = rows[c].clone();
                if let Some(v) = value_of(&rows[c], &format!("row {}", c + 1))? {
                    *own[n].get_or_insert(0.0) += v;
                }
                placed[c] = Some(n);
            }
        }
    }
    // Sum up from the leaves: children always come after their parent.
    for k in (0..nodes.len()).rev() {
        let kids: f64 = nodes[k].children.iter().map(|&c| nodes[c].value).sum();
        let v = own[k].map_or(kids, |o| o.max(kids));
        nodes[k].value = v;
    }
    if !nodes[0].value.is_finite() {
        return Err("the values add up past what a number holds".into());
    }
    // Biggest first among siblings, and items breadth first.
    let values: Vec<f64> = nodes.iter().map(|n| n.value).collect();
    for n in &mut nodes {
        n.children.sort_by(|a, b| values[*b].total_cmp(&values[*a]));
    }
    let mut order = vec![];
    let mut queue = std::collections::VecDeque::from([0usize]);
    while let Some(k) = queue.pop_front() {
        order.push(k);
        queue.extend(nodes[k].children.iter().copied());
    }
    Ok(Tree { nodes, order })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::spec::Dashboard;

    fn panel(body: &str) -> Panel {
        let text = format!(
            "title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"x\"]\ntool = \"list\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\n{body}"
        );
        Dashboard::parse(&text).unwrap_or_else(|e| panic!("{e:#}")).panels.remove(0)
    }

    fn eval(body: &str, data: Value) -> Result<PanelData, String> {
        let r = json!({"content": [{"type": "text", "text": data.to_string()}]});
        crate::dash::model::evaluate(&panel(body), Some(&r))
    }

    fn c2(body: &str, data: Value) -> Data {
        match eval(body, data).unwrap() {
            PanelData::Charts2(d) => d,
            other => panic!("{other:?}"),
        }
    }

    fn err(body: &str) -> String {
        let text = format!(
            "title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"x\"]\ntool = \"list\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\n{body}"
        );
        format!("{:#}", Dashboard::parse(&text).err().expect("an error"))
    }

    #[test]
    fn specs_say_what_a_kind_does_not_read() {
        assert!(err("kind = \"column_chart\"\nvalue = \"m[].v\"\nbins = 4").contains("does not read bins"));
        assert!(err("kind = \"waterfall\"\nvalue = \"m[].v\"").contains("reads its rows by role"));
        assert!(err("kind = \"waterfall\"\nfields = { amount = \"x\" }").contains("not a role"));
        assert!(err("kind = \"combo\"\nseries = [\"m[].a\"]").contains("series = [columns, line]"));
        assert!(err("kind = \"radar\"\nlabel = \"m[].k\"\nvalue = \"m[].v\"\ngrid = \"hex\"").contains("grid is"));
        assert!(err("kind = \"depth\"\nwindow = 0").contains("window is a percent"));
        assert!(err("kind = \"column_chart\"\nvalue = \"m[].v\"\nstack = true").contains("stack needs several series"));
        assert_eq!(Kind::ColumnChart.name(), "column_chart");
        assert_eq!(Kind::Waterfall.name(), "waterfall");
    }

    #[test]
    fn matrix_kinds_say_what_they_cannot_read_rather_than_leave_a_gap() {
        // Review 12: "NaN", "inf" and "oops" became gaps that read as zeros.
        let spec = "kind = \"column_chart\"\nlabel = \"r[].m\"\nvalue = \"r[].v\"";
        let e = eval(spec, json!({"r": [{"m": "Jan", "v": "NaN"}, {"m": "Feb", "v": "inf"}, {"m": "Mar", "v": "oops"}]})).unwrap_err();
        assert!(e.contains("at Jan") && e.contains("NaN") && e.contains("not a number"), "{e}");
        // Parts that add up past a number, before the aggregate drops them.
        let spec = "kind = \"column_chart\"\nlabel = \"r[].m\"\nsplit_by = \"r[].k\"\nvalue = \"r[].v\"";
        let e = eval(spec, json!({"r": [{"m": "Jan", "k": "a", "v": 1e308}, {"m": "Jan", "k": "a", "v": 1e308}]})).unwrap_err();
        assert!(e.contains("a at Jan") && e.contains("past what a number holds"), "{e}");
        // The same holds for every matrix kind.
        for kind in ["share_area", "radar", "bump", "combo"] {
            let spec = format!("kind = \"{kind}\"\nlabel = \"r[].m\"\nseries = [\"r[].a\", \"r[].b\"]");
            let e = eval(&spec, json!({"r": [{"m": "Jan", "a": 1, "b": "oops"}, {"m": "Feb", "a": 2, "b": 3}, {"m": "Mar", "a": 2, "b": 3}]})).unwrap_err();
            assert!(e.contains("b at Jan"), "{kind}: {e}");
        }
    }

    #[test]
    fn columns_read_time_labels_in_time_order_and_stacks_refuse_negatives() {
        let data = json!({"m": [{"t": "2026-12-03", "v": 3}, {"t": "2026-12-01", "v": 1}, {"t": "2026-12-02", "v": -2}]});
        let PanelData::Matrix(m) = eval("kind = \"column_chart\"\nlabel = \"m[].t\"\nvalue = \"m[].v\"", data.clone()).unwrap() else { panic!() };
        assert_eq!(m.labels, ["2026-12-01", "2026-12-02", "2026-12-03"]);
        assert_eq!(m.column(0), [1.0, -2.0, 3.0]);
        let e = eval("kind = \"column_chart\"\nlabel = \"m[].t\"\nseries = [\"m[].v\", \"m[].v\"]\nstack = true", data).unwrap_err();
        assert!(e.contains("none can be negative"), "{e}");
    }

    #[test]
    fn diverging_bars_sort_by_value_and_keep_their_sign() {
        let data = json!({"s": [{"k": "a", "v": -1.4}, {"k": "b", "v": 15.3}, {"k": "c", "v": 0}]});
        let PanelData::Series(p) = eval("kind = \"diverging_bar\"\nlabel = \"s[].k\"\nvalue = \"s[].v\"", data).unwrap() else { panic!() };
        assert_eq!(p.iter().map(|x| x.value).collect::<Vec<_>>(), [15.3, 0.0, -1.4]);
        assert_eq!(signed(-1.4, &NumFmt::default()), "−1.4");
        assert_eq!(signed(15.3, &NumFmt::default()), "+15.3");
        assert_eq!(signed(0.0, &NumFmt::default()), "0");
    }

    #[test]
    fn waterfalls_bridge_and_say_when_the_totals_disagree() {
        let data = json!({"bridge": [
            {"name": "start", "value": 40000, "total": true},
            {"name": "new", "value": 12100},
            {"name": "churn", "value": -3900},
            {"name": "end", "value": 48100, "total": true},
        ]});
        let Data::Waterfall(w) = c2("kind = \"waterfall\"", data) else { panic!() };
        assert_eq!(w.steps.len(), 4);
        assert_eq!((w.steps[2].from, w.steps[2].to), (52100.0, 48200.0));
        assert_eq!(w.mismatch, Some((3, 48200.0, 48100.0)));
        // No end total: the bridge closes with the steps' sum.
        let data = json!([{"step": "a", "amount": 5, "type": "start"}, {"step": "b", "amount": -2}]);
        let Data::Waterfall(w) = c2("kind = \"waterfall\"", data) else { panic!() };
        assert_eq!(w.steps.last().map(|s| (s.computed, s.to)), Some((true, 3.0)));
        assert_eq!(w.mismatch, None);
    }

    #[test]
    fn a_waterfall_keeps_every_step_at_the_input_precision_or_says_it_cannot() {
        // Review 5: a +1 on an opening of 1e16 vanished, and drew as a step of 0.
        let data = json!([{"name": "open", "value": 1e16, "total": true}, {"name": "one", "value": 1}]);
        let e = eval("kind = \"waterfall\"", data).unwrap_err();
        assert!(e.contains("row 2 (one)") && e.contains("exactly"), "{e}");
        // Review 5: a close of 1,000,000,000 after +1 was taken as matching.
        let data = json!([{"name": "open", "value": 1_000_000_000, "total": true}, {"name": "one", "value": 1}, {"name": "close", "value": 1_000_000_000, "total": true}]);
        let Data::Waterfall(w) = c2("kind = \"waterfall\"", data) else { panic!() };
        assert_eq!(w.mismatch, Some((2, 1_000_000_001.0, 1_000_000_000.0)));
        // Cents that add up in decimal but not in binary still close, and each
        // step is the change the data gave, not the difference of two sums.
        let data = json!([{"name": "a", "value": 0.1, "total": true}, {"name": "b", "value": 0.2}, {"name": "c", "value": 0.3, "total": true}]);
        let Data::Waterfall(w) = c2("kind = \"waterfall\"", data) else { panic!() };
        assert_eq!((w.mismatch, w.steps[1].delta()), (None, 0.2));
        // Verify 2: at 1e16 the float slack was 6.7, so a close missing a +2 passed.
        let data = json!([{"name": "open", "value": 1e16, "total": true}, {"name": "two", "value": 2}, {"name": "close", "value": 1e16, "total": true}]);
        let Data::Waterfall(w) = c2("kind = \"waterfall\"", data) else { panic!() };
        assert_eq!(w.mismatch, Some((2, 10_000_000_000_000_002.0, 1e16)));
        // Final 3: the two totals read apart, not both 1.0e16.
        let j = Data::Waterfall(w).json(&NumFmt::default());
        let said = j["mismatch"]["text"].as_str().unwrap().to_string();
        assert!(said.contains("10000000000000002") && said.contains("10000000000000000"), "{said}");
        // Final 3: 10 trillion and 100 cents reconciled with a close of 10 trillion and 1,
        // but the plotted steps drifted to 10000000000000.977 and the close jumped.
        let mut data = vec![json!({"name": "open", "value": 10_000_000_000_000u64, "total": true})];
        data.extend((1..=100).map(|k| json!({"name": format!("c{k}"), "value": 0.01})));
        data.push(json!({"name": "close", "value": 10_000_000_000_001u64, "total": true}));
        let Data::Waterfall(w) = c2("kind = \"waterfall\"", json!(data)) else { panic!() };
        assert_eq!((w.mismatch, w.steps[100].to), (None, 10_000_000_000_001.0));
        assert!(w.steps.windows(2).all(|p| p[1].total || p[1].from == p[0].to), "every step starts where the last ended");
        // Many decimals at a large size still close when they add up in decimal.
        let data = json!([{"name": "a", "value": 1234.5678901234, "total": true}, {"name": "b", "value": 0.0000000001}, {"name": "c", "value": 1234.5678901235, "total": true}]);
        let Data::Waterfall(w) = c2("kind = \"waterfall\"", data) else { panic!() };
        assert_eq!(w.mismatch, None);
    }

    #[test]
    fn a_book_names_its_window_and_its_whole_and_refuses_depth_past_a_number() {
        // Review 16: the header said bids 5 and asks 8 in the window; the JSON's totals were the book's 505 and 808.
        let data = json!({"bids": [[99, 5], [50, 500]], "asks": [[101, 8], [150, 800]]});
        let d = c2("kind = \"depth\"\nwindow = 2", data);
        let j = d.json(&NumFmt::default());
        assert_eq!((j["bids_total"].clone(), j["asks_total"].clone()), (json!(505.0), json!(808.0)));
        assert_eq!((j["window"].clone(), j["bids_within"].clone(), j["asks_within"].clone()), (json!(2.0), json!(5.0), json!(8.0)));
        let Data::Depth(b) = d else { panic!() };
        assert_eq!(b.within(), (5.0, 8.0));
        // Review 16: two bids of 1e308 printed ∞ and exported a null depth.
        let e = eval("kind = \"depth\"", json!({"bids": [[99, 1e308], [98, 1e308]], "asks": [[101, 1]]})).unwrap_err();
        assert!(e.contains("bids") && e.contains("past what a number holds"), "{e}");
    }

    #[test]
    fn a_book_reads_objects_or_pairs_and_counts_depth_from_the_best_price() {
        let data = json!({"bids": [["99.5", "2"], ["100", "1"]], "asks": [{"price": 101, "size": 3}, {"price": 100.5, "size": 1}]});
        let Data::Depth(b) = c2("kind = \"depth\"", data) else { panic!() };
        assert_eq!(b.bids.iter().map(|l| (l.price, l.cum)).collect::<Vec<_>>(), [(100.0, 1.0), (99.5, 3.0)]);
        assert_eq!(b.asks.iter().map(|l| (l.price, l.cum)).collect::<Vec<_>>(), [(100.5, 1.0), (101.0, 4.0)]);
        assert_eq!((b.mid(), b.spread()), (Some(100.25), Some(0.5)));
        let e = eval("kind = \"depth\"", json!({"bids": [[1, -1]], "asks": []})).unwrap_err();
        assert!(e.contains("negative"), "{e}");
    }

    #[test]
    fn sankeys_stage_nodes_by_their_longest_chain_and_cut_loops() {
        let data = json!({"links": [
            {"source": "Google", "target": "Signup", "value": 40},
            {"source": "Ads", "target": "Signup", "value": 10},
            {"source": "Signup", "target": "Paid", "value": 20},
            {"source": "Google", "target": "Paid", "value": 5},
            {"source": "Paid", "target": "Google", "value": 1},
        ]});
        let Data::Sankey(s) = c2("kind = \"sankey\"", data) else { panic!() };
        let stage = |n: &str| s.nodes.iter().find(|x| x.name == n).unwrap().stage;
        assert_eq!((stage("Google"), stage("Signup"), stage("Paid")), (0, 1, 2));
        assert_eq!((s.links.len(), s.cut), (4, 1));
        assert_eq!(s.link_words(0, &NumFmt::default()).unwrap(), "Google → Signup 40 · 89% of Google");
        // Recharts' nodes by index.
        let data = json!({"nodes": [{"name": "A"}, {"name": "B"}], "links": [{"source": 0, "target": 1, "value": 3}]});
        let Data::Sankey(s) = c2("kind = \"sankey\"", data) else { panic!() };
        assert_eq!(s.nodes[1].name, "B");
    }

    #[test]
    fn a_sankey_keeps_indexed_nodes_apart_when_they_share_a_name() {
        // Review 8: two nodes named Review merged into one, and their flow was cut as a loop.
        let data = json!({"nodes": [{"name": "Review"}, {"name": "Review"}, {"name": "Done"}], "links": [
            {"source": 0, "target": 1, "value": 10}, {"source": 1, "target": 2, "value": 10},
        ]});
        let d = c2("kind = \"sankey\"", data);
        let Data::Sankey(s) = &d else { panic!() };
        assert_eq!((s.nodes.len(), s.links.len(), s.cut), (3, 2, 0));
        assert_eq!(s.nodes.iter().map(|n| n.stage).collect::<Vec<_>>(), [0, 1, 2]);
        let j = d.json(&NumFmt::default());
        assert_eq!(j["nodes"].as_array().unwrap().iter().map(|n| n["id"].clone()).collect::<Vec<_>>(), [json!(0), json!(1), json!(2)]);
        assert_eq!(j["links"][0], json!({"from": 0, "to": 1, "value": 10.0}));
        // Named nodes keep their names as ids.
        let d = c2("kind = \"sankey\"", json!({"links": [{"source": "A", "target": "B", "value": 3}]}));
        assert_eq!(d.json(&NumFmt::default())["links"][0], json!({"from": "A", "to": "B", "value": 3.0}));
    }

    #[test]
    fn a_ring_short_of_its_max_never_reads_full_and_past_it_reads_past() {
        // Review 17: 99.999999999999 of 100 read 100%.
        let ring = |value: f64| Ring { label: "x".into(), value, max: 100.0, row: Value::Null };
        assert_eq!(ring(99.999999999999).pct(), "99%");
        assert_eq!(ring(100.0).pct(), "100%");
        // Past the max: the text and the alarms read the whole ratio; only the fill stops at full.
        assert_eq!((ring(150.0).pct(), ring(150.0).ratio(), ring(150.0).frac()), ("150%".to_string(), 1.5, 1.0));
        // Verify 6: 1e308 of 1e-308 read inf% in text and JSON.
        let spec = "kind = \"radial\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nmax = \"r[].max\"";
        let d = c2(spec, json!({"r": [{"k": "Move", "v": 1e308, "max": 1e-308}]}));
        let j = d.json(&NumFmt::default());
        assert_eq!((j["rings"][0]["pct"].clone(), j["rings"][0]["value"].clone(), j["rings"][0]["max"].clone()), (json!("out of range"), json!(1e308), json!(1e-308)));
        assert_eq!(d.summary(&NumFmt::default()), "Move out of range");
    }

    #[test]
    fn rings_fill_against_their_max_and_shares_are_cut() {
        let data = json!({"r": [{"k": "Move", "v": 420, "max": 600}, {"k": "Stand", "v": 11.95, "max": 12}]});
        let Data::Rings(r) = c2("kind = \"radial\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nmax = \"r[].max\"", data) else { panic!() };
        assert_eq!(r[0].pct(), "70%");
        assert_eq!(r[1].pct(), "99%", "99.6% of the way is not 100%");
        assert_eq!(pct_cut(0.2, 100.0), "<1%");
        assert_eq!(pct_cut(1.0, 0.0), "—");
    }

    #[test]
    fn ranges_place_a_value_and_refuse_a_low_above_its_high() {
        let data = json!({"q": [{"s": "A", "v": 176.8, "lo": 150.2, "hi": 194.0, "prev": 175}]});
        let Data::Ranges(r) = c2("kind = \"range_bar\"\nlabel = \"q[].s\"\nvalue = \"q[].v\"\nlow = \"q[].lo\"\nhigh = \"q[].hi\"\nclose = \"q[].prev\"", data) else { panic!() };
        assert_eq!(r[0].place(), "60% of range");
        assert_eq!(r[0].mark, Some(175.0));
        let e = eval("kind = \"range_bar\"\nlabel = \"q[].s\"\nvalue = \"q[].v\"\nlow = \"q[].lo\"\nhigh = \"q[].hi\"", json!({"q": [{"s": "A", "v": 1, "lo": 3, "hi": 2}]})).unwrap_err();
        assert!(e.contains("above high"), "{e}");
    }

    #[test]
    fn bump_ranks_highest_first_or_lowest_with_sort_asc() {
        let data = json!({"m": [
            {"t": "Oct", "a": 10, "b": 20}, {"t": "Nov", "a": 30, "b": 20},
        ]});
        let Data::Bump(b) = c2("kind = \"bump\"\nlabel = \"m[].t\"\nseries = [\"m[].a\", \"m[].b\"]", data.clone()) else { panic!() };
        assert_eq!(b.ranks, [[Some(2), Some(1)], [Some(1), Some(2)]]);
        assert_eq!(b.last_move(0), Some((2, 1, 1)));
        assert_eq!(b.standing(), [0, 1]);
        let Data::Bump(b) = c2("kind = \"bump\"\nlabel = \"m[].t\"\nseries = [\"m[].a\", \"m[].b\"]\nsort = \"asc\"", data) else { panic!() };
        assert_eq!(b.ranks[0], [Some(1), Some(2)]);
    }

    #[test]
    fn bump_stands_by_the_latest_period_and_ranks_only_what_it_can_tell_apart() {
        let spec = "kind = \"bump\"\nlabel = \"m[].t\"\nseries = [\"m[].a\", \"m[].b\"]";
        // Review 10: A led W1 and is missing from W2, which B leads; A's old #1 stood first.
        let Data::Bump(b) = c2(spec, json!({"m": [{"t": "W1", "a": 100, "b": 20}, {"t": "W2", "b": 30}]})) else { panic!() };
        assert_eq!(b.ranks[1], [None, Some(1)]);
        assert_eq!(b.standing(), [1, 0]);
        // Review 10: 9007199254740993 reads as …992 in a float, tied with A, and A ranked first.
        let e = eval(spec, json!({"m": [{"t": "W1", "a": 9007199254740992u64, "b": 9007199254740993u64}]})).unwrap_err();
        assert!(e.contains("b at W1") && e.contains("9007199254740993") && e.contains("exactly"), "{e}");
        let e = eval(spec, json!({"m": [{"t": "W1", "a": 1, "b": "9007199254740993"}]})).unwrap_err();
        assert!(e.contains("b at W1"), "{e}");
        // Verify 1: a field the chart never reads, past 2^53, blamed a.
        let Data::Bump(b) = c2(spec, json!({"m": [{"t": "W1", "a": 9007199254740992u64, "b": 10, "reference": 9007199254740993u64}]})) else { panic!() };
        assert_eq!(b.ranks[0], [Some(1), Some(2)]);
        // Verify 1: exact samples whose sum is not: b's 2^53 + 1 read as a's 2^53, and a won the tie.
        let split = "kind = \"bump\"\nlabel = \"r[].t\"\nsplit_by = \"r[].k\"\nvalue = \"r[].v\"";
        let two53 = 9007199254740992u64;
        let rows = json!({"r": [{"t": "W1", "k": "a", "v": two53}, {"t": "W1", "k": "a", "v": 0}, {"t": "W1", "k": "b", "v": two53}, {"t": "W1", "k": "b", "v": 1}]});
        let e = eval(split, rows).unwrap_err();
        assert!(e.contains("b at W1") && e.contains("adds up to 9007199254740993") && e.contains("exactly"), "{e}");
        // Final 1: two samples of 2^126 overflowed the whole-number sum and panicked.
        let big = "85070591730234615865843651857942052864";
        let rows = json!({"r": [{"t": "W1", "k": "a", "v": big}, {"t": "W1", "k": "a", "v": big}, {"t": "W1", "k": "b", "v": 10}]});
        let e = eval(split, rows).unwrap_err();
        assert!(e.contains("a at W1") && e.contains("exactly"), "{e}");
        // Final 2: a's exact total is 1, but it ranked and exported as 0, under b's 0.5.
        let rows = json!({"r": [{"t": "W1", "k": "a", "v": two53}, {"t": "W1", "k": "a", "v": 1}, {"t": "W1", "k": "a", "v": -9007199254740992i64}, {"t": "W1", "k": "b", "v": 0.5}]});
        let Data::Bump(b) = c2(split, rows) else { panic!() };
        assert_eq!((b.ranks[0].clone(), b.m.values[0].clone()), (vec![Some(1), Some(2)], vec![Some(1.0), Some(0.5)]));
        // Final 2: 0.3 against 0.1 + 0.2 is a tie, which the names break.
        let rows = json!({"r": [{"t": "W1", "k": "a", "v": 0.3}, {"t": "W1", "k": "b", "v": 0.1}, {"t": "W1", "k": "b", "v": 0.2}]});
        let Data::Bump(b) = c2(split, rows) else { panic!() };
        assert_eq!((b.ranks[0].clone(), b.m.values[0].clone()), (vec![Some(1), Some(2)], vec![Some(0.3), Some(0.3)]));
        // Last fix: an average of 0.6, 0.7 and 0.8 is 0.7000000000000001 in a
        // float, and B ranked over A's 0.7; equal totals tie, in source order.
        let avg = format!("{split}\nagg = \"avg\"");
        let rows = json!({"r": [{"t": "W1", "k": "a", "v": 0.7}, {"t": "W1", "k": "b", "v": 0.6}, {"t": "W1", "k": "b", "v": 0.7}, {"t": "W1", "k": "b", "v": 0.8}]});
        let Data::Bump(b) = c2(&avg, rows) else { panic!() };
        assert_eq!(b.ranks[0], [Some(1), Some(2)]);
        // Last fix: "1e-1" and "2e-1" add up to 0.30000000000000004 and ranked over 0.3.
        let rows = json!({"r": [{"t": "W1", "k": "a", "v": 0.3}, {"t": "W1", "k": "b", "v": "1e-1"}, {"t": "W1", "k": "b", "v": "2e-1"}]});
        let Data::Bump(b) = c2(split, rows) else { panic!() };
        assert_eq!(b.ranks[0], [Some(1), Some(2)]);
        // A tie keeps the source order, whatever the names.
        let rows = json!({"r": [{"t": "W1", "k": "z", "v": 0.3}, {"t": "W1", "k": "a", "v": "3e-1"}]});
        let Data::Bump(b) = c2(split, rows) else { panic!() };
        assert_eq!((b.m.series.clone(), b.ranks[0].clone()), (vec!["z".to_string(), "a".to_string()], vec![Some(1), Some(2)]));
        // Review 10: -0.0 and 0.0 are equal, so they tie.
        let Data::Bump(b) = c2(spec, json!({"m": [{"t": "W1", "a": -0.0, "b": 0.0}]})) else { panic!() };
        assert_eq!(b.ranks[0], [Some(1), Some(2)]);
    }

    #[test]
    fn a_box_skips_words_but_says_when_a_sample_is_not_finite() {
        let spec = "kind = \"boxplot\"\nlabel = \"r[].g\"\nvalue = \"r[].ms\"";
        // Review 18: [1, "NaN", "inf"] read as n = 1 and a normal box.
        let e = eval(spec, json!({"r": [{"g": "api", "ms": [1, "NaN", "inf"]}]})).unwrap_err();
        assert!(e.contains("api") && e.contains("2 samples") && e.contains("NaN or infinite"), "{e}");
        // A word is still skipped, as documented.
        let Data::Boxes(b) = c2(spec, json!({"r": [{"g": "api", "ms": [1, "oops", 3]}]})) else { panic!() };
        assert_eq!(b[0].n, 2);
    }

    #[test]
    fn boxes_use_values_from_the_sample_and_mark_outliers() {
        let data = json!({"r": [{"g": "api", "ms": [1, 2, 3, 4, 5, 6, 7, 8, 100]}, {"g": "web", "ms": 10}]});
        let Data::Boxes(b) = c2("kind = \"boxplot\"\nlabel = \"r[].g\"\nvalue = \"r[].ms\"", data) else { panic!() };
        assert_eq!((b[0].q1, b[0].median, b[0].q3), (3.0, 5.0, 7.0));
        assert_eq!((b[0].lo, b[0].hi, b[0].outliers.clone()), (1.0, 8.0, vec![100.0]));
        assert_eq!((b[1].n, b[1].median), (1, 10.0));
    }

    #[test]
    fn an_icicle_says_when_rows_mix_schemes_or_one_is_negative() {
        // Review 11: a row with an id among rows with paths was dropped, and the total read 5.
        let e = eval("kind = \"icicle\"", json!([{"path": "eng/api", "value": 5}, {"id": "finance", "value": 6}])).unwrap_err();
        assert!(e.contains("row 2") && e.contains("path"), "{e}");
        let e = eval("kind = \"icicle\"", json!([{"path": "eng/api", "value": 5}, {"path": " / ", "value": 6}])).unwrap_err();
        assert!(e.contains("row 2"), "{e}");
        // Review 11: -5 and +6 on one path netted to 1 before the check.
        let e = eval("kind = \"icicle\"", json!([{"path": "eng/api", "value": -5}, {"path": "eng/api", "value": 6}])).unwrap_err();
        assert!(e.contains("row 1") && e.contains("negative"), "{e}");
        let e = eval("kind = \"icicle\"", json!([{"id": "a", "value": -5}, {"id": "a", "value": 6}])).unwrap_err();
        assert!(e.contains("row 1") && e.contains("negative"), "{e}");
    }

    #[test]
    fn icicles_build_from_paths_or_parents_and_sum_up() {
        let data = json!([{"path": "eng/infra", "value": 31}, {"path": "eng/web", "value": 20}, {"path": "sales", "value": 49}]);
        let Data::Icicle(t) = c2("kind = \"icicle\"", data) else { panic!() };
        assert_eq!(t.nodes[0].value, 100.0);
        let eng = t.order.iter().copied().find(|&k| t.nodes[k].name == "eng").unwrap();
        assert_eq!(t.nodes[eng].value, 51.0);
        assert_eq!(t.nodes[t.order[1]].name, "eng", "biggest first");
        let infra = t.order.iter().copied().find(|&k| t.nodes[k].name == "infra").unwrap();
        assert_eq!(t.path(infra), "all › eng › infra");
        // Parents after their children, and a loop that falls back to the root.
        let data = json!([{"id": "b", "parent": "a", "value": 2}, {"id": "a"}, {"id": "x", "parent": "y"}, {"id": "y", "parent": "x", "value": 1}]);
        let Data::Icicle(t) = c2("kind = \"icicle\"", data) else { panic!() };
        assert_eq!(t.nodes[0].value, 3.0);
        assert_eq!(t.depth(), 2);
    }
}
