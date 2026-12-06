//! The chart kinds beyond kpi, bar, line, sparkline, pie and gauge: the panel
//! fields they add, which fields each kind needs, and how a tool result becomes
//! the data they draw. Pure.

use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

use super::mapping::{Agg, Expr, NumFmt, Step, aggregate, display, fmt_num, to_number};
use super::model::{PanelData, Point, reduce, series};
use super::spec::{ColumnSpec, Kind, Max, MaxSpec, Panel, PanelSpec, Sort};

/// A panel's chart fields, compiled.
#[derive(Debug, Clone, Default)]
pub struct Chart {
    /// Paths and their legend names.
    pub series: Vec<(Expr, String)>,
    pub split_by: Option<Expr>,
    pub bins: Option<usize>,
    pub x: Option<Expr>,
    pub y: Option<Expr>,
    /// Open, high, low, close: empty or all four.
    pub ohlc: Vec<Expr>,
    pub target: Option<Max>,
    pub compare: Option<Max>,
    pub bands: Vec<f64>,
    pub src: Option<String>,
    /// A gauge drawn as a dial.
    pub dial: bool,
    /// Timeline, uptime, map and flow: rows read by role.
    pub plot: Option<super::plots::Config>,
    /// The charts2 kinds' own options and roles.
    pub c2: Option<super::charts2_model::Config>,
}

impl Chart {
    /// Every path of the chart fields, for the panel's same-rows check.
    pub fn exprs(&self) -> Vec<&Expr> {
        let mut out: Vec<&Expr> = self.series.iter().map(|(e, _)| e).collect();
        out.extend([&self.split_by, &self.x, &self.y].into_iter().flatten());
        out.extend(&self.ohlc);
        if let Some(c) = &self.c2 {
            out.extend(c.exprs());
        }
        // A target or compare without `[]` is read once from the result.
        for m in [&self.target, &self.compare].into_iter().flatten() {
            if let Max::Expr(e) = m
                && e.prefix().is_some()
            {
                out.push(e);
            }
        }
        out
    }
}

fn last_key(e: &Expr) -> String {
    match e.alts[0].steps.iter().rev().find_map(|s| match s {
        Step::Key(k) => Some(k.clone()),
        _ => None,
    }) {
        Some(k) => k,
        None => e.src.clone(),
    }
}

/// Compile the chart fields and check that the kind has what it needs and
/// nothing it ignores.
pub fn compile(what: &str, p: &PanelSpec, _fmt: &NumFmt) -> Result<Chart> {
    let ctx = |e: anyhow::Error| e.context(what.to_string());
    let expr = |s: &Option<String>| s.as_deref().map(Expr::parse).transpose().map_err(ctx);
    let max = |m: &Option<MaxSpec>| -> Result<Option<Max>> {
        Ok(match m {
            None => None,
            Some(MaxSpec::Number(n)) => Some(Max::Number(*n)),
            Some(MaxSpec::Path(s)) => Some(Max::Expr(Expr::parse(s).map_err(ctx)?)),
        })
    };
    let series = p
        .series
        .iter()
        .map(|c| {
            let (path, title) = match c {
                ColumnSpec::Path(path) => (path, None),
                ColumnSpec::Full { path, title, .. } => (path, title.clone()),
            };
            let e = Expr::parse(path).map_err(ctx)?;
            let name = title.unwrap_or_else(|| last_key(&e));
            Ok((e, name))
        })
        .collect::<Result<Vec<_>>>()?;
    let ohlc = [&p.open, &p.high, &p.low, &p.close]
        .into_iter()
        .map(|s| expr(s))
        .collect::<Result<Vec<_>>>()?;
    let given = ohlc.iter().filter(|e| e.is_some()).count();
    let chart = Chart {
        series,
        split_by: expr(&p.split_by)?,
        bins: p.bins,
        x: expr(&p.x)?,
        y: expr(&p.y)?,
        ohlc: if given == 4 {
            ohlc.into_iter().flatten().collect()
        } else {
            vec![]
        },
        target: max(&p.target)?,
        compare: max(&p.compare)?,
        bands: p.bands.clone(),
        src: p.src.clone(),
        dial: p.dial.unwrap_or(false),
        plot: super::plots::compile(p).map_err(ctx)?,
        c2: None,
    };

    let k = p.kind;
    if k.is_charts2() {
        let mut chart = chart;
        chart.c2 = Some(super::charts2_model::compile(what, p, &chart)?);
        return Ok(chart);
    }
    let need = |ok: bool, msg: &str| {
        if ok {
            Ok(())
        } else {
            Err(anyhow::anyhow!("{what}: {msg}"))
        }
    };
    let only = |set: bool, field: &str, kinds: &[Kind], names: &str| {
        need(
            !set || kinds.contains(&k),
            &format!("{field} works on {names} panels"),
        )
    };
    use Kind::*;
    let multi = [Line, Bar, Stacked, Grouped, Area, Heatmap, Multiples];
    let multi_names = "line, bar, stacked, grouped, area, heatmap and multiples";
    only(!chart.series.is_empty(), "series", &multi, multi_names)?;
    only(chart.split_by.is_some(), "split_by", &multi, multi_names)?;
    only(chart.bins.is_some(), "bins", &[Histogram], "histogram")?;
    only(chart.x.is_some() || chart.y.is_some(), "x and y", &[Scatter], "scatter")?;
    only(given > 0, "open, high, low and close", &[Candles], "candles")?;
    only(chart.target.is_some(), "target", &[Bullet, Scorecard, Line, Gauge], "line, gauge, bullet and scorecard")?;
    only(chart.compare.is_some(), "compare", &[Scorecard, StatCard], "scorecard and stat_card")?;
    only(!chart.bands.is_empty(), "bands", &[Bullet, Gauge], "bullet and gauge")?;
    only(chart.dial, "dial", &[Gauge], "gauge")?;
    only(chart.src.is_some(), "src", &[Image], "image")?;
    if chart.split_by.is_some() {
        need(
            p.group_by.is_some() || p.label.is_some(),
            "split_by needs group_by (or label) for the other axis",
        )?;
        need(
            chart.series.is_empty(),
            "give series or split_by, not both",
        )?;
    }
    if chart.bins.is_some_and(|b| b == 0 || b > MAX_BINS) {
        bail!("{what}: bins must be 1 to {MAX_BINS}");
    }
    if chart.bands.windows(2).any(|w| w[0] > w[1]) && chart.bands.windows(2).any(|w| w[0] < w[1]) {
        bail!("{what}: bands must go one way: up, e.g. bands = [50, 80], or down when lower is better, e.g. [80, 50]");
    }
    let one = p.value.is_some() || p.group_by.is_some();
    match k {
        Histogram => need(p.value.is_some(), "a histogram needs value: the numbers to count")?,
        Stacked | Grouped | Area | Multiples => need(
            !chart.series.is_empty() || chart.split_by.is_some() || one,
            "needs series = [paths], or group_by and split_by",
        )?,
        Heatmap => need(
            !chart.series.is_empty() || chart.split_by.is_some(),
            "a heatmap needs group_by and split_by (the two axes), or series",
        )?,
        Calendar => need(
            p.group_by.is_some() || (p.label.is_some() && p.value.is_some()),
            "a calendar needs group_by = \"...date path... | date\", or label (the date) and value",
        )?,
        Scatter => need(
            chart.x.is_some() && chart.y.is_some(),
            "a scatter needs x and y",
        )?,
        Candles => need(given == 4, "candles need open, high, low and close")?,
        Bullet | Scorecard => need(p.value.is_some(), "needs value")?,
        Agenda => need(
            p.label.is_some() && p.value.is_some(),
            "an agenda needs label (each event's title) and value (its start: a time or a date)",
        )?,
        Waffle | Funnel | Treemap => need(one, "needs value or group_by")?,
        Image => need(
            chart.src.is_some() || p.value.is_some(),
            "an image needs src (a file, URL or data: URI) or value (a path to one)",
        )?,
        _ => {}
    }
    Ok(chart)
}

/// Kinds that read `agg`.
pub fn takes_agg(k: Kind) -> bool {
    use Kind::*;
    super::charts2_model::takes_agg(k) || matches!(
        k,
        Stacked
            | Grouped
            | Area
            | Heatmap
            | Calendar
            | Multiples
            | Funnel
            | Treemap
            | Waffle
            | Scorecard
            | Bullet
    )
}

/// Kinds whose paths must walk rows (`prices[].close`, not `close`).
pub fn needs_rows(k: Kind, c: &Chart) -> bool {
    use Kind::*;
    super::charts2_model::needs_rows(k) || matches!(k, Scatter | Candles | Calendar | Heatmap | Multiples) || c.split_by.is_some()
}

/// A line, area, stacked, grouped or multiples chart with several series.
/// A gauge that needs more than value and max: drawn by ui/charts.rs.
pub fn is_gauge_v2(p: &Panel) -> bool {
    p.kind == Kind::Gauge && (p.chart.target.is_some() || !p.chart.bands.is_empty() || p.chart.dial)
}

pub fn is_multi(p: &Panel) -> bool {
    !p.chart.series.is_empty() || p.chart.split_by.is_some() || p.chart.target.is_some()
}

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

/// What a click or arrow selects in a matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// A label (an x position): stacked, grouped, line, area.
    Label,
    /// A cell, numbered label by label: heatmap.
    Cell,
    /// A series: multiples.
    Series,
}

/// Several series over shared labels.
#[derive(Debug, Clone, PartialEq)]
pub struct Matrix {
    pub labels: Vec<String>,
    pub series: Vec<String>,
    /// `values[label][series]`; None where no row gave one.
    pub values: Vec<Vec<Option<f64>>>,
    /// Rows behind each cell, counted: `counts[label][series]`.
    pub counts: Vec<Vec<usize>>,
    /// Rows behind each label.
    pub rows: Vec<Vec<Value>>,
    pub pick: Pick,
    /// A line's threshold: one value across every label.
    pub target: Option<f64>,
}

