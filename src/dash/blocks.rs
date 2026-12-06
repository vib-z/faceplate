//! Dashboard-level blocks, after shadcn's blocks: range toggles on charts,
//! metric tabs that drive a chart, tab groups, board filters, a sidebar,
//! the inspector's history and a bento grid. The spec parts are compiled
//! once here; everything here is pure. Drawing is in `ui/blocks.rs`.

use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::Value;

use std::collections::BTreeMap;

use super::mapping::{Agg, Expr, Format, NumFmt};
use super::spec::{Dashboard, Fetch, Kind, Panel, PanelSpec, Size, Source};
use crate::views;

/// One choice of a range toggle: its name as written (`30d`) and its span
/// in seconds; `None` is `all`.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub name: String,
    pub secs: Option<u64>,
}

impl Span {
    /// "last 30 days", "last 12 hours", "all time": in the unit as written.
    pub fn words(&self) -> String {
        if self.secs.is_none() {
            return "all time".into();
        }
        let (n, unit) = self.name.split_at(self.name.find(|c: char| !c.is_ascii_digit()).unwrap_or(0));
        let unit = match unit {
            "s" => "second",
            "m" => "minute",
            "h" => "hour",
            "d" => "day",
            "w" => "week",
            "mo" => "month",
            _ => "year",
        };
        match n.parse::<u64>().unwrap_or(1) {
            1 => format!("last {unit}"),
            n => format!("last {n} {unit}s"),
        }
    }
}

/// A panel's range toggle: the spans, the time of each row, and the span on
/// show (switched by the owner, so it lives with the compiled panel).
#[derive(Debug, Clone)]
pub struct Range {
    pub spans: Vec<Span>,
    pub by: Expr,
    pub active: usize,
}

impl Range {
    pub fn span(&self) -> &Span {
        &self.spans[self.active]
    }
}

/// A metric tab as written: the series it picks, and how to show it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardSpec {
    pub series: String,
    pub title: Option<String>,
    pub agg: Option<Agg>,
    pub format: Option<Format>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
}

/// A metric tab: a series of the driven chart reduced to one number.
#[derive(Debug, Clone)]
pub struct Card {
    pub series: String,
    pub title: String,
    pub agg: Agg,
    pub fmt: Option<NumFmt>,
}

/// Metric tabs: cards that choose which series a chart shows. The panel
/// evaluates as the chart does (`kind`), on a copy of its data paths.
#[derive(Debug, Clone)]
pub struct Tabs {
    pub drives: usize,
    /// The driven panel's title, so a board cut down to fewer panels (the
    /// gallery's captures) never drives the wrong one.
    pub driven: String,
    pub kind: Kind,
    pub cards: Vec<Card>,
    /// A driven column chart's every series: the tabs set the one it shows.
    pub all: Vec<(Expr, String)>,
    name: String,
    specs: Vec<CardSpec>,
}

/// A tab group: the panels it shows one at a time, by name as written and
/// by number once linked.
#[derive(Debug, Clone)]
pub struct Group {
    pub children: Vec<usize>,
    names: Vec<String>,
}

/// The blocks part of a compiled panel.
#[derive(Debug, Clone, Default)]
pub struct PanelCfg {
    pub range: Option<Range>,
    pub tabs: Option<Tabs>,
    pub group: Option<Group>,
    /// The detail drawer's history of the row open.
    pub history: Option<Expr>,
    /// The detail drawer's related panel.
    pub related: Option<Related>,
}

/// A panel whose rows the detail drawer lists when they share a key with
/// the row open: the panel by name as written, by number once linked, and
/// the key as read in this panel's row (`here`) and in its (`there`).
#[derive(Debug, Clone)]
pub struct Related {
    pub panel: usize,
    name: String,
    pub here: Expr,
    pub there: Expr,
}

impl PanelCfg {
    /// The paths a block reads in each row, which walk the panel's rows.
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        self.range.iter().map(|r| &r.by).chain(&self.history).chain(self.related.iter().map(|r| &r.here))
    }
}

/// A span name: `90s`, `12h`, `7d`, `4w`, `3mo`, `1y`, or `all`.
pub fn parse_span(s: &str) -> Result<Span> {
    let t = s.trim();
    if t == "all" {
        return Ok(Span { name: t.into(), secs: None });
    }
    let (n, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len()));
    let n: u64 = n.parse().map_err(|_| anyhow::anyhow!("range {s:?}: write a number and a unit, such as 30d"))?;
    let unit = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        "w" => 86_400 * 7,
        "mo" => 86_400 * 30,
        "y" => 86_400 * 365,
        _ => bail!("range {s:?}: the unit is s, m, h, d, w, mo or y (or the range is all)"),
    };
    if n == 0 {
        bail!("range {s:?} is empty");
    }
    // A window is measured in milliseconds, so a span must count in them.
    match n.checked_mul(unit).filter(|&secs| secs <= i64::MAX as u64 / 1000) {
        Some(secs) => Ok(Span { name: t.into(), secs: Some(secs) }),
        None => bail!("range {s:?} is longer than a dashboard can count"),
    }
}

