//! One panel evaluated against its source's result: the data it draws and the
//! items a person can select. Pure.

use serde_json::{Value, json};

use super::mapping::{
    Agg, Expr, NumFmt, aggregate, display, error_text, to_number, walk,
};
use super::spec::{Kind, Max, Panel, Sort};

pub mod motion;

#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub label: String,
    pub value: f64,
    /// The rows behind this bar or point (one, or a group's).
    pub rows: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PanelData {
    /// A number, or a text value for a status-like KPI; Null when nothing matched.
    Kpi(Value),
    Gauge {
        value: f64,
        max: f64,
    },
    Series(Vec<Point>),
    Table {
        headers: Vec<String>,
        right: Vec<bool>,
        cells: Vec<Vec<String>>,
        rows: Vec<Value>,
    },
    List(Vec<(String, String, Value)>),
    Text(String),
    // Chart kinds (charts_model).
    Matrix(super::charts_model::Matrix),
    Histogram {
        edges: Vec<f64>,
        bins: Vec<Point>,
        /// p50, p90 and p99 of the values themselves (nearest rank), so each
        /// is a value in the sample.
        pcts: Option<[f64; 3]>,
    },
    Scatter(Vec<super::charts_model::Dot>),
    Candles(Vec<super::charts_model::Candle>),
    Bullets(Vec<super::charts_model::BulletRow>),
    Scorecard(super::charts_model::Scorecard),
    Image {
        src: String,
        alt: String,
    },
    /// Upcoming events in time order, and the start of every event (past
    /// ones too) to mark days on the month.
    Agenda {
        events: Vec<super::charts_model::Event>,
        days: Vec<i64>,
    },
    /// Timeline, uptime, map and flow.
    Plot(super::plots::Plot),
    /// The charts2 kinds that need more than a series or a matrix.
    Charts2(super::charts2_model::Data),
    /// Agents, tasks, log, kanban and the other collaboration panels.
    Collab(super::collab::Collab),
    /// Motion kinds: one item per row, or one for the whole result.
    Motion(Vec<motion::Item>),
    /// Card kinds: stat cards, trees, cohorts and the rest (cards.rs).
    Card(super::cards::Card),
    /// Things that move: order book, notifications, globe and the rest.
    Motion2(super::motion2::Data),
}

/// Where a selection goes when the data refreshes: to its item, found by
/// `identity` (the nth of equal ones stays the nth). When the item left, to
/// the nearest one after it that stayed, else the nearest before. With none
/// left at all, `None`: no item the owner picked is there to act on.
pub fn follow(old: Option<&PanelData>, new: Option<&PanelData>, sel: usize, key: Option<&super::mapping::Expr>) -> Option<usize> {
    let (Some(o), Some(n)) = (old, new) else { return Some(sel) };
    if sel >= o.len() || o.identity(sel, key).is_some_and(|k| n.identity(sel, key) == Some(k)) {
        return Some(sel);
    }
    let mut at: std::collections::HashMap<String, Vec<usize>> = Default::default();
    for j in 0..n.len() {
        if let Some(k) = n.identity(j, key) {
            at.entry(k).or_default().push(j);
        }
    }
    let was: Vec<Option<String>> = (0..o.len()).map(|j| o.identity(j, key)).collect();
    let nth = |j: usize| was[..j].iter().filter(|x| **x == was[j]).count();
    (sel..o.len())
        .chain((0..sel).rev())
        .find_map(|j| at.get(was[j].as_ref()?)?.get(nth(j)).copied())
}

impl PanelData {
    /// How many items can be selected (bars, points, rows).
    pub fn len(&self) -> usize {
        match self {
            PanelData::Series(p) => p.len(),
            PanelData::Table { rows, .. } => rows.len(),
            PanelData::List(items) => items.len(),
            PanelData::Matrix(_)
            | PanelData::Histogram { .. }
            | PanelData::Scatter(_)
            | PanelData::Candles(_)
            | PanelData::Bullets(_)
            | PanelData::Scorecard(_)
            | PanelData::Agenda { .. }
            | PanelData::Plot(_) => super::charts_model::len(self),
            PanelData::Charts2(d) => d.len(),
            PanelData::Collab(c) => c.len(),
            PanelData::Motion(items) => items.len(),
            PanelData::Card(c) => c.len(),
            PanelData::Motion2(d) => d.len(),
            _ => 0,
        }
    }