impl Matrix {
    pub fn get(&self, label: usize, series: usize) -> f64 {
        self.values
            .get(label)
            .and_then(|r| r.get(series).copied().flatten())
            .unwrap_or(0.0)
    }

    pub fn total(&self, label: usize) -> f64 {
        (0..self.series.len()).map(|s| self.get(label, s)).sum()
    }

    /// The total of some series at a label: the ones a chart shows.
    pub fn total_of(&self, label: usize, series: &[usize]) -> f64 {
        series.iter().map(|&s| self.get(label, s)).sum()
    }

    /// One series over the labels.
    pub fn column(&self, series: usize) -> Vec<f64> {
        (0..self.labels.len()).map(|l| self.get(l, series)).collect()
    }

    pub fn len(&self) -> usize {
        match self.pick {
            Pick::Label => self.labels.len(),
            Pick::Cell => self.labels.len() * self.series.len(),
            Pick::Series => self.series.len(),
        }
    }

    /// The last label with a value in this series, and that value.
    pub fn last(&self, series: usize) -> Option<(usize, f64)> {
        (0..self.labels.len())
            .rev()
            .find_map(|l| self.values[l][series].map(|v| (l, v)))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub size: Option<f64>,
    pub label: String,
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Candle {
    pub label: String,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub row: Value,
}

impl Candle {
    pub fn up(&self) -> bool {
        self.close >= self.open
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BulletRow {
    pub label: String,
    pub value: f64,
    pub target: Option<f64>,
    /// The scale's end.
    pub max: f64,
    /// Qualitative band edges: rising, or falling when lower is better.
    pub bands: Vec<f64>,
    pub row: Value,
}

impl BulletRow {
    /// Bands that fall mean a lower value is better, for the target too.
    pub fn lower_is_better(&self) -> bool {
        self.bands.len() >= 2 && self.bands[0] > self.bands[self.bands.len() - 1]
    }

    /// The band a value sits in: 0 poor, 1 fair, 2 good (with two edges).
    pub fn band(&self, v: f64) -> usize {
        let down = self.lower_is_better();
        self.bands.iter().filter(|e| if down { **e >= v } else { **e <= v }).count()
    }

    /// Whether the value meets its target, when it has one.
    pub fn met(&self) -> Option<bool> {
        self.target.map(|t| if self.lower_is_better() { self.value <= t } else { self.value >= t })
    }
}

/// One event on an agenda.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub title: String,
    /// Unix seconds.
    pub start: i64,
    /// Given as a date with no time.
    pub all_day: bool,
    pub row: Value,
}

/// The local date of a time.
pub fn date_of(t: i64) -> Option<jiff::civil::Date> {
    jiff::Timestamp::from_second(t).ok().map(|ts| ts.to_zoned_datetime(super::collab::local()).date())
}

/// "Today", "Tomorrow", "Yesterday" or "Mon 7 Dec" (with the year when not this one).
pub fn day_words(t: i64, now: i64) -> String {
    let (Some(d), Some(today)) = (date_of(t), date_of(now)) else {
        return String::new();
    };
    if d == today {
        "Today".into()
    } else if today.tomorrow().ok() == Some(d) {
        "Tomorrow".into()
    } else if today.yesterday().ok() == Some(d) {
        "Yesterday".into()
    } else if d.year() == today.year() {
        d.strftime("%a %-d %b").to_string()
    } else {
        d.strftime("%a %-d %b %Y").to_string()
    }
}

/// When an event starts, in words: "Today 10:00", "Fri 11 Dec all day".
pub fn when(e: &Event, now: i64) -> String {
    let at = if e.all_day { "all day".into() } else { super::collab::clock_time(e.start, &super::collab::local(), false) };
    format!("{} {at}", day_words(e.start, now))
}

/// "now", "in 25m", "in 2h 14m", "in 3d".
pub fn until_words(secs: i64) -> String {
    match secs {
        s if s < 60 => "now".into(),
        s if s < 3600 => format!("in {}m", s / 60),
        s if s < 86_400 && s % 3600 / 60 > 0 => format!("in {}h {}m", s / 3600, s % 3600 / 60),
        s if s < 86_400 => format!("in {}h", s / 3600),
        s => format!("in {}d", s / 86_400),
    }
}

/// The event an agenda's summary line names: the first not yet started.
pub fn next_event(events: &[Event], now: i64) -> Option<&Event> {
    let today = date_of(now);
    events.iter().find(|e| e.start >= now || (e.all_day && date_of(e.start) == today))
}

fn agenda(panel: &Panel, rows: &[&Value], skip: usize) -> PanelData {
    let now = crate::views::now();
    let today = date_of(now)
        .and_then(|d| d.to_zoned_datetime(super::collab::local()).ok())
        .map_or(now, |z| z.timestamp().as_second());
    let mut all: Vec<Event> = rows
        .iter()
        .filter_map(|r| {
            let v = value(panel).at(r, skip);
            let start = super::collab::epoch(&v)?;
            let all_day = matches!(&v, Value::String(s) if s.trim().parse::<jiff::civil::Date>().is_ok());
            let title = panel.label.as_ref().map_or(Value::Null, |l| l.at(r, skip));
            Some(Event { title: display(&title, &NumFmt::default()), start, all_day, row: (*r).clone() })
        })
        .collect();
    all.sort_by_key(|e| e.start);
    let days = all.iter().map(|e| e.start).collect();
    PanelData::Agenda { events: all.into_iter().filter(|e| e.start >= today).collect(), days }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scorecard {
    pub value: f64,
    /// Recent values, oldest first, with their labels.
    pub history: Vec<(String, f64)>,
    /// What the value is compared with, and its name.
    pub compare: Option<(f64, String)>,
    pub target: Option<f64>,
}

// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

/// Points that are parts of a whole, steps that narrow or counts per day:
/// none can be negative, or it would be drawn as nothing.
fn parts(panel: &Panel, pts: Vec<Point>) -> Result<Vec<Point>, String> {
    match pts.iter().find(|p| p.value < 0.0) {
        Some(p) => Err(format!(
            "a {} shows amounts, so none can be negative: {} is {}",
            panel.kind.name(),
            p.label,
            fmt_num(p.value, &panel.fmt)
        )),
        None => Ok(pts),
    }
}

/// A part's share of a whole: rounded, but a part above nothing never says
/// 0% and a part short of the whole never says 100%. "—" without a whole.
pub fn share_text(v: f64, total: f64) -> String {
    // A total past f64 (values that overflowed adding up) gives no share.
    if !(total > 0.0) || !total.is_finite() || !v.is_finite() {
        return "—".into();
    }
    match v.max(0.0) / total * 100.0 {
        p if p <= 0.0 => "0%".into(),
        p if p < 1.0 => "<1%".into(),
        p if p >= 100.0 => "100%".into(),
        p if p > 99.0 => ">99%".into(),
        p => format!("{p:.0}%"),
    }
}

/// What share of `from` reached `to`, as a funnel says it: "—" from zero,
/// a decimal under 10% (0.9%, not 1%), and never 0% or 100% unless exact.
pub fn conversion_text(from: f64, to: f64) -> String {
    if !(from > 0.0) || !to.is_finite() {
        return "—".into();
    }
    match to / from * 100.0 {
        p if p <= 0.0 => "0%".into(),
        p if p < 0.1 => "<0.1%".into(),
        p if p < 10.0 => format!("{p:.1}%"),
        p if (99.5..100.0).contains(&p) => ">99%".into(),
        p => format!("{p:.0}%"),
    }
}

/// Evaluate a chart kind against the panel's rows.
/// `root` is the whole result, where a path without `[]` is read once.
pub fn evaluate(panel: &Panel, root: &Value, rows: &[&Value], skip: usize) -> Result<PanelData, String> {
    Ok(match panel.kind {
        Kind::Histogram => histogram(panel, rows, skip)?,
        Kind::Stacked | Kind::Grouped | Kind::Area | Kind::Line | Kind::Bar => {
            let mut m = matrix(panel, rows, skip, Pick::Label);
            if let (Kind::Line, Some(t)) = (panel.kind, &panel.chart.target) {
                m.target = line_target(panel, t, root, rows, skip)?;
            }
            // Stacks add their parts: a negative one would make the stack
            // and its total disagree.
            if matches!(panel.kind, Kind::Stacked | Kind::Area) {
                let bad = (0..m.labels.len()).flat_map(|l| (0..m.series.len()).map(move |s| (l, s)));
                if let Some((l, s, v)) = bad.filter_map(|(l, s)| Some((l, s, m.values[l][s]?))).find(|x| x.2 < 0.0) {
                    return Err(format!(
                        "a {} chart adds its parts, so none can be negative: {} is {} at {} (grouped or line show signed values)",
                        if panel.kind == Kind::Area { "area" } else { "stacked" },
                        m.series[s],
                        fmt_num(v, &panel.fmt),
                        m.labels[l],
                    ));
                }
            }
            PanelData::Matrix(m)
        }
        Kind::Heatmap => PanelData::Matrix(matrix(panel, rows, skip, Pick::Cell)),
        Kind::Multiples => PanelData::Matrix(matrix(panel, rows, skip, Pick::Series)),
        Kind::Calendar => PanelData::Series(calendar(parts(panel, series(panel, rows, skip))?)),
        Kind::Funnel => PanelData::Series(parts(panel, series(panel, rows, skip))?),
        Kind::Treemap => PanelData::Series(parts(panel, whole(panel, rows, skip))?),
        Kind::Waffle if panel.group_by.is_some() || panel.label.is_some() => {
            let mut pts = parts(panel, whole(panel, rows, skip))?;
            if panel.sort.is_none() {
                pts.sort_by(|a, b| b.value.total_cmp(&a.value));
            }
            PanelData::Series(pts)
        }
        Kind::Waffle => {
            let value = number(reduce(panel, value(panel), rows, skip))?;
            let max = match &panel.max {
                Some(m) => max_of(panel, m, rows, skip).ok_or("the max is not a number")?,
                None => 100.0,
            };
            PanelData::Gauge { value, max }
        }
        Kind::Scatter => PanelData::Scatter(scatter(panel, rows, skip)),
        Kind::Candles => PanelData::Candles(candles(panel, rows, skip)?),
        // A gauge with a target, bands or a dial is a one-row bullet.
        Kind::Bullet | Kind::Gauge => PanelData::Bullets(bullets(panel, root, rows, skip)?),
        Kind::Scorecard => PanelData::Scorecard(scorecard(panel, root, rows, skip)?),
        Kind::Agenda => agenda(panel, rows, skip),
        Kind::Image => {
            let src = match &panel.chart.src {
                Some(s) => s.clone(),
                None => match value(panel).at(rows.first().copied().unwrap_or(&Value::Null), skip)
                {
                    Value::String(s) => s,
                    Value::Null => return Err(format!("{} matched nothing", value(panel).src)),
                    other => return Err(format!("{} is not a string: {other}", value(panel).src)),
                },
            };
            let alt = panel
                .label
                .as_ref()
                .map(|l| l.at(rows.first().copied().unwrap_or(&Value::Null), skip))
                .filter(|v| !v.is_null())
                .map(|v| display(&v, &NumFmt::default()))
                .unwrap_or_default();
            PanelData::Image { src, alt }
        }
        other => return Err(format!("{other:?} is not a chart kind")),
    })
}

fn value(panel: &Panel) -> &Expr {
    panel.value.as_ref().expect("validated")
}

fn number(v: Value) -> Result<f64, String> {
    to_number(&v).ok_or_else(|| "the value is not a number".to_string())
}

/// A max, target or compare: a number, a path read once, or a path per row.
fn max_of(panel: &Panel, m: &Max, rows: &[&Value], skip: usize) -> Option<f64> {
    match m {
        Max::Number(n) => Some(*n),
        Max::Expr(e) => to_number(&reduce(panel, e, rows, skip)),
    }
}

fn max_at(m: &Max, row: &Value, skip: usize) -> Option<f64> {
    match m {
        Max::Number(n) => Some(*n),
        Max::Expr(e) => to_number(&e.at(row, skip)),
    }
}

/// The parts of a whole: a label is one part, so rows that share a label
/// merge as `group_by` merges them, by `agg` (a sum unless it says otherwise).
fn whole(panel: &Panel, rows: &[&Value], skip: usize) -> Vec<Point> {
    match (&panel.group_by, &panel.label) {
        (None, Some(l)) => {
            let mut by_label = panel.clone();
            by_label.group_by = Some(l.clone());
            series(&by_label, rows, skip)
        }
        _ => series(panel, rows, skip),
    }
}

/// A target or compare for one row: a number, a path kept once in the
/// result (no `[]`), or a path per row.
fn target_at(m: &Max, root: &Value, row: &Value, skip: usize) -> Option<f64> {
    match m {
        Max::Expr(e) if e.prefix().is_none() => to_number(&e.at(root, 0)),
        m => max_at(m, row, skip),
    }
}

/// A target or compare for the whole panel: as `max_of`, but a path without
/// `[]` is read once from the result.
fn target_of(panel: &Panel, m: &Max, root: &Value, rows: &[&Value], skip: usize) -> Option<f64> {
    match m {
        Max::Expr(e) if e.prefix().is_none() => to_number(&e.at(root, 0)),
        m => max_of(panel, m, rows, skip),
    }
}

/// A line's threshold is one line across the chart: a number, a path kept
/// once in the result, or a path per row that gives the same value on every
/// row. None while there are no rows to read.
fn line_target(panel: &Panel, t: &Max, root: &Value, rows: &[&Value], skip: usize) -> Result<Option<f64>, String> {
    let e = match t {
        Max::Number(n) => return Ok(Some(*n)),
        Max::Expr(e) => e,
    };
    let vals: Vec<f64> = rows.iter().filter_map(|r| target_at(t, root, r, skip)).collect();
    let (lo, hi) = vals.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    match vals.len() {
        0 if rows.is_empty() => Ok(None),
        0 => Err(format!("the target {} is not a number", e.src)),
        _ if lo != hi => Err(format!(
            "a line's target is one value, but {} runs from {} to {}",
            e.src,
            fmt_num(lo, &panel.fmt),
            fmt_num(hi, &panel.fmt)
        )),
        _ => Ok(Some(lo)),
    }
}

/// A step of 1, 2, 2.5 or 5 times a power of ten, at least `raw`.
pub fn nice_step(raw: f64) -> f64 {
    if !(raw > 0.0) || !raw.is_finite() {
        return 1.0;
    }
    let p = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|m| m * p)
        .find(|s| *s >= raw * (1.0 - 1e-9))
        .unwrap_or(10.0 * p)
}

/// The smallest round number at or above `x` (for a scale's end).
pub fn nice_ceil(x: f64) -> f64 {
    if x <= 0.0 {
        return 1.0;
    }
    let s = nice_step(x / 5.0);
    (x / s).ceil() * s
}

/// More bins than a terminal has columns says nothing more.
pub const MAX_BINS: usize = 200;

fn histogram(panel: &Panel, rows: &[&Value], skip: usize) -> Result<PanelData, String> {
    let e = value(panel);
    let mut vals: Vec<(f64, &Value)> = vec![];
    for r in rows {
        match e.at(r, skip) {
            Value::Array(a) => vals.extend(a.iter().filter_map(to_number).map(|n| (n, *r))),
            v => vals.extend(to_number(&v).map(|n| (n, *r))),
        }
    }
    vals.retain(|(n, _)| n.is_finite());
    if vals.is_empty() {
        return Ok(PanelData::Histogram {
            edges: vec![],
            bins: vec![],
            pcts: None,
        });
    }
    let (mut lo, mut hi) = vals
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), (v, _)| (a.min(*v), b.max(*v)));
    if !(hi - lo).is_finite() {
        return Err(format!("the values run from {lo:e} to {hi:e}, too far apart to bin"));
    }
    let mut sorted: Vec<f64> = vals.iter().map(|v| v.0).collect();
    sorted.sort_by(f64::total_cmp);
    let rank = |p: f64| sorted[((p * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len()) - 1];
    let pcts = Some([rank(0.5), rank(0.9), rank(0.99)]);
    let (min, max) = (lo, hi);
    let same = lo == hi;
    if same {
        lo -= 0.5;
        hi += 0.5;
    }
    let (start, step, count) = match panel.chart.bins {
        Some(k) => (lo, (hi - lo) / k as f64, k),
        None if same => (lo, 1.0, 1),
        None => {
            let sturges = (vals.len() as f64).log2().ceil() as usize + 1;
            let q = |p: f64| sorted[((sorted.len() - 1) as f64 * p).round() as usize];
            let fd_width = 2.0 * (q(0.75) - q(0.25)) / (sorted.len() as f64).cbrt();
            let fd = if fd_width > 0.0 { ((hi - lo) / fd_width).ceil() as usize } else { 0 };
            let k = sturges.max(fd).min(sturges * 2).clamp(1, 24);
            let step = nice_step((hi - lo) / k as f64);
            let start = (lo / step).floor() * step;
            let count = ((hi - start) / step).ceil().max(1.0);
            if !(count < MAX_BINS as f64) {
                return Err(format!("the values from {lo:e} to {hi:e} need more than {MAX_BINS} bins"));
            }
            let mut count = count as usize;
            if start + count as f64 * step < hi {
                count += 1;
            }
            (start, step, count)
        }
    };
    let n = |x: f64| fmt_num(x, &panel.fmt);
    let along = |start: f64, step: f64, count: usize| (0..=count).map(|i| start + i as f64 * step).collect::<Vec<f64>>();
    // Edges that do not rise, or that print the same, say nothing: halve the
    // bins until they read apart, or else put every value in one bucket.
    let readable = |edges: &[f64]| edges.windows(2).all(|w| w[0] < w[1] && n(w[0]) != n(w[1]));
    let (mut edges, mut count) = (along(start, step, count), count);
    while !readable(&edges) && count > 1 {
        count /= 2;
        edges = along(min, (max - min) / count as f64, count);
    }
    if !readable(&edges) {
        (edges, count) = (vec![min, max], 1);
    }
    let mut buckets: Vec<Vec<Value>> = vec![vec![]; count];
    for (v, r) in &vals {
        let b = edges.partition_point(|e| e <= v).saturating_sub(1).min(count - 1);
        buckets[b].push((*r).clone());
    }
    let bins = buckets
        .into_iter()
        .enumerate()
        .map(|(i, rows)| Point {
            label: match (n(edges[i]), n(edges[i + 1])) {
                (a, b) if a == b => a,
                (a, b) => format!("{a}–{b}"),
            },
            value: rows.len() as f64,
            rows,
        })
        .collect();
    Ok(PanelData::Histogram { edges, bins, pcts })
}

const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// An order for labels that are all numbers, weekdays or month names.
fn natural_order(labels: &[String]) -> Option<Vec<usize>> {
    let rank = |f: &dyn Fn(&str) -> Option<f64>| -> Option<Vec<f64>> {
        labels.iter().map(|l| f(l)).collect()
    };
    let named = |names: &'static [&'static str]| {
        move |l: &str| -> Option<f64> {
            let l = l.trim().to_lowercase();
            names
                .iter()
                .position(|n| l.starts_with(n))
                .map(|i| i as f64)
        }
    };
    let keys = rank(&|l| l.trim().parse::<f64>().ok())
        .or_else(|| rank(&named(&WEEKDAYS)))
        .or_else(|| rank(&named(&MONTHS)))?;
    let mut idx: Vec<usize> = (0..labels.len()).collect();
    idx.sort_by(|a, b| keys[*a].total_cmp(&keys[*b]));
    Some(idx)
}

pub(crate) fn matrix(panel: &Panel, rows: &[&Value], skip: usize, pick: Pick) -> Matrix {
    let plain = NumFmt::default();
    let c = &panel.chart;
    let xkey = panel.group_by.as_ref().or(panel.label.as_ref());
    let merge = panel.group_by.is_some() || c.split_by.is_some();
    let mut labels: Vec<String> = vec![];
    let mut groups: Vec<Vec<&Value>> = vec![];
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (n, r) in rows.iter().enumerate() {
        let k = match xkey {
            Some(e) => display(&e.at(r, skip), &plain),
            None => (n + 1).to_string(),
        };
        match seen.get(&k).filter(|_| merge) {
            Some(&g) => groups[g].push(r),
            None => {
                seen.insert(k.clone(), labels.len());
                labels.push(k);
                groups.push(vec![r]);
            }
        }
    }
    let agg = panel.agg.unwrap_or(Agg::Sum);
    let cell = |rs: &[&Value], e: Option<&Expr>| -> Option<f64> {
        match e {
            Some(e) => {
                let vals: Vec<Value> = rs
                    .iter()
                    .map(|r| e.at(r, skip))
                    .filter(|v| !v.is_null())
                    .collect();
                if vals.is_empty() {
                    return None;
                }
                aggregate(agg, &vals).and_then(|v| to_number(&v))
            }
            None => (!rs.is_empty()).then_some(rs.len() as f64),
        }
    };
    let (mut names, mut values, mut counts): (Vec<String>, Vec<Vec<Option<f64>>>, Vec<Vec<usize>>);
    if let Some(split) = &c.split_by {
        names = vec![];
        let mut sidx: HashMap<String, usize> = HashMap::new();
        let mut keyed: Vec<Vec<(usize, &Value)>> = vec![];
        for g in &groups {
            let mut out = vec![];
            for r in g {
                let k = display(&split.at(r, skip), &plain);
                let s = *sidx.entry(k.clone()).or_insert_with(|| {
                    names.push(k);
                    names.len() - 1
                });
                out.push((s, *r));
            }
            keyed.push(out);
        }
        values = vec![];
        counts = vec![];
        for g in &keyed {
            let mut vrow = vec![];
            let mut crow = vec![];
            for s in 0..names.len() {
                let rs: Vec<&Value> = g.iter().filter(|(k, _)| *k == s).map(|(_, r)| *r).collect();
                vrow.push(cell(&rs, panel.value.as_ref()));
                crow.push(rs.len());
            }
            values.push(vrow);
            counts.push(crow);
        }
    } else if !c.series.is_empty() {
        names = c.series.iter().map(|(_, n)| n.clone()).collect();
        values = groups
            .iter()
            .map(|g| c.series.iter().map(|(e, _)| cell(g, Some(e))).collect())
            .collect();
        counts = groups.iter().map(|g| vec![g.len(); names.len()]).collect();
    } else {
        // Named like a `series` path, never after the panel: the title is
        // already over it.
        names = vec![panel.value.as_ref().map_or_else(|| "count".to_string(), last_key)];
        values = groups
            .iter()
            .map(|g| vec![cell(g, panel.value.as_ref())])
            .collect();
        counts = groups.iter().map(|g| vec![g.len()]).collect();
    }

    // Order: the spec's sort, else (heatmaps) numbers, weekdays and months in their own order.
    let total = |l: usize| values[l].iter().flatten().sum::<f64>();
    let mut order: Vec<usize> = (0..labels.len()).collect();
    match panel.sort {
        Some(Sort::Desc) => order.sort_by(|a, b| total(*b).total_cmp(&total(*a))),
        Some(Sort::Asc) => order.sort_by(|a, b| total(*a).total_cmp(&total(*b))),
        Some(Sort::Label) => {
            order = natural_order(&labels).unwrap_or_else(|| {
                let mut o = order.clone();
                o.sort_by(|a, b| labels[*a].cmp(&labels[*b]));
                o
            })
        }
        None if pick == Pick::Cell => order = natural_order(&labels).unwrap_or(order),
        None => {}
    }
    if let Some(l) = panel.limit {
        order.truncate(l);
    }
    let mut srt: Vec<usize> = (0..names.len()).collect();
    if pick == Pick::Cell {
        srt = natural_order(&names).unwrap_or(srt);
    }
    let reorder = |row: &Vec<Option<f64>>| srt.iter().map(|s| row[*s]).collect::<Vec<_>>();
    labels = order.iter().map(|l| labels[*l].clone()).collect();
    values = order.iter().map(|l| reorder(&values[*l])).collect();
    counts = order
        .iter()
        .map(|l| srt.iter().map(|s| counts[*l][*s]).collect())
        .collect();
    let rows = order
        .iter()
        .map(|l| groups[*l].iter().map(|r| (*r).clone()).collect())
        .collect();
    names = srt.iter().map(|s| names[*s].clone()).collect();
    let m = Matrix {
        labels,
        series: names,
        values,
        counts,
        rows,
        pick,
        target: None,
    };
    if pick == Pick::Cell { fill_gaps(m) } else { m }
}

/// Whole numbers from the first to the last, padded like the labels, when
/// every label is a whole number in order: a quiet hour still gets its column.
fn with_gaps(labels: &[String]) -> Option<Vec<String>> {
    let nums: Vec<i64> = labels.iter().map(|l| l.trim().parse().ok()).collect::<Option<_>>()?;
    let (lo, hi) = (*nums.first()?, *nums.last()?);
    // A span past the cap (or past i64) keeps the labels as they are.
    let span = hi.checked_sub(lo).filter(|s| *s <= 400)?;
    if nums.windows(2).any(|w| w[0] >= w[1]) || span + 1 == nums.len() as i64 {
        return None;
    }
    let pad = labels.iter().any(|l| l.len() > 1 && l.starts_with('0'));
    let w = if pad { labels.iter().map(String::len).max()? } else { 0 };
    Some((lo..=hi).map(|n| format!("{n:0w$}")).collect())
}

fn fill_gaps(mut m: Matrix) -> Matrix {
    let index = |names: &[String]| -> HashMap<i64, usize> {
        names
            .iter()
            .enumerate()
            .filter_map(|(i, l)| Some((l.trim().parse().ok()?, i)))
            .collect()
    };
    if let Some(full) = with_gaps(&m.labels) {
        let at = index(&m.labels);
        let ns = m.series.len();
        let (mut values, mut counts, mut rows) = (vec![], vec![], vec![]);
        for l in &full {
            match l.parse::<i64>().ok().and_then(|n| at.get(&n)) {
                Some(&k) => {
                    values.push(m.values[k].clone());
                    counts.push(m.counts[k].clone());
                    rows.push(std::mem::take(&mut m.rows[k]));
                }
                None => {
                    values.push(vec![None; ns]);
                    counts.push(vec![0; ns]);
                    rows.push(vec![]);
                }
            }
        }
        (m.labels, m.values, m.counts, m.rows) = (full, values, counts, rows);
    }
    if let Some(full) = with_gaps(&m.series) {
        let at = index(&m.series);
        let idx: Vec<Option<usize>> = full
            .iter()
            .map(|s| s.parse::<i64>().ok().and_then(|n| at.get(&n).copied()))
            .collect();
        m.values = m.values.iter().map(|r| idx.iter().map(|k| k.and_then(|k| r[k])).collect()).collect();
        m.counts = m.counts.iter().map(|r| idx.iter().map(|k| k.map_or(0, |k| r[k])).collect()).collect();
        m.series = full;
    }
    m
}

// Days since 1970-01-01 and back (Howard Hinnant's algorithms).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Monday is 0.
pub fn weekday(days: i64) -> usize {
    (days + 3).rem_euclid(7) as usize
}

/// The day of a label that starts with YYYY-MM-DD, a real date only
/// (2025-02-31 is none). A time with an offset or `Z` is an instant: its
/// day is the one it falls on in the board's zone, so
/// 2025-01-31T23:30:00-02:00 is 1 Feb in UTC. A time without one is
/// already the board's own.
pub fn parse_day(s: &str) -> Option<i64> {
    let d = s.get(..10)?;
    let b = d.as_bytes();
    if b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, m, dd) = (
        d[..4].parse().ok()?,
        d[5..7].parse().ok()?,
        d[8..10].parse().ok()?,
    );
    let day = days_from_civil(y, m, dd);
    if civil_from_days(day) != (y, m, dd) {
        return None;
    }
    if s.len() > 10
        && let Ok(t) = s.trim().parse::<jiff::Timestamp>()
    {
        let z = t.to_zoned_datetime(crate::dash::collab::local()).date();
        return Some(days_from_civil(i64::from(z.year()), z.month() as u32, z.day() as u32));
    }
    Some(day)
}