pub fn compile(what: &str, p: &PanelSpec) -> Result<PanelCfg> {
    if (p.history.is_some() || p.related.is_some() || p.related_by.is_some()) && !matches!(p.kind, Kind::Table | Kind::List) {
        bail!("{what}: history and related are for table and list panels, whose rows open the detail drawer");
    }
    if p.kind == Kind::TabGroup {
        if p.panels.len() < 2 {
            bail!("{what}: a tab group needs panels, the ids or titles of two or more panels to show");
        }
        if p.source.is_some() || p.value.is_some() || p.label.is_some() || !p.ranges.is_empty() || p.drives.is_some() {
            bail!("{what}: a tab group shows other panels; give it no source, value, label, ranges or drives");
        }
        return Ok(PanelCfg { group: Some(Group { children: vec![], names: p.panels.clone() }), ..Default::default() });
    }
    if !p.panels.is_empty() {
        bail!("{what}: panels is for tab_group");
    }
    let tabs = match (p.kind, &p.drives) {
        (Kind::MetricTabs, None) => bail!("{what}: metric tabs need drives, the id of the chart they choose for"),
        (Kind::MetricTabs, Some(name)) => {
            if p.source.is_some() || p.value.is_some() || p.label.is_some() || !p.ranges.is_empty() {
                bail!("{what}: metric tabs read the chart they drive; give no source, value, label or ranges");
            }
            Some(Tabs { drives: usize::MAX, driven: String::new(), kind: Kind::Line, cards: vec![], all: vec![], name: name.clone(), specs: p.cards.clone() })
        }
        (_, Some(_)) => bail!("{what}: drives is for metric_tabs"),
        (_, None) if !p.cards.is_empty() => bail!("{what}: cards are for metric_tabs"),
        _ => None,
    };
    if let Some(t) = &tabs {
        return Ok(PanelCfg { tabs: Some(t.clone()), ..Default::default() });
    }
    let range = match (&p.range_by, p.ranges.is_empty()) {
        (None, true) if p.range.is_none() => None,
        (None, _) => bail!("{what}: ranges need range_by, the time of each row (days[].date)"),
        (Some(_), true) => bail!("{what}: range_by needs ranges, such as [\"7d\", \"30d\", \"90d\"]"),
        (Some(by), false) => {
            let spans = p.ranges.iter().map(|s| parse_span(s)).collect::<Result<Vec<_>>>().map_err(|e| e.context(what.to_string()))?;
            if spans.len() > 9 {
                bail!("{what}: at most 9 ranges");
            }
            for (k, s) in spans.iter().enumerate() {
                if spans[..k].iter().any(|o| o.name == s.name) {
                    bail!("{what}: range {:?} is listed twice", s.name);
                }
            }
            let active = match &p.range {
                Some(r) => spans
                    .iter()
                    .position(|s| s.name == r.trim())
                    .ok_or_else(|| anyhow::anyhow!("{what}: range {r:?} is not one of ranges"))?,
                None => spans.len() - 1,
            };
            let by = Expr::parse(by).map_err(|e| e.context(what.to_string()))?;
            Some(Range { spans, by, active })
        }
    };
    let history = p.history.as_deref().map(Expr::parse).transpose().map_err(|e| e.context(what.to_string()))?;
    let path = |s: &String| Expr::parse(s).map_err(|e| e.context(what.to_string()));
    let related = match (&p.related, &p.related_by) {
        (None, None) => None,
        (None, Some(_)) => bail!("{what}: related_by is for related, the panel whose rows it matches"),
        (Some(_), None) => bail!("{what}: related needs related_by, the key a row and its related rows share, as [\"this[].path\", \"that[].path\"]"),
        (Some(name), Some(by)) => {
            let [here, there] = by.as_slice() else {
                bail!("{what}: related_by is two paths, this panel's key and the related panel's, such as [\"services[].name\", \"audits[].service\"]");
            };
            Some(Related { panel: usize::MAX, name: name.clone(), here: path(here)?, there: path(there)? })
        }
    };
    Ok(PanelCfg { range, tabs, group: None, history, related })
}

/// Kinds a metric tab can drive: charts with a series per legend entry,
/// and a column chart, whose one series on show the tabs set.
fn drivable(kind: Kind) -> bool {
    matches!(kind, Kind::Line | Kind::Area | Kind::Bar | Kind::Stacked | Kind::Grouped | Kind::ColumnChart)
}