    pub fn kpi_number(&self) -> Option<f64> {
        match self {
            PanelData::Kpi(v) => to_number(v),
            PanelData::Card(c) => c.number(),
            PanelData::Gauge { value, .. } => Some(*value),
            PanelData::Scorecard(s) => Some(s.value),
            _ => None,
        }
    }

    /// What tells item `i` from the others across refreshes, so a selection
    /// stays on it: an A2UI button's component and action, else the row's `id`, else the field the panel's `key` names,
    /// else the kind's own identity (a tree's path, a tool call's id, a book
    /// level's price), else the whole row.
    pub fn identity(&self, i: usize, key: Option<&super::mapping::Expr>) -> Option<String> {
        // An A2UI button is its component and action name; an `id` in its
        // row is the server's event context, which any button may copy.
        if let PanelData::Card(c @ super::cards::Card::A2ui(_)) = self {
            return c.key(i).map(|k| format!("a2ui {k}"));
        }
        let row = self.row(i);
        if let Some(r) = &row {
            if let Some(id) = r.get("id").filter(|v| !v.is_null()) {
                return Some(format!("id {id}"));
            }
            if let Some(k) = key.map(|k| k.at(r, 0)).filter(|v| !v.is_null()) {
                return Some(format!("key {k}"));
            }
        }
        let own = match self {
            PanelData::Card(c) => c.key(i),
            PanelData::Motion2(d) => d.key(i),
            PanelData::Collab(super::collab::Collab::Calls(x)) => x.get(i).map(|c| match c.row.get("toolCallId") {
                Some(id) => format!("call {id}"),
                None => format!("call {}@{:?}", c.call, c.at),
            }),
            _ => None,
        };
        own.map(|k| format!("own {k}")).or_else(|| row.map(|r| format!("row {r}")))
    }

    /// The row an action's `{fields}` read: the item's own row, or for a
    /// group `{key, value, count}`.
    pub fn row(&self, i: usize) -> Option<Value> {
        match self {
            PanelData::Series(p) => p.get(i).map(|p| match p.rows.as_slice() {
                [one] => one.clone(),
                many => json!({"key": p.label, "value": p.value, "count": many.len()}),
            }),
            PanelData::Table { rows, .. } => rows.get(i).cloned(),
            PanelData::List(items) => items.get(i).map(|x| x.2.clone()),
            PanelData::Matrix(_)
            | PanelData::Histogram { .. }
            | PanelData::Scatter(_)
            | PanelData::Candles(_)
            | PanelData::Bullets(_)
            | PanelData::Scorecard(_)
            | PanelData::Agenda { .. }
            | PanelData::Plot(_) => super::charts_model::row(self, i),
            PanelData::Charts2(d) => d.row(i),
            PanelData::Collab(c) => c.row(i),
            PanelData::Motion(items) => items.get(i).map(|x| x.row.clone()),
            PanelData::Card(c) => c.row(i, &NumFmt::default()),
            PanelData::Motion2(d) => d.row(i),
            _ => None,
        }
    }