pub const DAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
pub const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// "2026-12-07 Mon"
pub fn day_label(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02} {}", DAY_NAMES[weekday(days)])
}

/// Every day from the first to the last dated point (at most three years,
/// the newest kept), with days that had nothing at zero.
fn calendar(pts: Vec<Point>) -> Vec<Point> {
    let mut by_day: BTreeMap<i64, (f64, Vec<Value>)> = BTreeMap::new();
    for p in pts {
        if let Some(d) = parse_day(&p.label) {
            let e = by_day.entry(d).or_default();
            e.0 += p.value;
            e.1.extend(p.rows);
        }
    }
    let (Some(&first), Some(&last)) = (by_day.keys().next(), by_day.keys().next_back()) else {
        return vec![];
    };
    let first = first.max(last - 3 * 366);
    (first..=last)
        .map(|d| {
            let (value, rows) = by_day.remove(&d).unwrap_or_default();
            Point {
                label: day_label(d),
                value,
                rows,
            }
        })
        .collect()
}

fn scatter(panel: &Panel, rows: &[&Value], skip: usize) -> Vec<Dot> {
    let c = &panel.chart;
    let (Some(xe), Some(ye)) = (&c.x, &c.y) else {
        return vec![];
    };
    rows.iter()
        .filter_map(|r| {
            let x = to_number(&xe.at(r, skip))?;
            let y = to_number(&ye.at(r, skip))?;
            Some(Dot {
                x,
                y,
                size: panel.value.as_ref().and_then(|e| to_number(&e.at(r, skip))),
                label: panel
                    .label
                    .as_ref()
                    .map(|l| display(&l.at(r, skip), &NumFmt::default()))
                    .unwrap_or_default(),
                row: (*r).clone(),
            })
        })
        .filter(|d| d.x.is_finite() && d.y.is_finite())
        .collect()
}