/// After every panel compiled: each metric tabs panel takes a copy of the
/// data paths of the chart it drives (its source, rows, series and range),
/// so it evaluates on its own and its cards cover what the chart shows.
pub fn link(specs: &[PanelSpec], panels: &mut [Panel]) -> Result<()> {
    for i in 0..panels.len() {
        let Some(tabs) = panels[i].blocks.tabs.clone() else { continue };
        let what = format!("panel {} {:?}", i + 1, panels[i].title);
        let d = specs
            .iter()
            .position(|s| s.id.as_deref() == Some(tabs.name.as_str()) || s.title == tabs.name)
            .ok_or_else(|| anyhow::anyhow!("{what}: drives {:?}, and no panel has that id or title", tabs.name))?;
        let driven = &panels[d];
        if d == i || !drivable(driven.kind) {
            bail!("{what}: drives {:?}, a {:?} panel; metric tabs drive a line, area, bar, stacked, grouped or column chart", tabs.name, driven.kind);
        }
        if driven.kind == Kind::ColumnChart && driven.chart.split_by.is_some() {
            bail!("{what}: {:?} splits its series by a field; a column chart the tabs drive names its series", tabs.name);
        }
        if driven.chart.series.len() < 2 && driven.chart.split_by.is_none() {
            bail!("{what}: {:?} shows one series; give it series or split_by so the cards have something to choose", tabs.name);
        }
        if panels.iter().enumerate().any(|(o, p)| o != i && p.blocks.tabs.as_ref().is_some_and(|t| t.drives == d)) {
            bail!("{what}: {:?} is driven by two metric tabs panels", tabs.name);
        }
        let names: Vec<&str> = driven.chart.series.iter().map(|(_, n)| n.as_str()).collect();
        let cards = tabs
            .specs
            .iter()
            .map(|c| {
                if driven.chart.split_by.is_none() && !names.contains(&c.series.as_str()) {
                    bail!("{what}: card {:?} names no series of {:?} ({})", c.series, tabs.name, names.join(", "));
                }
                let fmt = (c.format.is_some() || c.prefix.is_some() || c.suffix.is_some()).then(|| NumFmt {
                    format: c.format.unwrap_or_default(),
                    prefix: c.prefix.clone(),
                    suffix: c.suffix.clone(),
                });
                Ok(Card { series: c.series.clone(), title: c.title.clone().unwrap_or_else(|| c.series.clone()), agg: c.agg.unwrap_or(Agg::Sum), fmt })
            })
            .collect::<Result<Vec<_>>>()?;
        let own = panels[i].clone();
        let mut t = driven.clone();
        t.id = own.id;
        t.title = own.title;
        t.kind = Kind::MetricTabs;
        t.size = if specs[i].size.is_none() { Size::Full } else { own.size };
        t.height = own.height;
        t.color = own.color;
        t.priority = own.priority;
        t.warn = own.warn;
        t.bad = own.bad;
        if specs[i].format.is_some() || specs[i].prefix.is_some() || specs[i].suffix.is_some() {
            t.fmt = own.fmt;
        }
        // A column chart shows one series at a time: the tabs read every
        // one as a line does, and the chart starts on the first card's.
        let (kind, all) = match driven.kind {
            Kind::ColumnChart => (Kind::Line, driven.chart.series.clone()),
            k => (k, vec![]),
        };
        if !all.is_empty() {
            let first = cards.first().map_or(all[0].1.clone(), |c| c.series.clone());
            panels[d].chart.series.retain(|(_, n)| *n == first);
        }
        t.blocks.tabs = Some(Tabs { drives: d, driven: panels[d].title.clone(), kind, cards, all, ..tabs });
        panels[i] = t;
    }
    let mut held: Vec<(usize, usize)> = vec![];
    for g in 0..panels.len() {
        let Some(group) = panels[g].blocks.group.clone() else { continue };
        let what = format!("panel {} {:?}", g + 1, panels[g].title);
        let mut children = vec![];
        for name in &group.names {
            let c = specs
                .iter()
                .position(|s| s.id.as_deref() == Some(name.as_str()) || s.title == *name)
                .ok_or_else(|| anyhow::anyhow!("{what}: shows {name:?}, and no panel has that id or title"))?;
            if panels[c].blocks.group.is_some() {
                bail!("{what}: shows {name:?}, a tab group; a group holds panels, not groups");
            }
            if children.contains(&c) {
                bail!("{what}: shows {name:?} twice");
            }
            if let Some(&(_, other)) = held.iter().find(|(h, _)| *h == c) {
                bail!("{what}: {name:?} is already in the group {:?}; a panel sits in one group", panels[other].title);
            }
            held.push((c, g));
            children.push(c);
        }
        if specs[g].size.is_none() {
            panels[g].size = panels[children[0]].size;
        }
        panels[g].blocks.group = Some(Group { children, ..group });
    }
    for i in 0..panels.len() {
        let Some(rel) = panels[i].blocks.related.clone() else { continue };
        let what = format!("panel {} {:?}", i + 1, panels[i].title);
        let r = specs
            .iter()
            .position(|s| s.id.as_deref() == Some(rel.name.as_str()) || s.title == rel.name)
            .ok_or_else(|| anyhow::anyhow!("{what}: related {:?}, and no panel has that id or title", rel.name))?;
        if r == i {
            bail!("{what}: related names the panel itself");
        }
        panels[i].blocks.related = Some(Related { panel: r, ..rel });
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// How many times `metrics` reduced a chart's series, for the test that
    /// a draw does not.
    pub static REDUCED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A metric tabs panel as the chart it copies, for evaluation.
pub fn as_driven(panel: &Panel) -> Option<Panel> {
    let t = panel.blocks.tabs.as_ref()?;
    (panel.kind == Kind::MetricTabs).then(|| Panel { kind: t.kind, ..panel.clone() })
}

/// One card as shown: its title, its number over the window and over the
/// window before (when there is one), and how to write them.
#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
    pub title: String,
    pub series: String,
    pub value: Option<f64>,
    pub prior: Option<f64>,
    pub fmt: NumFmt,
}

/// The cards of a metric tabs panel from its data (a chart's matrix): the
/// spec's cards, or one per series summed.
pub fn metrics(tabs: &Tabs, fmt: &NumFmt, now: &super::model::PanelData, prior: Option<&super::model::PanelData>) -> Vec<Metric> {
    use super::model::PanelData;
    #[cfg(test)]
    REDUCED.with(|n| n.set(n.get() + 1));
    let PanelData::Matrix(m) = now else { return vec![] };
    let cards: Vec<Card> = if tabs.cards.is_empty() {
        m.series.iter().map(|s| Card { series: s.clone(), title: s.clone(), agg: Agg::Sum, fmt: None }).collect()
    } else {
        tabs.cards.clone()
    };
    let reduce = |d: Option<&PanelData>, c: &Card| -> Option<f64> {
        let Some(PanelData::Matrix(m)) = d else { return None };
        let s = m.series.iter().position(|n| *n == c.series)?;
        let vals: Vec<Value> = (0..m.labels.len()).filter_map(|l| m.values[l][s]).map(Value::from).collect();
        let v = super::mapping::aggregate(c.agg, &vals)?;
        super::mapping::to_number(&v).filter(|v| v.is_finite())
    };
    cards
        .iter()
        .map(|c| Metric {
            title: c.title.clone(),
            series: c.series.clone(),
            value: reduce(Some(now), c),
            prior: reduce(prior, c),
            fmt: c.fmt.clone().unwrap_or_else(|| fmt.clone()),
        })
        .collect()
}

/// Which window a ranged panel is evaluated in: a range (None: the one on
/// show) and how many windows back from the newest row (0: the window
/// itself, 1: the one before it, for the delta).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct At {
    pub span: Option<usize>,
    pub back: u32,
}