    /// The data for `--json`: values an agent can compute with, beside the
    /// text a person sees. A new kind adds its arm here.
    pub fn json(&self, fmt: &NumFmt) -> Value {
        match self {
            PanelData::Kpi(v) => json!({"value": v, "text": display(v, fmt)}),
            PanelData::Gauge { value, max } => json!({
                "value": value,
                "max": max,
                "text": format!("{} of {}", super::mapping::fmt_num(*value, fmt), super::mapping::fmt_num(*max, fmt)),
            }),
            PanelData::Series(pts) => json!({"points": pts.iter().map(|p| json!({
                "label": p.label,
                "value": p.value,
                "text": super::mapping::fmt_num(p.value, fmt),
                "rows": p.rows.len(),
            })).collect::<Vec<_>>()}),
            PanelData::Table { headers, cells, .. } => json!({"columns": headers, "rows": cells}),
            PanelData::List(items) => json!({"items": items.iter().map(|(label, detail, _)| json!({
                "label": label,
                "detail": detail,
            })).collect::<Vec<_>>()}),
            PanelData::Text(t) => json!({"text": crate::translate::clean(t)}),
            PanelData::Matrix(_)
            | PanelData::Histogram { .. }
            | PanelData::Scatter(_)
            | PanelData::Candles(_)
            | PanelData::Bullets(_)
            | PanelData::Scorecard(_)
            | PanelData::Image { .. }
            | PanelData::Agenda { .. }
            | PanelData::Plot(_) => super::charts_model::json(self, fmt),
            PanelData::Charts2(d) => d.json(fmt),
            PanelData::Collab(c) => c.json(crate::views::now()),
            PanelData::Motion(items) => json!({"items": items.iter().map(|x| json!({
                "label": x.label,
                "value": x.value,
                "max": x.max,
                "other": x.other,
                "at": x.at,
                "state": x.state,
                "text": x.caption,
            })).collect::<Vec<_>>()}),
            PanelData::Card(c) => c.json(fmt),
            PanelData::Motion2(d) => d.json(fmt),
        }
    }

    /// One line for the panel's caption: the item and its exact value.
    pub fn caption(&self, i: usize, fmt: &NumFmt) -> Option<String> {
        match self {
            PanelData::Series(p) => p.get(i).map(|p| {
                let n = if p.rows.len() > 1 {
                    format!(" ({} rows)", p.rows.len())
                } else {
                    String::new()
                };
                format!("{} · {}{n}", p.label, super::mapping::fmt_num(p.value, fmt))
            }),
            PanelData::Table { headers, cells, rows, .. } => cells.get(i).map(|c| {
                if super::cards::groups::is_head(c) && rows.get(i).is_some_and(|r| r.get("group").is_some()) {
                    return super::cards::groups::caption(headers, c, rows.get(i));
                }
                headers
                    .iter()
                    .zip(c)
                    .map(|(h, v)| format!("{h}: {}", v.trim_start()))
                    .collect::<Vec<_>>()
                    .join(" · ")
            }),
            PanelData::List(items) => items.get(i).map(|(l, d, _)| {
                if d.is_empty() {
                    l.clone()
                } else {
                    format!("{l} · {d}")
                }
            }),
            PanelData::Matrix(_)
            | PanelData::Histogram { .. }
            | PanelData::Scatter(_)
            | PanelData::Candles(_)
            | PanelData::Bullets(_)
            | PanelData::Scorecard(_)
            | PanelData::Agenda { .. }
            | PanelData::Plot(_) => super::charts_model::caption(self, i, fmt),
            PanelData::Charts2(d) => d.caption(i, fmt),
            PanelData::Collab(c) => c.caption(i, crate::views::now()),
            PanelData::Motion(items) => items.get(i).map(|x| x.caption.clone()),
            PanelData::Card(c) => c.caption(i, fmt),
            PanelData::Motion2(d) => d.caption(i, fmt),
            _ => None,
        }
    }
}

/// Lines for the detail popup: the item, then its row as `key: value`.
pub fn detail_lines(row: &Value) -> Vec<String> {
    detail_lines_with(row, |s| crate::translate::clean(s).replace('\n', " ⏎ "))
}

pub(super) fn detail_lines_with(row: &Value, show: fn(&str) -> String) -> Vec<String> {
    fn flat(prefix: &str, v: &Value, out: &mut Vec<String>, depth: usize, show: fn(&str) -> String) {
        match v {
            Value::Object(o) if depth < 3 => {
                for (k, x) in o {
                    let key = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    flat(&key, x, out, depth + 1, show);
                }
            }
            other => {
                let s = match other {
                    Value::String(s) => s.clone(),
                    x => x.to_string(),
                };
                let s = show(&s);
                out.push(if prefix.is_empty() {
                    s
                } else {
                    format!("{prefix}: {s}")
                });
            }
        }
    }
    let mut out = vec![];
    flat("", row, &mut out, 0, show);
    out.truncate(400);
    out
}