/// Bars as sent, checked: a row without all four prices is skipped, and
/// one whose prices are not finite or do not fit inside its high and low is
/// an error, never a candle made up to fit.
fn candles(panel: &Panel, rows: &[&Value], skip: usize) -> Result<Vec<Candle>, String> {
    let e = &panel.chart.ohlc;
    let mut out: Vec<(Option<f64>, Candle)> = vec![];
    for (i, r) in rows.iter().enumerate() {
        let row = i + 1;
        let mut prices = [0.0; 4];
        for (k, name) in ["open", "high", "low", "close"].into_iter().enumerate() {
            prices[k] = match e[k].at(r, skip) {
                Value::Null => return Err(format!("row {row}: {name} is missing")),
                v => to_number(&v).ok_or_else(|| format!("row {row}: {name} {} is not a number", display(&v, &NumFmt::default())))?,
            };
        }
        let [open, high, low, close] = prices;
        if ![open, high, low, close].iter().all(|v| v.is_finite()) {
            return Err(format!("row {row}: open {open}, high {high}, low {low}, close {close} is not a finite price"));
        }
        if high < low {
            return Err(format!("row {row}: high {high} is below low {low}"));
        }
        if let Some((name, v)) = [("open", open), ("close", close)].into_iter().find(|(_, v)| *v < low || *v > high) {
            return Err(format!("row {row}: {name} {v} is outside low {low} to high {high}"));
        }
        let raw = panel.label.as_ref().map(|l| l.at(r, skip));
        out.push((
            raw.as_ref().and_then(|v| super::plots::instant(v)).map(|t| t.0),
            Candle {
                label: raw.map_or_else(|| row.to_string(), |v| display(&v, &NumFmt::default())),
                open,
                high,
                low,
                close,
                row: (*r).clone(),
            },
        ));
    }
    // Price APIs often send the newest bar first: when every label is a
    // time, the bars go oldest to newest by the instant itself.
    if out.iter().all(|c| c.0.is_some()) {
        out.sort_by(|a, b| a.0.unwrap_or(0.0).total_cmp(&b.0.unwrap_or(0.0)));
    }
    Ok(out.into_iter().map(|c| c.1).collect())
}