/// The rows inside a range window. Rows without a readable time cannot be
/// placed, so a window leaves them out; `all` keeps every row. None for
/// the window before `all`, and for a window before that the data does not
/// cover (its oldest time is inside the window or after it), so no change
/// is measured against part of a window; a covered one counts, however
/// few rows it holds.
pub fn window<'a>(cfg: &PanelCfg, rows: Vec<&'a Value>, skip: usize, at: At) -> Option<Vec<&'a Value>> {
    let Some(r) = &cfg.range else { return Some(rows) };
    let back = at.back;
    let span = at.span.and_then(|k| r.spans.get(k)).unwrap_or(r.span());
    let Some(secs) = span.secs else {
        return (back == 0).then_some(rows);
    };
    // To the precision a time was written in: rounding it, to a second or
    // a millisecond, would move it across the edge.
    let at: Vec<Option<i128>> = rows.iter().map(|row| super::collab::epoch_ns(&r.by.at(row, skip))).collect();
    let Some(newest) = at.iter().flatten().max().copied() else { return Some(vec![]) };
    let span = i128::from(secs) * 1_000_000_000;
    // Edges past the clock's range clamp: no time lies beyond them.
    let inside = |back: u32, t: &Option<i128>| {
        let end = newest.saturating_sub(span.saturating_mul(i128::from(back)));
        t.is_some_and(|t| t > end.saturating_sub(span) && t <= end)
    };
    let start = newest.saturating_sub(span.saturating_mul(i128::from(back) + 1));
    if back > 0 && at.iter().flatten().min().is_some_and(|&oldest| oldest > start) {
        return None;
    }
    Some(rows.into_iter().zip(at).filter(|(_, t)| inside(back, t)).map(|(row, _)| row).collect())
}

/// Why a window before has no data: the data starts inside it.
pub const NOT_COVERED: &str = "the data starts inside the window before";

/// The sum a range caption reports: a number's value, a series' points,
/// every shown cell of a chart with several series, a combo's bars, each
/// bullet's value, a histogram's count, or a table's or list's rows.
pub fn total(d: &super::model::PanelData, hidden: &dyn Fn(&str) -> bool) -> Option<f64> {
    use super::charts2_model::Data;
    use super::model::PanelData;
    let cells = |m: &super::charts_model::Matrix, series: &mut dyn Iterator<Item = usize>| -> f64 {
        series.filter(|s| !hidden(&m.series[*s])).map(|s| (0..m.labels.len()).map(|l| m.values[l][s].unwrap_or(0.0)).sum::<f64>()).sum()
    };
    let t = match d {
        PanelData::Kpi(v) => super::mapping::to_number(v)?,
        PanelData::Gauge { value, .. } => *value,
        PanelData::Series(pts) => pts.iter().map(|p| p.value).sum(),
        PanelData::Matrix(m) => cells(m, &mut (0..m.series.len())),
        // The bars: the line beside them is on another axis.
        PanelData::Charts2(Data::Combo(c)) => cells(&c.m, &mut (0..c.m.series.len().min(1))),
        PanelData::Bullets(rows) => rows.iter().map(|r| r.value).sum(),
        PanelData::Histogram { bins, .. } => bins.iter().map(|p| p.value).sum(),
        PanelData::Scorecard(s) => s.value,
        PanelData::Table { rows, .. } => rows.len() as f64,
        PanelData::List(items) => items.len() as f64,
        _ => return None,
    };
    t.is_finite().then_some(t)
}

/// A change as glyph, sign and percent: `▲ +8.1%`, `▼ −2.0%`, `■ 0.0% flat`,
/// `▲ new` from nothing; None when there is nothing to compare.
pub fn delta(now: f64, before: Option<f64>) -> Option<(String, std::cmp::Ordering)> {
    use std::cmp::Ordering;
    let b = before.filter(|b| b.is_finite())?;
    if !now.is_finite() {
        return None;
    }
    if b == 0.0 {
        return match now.total_cmp(&0.0) {
            Ordering::Greater => Some(("▲ new".to_string(), Ordering::Greater)),
            Ordering::Less => Some(("▼ new".to_string(), Ordering::Less)),
            Ordering::Equal => None,
        };
    }
    let pct = (now - b) / b.abs() * 100.0;
    Some(match pct {
        p if p.abs() < 0.05 => ("■ 0.0% flat".into(), Ordering::Equal),
        p if p > 0.0 => (format!("▲ +{}", pct_text(p)), Ordering::Greater),
        p => (format!("▼ −{}", pct_text(-p)), Ordering::Less),
    })
}