pub(super) fn reduce(panel: &Panel, e: &Expr, rows: &[&Value], skip: usize) -> Value {
    let values: Vec<Value> = rows
        .iter()
        .map(|r| e.at(r, skip))
        .filter(|v| !v.is_null())
        .collect();
    let agg = panel.agg.unwrap_or(match &panel.rows {
        Some(_) if e.is_rows(skip) => Agg::Count,
        Some(_) => Agg::Sum,
        None => Agg::First,
    });
    aggregate(agg, &values).unwrap_or(Value::Null)
}

pub(super) fn series(panel: &Panel, rows: &[&Value], skip: usize) -> Vec<Point> {
    let plain = NumFmt::default();
    let mut pts: Vec<Point> = match &panel.group_by {
        Some(g) => {
            // ponytail: linear group lookup; dashboards group a few dozen keys.
            let mut groups: Vec<(String, Vec<&Value>)> = vec![];
            for r in rows {
                let k = display(&g.at(r, skip), &plain);
                match groups.iter_mut().find(|(gk, _)| *gk == k) {
                    Some((_, rs)) => rs.push(r),
                    None => groups.push((k, vec![r])),
                }
            }
            groups
                .into_iter()
                .map(|(label, rs)| {
                    let value = match &panel.value {
                        Some(e) => {
                            let vals: Vec<Value> = rs
                                .iter()
                                .map(|r| e.at(r, skip))
                                .filter(|v| !v.is_null())
                                .collect();
                            aggregate(panel.agg.unwrap_or(Agg::Sum), &vals)
                                .and_then(|v| to_number(&v))
                                .unwrap_or(0.0)
                        }
                        None => rs.len() as f64,
                    };
                    Point {
                        label,
                        value,
                        rows: rs.into_iter().cloned().collect(),
                    }
                })
                .collect()
        }
        None => rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let value = to_number(&panel.value.as_ref()?.at(r, skip))?;
                let label = panel
                    .label
                    .as_ref()
                    .map_or_else(|| (i + 1).to_string(), |l| display(&l.at(r, skip), &plain));
                Some(Point {
                    label,
                    value,
                    rows: vec![(*r).clone()],
                })
            })
            .collect(),
    };
    match panel.sort {
        Some(Sort::Desc) => pts.sort_by(|a, b| b.value.total_cmp(&a.value)),
        Some(Sort::Asc) => pts.sort_by(|a, b| a.value.total_cmp(&b.value)),
        Some(Sort::Label) => pts.sort_by(|a, b| a.label.cmp(&b.label)),
        None => {}
    }
    pts
}

/// Evaluate a panel against its source's latest result (None: not fetched).
pub fn evaluate(panel: &Panel, result: Option<&Value>) -> Result<PanelData, String> {
    evaluate_at(panel, result, super::blocks::At::default())
}

/// Whether a range toggle can window panel `p`: `evaluate_at` hands its
/// evaluator the rows the window keeps, and the data it gives has a total
/// (`blocks::total`) for the caption.
pub fn takes_ranges(p: &Panel) -> bool {
    let reads_rows = p.collab.is_none() && p.chart.plot.is_none() && p.motion2.is_none() && p.blocks.group.is_none() && p.blocks.tabs.is_none();
    let card = p.kind.is_card() || super::cards::is_board(p) || super::cards::is_cohort(p) || super::cards::is_month(p) || super::cards::is_versus(p);
    reads_rows
        && !card
        && matches!(
            p.kind,
            Kind::Kpi
                | Kind::Odometer
                | Kind::Gauge
                | Kind::Scorecard
                | Kind::Line
                | Kind::Area
                | Kind::Bar
                | Kind::ColumnChart
                | Kind::Stacked
                | Kind::Grouped
                | Kind::Multiples
                | Kind::ShareArea
                | Kind::Sparkline
                | Kind::Pie
                | Kind::Funnel
                | Kind::Treemap
                | Kind::Waffle
                | Kind::DivergingBar
                | Kind::Radar
                | Kind::Heatmap
                | Kind::Calendar
                | Kind::Combo
                | Kind::Histogram
                | Kind::Table
                | Kind::List
        )
}