fn bullets(panel: &Panel, root: &Value, rows: &[&Value], skip: usize) -> Result<Vec<BulletRow>, String> {
    let c = &panel.chart;
    let finish = |label: String, value: f64, target: Option<f64>, max: Option<f64>, row: Value| {
        let top = [Some(value), target, c.bands.iter().copied().reduce(f64::max)]
            .into_iter()
            .flatten()
            .fold(0.0, f64::max);
        BulletRow {
            label,
            value,
            target,
            max: max.filter(|m| *m > 0.0).unwrap_or_else(|| nice_ceil(top)),
            bands: c.bands.clone(),
            row,
        }
    };
    match (&panel.label, &panel.rows) {
        (Some(l), Some(_)) => Ok(rows
            .iter()
            .filter_map(|r| {
                let v = to_number(&value(panel).at(r, skip))?;
                Some(finish(
                    display(&l.at(r, skip), &NumFmt::default()),
                    v,
                    c.target.as_ref().and_then(|t| target_at(t, root, r, skip)),
                    panel.max.as_ref().and_then(|m| max_at(m, r, skip)),
                    (*r).clone(),
                ))
            })
            .collect()),
        _ => {
            let v = number(reduce(panel, value(panel), rows, skip))?;
            Ok(vec![finish(
                panel.title.clone(),
                v,
                c.target.as_ref().and_then(|t| target_of(panel, t, root, rows, skip)),
                panel.max.as_ref().and_then(|m| max_of(panel, m, rows, skip)),
                json!({"value": v}),
            )])
        }
    }
}

fn scorecard(panel: &Panel, root: &Value, rows: &[&Value], skip: usize) -> Result<Scorecard, String> {
    let c = &panel.chart;
    let e = value(panel);
    let plain = NumFmt::default();
    let history: Vec<(String, f64)> = if panel.rows.is_some() {
        rows.iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let v = to_number(&e.at(r, skip))?;
                let label = panel
                    .label
                    .as_ref()
                    .map_or_else(|| (i + 1).to_string(), |l| display(&l.at(r, skip), &plain));
                Some((label, v))
            })
            .collect()
    } else {
        vec![]
    };
    let value = match (panel.agg, history.last()) {
        (None, Some((_, v))) => *v,
        _ => number(reduce(panel, e, rows, skip))?,
    };
    let last_row = rows.last().copied().filter(|_| panel.rows.is_some());
    let read = |m: &Max| match (m, last_row) {
        (m @ Max::Expr(_), Some(r)) => target_at(m, root, r, skip),
        (m, _) => target_of(panel, m, root, rows, skip),
    };
    let compare = match &c.compare {
        Some(m) => read(m).map(|n| {
            let name = match m {
                Max::Number(_) => fmt_num(n, &panel.fmt),
                Max::Expr(e) => last_key(e),
            };
            (n, name)
        }),
        None if history.len() >= 2 && panel.agg.is_none() => {
            let (l, v) = &history[history.len() - 2];
            Some((*v, l.clone()))
        }
        None => None,
    };
    Ok(Scorecard {
        value,
        compare,
        target: c.target.as_ref().and_then(read),
        history,
    })
}

// ---------------------------------------------------------------------------
// Items: what a click selects, its caption and its row
// ---------------------------------------------------------------------------

pub fn len(d: &PanelData) -> usize {
    match d {
        PanelData::Matrix(m) => m.len(),
        PanelData::Histogram { bins, .. } => bins.len(),
        PanelData::Scatter(d) => d.len(),
        PanelData::Candles(c) => c.len(),
        PanelData::Bullets(b) => b.len(),
        PanelData::Scorecard(s) => s.history.len(),
        PanelData::Agenda { events, .. } => events.len(),
        PanelData::Plot(p) => super::plots::len(p),
        _ => 0,
    }
}

pub fn caption(d: &PanelData, i: usize, fmt: &NumFmt) -> Option<String> {
    let n = |v: f64| fmt_num(v, fmt);
    match d {
        PanelData::Matrix(m) => match m.pick {
            Pick::Label => {
                let l = i.min(m.labels.len().checked_sub(1)?);
                let mut parts = vec![m.labels[l].clone()];
                parts.extend(
                    m.series
                        .iter()
                        .enumerate()
                        .map(|(s, name)| match m.values[l][s] {
                            Some(v) => format!("{name} {}", n(v)),
                            None => format!("{name} —"),
                        }),
                );
                // A total of nothing is no total, not 0.
                if m.series.len() > 1 && m.values[l].iter().any(Option::is_some) {
                    let t = m.total(l);
                    parts.push(if t.is_finite() { format!("total {}", n(t)) } else { "total too large to add up".into() });
                }
                Some(parts.join(" · "))
            }
            Pick::Cell => {
                let ns = m.series.len().max(1);
                let (l, s) = (i / ns, i % ns);
                let v = m.values.get(l)?.get(s)?;
                let count = m.counts[l][s];
                Some(format!(
                    "{} · {} · {}{}",
                    m.labels[l],
                    m.series[s],
                    v.map_or("—".into(), n),
                    if count > 1 && v.is_some_and(|v| v != count as f64) {
                        format!(" ({count} rows)")
                    } else {
                        String::new()
                    }
                ))
            }
            Pick::Series => {
                let col = m.column(i.min(m.series.len().checked_sub(1)?));
                let s = i.min(m.series.len() - 1);
                let (lo, hi) = col.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
                let last = m.last(s).map_or("—".into(), |(l, v)| format!("{} {}", m.labels[l], n(v)));
                Some(format!(
                    "{} · last {last} · low {} · high {}",
                    m.series[s],
                    n(lo),
                    n(hi)
                ))
            }
        },
        PanelData::Histogram { bins, .. } => {
            let total: f64 = bins.iter().map(|b| b.value).sum();
            bins.get(i).map(|b| {
                format!("{} · {} of {} ({})", b.label, b.value, total, share_text(b.value, total))
            })
        }
        PanelData::Scatter(dots) => dots.get(i).map(|d| {
            let mut s = if d.label.is_empty() {
                String::new()
            } else {
                format!("{} · ", d.label)
            };
            // The panel's format is for y, the value; x and the size are
            // in units of their own.
            let plain = |v: f64| fmt_num(v, &NumFmt::default());
            s.push_str(&format!("x {} · y {}", plain(d.x), n(d.y)));
            if let Some(z) = d.size {
                s.push_str(&format!(" · size {}", plain(z)));
            }
            s
        }),
        PanelData::Candles(cs) => cs.get(i).map(|c| {
            let prev = i.checked_sub(1).and_then(|p| cs.get(p)).map_or(c.open, |p| p.close);
            let ch = if prev.abs() > f64::EPSILON {
                format!(" ({:+.2}%)", (c.close - prev) / prev.abs() * 100.0)
            } else {
                String::new()
            };
            format!(
                "{} · O {} H {} L {} C {}{ch}",
                c.label,
                n(c.open),
                n(c.high),
                n(c.low),
                n(c.close)
            )
        }),
        PanelData::Bullets(bs) => bs.get(i).map(|b| {
            let mut s = format!("{} · {}", b.label, n(b.value));
            if let Some(t) = b.target {
                s.push_str(&format!(" of target {}", n(t)));
                if t.abs() > f64::EPSILON {
                    s.push_str(&format!(" ({:.0}%)", b.value / t * 100.0));
                }
            }
            s
        }),
        PanelData::Scorecard(sc) => sc.history.get(i).map(|(l, v)| format!("{l} · {}", n(*v))),
        PanelData::Plot(p) => super::plots::caption(p, i, fmt),
        PanelData::Agenda { events, .. } => events.get(i).map(|e| format!("{} · {}", e.title, when(e, crate::views::now()))),
        _ => None,
    }
}