/// A percent with one decimal, or none from 1,000% up.
fn pct_text(p: f64) -> String {
    if p >= 1000.0 {
        format!("{}%", super::mapping::fmt_num(p.round(), &super::mapping::NumFmt::default()))
    } else {
        format!("{p:.1}%")
    }
}

// ---------------------------------------------------------------------------
// Sidebar
// ---------------------------------------------------------------------------

/// `nav`: how a board with pages names them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Nav {
    /// A tab row under the header.
    #[default]
    Tabs,
    /// A rail down the left with each page's glyph, title and problems.
    Sidebar,
}

/// A page's glyph: the one given, else its title's first letter, else ◆.
/// One cell wide, so the folded rail lines up.
pub fn glyph(title: &str, given: Option<&str>) -> Result<char> {
    let one = |c: char| ratatui::text::Span::raw(c.to_string()).width() == 1;
    match given {
        Some(g) => match g.chars().collect::<Vec<_>>()[..] {
            [c] if one(c) => Ok(c),
            _ => bail!("glyph is one narrow character, such as \"◆\", not {g:?}"),
        },
        None => Ok(title.chars().next().filter(|c| c.is_alphanumeric() && one(*c)).map_or('◆', |c| c.to_uppercase().next().unwrap_or(c))),
    }
}

// ---------------------------------------------------------------------------
// Bento layout
// ---------------------------------------------------------------------------

/// `layout`: the board's panels on a grid, each a rectangle of cells.
#[derive(Debug, Clone, PartialEq)]
pub struct Bento {
    pub cols: u16,
    pub rows: u16,
    /// Each panel's rectangle, in reading order (its first cell's).
    pub areas: Vec<Area>,
}

/// A panel's cells on the grid: from column `x` and row `y`, `w` by `h`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub panel: usize,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

/// A board's `layout` rows, a letter a cell: `a` is the first panel, `b`
/// the second, and `.` an empty cell. A panel a tab group holds (`held`
/// names its group) takes the group's place, so it has no cells of its
/// own. None without a layout.
pub fn bento(layout: &[String], titles: &[String], held: &[Option<String>], pages: bool) -> Result<Option<Bento>> {
    if layout.is_empty() {
        return Ok(None);
    }
    if pages {
        bail!("layout places every panel; a board with [[page]] blocks has no layout");
    }
    if titles.len() > 26 {
        bail!("layout places up to 26 panels, a to z; this board has {}", titles.len());
    }
    let grid: Vec<Vec<char>> = layout.iter().map(|r| r.trim().chars().collect()).collect();
    let cols = grid[0].len();
    if cols == 0 || grid.iter().any(|r| r.len() != cols) {
        bail!("layout: every row is as long, a letter a cell, such as [\"abb\", \"acd\"]");
    }
    if cols > 12 || grid.len() > 12 {
        bail!("layout: at most 12 columns and 12 rows");
    }
    let letter = |k: usize| (b'a' + k as u8) as char;
    let mut areas: Vec<Area> = vec![];
    for (y, row) in grid.iter().enumerate() {
        for (x, &c) in row.iter().enumerate() {
            if c == '.' {
                continue;
            }
            if !c.is_ascii_lowercase() {
                bail!("layout: {c:?} is not a panel; a is the first panel, b the second, and . an empty cell");
            }
            let k = (c as u8 - b'a') as usize;
            if k >= titles.len() {
                bail!("layout: {c:?} is panel {}, and the board has {}", k + 1, titles.len());
            }
            if let Some(Some(group)) = held.get(k) {
                bail!("layout: {c:?} ({:?}) is a tab of the group {group:?}, which holds its place; give its cells to the group", titles[k]);
            }
            if areas.iter().any(|a| a.panel == k) {
                continue;
            }
            let w = row[x..].iter().take_while(|&&d| d == c).count();
            let h = grid[y..].iter().take_while(|r| r[x] == c).count();
            areas.push(Area { panel: k, x: x as u16, y: y as u16, w: w as u16, h: h as u16 });
        }
    }
    for a in &areas {
        let c = letter(a.panel);
        for (y, row) in grid.iter().enumerate() {
            for (x, &d) in row.iter().enumerate() {
                let (x, y) = (x as u16, y as u16);
                let inside = (a.x..a.x + a.w).contains(&x) && (a.y..a.y + a.h).contains(&y);
                if (d == c) != inside {
                    bail!("layout: {c:?} ({:?}) is not a rectangle", titles[a.panel]);
                }
            }
        }
    }
    if let Some(k) = (0..titles.len()).find(|&k| held.get(k).is_none_or(Option::is_none) && !areas.iter().any(|a| a.panel == k)) {
        bail!("layout: panel {} {:?} has no cells; give it some as {:?}", k + 1, titles[k], letter(k));
    }
    Ok(Some(Bento { cols: cols as u16, rows: grid.len() as u16, areas }))
}