/// Evaluate a panel with a range toggle in another window than the one on
/// show (blocks.rs): another range, or the window before.
pub fn evaluate_at(panel: &Panel, result: Option<&Value>, at: super::blocks::At) -> Result<PanelData, String> {
    if let Some(chart) = super::blocks::as_driven(panel) {
        return evaluate_at(&chart, result, at);
    }
    if panel.blocks.group.is_some() {
        return Ok(PanelData::Text(String::new()));
    }
    if let (Some(cfg), None) = (&panel.collab, panel.source) {
        return super::collab::evaluate(panel.kind, cfg, &Value::Null).map(PanelData::Collab);
    }
    let Some(result) = result else {
        return match (&panel.text, panel.source) {
            (Some(t), None) => Ok(PanelData::Text(t.clone())),
            (None, None) if panel.kind == Kind::Image => super::charts_model::evaluate(panel, &Value::Null, &[], 0),
            _ => Err("no data yet".into()),
        };
    };
    if let Some(e) = error_text(result) {
        return Err(e);
    }
    // The raw result: an A2UI payload can sit in a resource the root drops.
    if panel.kind == Kind::A2ui {
        let path = panel.cards.as_ref().and_then(|c| c.items.as_ref());
        return super::cards::a2ui::evaluate(result, path).map(|u| PanelData::Card(super::cards::Card::A2ui(Box::new(u))));
    }
    let root = super::mapping::shared_root(result);
    if let Some(cfg) = &panel.collab {
        return super::collab::evaluate(panel.kind, cfg, &root).map(PanelData::Collab);
    }
    if let Some(cfg) = &panel.chart.plot {
        return super::plots::evaluate(panel.kind, cfg, &root).map(PanelData::Plot);
    }
    if let Some(cfg) = &panel.motion2 {
        return super::motion2::evaluate(panel.kind, cfg, &root).map(PanelData::Motion2);
    }
    let skip = panel.rows.as_ref().map_or(0, Vec::len);
    let rows: Vec<&Value> = match &panel.rows {
        Some(prefix) => {
            let mut out = vec![];
            walk(prefix, &root, &mut out);
            out
        }
        None => vec![&root],
    };
    let Some(rows) = super::blocks::window(&panel.blocks, rows, skip, at) else {
        return Err(super::blocks::NOT_COVERED.into());
    };
    if panel.kind.is_card() || super::cards::is_board(panel) || super::cards::is_cohort(panel) || super::cards::is_month(panel) || super::cards::is_versus(panel) {
        return super::cards::evaluate(panel, &root, &rows, skip).map(PanelData::Card);
    }
    if panel.kind.is_charts2() {
        return super::charts2_model::evaluate(panel, &root, &rows, skip);
    }
    let limited = |n: usize| panel.limit.map_or(n, |l| l.min(n));
    let mut data = match panel.kind {
        Kind::Kpi | Kind::Odometer => PanelData::Kpi(reduce(
            panel,
            panel.value.as_ref().expect("validated"),
            &rows,
            skip,
        )),
        Kind::Gauge if super::charts_model::is_gauge_v2(panel) => {
            super::charts_model::evaluate(panel, &root, &rows, skip)?
        }
        Kind::Gauge => {
            let value = to_number(&reduce(
                panel,
                panel.value.as_ref().expect("validated"),
                &rows,
                skip,
            ));
            let max = match &panel.max {
                Some(Max::Number(n)) => Some(*n),
                Some(Max::Expr(e)) => to_number(&reduce(panel, e, &rows, skip)),
                None => None,
            };
            match (value, max) {
                (Some(value), Some(max)) => PanelData::Gauge { value, max },
                _ => return Err("the value or max is not a number".into()),
            }
        }
        Kind::Bar | Kind::Line if super::charts_model::is_multi(panel) => {
            super::charts_model::evaluate(panel, &root, &rows, skip)?
        }
        Kind::Bar | Kind::Line | Kind::Sparkline | Kind::Pie => {
            PanelData::Series(series(panel, &rows, skip))
        }
        Kind::Table => {
            let rows = &rows[..limited(rows.len())];
            let values: Vec<Vec<Value>> = rows
                .iter()
                .map(|r| panel.columns.iter().map(|c| c.expr.at(r, skip)).collect())
                .collect();
            let right = (0..panel.columns.len())
                .map(|j| {
                    let filled = values.iter().filter(|v| !v[j].is_null()).count();
                    let nums = values.iter().filter(|v| v[j].is_number()).count();
                    filled > 0 && nums * 2 >= filled
                })
                .collect();
            PanelData::Table {
                headers: panel.columns.iter().map(|c| c.title.clone()).collect(),
                right,
                cells: values
                    .iter()
                    .map(|v| {
                        v.iter()
                            .zip(&panel.columns)
                            .map(|(x, c)| if c.delta { super::cards::delta_text(x, &c.fmt) } else { display(x, &c.fmt) })
                            .collect()
                    })
                    .collect(),
                rows: rows.iter().map(|r| (*r).clone()).collect(),
            }
        }
        Kind::List => PanelData::List(
            rows[..limited(rows.len())]
                .iter()
                .map(|r| {
                    let label = display(
                        &panel.label.as_ref().expect("validated").at(r, skip),
                        &NumFmt::default(),
                    );
                    let detail = panel
                        .value
                        .as_ref()
                        .map(|v| display(&v.at(r, skip), &panel.fmt))
                        .unwrap_or_default();
                    (label, detail, (*r).clone())
                })
                .collect(),
        ),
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
        | Kind::Toggle
        | Kind::Listening => motion::evaluate(panel, &rows, skip),
        // A stepper reads its rows exactly as steps do; a state that is a
        // number must be a fraction from 0 to 1.
        Kind::Stepper => {
            let d = motion::evaluate(&Panel { kind: Kind::Steps, ..panel.clone() }, &rows, skip);
            if let PanelData::Motion(items) = &d
                && let Some(it) = items.iter().find(|it| {
                    !it.state.chars().any(char::is_alphabetic) && it.value.is_some_and(|v| !(0.0..=1.0).contains(&v))
                })
            {
                return Err(format!("step {}: {} is not a fraction from 0 to 1", it.label, it.state));
            }
            d
        }
        // A marquee reads its rows as a tape does; without a label an item
        // is its text alone, and that is its caption.
        Kind::Marquee => {
            let mut d = motion::evaluate(&Panel { kind: Kind::Tape, ..panel.clone() }, &rows, skip);
            if panel.label.is_none()
                && let PanelData::Motion(items) = &mut d
            {
                for it in items {
                    it.caption = it.state.clone();
                }
            }
            d
        }
        // Evaluated as the chart it drives (blocks::as_driven).
        Kind::MetricTabs => return Err("metric tabs drive no chart".into()),
        Kind::TabGroup => return Err("a tab group shows its panels".into()),
        Kind::Text | Kind::Typewriter => PanelData::Text(match (&panel.value, &panel.text) {
            (Some(e), _) => match e.at(rows[0], skip) {
                Value::String(s) => s,
                Value::Null => return Err(format!("{} matched nothing", e.src)),
                other => serde_json::to_string_pretty(&other).unwrap_or_default(),
            },
            (None, Some(t)) => t.clone(),
            // No value: the source's whole text (Markdown reports, prose).
            (None, None) => match rows[0] {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                other => serde_json::to_string_pretty(other).unwrap_or_default(),
            },
        }),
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
        | Kind::Agenda => super::charts_model::evaluate(panel, &root, &rows, skip)?,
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
        | Kind::Diff => unreachable!("collaboration panels are evaluated above"),
        Kind::Timeline | Kind::Uptime | Kind::Map | Kind::Flow => unreachable!("plots are evaluated above"),
        Kind::StatCard | Kind::TokenMeter | Kind::Tree | Kind::Changelog | Kind::Badges | Kind::A2ui => unreachable!("cards are evaluated above"),
        Kind::Orderbook | Kind::Notifications | Kind::Reasoning | Kind::Globe | Kind::Routes | Kind::Trades | Kind::Beam | Kind::Carousel | Kind::Orbit => unreachable!("motion2 kinds are evaluated above"),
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
        | Kind::Icicle => unreachable!("charts2 kinds are evaluated above"),
    };
    let pie = panel.kind == Kind::Pie;
    // A pie keeps six slices by default and folds the rest into one "Other".
    if let (PanelData::Series(p), Some(l)) = (&mut data, panel.limit.or(pie.then_some(6)))
        && p.len() > l
    {
        let rest = p.split_off(if pie { l.saturating_sub(1) } else { l });
        if pie {
            p.push(Point {
                label: "Other".into(),
                value: rest.iter().map(|x| x.value).sum(),
                rows: rest.into_iter().flat_map(|x| x.rows).collect(),
            });
        }
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::spec::Dashboard;

    fn panel(body: &str) -> Panel {
        let text = format!(
            "title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"x\"]\ntool = \"list\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\n{body}"
        );
        Dashboard::parse(&text).unwrap().panels.remove(0)
    }

    fn result() -> Value {
        let data = json!({"data": [
            {"amount": 1200, "status": "paid", "customer": {"name": "Ana"}},
            {"amount": 300, "status": "open", "customer": {"name": "Raj"}},
            {"amount": 99, "status": "paid", "customer": {"name": "Sam"}}
        ], "has_more": false, "series": [3, 5, 4]});
        json!({"content": [{"type": "text", "text": data.to_string()}]})
    }

    #[test]
    fn kpis_aggregate_with_sensible_defaults() {
        let r = result();
        let sum = panel("kind = \"kpi\"\nvalue = \"data[].amount\"");
        assert_eq!(
            evaluate(&sum, Some(&r)).unwrap(),
            PanelData::Kpi(json!(1599.0))
        );
        let count = panel("kind = \"kpi\"\nvalue = \"data[]\"");
        assert_eq!(
            evaluate(&count, Some(&r)).unwrap(),
            PanelData::Kpi(json!(3))
        );
        let max = panel("kind = \"kpi\"\nvalue = \"data[].amount\"\nagg = \"max\"");
        assert_eq!(evaluate(&max, Some(&r)).unwrap().kpi_number(), Some(1200.0));
        let flag = panel("kind = \"kpi\"\nvalue = \"has_more\"");
        assert_eq!(
            evaluate(&flag, Some(&r)).unwrap(),
            PanelData::Kpi(json!(false))
        );
        let gauge = panel("kind = \"gauge\"\nvalue = \"data[]\"\nagg = \"count\"\nmax = 10");
        assert_eq!(
            evaluate(&gauge, Some(&r)).unwrap(),
            PanelData::Gauge {
                value: 3.0,
                max: 10.0
            }
        );
    }

    #[test]
    fn bars_group_and_sort() {
        let r = result();
        let by_status = panel(
            "kind = \"bar\"\ngroup_by = \"data[].status\"\nvalue = \"data[].amount\"\nsort = \"desc\"",
        );
        let PanelData::Series(p) = evaluate(&by_status, Some(&r)).unwrap() else {
            panic!()
        };
        assert_eq!(
            p.iter()
                .map(|p| (p.label.as_str(), p.value))
                .collect::<Vec<_>>(),
            [("paid", 1299.0), ("open", 300.0)]
        );
        assert_eq!(p[0].rows.len(), 2);
        let data = evaluate(&by_status, Some(&r)).unwrap();
        assert_eq!(data.row(0).unwrap()["count"], 2);
        assert_eq!(
            data.caption(0, &NumFmt::default()).unwrap(),
            "paid · 1,299 (2 rows)"
        );
        let counted = panel("kind = \"bar\"\ngroup_by = \"data[].status\"");
        let PanelData::Series(p) = evaluate(&counted, Some(&r)).unwrap() else {
            panic!()
        };
        assert_eq!(p[0].value, 2.0, "no value: count rows");
        let per_row = panel("kind = \"line\"\nvalue = \"series[]\"");
        let PanelData::Series(p) = evaluate(&per_row, Some(&r)).unwrap() else {
            panic!()
        };
        assert_eq!(
            p.iter().map(|p| p.value).collect::<Vec<_>>(),
            [3.0, 5.0, 4.0]
        );
        assert_eq!(p[2].label, "3");
    }

    #[test]
    fn tables_and_lists_keep_their_rows() {
        let r = result();
        let t = panel(
            "kind = \"table\"\ncolumns = [\"data[].customer.name\", { path = \"data[].amount\", format = \"money\" }]\nlimit = 2",
        );
        let data = evaluate(&t, Some(&r)).unwrap();
        let PanelData::Table {
            headers,
            right,
            cells,
            rows,
        } = &data
        else {
            panic!()
        };
        assert_eq!(headers, &["name", "amount"]);
        assert_eq!(right, &[false, true]);
        assert_eq!(cells[0], ["Ana", "$1,200.00"]);
        assert_eq!(rows.len(), 2);
        assert_eq!(data.row(1).unwrap()["customer"]["name"], "Raj");
        let l =
            panel("kind = \"list\"\nlabel = \"data[].customer.name\"\nvalue = \"data[].status\"");
        let data = evaluate(&l, Some(&r)).unwrap();
        assert_eq!(data.caption(2, &NumFmt::default()).unwrap(), "Sam · paid");
        // Meta sends spend as a string: the column's format still applies.
        let meta =
            json!({"structuredContent": {"ads": [{"name": "A", "spend": {"value": "1374"}}]}});
        let t = panel(
            "kind = \"table\"\ncolumns = [\"ads[].name\", { path = \"ads[].spend.value\", format = \"money\" }]",
        );
        let PanelData::Table { cells, .. } = evaluate(&t, Some(&meta)).unwrap() else {
            panic!()
        };
        assert_eq!(cells[0], ["A", "$1,374.00"]);
    }

    #[test]
    fn errors_and_missing_data_stay_in_the_panel() {
        let p = panel("kind = \"kpi\"\nvalue = \"x\"");
        assert_eq!(evaluate(&p, None).unwrap_err(), "no data yet");
        let err = json!({"isError": true, "content": [{"type": "text", "text": "401"}]});
        assert!(evaluate(&p, Some(&err)).unwrap_err().contains("401"));
        assert_eq!(
            evaluate(&p, Some(&result())).unwrap(),
            PanelData::Kpi(Value::Null)
        );
        assert_eq!(
            detail_lines(&json!({"a": {"b": 1}, "c": "x\ny"})),
            ["a.b: 1", "c: x ⏎ y"]
        );
    }

    #[test]
    fn a_text_panel_with_only_a_source_shows_its_whole_text() {
        let p = panel("kind = \"text\"");
        let md = json!({"content": [{"type": "text", "text": "## Runtime Errors\n\nNone found."}]});
        match evaluate(&p, Some(&md)).unwrap() {
            PanelData::Text(t) => assert!(t.starts_with("## Runtime Errors")),
            other => panic!("{other:?}"),
        }
        // A typewriter reads its source the same way: prose types itself in.
        let p = panel("kind = \"typewriter\"");
        match evaluate(&p, Some(&md)).unwrap() {
            PanelData::Text(t) => assert!(t.ends_with("None found.")),
            other => panic!("{other:?}"),
        }
    }
}