pub fn row(d: &PanelData, i: usize) -> Option<Value> {
    match d {
        PanelData::Matrix(m) => match m.pick {
            Pick::Label => {
                let rows = m.rows.get(i)?;
                Some(match rows.as_slice() {
                    [one] => one.clone(),
                    many => {
                        let mut o = serde_json::Map::new();
                        o.insert("key".into(), json!(m.labels[i]));
                        for (s, name) in m.series.iter().enumerate() {
                            o.insert(name.clone(), json!(m.values[i][s]));
                        }
                        o.insert("count".into(), json!(many.len()));
                        Value::Object(o)
                    }
                })
            }
            Pick::Cell => {
                let ns = m.series.len().max(1);
                let (l, s) = (i / ns, i % ns);
                Some(json!({
                    "x": m.labels.get(l)?, "y": m.series.get(s)?,
                    "value": m.values[l][s], "count": m.counts[l][s],
                }))
            }
            Pick::Series => {
                let s = m.series.get(i)?;
                Some(json!({
                    "series": s,
                    "last": m.last(i).map(|(_, v)| v),
                    "values": m.column(i),
                }))
            }
        },
        PanelData::Histogram { bins, .. } => bins.get(i).map(|b| {
            json!({"bin": b.label, "count": b.rows.len(), "rows": b.rows.iter().take(50).collect::<Vec<_>>()})
        }),
        PanelData::Scatter(dots) => dots.get(i).map(|d| d.row.clone()),
        PanelData::Candles(cs) => cs.get(i).map(|c| c.row.clone()),
        PanelData::Bullets(bs) => bs.get(i).map(|b| b.row.clone()),
        PanelData::Scorecard(sc) => sc
            .history
            .get(i)
            .map(|(l, v)| json!({"label": l, "value": v})),
        PanelData::Agenda { events, .. } => events.get(i).map(|e| e.row.clone()),
        PanelData::Plot(p) => super::plots::row(p, i),
        _ => None,
    }
}

/// The data for `--json`: values to compute with, and the text a person sees.
pub fn json(d: &PanelData, fmt: &NumFmt) -> Value {
    let n = |v: f64| fmt_num(v, fmt);
    match d {
        PanelData::Matrix(m) => {
            let series: Vec<Value> = m
                .series
                .iter()
                .enumerate()
                .map(|(s, name)| json!({"name": name, "values": (0..m.labels.len()).map(|l| m.values[l][s]).collect::<Vec<_>>()}))
                .collect();
            let text: Vec<String> = (0..m.len()).filter_map(|i| caption(d, i, fmt)).collect();
            let mut v = json!({"labels": m.labels, "series": series, "text": text});
            if let Some(t) = m.target {
                v["target"] = json!(t);
            }
            v
        }
        PanelData::Histogram { edges, bins, pcts } => json!({
            "bins": bins.iter().enumerate().map(|(i, b)| json!({
                "from": edges[i], "to": edges[i + 1], "count": b.value, "text": b.label,
            })).collect::<Vec<_>>(),
            "count": bins.iter().map(|b| b.value).sum::<f64>(),
            "p50": pcts.map(|p| p[0]),
            "p90": pcts.map(|p| p[1]),
            "p99": pcts.map(|p| p[2]),
        }),
        PanelData::Scatter(dots) => json!({
            "points": dots.iter().map(|p| json!({"label": p.label, "x": p.x, "y": p.y, "size": p.size})).collect::<Vec<_>>(),
            "correlation": correlation(dots),
        }),
        PanelData::Candles(cs) => json!({
            "candles": cs.iter().map(|c| json!({
                "label": c.label, "open": c.open, "high": c.high, "low": c.low, "close": c.close,
            })).collect::<Vec<_>>(),
            "text": cs.len().checked_sub(1).and_then(|i| caption(d, i, fmt)),
        }),
        PanelData::Bullets(bs) => json!({
            "bullets": bs.iter().enumerate().map(|(i, b)| json!({
                "label": b.label, "value": b.value, "target": b.target, "max": b.max,
                "bands": b.bands, "text": caption(d, i, fmt),
            })).collect::<Vec<_>>(),
        }),
        PanelData::Scorecard(s) => json!({
            "value": s.value,
            "text": n(s.value),
            "compare": s.compare.as_ref().map(|(c, name)| json!({
                "name": name, "value": c, "change": s.value - c,
                "change_pct": (c.abs() > f64::EPSILON).then(|| (s.value - c) / c.abs() * 100.0),
            })),
            "target": s.target,
            "history": s.history.iter().map(|(l, v)| json!({"label": l, "value": v})).collect::<Vec<_>>(),
        }),
        PanelData::Image { src, alt } => json!({"src": short_src(src), "alt": alt}),
        PanelData::Plot(p) => super::plots::json(p, fmt),
        PanelData::Agenda { events, .. } => {
            let now = crate::views::now();
            json!({
                "events": events.iter().map(|e| json!({
                    "title": e.title,
                    "start": jiff::Timestamp::from_second(e.start).map(|t| t.to_string()).unwrap_or_default(),
                    "all_day": e.all_day,
                    "text": when(e, now),
                })).collect::<Vec<_>>(),
                "next": next_event(events, now).map(|e| &e.title),
            })
        }
        _ => Value::Null,
    }
}

/// Pearson's r for a scatter, when it means something.
pub fn correlation(dots: &[Dot]) -> Option<f64> {
    let n = dots.len() as f64;
    if dots.len() < 3 {
        return None;
    }
    let (mx, my) = (
        dots.iter().map(|d| d.x).sum::<f64>() / n,
        dots.iter().map(|d| d.y).sum::<f64>() / n,
    );
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for d in dots {
        sxy += (d.x - mx) * (d.y - my);
        sxx += (d.x - mx).powi(2);
        syy += (d.y - my).powi(2);
    }
    let r = sxy / (sxx * syy).sqrt();
    r.is_finite().then_some(r)
}

/// One line for `dash check`.
pub fn summary(d: &PanelData, fmt: &NumFmt) -> String {
    let n = |v: f64| fmt_num(v, fmt);
    match d {
        PanelData::Matrix(m) => format!(
            "{} labels × {} series ({})",
            m.labels.len(),
            m.series.len(),
            m.series.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
        ),
        PanelData::Histogram { bins, edges, .. } => {
            let count = bins.iter().map(|b| b.value).sum::<f64>();
            let (a, b) = (edges.first().map_or("—".into(), |e| n(*e)), edges.last().map_or("—".into(), |e| n(*e)));
            if a == b && bins.len() == 1 {
                format!("{count} values, all {a}")
            } else {
                format!("{count} values in {} bins from {a} to {b}", bins.len())
            }
        }
        PanelData::Scatter(d) => format!("{} points", d.len()),
        PanelData::Candles(c) => match c.last() {
            Some(l) => format!("{} candles, last close {} ({})", c.len(), n(l.close), l.label),
            None => "no candles".into(),
        },
        PanelData::Bullets(b) => b
            .iter()
            .map(|b| format!("{} {}", b.label, n(b.value)))
            .collect::<Vec<_>>()
            .join(", "),
        PanelData::Scorecard(s) => format!("shows {} over {} points", n(s.value), s.history.len()),
        PanelData::Image { src, .. } => format!("shows {}", short_src(src)),
        PanelData::Plot(p) => super::plots::summary(p, fmt),
        PanelData::Agenda { events, .. } => {
            let now = crate::views::now();
            match next_event(events, now) {
                Some(e) => format!("{} upcoming; next {} {}", events.len(), e.title, when(e, now)),
                None => "nothing coming up".into(),
            }
        }
        _ => String::new(),
    }
}