// ---------------------------------------------------------------------------
// Board filters
// ---------------------------------------------------------------------------

/// `[[filter]]`: a choice the board's sources take as `{filter.<id>}`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterSpec {
    pub id: String,
    pub title: Option<String>,
    pub options: Vec<String>,
    pub default: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Filter {
    pub id: String,
    pub title: String,
    pub options: Vec<String>,
    /// The choice the board shows: the last one whose data landed.
    pub active: usize,
    /// A choice whose data is still on its way.
    pub choosing: Option<usize>,
}

impl Filter {
    /// The value the board shows and saves.
    pub fn value(&self) -> &str {
        &self.options[self.active]
    }

    /// The value its sources are filled with: a choice on its way, else the value.
    fn wanted(&self) -> &str {
        &self.options[self.choosing.unwrap_or(self.active)]
    }
}

/// The board's filters, and the sources that take them.
#[derive(Debug, Clone, Default)]
pub struct Filters {
    pub list: Vec<Filter>,
    pub takers: Vec<Taker>,
}

/// A source that takes a filter: its index and id, its fetch as written
/// (the `{filter.…}` left in) and the filters it names.
#[derive(Debug, Clone)]
pub struct Taker {
    pub source: usize,
    pub id: String,
    pub fetch: Fetch,
    pub uses: Vec<usize>,
}

impl Filters {
    /// The sources that take filter `f`.
    pub fn takers_of(&self, f: usize) -> Vec<usize> {
        self.takers.iter().filter(|t| t.uses.contains(&f)).map(|t| t.source).collect()
    }

    /// Every taker filled with `list`'s values passes the checks a source
    /// passes: it only reads and names no secret. A file path also stays
    /// inside the board's folder: no root and no `..`.
    pub fn check(&self, list: &[Filter]) -> Result<()> {
        self.takers.iter().try_for_each(|t| {
            let what = format!("source {:?}", t.id);
            let fetch = fill(&t.fetch, list);
            super::spec::check_fetch(&what, &fetch)?;
            if let Fetch::File(p) = &fetch
                && !p.components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir))
            {
                bail!("{what}: {:?} leaves the board's folder, and a file path filled from a filter stays inside it", p.display().to_string());
            }
            Ok(())
        })
    }

    /// The chosen value of each filter, by id: what persists per board.
    pub fn saved(&self) -> BTreeMap<String, String> {
        self.list.iter().map(|f| (f.id.clone(), f.value().to_string())).collect()
    }

    /// Choose saved values again; one no longer among a filter's options
    /// is dropped and the default stays, and values that together fail a
    /// source's checks leave every default.
    pub fn restore(&mut self, saved: &BTreeMap<String, String>) {
        let mut list = self.list.clone();
        for f in &mut list {
            if let Some(k) = saved.get(&f.id).and_then(|v| f.options.iter().position(|o| o == v)) {
                f.active = k;
            }
        }
        if self.check(&list).is_ok() {
            self.list = list;
        }
    }
}

const MAX_OPTIONS: usize = 20;

/// Each `{filter.<id>}` a template holds, as its byte range and id, in order.
fn placeholders(s: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    const OPEN: &str = "{filter.";
    let mut out = vec![];
    let mut from = 0;
    while let Some(at) = s[from..].find(OPEN).map(|a| from + a) {
        let id = at + OPEN.len();
        let Some(end) = s[id..].find('}').map(|e| id + e) else { break };
        out.push((at..end + 1, &s[id..end]));
        from = end + 1;
    }
    out
}

/// The filter ids a string names, in order.
fn named(s: &str) -> Vec<&str> {
    placeholders(s).into_iter().map(|p| p.1).collect()
}

fn strings(fetch: &Fetch) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.clone()),
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            Value::Object(o) => o.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    match fetch {
        Fetch::Exec(argv) => argv.clone(),
        Fetch::File(p) => vec![p.to_string_lossy().into_owned()],
        Fetch::Agents(_) => vec![],
        Fetch::Tool { args, .. } => {
            let mut out = vec![];
            walk(args, &mut out);
            out
        }
    }
}

/// The template with each placeholder it holds replaced by its filter's
/// value, as it is: a value is never read for placeholders.
fn fill_str(s: &str, list: &[Filter]) -> String {
    let mut out = String::new();
    let mut last = 0;
    for (at, id) in placeholders(s) {
        if let Some(f) = list.iter().find(|f| f.id == id) {
            out.push_str(&s[last..at.start]);
            out.push_str(f.wanted());
            last = at.end;
        }
    }
    out + &s[last..]
}

fn fill_value(v: &Value, list: &[Filter]) -> Value {
    match v {
        Value::String(s) => Value::String(fill_str(s, list)),
        Value::Array(a) => Value::Array(a.iter().map(|x| fill_value(x, list)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), fill_value(x, list))).collect()),
        other => other.clone(),
    }
}

/// A fetch with every `{filter.<id>}` replaced by the filter's value.
pub fn fill(fetch: &Fetch, list: &[Filter]) -> Fetch {
    match fetch {
        Fetch::Exec(argv) => Fetch::Exec(argv.iter().map(|a| fill_str(a, list)).collect()),
        Fetch::File(p) => Fetch::File(fill_str(&p.to_string_lossy(), list).into()),
        Fetch::Tool { via, tool, args } => Fetch::Tool { via: via.clone(), tool: tool.clone(), args: fill_value(args, list) },
        Fetch::Agents(r) => Fetch::Agents(r.clone()),
    }
}

/// Compile the board's filters and fill the sources that take them with
/// each filter's default. Every problem goes to `note`.
pub fn filters(specs: &[FilterSpec], sources: &mut [Source], note: &mut impl FnMut(Result<()>)) -> Filters {
    let mut list: Vec<Filter> = vec![];
    for (k, f) in specs.iter().enumerate() {
        let what = format!("filter {} ({:?})", k + 1, f.id);
        let r = (|| {
            if !views::valid_name(&f.id) {
                bail!("{what}: id must be 1-64 letters, digits, - or _");
            }
            if list.iter().any(|o| o.id == f.id) {
                bail!("{what}: the id is used twice");
            }
            if f.options.is_empty() || f.options.len() > MAX_OPTIONS {
                bail!("{what}: give 1 to {MAX_OPTIONS} options");
            }
            for (j, o) in f.options.iter().enumerate() {
                if o.trim().is_empty() {
                    bail!("{what}: an option is empty");
                }
                if f.options[..j].contains(o) {
                    bail!("{what}: {o:?} is an option twice");
                }
                if views::looks_secret(o) {
                    bail!("{what}: {o:?} looks like it holds a secret, and spec files never hold secrets");
                }
            }
            let active = match &f.default {
                Some(d) => f.options.iter().position(|o| o == d).ok_or_else(|| anyhow::anyhow!("{what}: the default {d:?} is not one of its options"))?,
                None => 0,
            };
            let title = f.title.clone().unwrap_or_else(|| {
                let mut c = f.id.chars();
                c.next().map(|h| h.to_uppercase().chain(c).collect()).unwrap_or_default()
            });
            list.push(Filter { id: f.id.clone(), title, options: f.options.clone(), active, choosing: None });
            Ok(())
        })();
        note(r);
    }
    let mut takers = vec![];
    for (i, s) in sources.iter_mut().enumerate() {
        let what = format!("source {:?}", s.id);
        let texts = strings(&s.fetch);
        let mut uses = vec![];
        for id in texts.iter().flat_map(|t| named(t)) {
            match list.iter().position(|f| f.id == id) {
                Some(f) if !uses.contains(&f) => uses.push(f),
                Some(_) => {}
                None => note(Err(anyhow::anyhow!("{what}: no filter {id:?} (filters: {})", list.iter().map(|f| f.id.as_str()).collect::<Vec<_>>().join(", ")))),
            }
        }
        if uses.is_empty() {
            continue;
        }
        if matches!(&s.fetch, Fetch::Exec(argv) if argv.first().is_some_and(|p| !named(p).is_empty())) {
            note(Err(anyhow::anyhow!("{what}: the program cannot be a {{filter}}")));
        }
        takers.push(Taker { source: i, id: s.id.clone(), fetch: s.fetch.clone(), uses });
        s.filled = true;
        s.fetch = fill(&s.fetch, &list);
    }
    let filters = Filters { list, takers };
    for (k, f) in filters.list.iter().enumerate() {
        if !filters.takers.iter().any(|t| t.uses.contains(&k)) {
            note(Err(anyhow::anyhow!("filter {:?}: no source takes it; put {{filter.{}}} in a source's args, exec or file", f.id, f.id)));
        }
        // Each value, with the other filters at their defaults, is checked
        // as the source it fills in.
        for (j, o) in f.options.iter().enumerate() {
            let mut list = filters.list.clone();
            list[k].active = j;
            note(filters.check(&list).map_err(|e| e.context(format!("filter {:?} = {o:?}", f.id))));
        }
    }
    filters
}