/// A source for display: data: URIs by their type and size, paths and URLs as given.
pub fn short_src(src: &str) -> String {
    match src.strip_prefix("data:") {
        Some(rest) => format!(
            "data:{} ({} bytes)",
            rest.split([';', ',']).next().unwrap_or(""),
            rest.split_once(',').map_or(0, |(_, b64)| b64.trim_end_matches('=').len() * 3 / 4)
        ),
        None => src.chars().take(80).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::model::evaluate;
    use crate::dash::spec::Dashboard;

    fn panel(body: &str) -> Panel {
        let text = format!(
            "title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"x\"]\ntool = \"list\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\n{body}"
        );
        Dashboard::parse(&text).unwrap().panels.remove(0)
    }

    fn eval(body: &str, data: Value) -> PanelData {
        evaluate(&panel(body), Some(&json!({"structuredContent": data}))).unwrap()
    }

    fn bad(body: &str) -> String {
        let text = format!(
            "title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"x\"]\ntool = \"list\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\n{body}"
        );
        Dashboard::parse(&text).unwrap_err().to_string()
    }

    #[test]
    fn agendas_keep_upcoming_events_and_name_the_next() {
        crate::views::FROZEN_NOW.with(|c| c.set(Some(1_796_500_000))); // Sat 5 Dec 2026 19:46 UTC
        let rows = json!({"m": [
            {"t": "Later", "at": "2026-12-07T09:30:00Z"},
            {"t": "Gone", "at": "2026-12-01T09:00:00Z"},
            {"t": "Earlier today", "at": "2026-12-05T09:00:00Z"},
            {"t": "Release", "at": "2026-12-09"},
            {"t": "No time", "at": "soon"},
        ]});
        let PanelData::Agenda { events, days } = eval("kind = \"agenda\"\nlabel = \"m[].t\"\nvalue = \"m[].at\"", rows) else {
            panic!("an agenda")
        };
        assert_eq!(days.len(), 4, "every dated event marks its day");
        let titles: Vec<&str> = events.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["Earlier today", "Later", "Release"], "from the start of today, in time order");
        assert!(events[2].all_day && !events[1].all_day);
        let now = 1_796_500_000;
        assert_eq!(next_event(&events, now).unwrap().title, "Later");
        assert_eq!(when(&events[1], now), "Mon 7 Dec 09:30");
        assert_eq!(when(&events[2], now), "Wed 9 Dec all day");
        assert_eq!(day_words(now + 86_400, now), "Tomorrow");
        assert_eq!(
            [30, 600, 7200, 8040, 3 * 86_400].map(until_words),
            ["now", "in 10m", "in 2h", "in 2h 14m", "in 3d"]
        );
        crate::views::FROZEN_NOW.with(|c| c.set(None));
    }

    #[test]
    fn bands_that_fall_mean_lower_is_better() {
        let row = |value: f64, target: Option<f64>, bands: Vec<f64>| BulletRow {
            label: String::new(),
            value,
            target,
            max: 100.0,
            bands,
            row: Value::Null,
        };
        let up = row(60.0, Some(80.0), vec![50.0, 75.0]);
        assert_eq!((up.band(40.0), up.band(60.0), up.band(90.0)), (0, 1, 2));
        assert_eq!(up.met(), Some(false));
        let down = row(60.0, Some(80.0), vec![75.0, 50.0]);
        assert!(down.lower_is_better());
        assert_eq!((down.band(90.0), down.band(60.0), down.band(40.0)), (0, 1, 2));
        assert_eq!(down.met(), Some(true), "60 is under a target of 80");
        assert_eq!(row(1.0, None, vec![]).met(), None);
    }

    #[test]
    fn specs_name_what_each_kind_needs() {
        assert!(bad("kind = \"scatter\"\nx = \"r[].a\"").contains("needs x and y"));
        assert!(bad("kind = \"candles\"\nopen = \"r[].o\"").contains("open, high, low and close"));
        assert!(bad("kind = \"bar\"\nvalue = \"r[].v\"\nbins = 4").contains("bins works on histogram"));
        assert!(bad("kind = \"bullet\"\nvalue = \"v\"\nbands = [3, 9, 5]").contains("bands must go one way"));
        assert!(bad("kind = \"heatmap\"\ngroup_by = \"r[].a\"").contains("heatmap needs"));
        assert!(bad("kind = \"stacked\"\nsplit_by = \"r[].a\"").contains("needs group_by"));
        assert!(bad("kind = \"candles\"\nopen = \"o\"\nhigh = \"h\"\nlow = \"l\"\nclose = \"c\"").contains("needs rows"));
        assert!(bad("kind = \"scatter\"\nx = \"r[].a\"\ny = \"q[].b\"").contains("same rows"));
        let p = panel("kind = \"stacked\"\ngroup_by = \"r[].day\"\nsplit_by = \"r[].plan\"\nagg = \"sum\"\nvalue = \"r[].n\"");
        assert!(p.chart.split_by.is_some());
    }

    #[test]
    fn parts_with_the_same_label_are_one_part() {
        let deals = json!({"deals": [
            {"owner": "Ana", "amount": 10}, {"owner": "Bo", "amount": 5}, {"owner": "Ana", "amount": 7},
            {"owner": "Cy", "amount": 2}, {"owner": "Bo", "amount": 1}, {"owner": "Ana", "amount": 3},
        ]});
        let tiles = |kind: &str, agg: &str| {
            let body = format!("kind = \"{kind}\"\nlabel = \"deals[].owner\"\nvalue = \"deals[].amount\"\n{agg}");
            let PanelData::Series(pts) = eval(&body, deals.clone()) else { panic!() };
            let mut v: Vec<(String, f64)> = pts.iter().map(|p| (p.label.clone(), p.value)).collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        };
        let sums = vec![("Ana".to_string(), 20.0), ("Bo".to_string(), 6.0), ("Cy".to_string(), 2.0)];
        assert_eq!(tiles("treemap", "agg = \"sum\""), sums);
        assert_eq!(tiles("treemap", ""), sums, "sum unless agg says otherwise");
        assert_eq!(tiles("treemap", "agg = \"max\"")[0], ("Ana".to_string(), 10.0));
        assert_eq!(tiles("waffle", "")[0], ("Ana".to_string(), 20.0));
    }

    #[test]
    fn histogram_edges_rise_and_read_apart() {
        let fmt = NumFmt::default();
        let check = |body: &str, vals: Vec<f64>| -> Vec<String> {
            let n = vals.len() as f64;
            let PanelData::Histogram { edges, bins, .. } = eval(body, json!({ "v": vals })) else { panic!() };
            assert_eq!(edges.len(), bins.len() + 1);
            assert_eq!(bins.iter().map(|b| b.value).sum::<f64>(), n, "{body}: every value in a bin");
            let labels: Vec<String> = bins.iter().map(|b| b.label.clone()).collect();
            if bins.len() > 1 {
                for w in edges.windows(2) {
                    assert!(w[0] < w[1] && fmt_num(w[0], &fmt) != fmt_num(w[1], &fmt), "{body}: edges {edges:?} labels {labels:?}");
                }
            }
            for (k, l) in labels.iter().enumerate() {
                assert!(!labels[..k].contains(l), "{body}: {labels:?}");
            }
            labels
        };
        let close = vec![1.0, 1.0 + f64::EPSILON];
        for body in ["kind = \"histogram\"\nvalue = \"v[]\"\nbins = 4", "kind = \"histogram\"\nvalue = \"v[]\""] {
            // A value too big for half a unit to move it: one bucket, named
            // by the value alone.
            let labels = check(body, vec![1e30]);
            assert_eq!(labels.len(), 1);
            assert!(!labels[0].contains('–'), "{labels:?}");
            // Neighbouring floats print the same: one bucket.
            assert_eq!(check(body, close.clone()), [fmt_num(1.0, &fmt)]);
        }
        // Ordinary values keep the bins asked for.
        assert_eq!(check("kind = \"histogram\"\nvalue = \"v[]\"\nbins = 4", vec![0.0, 1.0, 2.0, 3.0, 4.0]).len(), 4);
        assert_eq!(check("kind = \"histogram\"\nvalue = \"v[]\"\nbins = 4", vec![5.0, 5.0]).len(), 4);
    }

    #[test]
    fn histograms_bin_on_round_edges() {
        let vals: Vec<Value> = [1, 3, 4, 7, 8, 9, 12, 15, 19, 22, 40].iter().map(|v| json!({"ms": v})).collect();
        let PanelData::Histogram { edges, bins, .. } = eval("kind = \"histogram\"\nvalue = \"r[].ms\"", json!({"r": vals})) else {
            panic!()
        };
        assert_eq!(edges.first(), Some(&0.0));
        assert_eq!(edges.last(), Some(&40.0));
        assert_eq!(bins.iter().map(|b| b.value).sum::<f64>(), 11.0);
        assert_eq!(bins[0].label, "0–10");
        assert_eq!(bins[0].value, 6.0, "1 3 4 7 8 9");
        assert_eq!(bins.last().unwrap().value, 1.0, "the last edge is in the last bin");
        let PanelData::Histogram { bins, .. } = eval("kind = \"histogram\"\nvalue = \"xs\"\nbins = 2", json!({"xs": [0, 1, 2, 3]})) else {
            panic!()
        };
        assert_eq!(bins.iter().map(|b| b.value).collect::<Vec<_>>(), [2.0, 2.0], "an array without []");
        let d = eval("kind = \"histogram\"\nvalue = \"xs\"", json!({"xs": [5, 5]}));
        assert_eq!(len(&d), 1, "one value still makes a bin");
    }

    #[test]
    fn matrices_from_series_columns_and_from_split_by() {
        let rows = json!({"r": [
            {"day": "Mon", "plan": "Pro", "n": 3, "a": 1, "b": 2},
            {"day": "Mon", "plan": "Team", "n": 5, "a": 4, "b": 1},
            {"day": "Tue", "plan": "Pro", "n": 2, "a": 0, "b": 9},
        ]});
        let PanelData::Matrix(m) = eval("kind = \"stacked\"\ngroup_by = \"r[].day\"\nsplit_by = \"r[].plan\"\nvalue = \"r[].n\"", rows.clone()) else {
            panic!()
        };
        assert_eq!(m.labels, ["Mon", "Tue"]);
        assert_eq!(m.series, ["Pro", "Team"]);
        assert_eq!(m.values, [[Some(3.0), Some(5.0)], [Some(2.0), None]]);
        assert_eq!(m.total(0), 8.0);
        let d = PanelData::Matrix(m);
        assert_eq!(caption(&d, 0, &NumFmt::default()).unwrap(), "Mon · Pro 3 · Team 5 · total 8");
        assert_eq!(row(&d, 0).unwrap()["count"], 2);

        let PanelData::Matrix(m) = eval("kind = \"line\"\nlabel = \"r[].day\"\nseries = [\"r[].a\", { path = \"r[].b\", title = \"Bravo\" }]", rows.clone()) else {
            panic!()
        };
        assert_eq!(m.labels, ["Mon", "Mon", "Tue"], "without group_by every row is a point");
        assert_eq!(m.series, ["a", "Bravo"]);
        assert_eq!(m.column(1), [2.0, 1.0, 9.0]);
        assert_eq!(m.last(0), Some((2, 0.0)));

        let PanelData::Matrix(m) = eval("kind = \"line\"\nlabel = \"r[].day\"\nvalue = \"r[].n\"\ntarget = 4", rows.clone()) else {
            panic!("a line with a threshold draws as a chart")
        };
        assert_eq!((m.series.len(), m.column(0)), (1, vec![3.0, 5.0, 2.0]));

        let PanelData::Matrix(m) = eval("kind = \"grouped\"\ngroup_by = \"r[].day\"\nseries = [\"r[].a\", \"r[].b\"]\nsort = \"desc\"", rows.clone()) else {
            panic!()
        };
        assert_eq!(m.labels, ["Tue", "Mon"], "Tue 9, Mon 8");
        assert_eq!(m.values[1], [Some(5.0), Some(3.0)]);

        let one = eval("kind = \"area\"\nvalue = \"r[].n\"\nlabel = \"r[].day\"", rows);
        let PanelData::Matrix(m) = one else { panic!() };
        assert_eq!((m.series.len(), m.labels.len()), (1, 3));
    }

    #[test]
    fn heatmaps_count_cells_and_order_weekdays_and_hours() {
        let ev = |d: &str, h: &str| json!({"start": format!("{d}T{h}:00:00Z")});
        let data = json!({"events": [
            ev("2026-12-09", "14"), ev("2026-12-07", "09"), ev("2026-12-07", "09"), ev("2026-12-08", "14"),
        ]});
        let d = eval(
            "kind = \"heatmap\"\ngroup_by = \"events[].start | weekday\"\nsplit_by = \"events[].start | hour\"",
            data,
        );
        let PanelData::Matrix(m) = &d else { panic!() };
        assert_eq!(m.labels, ["Mon", "Tue", "Wed"], "weekdays in week order");
        assert_eq!(m.series, ["09", "10", "11", "12", "13", "14"], "hours in order, quiet ones too");
        assert_eq!(m.values[0], [Some(2.0), None, None, None, None, None]);
        assert_eq!(len(&d), 18);
        assert_eq!(caption(&d, 0, &NumFmt::default()).unwrap(), "Mon · 09 · 2");
        assert_eq!(row(&d, 11).unwrap()["y"], "14");
    }

    #[test]
    fn calendars_fill_every_day() {
        let d = eval(
            "kind = \"calendar\"\ngroup_by = \"c[].at | date\"",
            json!({"c": [{"at": "2026-12-01T10:00:00Z"}, {"at": "2026-12-04"}, {"at": "2026-12-04"}]}),
        );
        let PanelData::Series(p) = d else { panic!() };
        assert_eq!(p.len(), 4);
        assert_eq!(p[0].label, "2026-12-01 Tue");
        assert_eq!(p.iter().map(|x| x.value).collect::<Vec<_>>(), [1.0, 0.0, 0.0, 2.0]);
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(weekday(days_from_civil(2026, 12, 7)), 0, "a Monday");
        assert_eq!(days_from_civil(1970, 1, 1), 0);
    }

    #[test]
    fn scatter_candles_bullets_and_scorecards() {
        let d = eval(
            "kind = \"scatter\"\nx = \"r[].a\"\ny = \"r[].b\"\nvalue = \"r[].n\"\nlabel = \"r[].day\"",
            json!({"r": [{"a": 1, "b": 2, "n": 5, "day": "Mon"}, {"a": "x", "b": 1}]}),
        );
        assert_eq!(caption(&d, 0, &NumFmt::default()).unwrap(), "Mon · x 1 · y 2 · size 5");
        assert_eq!(len(&d), 1, "rows without numbers are skipped");

        let d = eval(
            "kind = \"candles\"\nlabel = \"q[].t\"\nopen = \"q[].o\"\nhigh = \"q[].h\"\nlow = \"q[].l\"\nclose = \"q[].c\"",
            json!({"q": [
                {"t": "2026-12-04", "o": 10, "h": 12, "l": 9, "c": 11},
                {"t": "2026-12-03", "o": 11, "h": 11.5, "l": 9.5, "c": 10},
            ]}),
        );
        let PanelData::Candles(c) = &d else { panic!() };
        assert_eq!(c[0].label, "2026-12-03", "newest-first prices are drawn oldest first");
        assert!(!c[0].up() && c[1].up());
        assert_eq!(caption(&d, 1, &NumFmt::default()).unwrap(), "2026-12-04 · O 10 H 12 L 9 C 11 (+10.00%)");
        // A bar short of a price, or with one that is not a number, is an
        // error like an impossible price, never a bar left out.
        let ohlc = "kind = \"candles\"\nopen = \"q[].o\"\nhigh = \"q[].h\"\nlow = \"q[].l\"\nclose = \"q[].c\"";
        for (second, word) in [(json!({"o": 11, "h": 12, "l": 10}), "missing"), (json!({"o": 11, "h": 12, "l": 10, "c": "n/a"}), "n/a")] {
            let q = json!({"q": [{"o": 10, "h": 12, "l": 9, "c": 11}, second]});
            let e = evaluate(&panel(ohlc), Some(&json!({ "structuredContent": q }))).unwrap_err().to_string();
            assert!(e.contains("row 2") && e.contains("close") && e.contains(word), "{e}");
        }

        let d = eval(
            "kind = \"bullet\"\nlabel = \"r[].name\"\nvalue = \"r[].v\"\ntarget = \"r[].t\"\nbands = [50, 80]",
            json!({"r": [{"name": "Revenue", "v": 70, "t": 90}]}),
        );
        let PanelData::Bullets(b) = &d else { panic!() };
        assert_eq!((b[0].target, b[0].max), (Some(90.0), 100.0));
        assert_eq!(caption(&d, 0, &NumFmt::default()).unwrap(), "Revenue · 70 of target 90 (78%)");
        let PanelData::Bullets(b) = eval("kind = \"bullet\"\nvalue = \"v\"\ntarget = 10\nmax = 20", json!({"v": 7})) else {
            panic!()
        };
        assert_eq!((b[0].label.as_str(), b[0].value, b[0].max), ("p", 7.0, 20.0));

        let d = eval(
            "kind = \"scorecard\"\nvalue = \"d[].n\"\nlabel = \"d[].day\"\ntarget = 50",
            json!({"d": [{"day": "Mon", "n": 30}, {"day": "Tue", "n": 40}]}),
        );
        let PanelData::Scorecard(s) = &d else { panic!() };
        assert_eq!(s.value, 40.0);
        assert_eq!(s.compare, Some((30.0, "Mon".into())));
        assert_eq!(s.target, Some(50.0));
        assert_eq!(d.kpi_number(), Some(40.0));
        let PanelData::Scorecard(s) = eval("kind = \"scorecard\"\nvalue = \"now\"\ncompare = \"last_week\"", json!({"now": 12, "last_week": 10})) else {
            panic!()
        };
        assert_eq!((s.value, s.compare), (12.0, Some((10.0, "last_week".into()))));
    }

    #[test]
    fn waffles_images_funnels_and_treemaps() {
        assert_eq!(
            eval("kind = \"waffle\"\nvalue = \"done\"\nmax = \"all\"", json!({"done": 42, "all": 120})),
            PanelData::Gauge { value: 42.0, max: 120.0 }
        );
        assert_eq!(
            eval("kind = \"waffle\"\nvalue = \"pct\"", json!({"pct": 64})),
            PanelData::Gauge { value: 64.0, max: 100.0 }
        );
        let PanelData::Series(p) = eval("kind = \"waffle\"\ngroup_by = \"r[].k\"", json!({"r": [{"k": "a"}, {"k": "b"}, {"k": "b"}]})) else {
            panic!()
        };
        assert_eq!(p[0].label, "b", "largest first");
        assert_eq!(
            eval("kind = \"image\"\nvalue = \"img.url\"\nlabel = \"img.alt\"", json!({"img": {"url": "https://x/y.png", "alt": "chart"}})),
            PanelData::Image { src: "https://x/y.png".into(), alt: "chart".into() }
        );
        assert_eq!(
            eval("kind = \"image\"\nsrc = \"logo.png\"", json!({})),
            PanelData::Image { src: "logo.png".into(), alt: String::new() }
        );
        let PanelData::Series(p) = eval("kind = \"funnel\"\nlabel = \"s[].step\"\nvalue = \"s[].n\"", json!({"s": [{"step": "Visit", "n": 100}, {"step": "Buy", "n": 9}]})) else {
            panic!()
        };
        assert_eq!(p[1].label, "Buy", "a funnel keeps the data's order");
        assert_eq!(nice_step(7.0), 10.0);
        assert_eq!(nice_step(2.2), 2.5);
        assert_eq!(nice_ceil(87.0), 100.0, "a step of 20");
        assert_eq!(short_src("data:image/png;base64,AAAA"), "data:image/png (3 bytes)");
    }
}