/// Fill the sources that take filter `f` (every taker when `None`) with the
/// filters' values. The sources filled; an exec source's command must be
/// resolved again before it runs.
pub fn apply(dash: &mut Dashboard, f: Option<usize>) -> Vec<usize> {
    let mut out = vec![];
    for t in &dash.filters.takers {
        if f.is_none_or(|f| t.uses.contains(&f)) {
            dash.sources[t.source].fetch = fill(&t.fetch, &dash.filters.list);
            out.push(t.source);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Review finding 4: a value that holds another filter's placeholder
    /// goes in as it is, and adds no dependency on that filter.
    #[test]
    fn a_value_goes_in_as_it_is_and_names_no_other_filter() {
        let spec = r#"title = "t"
[[filter]]
id = "a"
options = ["x{filter.b}", "y"]
[[filter]]
id = "b"
options = ["1", "2"]
[[source]]
id = "s"
exec = ["echo", "{filter.a}"]
[[source]]
id = "u"
exec = ["echo", "{filter.b}-{filter.a}"]
[[panel]]
title = "S"
source = "s"
kind = "text"
[[panel]]
title = "U"
source = "u"
kind = "text"
"#;
        let d = super::super::spec::Dashboard::parse(spec).unwrap();
        let argv = |s: usize| match &d.sources[s].fetch {
            Fetch::Exec(a) => a[1].clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!((argv(0), argv(1)), ("x{filter.b}".to_string(), "1-x{filter.b}".to_string()));
        assert_eq!((d.filters.takers_of(0), d.filters.takers_of(1)), (vec![0, 1], vec![1]));
    }

    fn cfg(ranges: &[&str], active: usize) -> PanelCfg {
        PanelCfg {
            range: Some(Range {
                spans: ranges.iter().map(|s| parse_span(s).unwrap()).collect(),
                by: Expr::parse("days[].date").unwrap(),
                active,
            }),
            tabs: None,
            group: None,
            history: None,
            related: None,
        }
    }

    #[test]
    fn spans_read_their_units_and_say_their_window_in_words() {
        assert_eq!(parse_span("7d").unwrap().secs, Some(7 * 86_400));
        assert_eq!(parse_span("3mo").unwrap().secs, Some(90 * 86_400));
        assert_eq!(parse_span("all").unwrap().secs, None);
        assert_eq!(parse_span("30d").unwrap().words(), "last 30 days");
        assert_eq!(parse_span("7d").unwrap().words(), "last 7 days", "not a week: the unit as written");
        assert_eq!(parse_span("3mo").unwrap().words(), "last 3 months");
        assert_eq!(parse_span("1w").unwrap().words(), "last week");
        assert_eq!(parse_span("12h").unwrap().words(), "last 12 hours");
        assert_eq!(parse_span("all").unwrap().words(), "all time");
        for bad in ["", "d", "0d", "7x", "-1d", "7 d"] {
            assert!(parse_span(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_window_ends_at_the_newest_row_and_the_one_before_follows_it() {
        let days: Vec<Value> = (1..=20).map(|d| json!({"date": format!("2026-06-{d:02}"), "n": d})).collect();
        let rows: Vec<&Value> = days.iter().collect();
        let n = |c: &PanelCfg, back| -> Option<Vec<i64>> {
            window(c, rows.clone(), 2, At { span: None, back }).map(|w| w.iter().map(|r| r["n"].as_i64().unwrap()).collect())
        };
        assert_eq!(n(&cfg(&["7d", "all"], 0), 0), Some((14..=20).collect()));
        assert_eq!(n(&cfg(&["7d", "all"], 0), 1), Some((7..=13).collect()));
        assert_eq!(n(&cfg(&["7d", "all"], 0), 3), None, "before the data starts");
        assert_eq!(n(&cfg(&["14d"], 0), 1), None, "the data starts inside it: partial, no change");
        assert_eq!(n(&cfg(&["7d", "all"], 1), 0).unwrap().len(), 20, "all keeps every row");
        assert_eq!(n(&cfg(&["7d", "all"], 1), 1), None, "all has nothing before it");
        // Newest-first data and rows with no time: the window is by time.
        let mut mixed = days.clone();
        mixed.reverse();
        mixed.push(json!({"date": "not a date", "n": 99}));
        let rows: Vec<&Value> = mixed.iter().collect();
        let got: Vec<i64> = window(&cfg(&["3d"], 0), rows.clone(), 2, At::default()).unwrap().iter().map(|r| r["n"].as_i64().unwrap()).collect();
        assert_eq!(got, [20, 19, 18]);
        // Another range than the one on show, for its total.
        let other = window(&cfg(&["3d", "7d"], 0), rows, 2, At { span: Some(1), back: 0 }).unwrap();
        assert_eq!(other.len(), 7);
    }

    #[test]
    fn deltas_carry_a_glyph_a_sign_and_never_divide_by_nothing() {
        assert_eq!(delta(108.1, Some(100.0)).unwrap().0, "▲ +8.1%");
        assert_eq!(delta(98.0, Some(100.0)).unwrap().0, "▼ −2.0%");
        assert_eq!(delta(100.0, Some(100.0)).unwrap().0, "■ 0.0% flat");
        assert_eq!(delta(5.0, Some(0.0)).unwrap().0, "▲ new");
        assert_eq!(delta(0.0, Some(0.0)), None);
        assert_eq!(delta(5.0, None), None);
        assert_eq!(delta(f64::NAN, Some(1.0)), None);
        assert_eq!(delta(1.0, Some(f64::INFINITY)), None);
        assert_eq!(delta(-50.0, Some(-100.0)).unwrap().0, "▲ +50.0%", "against the size of the base");
        assert_eq!(delta(30_000.0, Some(1.0)).unwrap().0, "▲ +2,999,900%");
    }

    #[test]
    fn filters_fill_tool_arguments_deep_and_leave_other_braces_alone() {
        let list = vec![
            Filter { id: "range".into(), title: "Range".into(), options: vec!["7d".into(), "30d".into()], active: 1, choosing: None },
            Filter { id: "region".into(), title: "Region".into(), options: vec!["eu".into()], active: 0, choosing: None },
        ];
        let tool = Fetch::Tool {
            via: super::super::spec::Via::Exec,
            tool: "report".into(),
            args: json!({"window": "{filter.range}", "where": ["region={filter.region}", "{a: .b}"], "n": 3}),
        };
        let Fetch::Tool { args, .. } = fill(&tool, &list) else { unreachable!() };
        assert_eq!(args, json!({"window": "30d", "where": ["region=eu", "{a: .b}"], "n": 3}));
        assert_eq!(named("{filter.range}-{filter.region}.json {x}"), ["range", "region"]);
        let mut f = Filters { list, takers: vec![] };
        f.restore(&[("range".to_string(), "7d".to_string()), ("region".to_string(), "gone".to_string())].into());
        assert_eq!((f.list[0].value(), f.list[1].value()), ("7d", "eu"));
    }

}
