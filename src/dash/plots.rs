//! Timeline, uptime, map and flow: chart kinds that read whole rows by role,
//! like the collaboration panels. `items` names the rows (default: the first
//! list in the result) and `fields` maps a role to a path; a role left out
//! is guessed from common key names, so trace spans, status checks, places
//! and pipeline jobs draw with no fields at all.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{Result, bail};
use serde_json::{Value, json};

use super::collab::{self, State};
use super::mapping::{Expr, NumFmt, display, fmt_num, to_number};
use super::spec::{Kind, PanelSpec};

pub fn is_plot(k: Kind) -> bool {
    matches!(k, Kind::Timeline | Kind::Uptime | Kind::Map | Kind::Flow)
}

/// Each kind's roles and the paths tried, in order, when `fields` leaves one out.
fn roles(kind: Kind) -> &'static [(&'static str, &'static str)] {
    match kind {
        Kind::Timeline => &[
            ("label", "name ?? label ?? title ?? operation ?? operationName ?? span ?? step ?? id"),
            (
                "start",
                "start ?? start_time ?? startTime ?? started_at ?? started ?? startTimeUnixNano ?? begin ?? from",
            ),
            ("end", "end ?? end_time ?? endTime ?? ended_at ?? finished_at ?? ended ?? endTimeUnixNano ?? to"),
            ("duration", "duration ?? secs ?? seconds ?? took ?? elapsed"),
            ("lane", "lane"),
            ("id", "id ?? span_id ?? spanId"),
            ("parent", "parent ?? parent_id ?? parentId ?? parent_span_id ?? parentSpanId"),
            ("state", "state ?? status ?? result ?? conclusion"),
        ],
        Kind::Uptime => &[
            ("label", "name ?? service ?? component ?? label ?? title ?? id"),
            ("buckets", "buckets ?? history ?? days ?? checks ?? statuses"),
            ("status", "status ?? state ?? up ?? ok ?? uptime ?? value"),
            ("at", "at ?? date ?? day ?? time ?? ts ?? timestamp"),
        ],
        Kind::Map => &[
            ("label", "name ?? label ?? city ?? title ?? region ?? id"),
            ("lat", "lat ?? latitude"),
            ("lon", "lon ?? lng ?? long ?? longitude"),
            ("value", "value ?? count ?? total"),
            ("state", "state ?? status"),
        ],
        Kind::Flow => &[
            ("id", "id ?? key ?? name ?? label"),
            ("label", "name ?? label ?? title ?? id ?? step ?? job"),
            (
                "needs",
                "needs ?? after ?? depends_on ?? dependencies ?? deps ?? upstream ?? upstream_task_ids",
            ),
            ("state", "state ?? status ?? conclusion ?? result"),
            ("secs", "duration ?? secs ?? seconds ?? took ?? elapsed"),
        ],
        _ => &[],
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub items: Option<Expr>,
    pub fields: BTreeMap<&'static str, Expr>,
    /// Uptime: a bucket under `warn` percent is degraded, under `bad` down.
    pub warn: f64,
    pub bad: f64,
}

pub fn compile(p: &PanelSpec) -> Result<Option<Config>> {
    if !is_plot(p.kind) {
        return Ok(None);
    }
    let known = roles(p.kind);
    if let Some(bad) = p.fields.keys().find(|k| !known.iter().any(|(r, _)| r == k)) {
        let names: Vec<&str> = known.iter().map(|(r, _)| *r).collect();
        bail!("fields: {bad:?} is not a role of a {:?} panel (roles: {})", p.kind, names.join(", "));
    }
    let mut fields = BTreeMap::new();
    for (role, default) in known {
        fields.insert(*role, Expr::parse(p.fields.get(*role).map_or(*default, String::as_str))?);
    }
    Ok(Some(Config {
        items: p.items.as_deref().map(Expr::parse).transpose()?,
        fields,
        warn: p.warn.unwrap_or(99.9),
        bad: p.bad.unwrap_or(95.0),
    }))
}

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Plot {
    Spans(Spans),
    Uptime(Uptime),
    Map(Vec<Place>),
    Flow(Flow),
}

/// Timeline: spans on one time axis, as rows (a waterfall when spans name
/// their parents, indented by depth) or on swimlanes.
#[derive(Debug, Clone, PartialEq)]
pub struct Spans {
    pub spans: Vec<Span>,
    /// Lane names in first-seen order; empty means a row per span.
    pub lanes: Vec<String>,
    /// Times are clock times (Unix seconds), not offsets.
    pub clock: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub label: String,
    pub lane: Option<usize>,
    pub start: f64,
    pub end: f64,
    pub depth: usize,
    pub state: Option<State>,
    pub row: Value,
}

impl Spans {
    pub fn range(&self) -> (f64, f64) {
        let lo = self.spans.iter().map(|s| s.start).fold(f64::MAX, f64::min);
        let hi = self.spans.iter().map(|s| s.end).fold(f64::MIN, f64::max);
        if lo > hi { (0.0, 1.0) } else if hi - lo < 1e-9 { (lo, lo + 1.0) } else { (lo, hi) }
    }
}

/// Uptime: one row of buckets per service, oldest first, all the same length.
#[derive(Debug, Clone, PartialEq)]
pub struct Uptime {
    pub services: Vec<Service>,
    /// Buckets per service.
    pub width: usize,
    /// "90d" when the buckets carry times.
    pub window: Option<String>,
    /// The axis under the cells: "90d ago" and "now" while the newest
    /// bucket is current, else the first and last buckets' names.
    pub ends: (String, String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Service {
    pub name: String,
    pub buckets: Vec<Bucket>,
    pub row: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Health {
    /// Worst last: a cell of several buckets shows the worst.
    NoData,
    Up,
    Maintenance,
    Degraded,
    Down,
}

impl Health {
    pub fn word(self) -> &'static str {
        match self {
            Health::Up => "up",
            Health::Degraded => "degraded",
            Health::Down => "down",
            Health::Maintenance => "maintenance",
            Health::NoData => "no data",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bucket {
    pub ratio: Option<f64>,
    pub health: Health,
    pub label: String,
}

impl Service {
    /// Buckets that count toward the share: not empty, not maintenance.
    fn counted(&self) -> impl Iterator<Item = &Bucket> {
        self.buckets.iter().filter(|b| !matches!(b.health, Health::NoData | Health::Maintenance))
    }

    /// The share of measured time up, only when every counted bucket gives a
    /// ratio: a day known only as `partial_outage` leaves the share unknown.
    /// 1.0 means every bucket was measured and fully up; with a gap in the
    /// record that is unknown too.
    pub fn uptime(&self) -> Option<f64> {
        let ratios: Option<Vec<f64>> = self.counted().map(|b| b.ratio).collect();
        let r = ratios.filter(|r| !r.is_empty())?;
        let all_up = r.iter().all(|x| *x >= 1.0);
        if all_up {
            return (!self.buckets.iter().any(|b| b.health == Health::NoData)).then_some(1.0);
        }
        // A sum of floats can round a sliver of downtime away.
        Some((r.iter().sum::<f64>() / r.len() as f64).min(1.0 - f64::EPSILON))
    }

    /// The share as text, or else how many buckets, out of all but
    /// maintenance, were fully up: "99.95%", "88/90 up", "no data". Every
    /// view says it this way.
    pub fn share_text(&self) -> String {
        match self.uptime() {
            Some(r) => pct_text(r),
            None if self.counted().next().is_none() => "no data".into(),
            None => {
                let n = self.buckets.iter().filter(|b| b.health != Health::Maintenance).count();
                format!("{}/{n} up", self.counted().filter(|b| b.health == Health::Up).count())
            }
        }
    }
}

/// "99.95%": two decimals at or over 99, one under. Always cut, never
/// rounded up, so 100% means every bucket was fully up and a sliver of
/// uptime is not 0%.
pub fn pct_text(r: f64) -> String {
    let p = r * 100.0;
    // The nudge undoes float error (0.9995 × 100 is 99.94999…).
    let cut = |places: i32| (p * 10f64.powi(places) + 1e-6).floor() / 10f64.powi(places);
    if r >= 1.0 {
        "100%".into()
    } else if r <= 0.0 {
        "0%".into()
    } else if p >= 99.0 {
        format!("{:.2}%", cut(2).min(99.99))
    } else if p < 0.1 {
        "<0.1%".into()
    } else {
        format!("{:.1}%", cut(1))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub label: String,
    pub lat: f64,
    pub lon: f64,
    pub value: Option<f64>,
    pub state: Option<State>,
    pub row: Value,
}

/// Flow: steps and what each needs, laid out in layers left to right.
#[derive(Debug, Clone, PartialEq)]
pub struct Flow {
    /// In layout order: by layer, then top to bottom.
    pub nodes: Vec<Node>,
    /// Each layer's slots top to bottom: a step, or an edge passing through.
    pub layers: Vec<Vec<Slot>>,
    /// The longest chain (by time when steps have times, else by steps).
    pub longest: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub needs: Vec<usize>,
    pub layer: usize,
    pub state: Option<State>,
    pub secs: Option<f64>,
    pub row: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    Node(usize),
    /// The edge `from` → `to` crossing this layer.
    Pass(usize, usize),
}

// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

pub fn items(e: Option<&Expr>, root: &Value) -> Vec<Value> {
    let v = match e {
        Some(e) => e.at(root, 0),
        None => match root {
            Value::Object(o) => o.values().find(|v| v.is_array()).cloned().unwrap_or_else(|| root.clone()),
            other => other.clone(),
        },
    };
    match v {
        Value::Array(a) => a,
        Value::Null => vec![],
        other => vec![other],
    }
}

pub fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        other => display(other, &NumFmt::default()).replace(['\n', '\t'], " ").trim().to_string(),
    }
}

pub fn state_of(v: &Value) -> Option<State> {
    let w = text(v);
    (!w.is_empty()).then(|| collab::state(&w))
}

/// A time as seconds, and whether it is a clock time: epoch seconds,
/// milliseconds, microseconds or nanoseconds, RFC 3339, a civil date-time,
/// or (a small number) an offset in the data's own unit.
pub fn instant(v: &Value) -> Option<(f64, bool)> {
    match v {
        Value::Number(n) => {
            let n = n.as_f64()?;
            Some(match n.abs() {
                a if a > 1e17 => (n / 1e9, true),
                a if a > 1e14 => (n / 1e6, true),
                a if a > 1e11 => (n / 1e3, true),
                a if a > 1e8 => (n, true),
                _ => (n, false),
            })
        }
        Value::String(s) => {
            let s = s.trim();
            // To the nanosecond the text gives, as far as a float holds it.
            let secs = |t: jiff::Timestamp| t.as_second() as f64 + t.subsec_nanosecond() as f64 / 1e9;
            if let Ok(t) = s.parse::<jiff::Timestamp>() {
                return Some((secs(t), true));
            }
            if let Ok(n) = s.parse::<f64>() {
                return instant(&json!(n));
            }
            if let Ok(dt) = s.replace(' ', "T").parse::<jiff::civil::DateTime>() {
                return dt.to_zoned_datetime(collab::local()).ok().map(|z| (secs(z.timestamp()), true));
            }
            collab::epoch(v).map(|t| (t as f64, true))
        }
        _ => None,
    }
}

pub fn evaluate(kind: Kind, cfg: &Config, root: &Value) -> Result<Plot, String> {
    let rows = items(cfg.items.as_ref(), root);
    let f = |role: &str, row: &Value| cfg.fields.get(role).map_or(Value::Null, |e| e.at(row, 0));
    Ok(match kind {
        Kind::Timeline => Plot::Spans(spans(&rows, &f)?),
        Kind::Uptime => Plot::Uptime(uptime(&rows, &f, cfg)?),
        Kind::Map => Plot::Map({
            let mut ps: Vec<Place> = rows
                .iter()
                .filter_map(|r| {
                    let (lat, lon) = (to_number(&f("lat", r))?, to_number(&f("lon", r))?);
                    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then(|| Place {
                        label: text(&f("label", r)),
                        lat,
                        lon,
                        value: to_number(&f("value", r)),
                        state: state_of(&f("state", r)),
                        row: r.clone(),
                    })
                })
                .collect();
            // Biggest first, so the list, the labels and the arrows agree.
            ps.sort_by(|a, b| b.value.unwrap_or(f64::MIN).total_cmp(&a.value.unwrap_or(f64::MIN)));
            ps
        }),
        Kind::Flow => {
            if rows.len() > MAX_STEPS {
                return Err(format!("a flow of {} steps is more than a panel lays out: at most {MAX_STEPS}", rows.len()));
            }
            Plot::Flow(flow(&rows, &f)?)
        }
        _ => return Err(format!("{kind:?} is not a plot")),
    })
}

fn spans(rows: &[Value], f: &dyn Fn(&str, &Value) -> Value) -> Result<Spans, String> {
    // Every start and end on one basis: real times, or offsets from zero.
    let mut basis: Option<(bool, String)> = None;
    let mut lanes: Vec<String> = vec![];
    let mut out = vec![];
    let mut ids = vec![];
    let mut parents = vec![];
    for r in rows {
        let Some((start, c)) = instant(&f("start", r)) else { continue };
        let label = text(&f("label", r));
        let end = match instant(&f("end", r)) {
            Some((e, ce)) if ce == c => e,
            Some(_) => return Err(format!("{label:?} starts and ends on different clocks: one is a time, one a plain number")),
            None => start + to_number(&f("duration", r)).unwrap_or(0.0).max(0.0),
        };
        match &basis {
            Some((b, first)) if *b != c => {
                let word = |t: bool| if t { "times" } else { "plain numbers" };
                return Err(format!("{first:?} is on {} but {label:?} on {}: one timeline needs one of them", word(*b), word(c)));
            }
            Some(_) => {}
            None => basis = Some((c, label.clone())),
        }
        let lane = Some(text(&f("lane", r))).filter(|l| !l.is_empty()).map(|l| {
            lanes.iter().position(|x| *x == l).unwrap_or_else(|| {
                lanes.push(l);
                lanes.len() - 1
            })
        });
        ids.push(text(&f("id", r)));
        parents.push(text(&f("parent", r)));
        out.push(Span {
            label,
            lane,
            start,
            end: end.max(start),
            depth: 0,
            state: state_of(&f("state", r)),
            row: r.clone(),
        });
    }
    // Spans that name a parent among them draw as a tree, depth first.
    let index: HashMap<&str, usize> =
        ids.iter().enumerate().filter(|(_, id)| !id.is_empty()).map(|(k, id)| (id.as_str(), k)).collect();
    let parent: Vec<Option<usize>> =
        parents.iter().enumerate().map(|(k, p)| index.get(p.as_str()).copied().filter(|&q| q != k)).collect();
    let mut order: Vec<usize> = (0..out.len()).collect();
    order.sort_by(|&a, &b| out[a].start.total_cmp(&out[b].start));
    if parent.iter().any(Option::is_some) {
        let mut kids: HashMap<usize, Vec<usize>> = HashMap::new();
        for &k in &order {
            if let Some(p) = parent[k] {
                kids.entry(p).or_default().push(k);
            }
        }
        let mut seen = HashSet::new();
        let mut tree = vec![];
        let mut stack: Vec<(usize, usize)> = order.iter().rev().filter(|&&k| parent[k].is_none()).map(|&k| (k, 0)).collect();
        // Spans in a loop of parents have no root: they start their own.
        let mut rest = order.iter().rev().copied().collect::<Vec<_>>();
        loop {
            while let Some((k, d)) = stack.pop() {
                if !seen.insert(k) {
                    continue;
                }
                out[k].depth = d;
                tree.push(k);
                for &c in kids.get(&k).into_iter().flatten().rev() {
                    stack.push((c, d + 1));
                }
            }
            match rest.pop() {
                Some(k) if !seen.contains(&k) => stack.push((k, 0)),
                Some(_) => {}
                None => break,
            }
        }
        order = tree;
        lanes.clear();
        for s in &mut out {
            s.lane = None;
        }
    } else if !lanes.is_empty() {
        // A span without a lane still gets a row: the last one, "—".
        if out.iter().any(|s| s.lane.is_none()) {
            lanes.push("—".into());
            for s in out.iter_mut().filter(|s| s.lane.is_none()) {
                s.lane = Some(lanes.len() - 1);
            }
        }
        order.sort_by_key(|&k| out[k].lane.unwrap_or(usize::MAX));
    }
    let mut slots: Vec<Option<Span>> = out.into_iter().map(Some).collect();
    let spans = order.into_iter().filter_map(|k| slots[k].take()).collect();
    let clock = basis.is_some_and(|b| b.0);
    Ok(Spans { spans, lanes, clock })
}

fn health(v: &Value, warn: f64, bad: f64) -> (Option<f64>, Health) {
    let from_ratio = |r: f64| {
        let p = r * 100.0;
        let h = if p >= warn { Health::Up } else if p >= bad { Health::Degraded } else { Health::Down };
        (Some(r), h)
    };
    match v {
        Value::Bool(b) => from_ratio(if *b { 1.0 } else { 0.0 }),
        Value::Number(n) => match n.as_f64() {
            Some(x) if (0.0..=1.0).contains(&x) => from_ratio(x),
            Some(x) if (0.0..=100.0).contains(&x) => from_ratio(x / 100.0),
            _ => (None, Health::NoData),
        },
        Value::String(s) => {
            // "0.5%" is half a percent, never half the time.
            if let Some(Ok(x)) = s.trim().strip_suffix('%').map(|n| n.trim().parse::<f64>()) {
                return if (0.0..=100.0).contains(&x) { from_ratio(x / 100.0) } else { (None, Health::NoData) };
            }
            if let Ok(x) = s.trim().parse::<f64>() {
                return health(&json!(x), warn, bad);
            }
            let w = s.trim().to_lowercase().replace([' ', '-'], "_");
            match w.as_str() {
                "" | "no_data" | "unknown" | "none" | "null" => (None, Health::NoData),
                "maintenance" | "under_maintenance" | "scheduled" => (None, Health::Maintenance),
                "operational" => from_ratio(1.0),
                "degraded_performance" | "partial_outage" | "partial" | "minor" | "degraded" => (None, Health::Degraded),
                "major_outage" | "outage" | "major" => from_ratio(0.0),
                _ => match collab::state(&w) {
                    State::Done => from_ratio(1.0),
                    State::Error => from_ratio(0.0),
                    State::Blocked => (None, Health::Degraded),
                    _ => (None, Health::NoData),
                },
            }
        }
        _ => (None, Health::NoData),
    }
}

fn uptime(rows: &[Value], f: &dyn Fn(&str, &Value) -> Value, cfg: &Config) -> Result<Uptime, String> {
    // Each service: its name, its row, and its buckets with their times.
    let mut services: Vec<(String, Value, Vec<(Value, Option<i64>)>)> = vec![];
    for r in rows {
        let name = text(&f("label", r));
        let bucket = |b: &Value| match b {
            Value::Object(_) => (f("status", b), collab::epoch(&f("at", b))),
            other => (other.clone(), None),
        };
        match f("buckets", r) {
            Value::Array(bs) => services.push((name, r.clone(), bs.iter().map(bucket).collect())),
            // One row a check: rows with the same name are one service.
            _ => {
                let b = bucket(r);
                match services.iter_mut().find(|s| s.0 == name) {
                    Some(s) => s.2.push(b),
                    None => services.push((name, r.clone(), vec![b])),
                }
            }
        }
    }
    // When buckets have times, the columns are the times themselves, oldest
    // first, shared by all services: a service missing one gets an empty
    // bucket there, whatever order its rows came in. Times for some buckets
    // and not others leave no one window to line them up on.
    let timed = services.iter().any(|s| s.2.iter().any(|b| b.1.is_some()));
    if let Some(s) = services.iter().find(|s| timed && s.2.iter().any(|b| b.1.is_none())) {
        return Err(format!("{} has a bucket without a time, beside buckets with one: give every bucket a time, or none", s.0));
    }
    let mut times: Vec<i64> = services.iter().flat_map(|s| s.2.iter().filter_map(|b| b.1)).collect();
    times.sort_unstable();
    times.dedup();
    let span_of = |ts: &[i64]| (ts.len() >= 2).then(|| (ts[ts.len() - 1] - ts[0]) as f64 / (ts.len() - 1) as f64);
    let step = span_of(&times).filter(|st| *st > 0.0);
    let daily = step.is_some_and(|st| st >= 86_400.0 * 0.9);
    // Daily buckets meet on their date, others on the exact time.
    let key = |t: i64| if daily { super::charts_model::date_of(t).map_or(t, day_number) } else { t };
    let mut columns: Vec<(i64, i64)> = vec![];
    for &t in &times {
        if columns.last().is_none_or(|c| c.0 != key(t)) {
            columns.push((key(t), t));
        }
    }
    if timed {
        for s in &mut services {
            let mut placed: Vec<(Value, Option<i64>)> = columns.iter().map(|c| (Value::Null, Some(c.1))).collect();
            let mut bs = std::mem::take(&mut s.2);
            bs.sort_by_key(|b| b.1);
            for (v, t) in bs {
                let Some(t) = t else { continue };
                if let Some(c) = columns.iter().position(|c| c.0 == key(t)) {
                    placed[c] = (v, Some(columns[c].1));
                }
            }
            s.2 = placed;
        }
    }
    let width = services.iter().map(|s| s.2.len()).max().unwrap_or(0);
    let window = step.map(|st| {
        let secs = st * width as f64;
        match secs {
            s if s >= 2.0 * 86_400.0 => format!("{:.0}d", s / 86_400.0),
            s if s >= 2.0 * 3600.0 => format!("{:.0}h", s / 3600.0),
            s => format!("{:.0}m", (s / 60.0).max(1.0)),
        }
    });
    let label = |t: Option<i64>, k: usize| match t.and_then(super::charts_model::date_of) {
        Some(d) if daily => d.strftime("%a %-d %b").to_string(),
        Some(_) => {
            let t = t.unwrap();
            format!("{} {}", super::charts_model::day_words(t, crate::views::now()), collab::clock_time(t, &collab::local(), false))
        }
        None => format!("{} of {width}", k + 1),
    };
    let services = services
        .into_iter()
        .map(|(name, row, bs)| {
            let pad = width - bs.len();
            let mut buckets: Vec<Bucket> =
                (0..pad).map(|k| Bucket { ratio: None, health: Health::NoData, label: label(None, k) }).collect();
            for (k, (v, t)) in bs.into_iter().enumerate() {
                let (ratio, health) = health(&v, cfg.warn, cfg.bad);
                buckets.push(Bucket { ratio, health, label: label(t, pad + k) });
            }
            Service { name, buckets, row }
        })
        .collect::<Vec<Service>>();
    // "now" only while the newest bucket covers the present: it has begun
    // and not long ended.
    let now = crate::views::now();
    let current = match (step, times.last()) {
        (Some(st), Some(&last)) => last <= now && (now as f64) < last as f64 + st * 1.5,
        _ => false,
    };
    let names = services.first().map(|s| (s.buckets.first(), s.buckets.last()));
    let ends = match (&window, names) {
        (Some(w), _) if current => (format!("{w} ago"), "now".into()),
        (_, Some((Some(a), Some(b)))) => (a.label.clone(), b.label.clone()),
        _ => (String::new(), String::new()),
    };
    Ok(Uptime { services, width, window, ends })
}

/// Days since 1970-01-01 for a civil date: a key that orders and compares.
fn day_number(d: jiff::civil::Date) -> i64 {
    d.since(jiff::civil::date(1970, 1, 1)).map_or(0, |s| i64::from(s.get_days()))
}

/// Steps a flow lays out, and the edge pieces its long edges may need.
pub const MAX_STEPS: usize = 2000;
const MAX_SLOTS: usize = 50_000;

fn flow(rows: &[Value], f: &dyn Fn(&str, &Value) -> Value) -> Result<Flow, String> {
    let mut nodes: Vec<Node> = vec![];
    let mut wants: Vec<Vec<String>> = vec![];
    for (k, r) in rows.iter().enumerate() {
        let label = text(&f("label", r));
        let id = Some(text(&f("id", r))).filter(|s| !s.is_empty()).unwrap_or_else(|| label.clone());
        let id = if id.is_empty() { format!("#{}", k + 1) } else { id };
        wants.push(match f("needs", r) {
            Value::Array(a) => a.iter().map(text).filter(|s| !s.is_empty()).collect(),
            Value::Null => vec![],
            v => text(&v).split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        });
        nodes.push(Node {
            label: if label.is_empty() { id.clone() } else { label },
            id,
            needs: vec![],
            layer: 0,
            state: state_of(&f("state", r)),
            secs: to_number(&f("secs", r)),
            row: r.clone(),
        });
    }
    let index: HashMap<String, usize> = nodes.iter().enumerate().map(|(k, n)| (n.id.clone(), k)).collect();
    for (k, w) in wants.iter().enumerate() {
        let mut needs: Vec<usize> = w.iter().filter_map(|id| index.get(id).copied()).filter(|&p| p != k).collect();
        needs.dedup();
        nodes[k].needs = needs;
    }
    // Layers: the longest path from a step with no needs. An edge that
    // closes a loop is left out.
    let n = nodes.len();
    // A depth-first walk on a stack of its own, so a long chain cannot
    // overflow the thread's.
    let mut layer: Vec<Option<usize>> = vec![None; n];
    let mut on = vec![false; n];
    let mut kept: Vec<Vec<usize>> = vec![vec![]; n];
    for root in 0..n {
        if layer[root].is_some() {
            continue;
        }
        let mut stack = vec![(root, 0)];
        on[root] = true;
        while let Some(&mut (k, ref mut next)) = stack.last_mut() {
            if let Some(&p) = nodes[k].needs.get(*next) {
                *next += 1;
                if on[p] {
                    continue; // closes a loop: left out
                }
                kept[k].push(p);
                if layer[p].is_none() {
                    on[p] = true;
                    stack.push((p, 0));
                }
            } else {
                layer[k] = Some(kept[k].iter().map(|&p| layer[p].unwrap_or(0) + 1).max().unwrap_or(0));
                on[k] = false;
                stack.pop();
            }
        }
    }
    for (node, needs) in nodes.iter_mut().zip(kept) {
        node.needs = needs;
    }
    for (k, node) in nodes.iter_mut().enumerate() {
        node.layer = layer[k].unwrap_or(0);
    }
    let depth = nodes.iter().map(|n| n.layer + 1).max().unwrap_or(0);
    // Slots per layer: the steps, and an edge for each layer it crosses.
    let mut layers: Vec<Vec<Slot>> = vec![vec![]; depth];
    for (k, node) in nodes.iter().enumerate() {
        layers[node.layer].push(Slot::Node(k));
    }
    let passes: usize = nodes.iter().flat_map(|node| node.needs.iter().map(|&p| node.layer - nodes[p].layer - 1)).sum();
    if passes > MAX_SLOTS {
        return Err(format!("this flow's edges skip {passes} stages in all, more than a panel routes: at most {MAX_SLOTS}"));
    }
    for (k, node) in nodes.iter().enumerate() {
        for &p in &node.needs {
            for l in nodes[p].layer + 1..node.layer {
                layers[l].push(Slot::Pass(p, k));
            }
        }
    }
    // Order each layer by the mean place of what feeds it (two sweeps).
    let pos_of = |layers: &[Vec<Slot>], l: usize, s: &Slot| -> f64 {
        let prev = &layers[l - 1];
        let at = |want: &dyn Fn(&Slot) -> bool| prev.iter().position(want).map(|p| p as f64);
        let feeds: Vec<f64> = match *s {
            Slot::Node(k) => nodes[k]
                .needs
                .iter()
                .filter_map(|&p| {
                    if nodes[p].layer + 1 == l {
                        at(&|x| *x == Slot::Node(p))
                    } else {
                        at(&|x| *x == Slot::Pass(p, k))
                    }
                })
                .collect(),
            Slot::Pass(from, to) => (if nodes[from].layer + 1 == l {
                at(&|x| *x == Slot::Node(from))
            } else {
                at(&|x| *x == Slot::Pass(from, to))
            })
            .into_iter()
            .collect(),
        };
        if feeds.is_empty() { f64::MAX } else { feeds.iter().sum::<f64>() / feeds.len() as f64 }
    };
    for _ in 0..2 {
        for l in 1..depth {
            let mut keyed: Vec<(f64, usize, Slot)> =
                layers[l].iter().enumerate().map(|(k, s)| (pos_of(&layers, l, s), k, *s)).collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            layers[l] = keyed.into_iter().map(|x| x.2).collect();
        }
    }
    // Number the steps in layout order, so arrows walk the picture.
    let order: Vec<usize> =
        layers.iter().flat_map(|l| l.iter().filter_map(|s| if let Slot::Node(k) = s { Some(*k) } else { None })).collect();
    let mut renum = vec![0; n];
    for (new, &old) in order.iter().enumerate() {
        renum[old] = new;
    }
    let mut sorted: Vec<Option<Node>> = nodes.into_iter().map(Some).collect();
    let mut nodes: Vec<Node> = order.iter().map(|&k| sorted[k].take().unwrap()).collect();
    for node in &mut nodes {
        for p in &mut node.needs {
            *p = renum[*p];
        }
    }
    for l in &mut layers {
        for s in l.iter_mut() {
            *s = match *s {
                Slot::Node(k) => Slot::Node(renum[k]),
                Slot::Pass(a, b) => Slot::Pass(renum[a], renum[b]),
            };
        }
    }
    // The longest chain, weighed by time when steps have one.
    let timed = nodes.iter().any(|n| n.secs.is_some());
    let mut best: Vec<(f64, Option<usize>)> = vec![(0.0, None); n];
    for k in 0..n {
        let own = if timed { nodes[k].secs.unwrap_or(0.0) } else { 1.0 };
        let (w, from) = nodes[k]
            .needs
            .iter()
            .map(|&p| (best[p].0, Some(p)))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((0.0, None));
        best[k] = (w + own, from);
    }
    let mut longest = vec![];
    let mut at = (0..n).max_by(|&a, &b| best[a].0.total_cmp(&best[b].0));
    while let Some(k) = at {
        longest.push(k);
        at = best[k].1;
    }
    longest.reverse();
    Ok(Flow { nodes, layers, longest })
}

// ---------------------------------------------------------------------------
// Items, captions, JSON and the check line
// ---------------------------------------------------------------------------

/// A duration in words: "340 ms", "2.4 s", "12m 30s", "2h 14m", "3d 4h".
pub fn secs_text(s: f64) -> String {
    let s = s.max(0.0);
    match s {
        s if s < 1.0 => format!("{:.0} ms", s * 1000.0),
        s if s < 10.0 && s.fract().abs() > 0.05 => format!("{s:.1} s"),
        s if s < 60.0 => format!("{s:.0} s"),
        s if s < 3600.0 => {
            let (m, r) = ((s / 60.0) as u64, (s % 60.0) as u64);
            if r == 0 { format!("{m}m") } else { format!("{m}m {r}s") }
        }
        s if s < 86_400.0 => {
            let (h, m) = ((s / 3600.0) as u64, (s % 3600.0 / 60.0) as u64);
            if m == 0 { format!("{h}h") } else { format!("{h}h {m}m") }
        }
        s => {
            let (d, h) = ((s / 86_400.0) as u64, (s % 86_400.0 / 3600.0) as u64);
            if h == 0 { format!("{d}d") } else { format!("{d}d {h}h") }
        }
    }
}

impl Spans {
    /// A span's length: in words for clock times, in the data's unit else.
    pub fn length(&self, s: &Span, fmt: &NumFmt) -> String {
        if self.clock { secs_text(s.end - s.start) } else { fmt_num(s.end - s.start, fmt) }
    }

    /// Where a span starts: the clock time, or its offset from the first.
    pub fn at(&self, t: f64, fmt: &NumFmt) -> String {
        if self.clock {
            let (lo, hi) = self.range();
            collab::clock_time(t as i64, &collab::local(), hi - lo < 3600.0)
        } else {
            format!("+{}", fmt_num(t - self.range().0, fmt))
        }
    }
}

fn state_word(s: Option<State>) -> String {
    s.map(|s| format!(" · {}", s.word())).unwrap_or_default()
}

pub fn len(p: &Plot) -> usize {
    match p {
        Plot::Spans(s) => s.spans.len(),
        Plot::Uptime(u) => u.width * u.services.len(),
        Plot::Map(ps) => ps.len(),
        Plot::Flow(f) => f.nodes.len(),
    }
}

/// An uptime item is a bucket: `bucket * services + service`, so ↑ ↓ move
/// between services and ← → (a stride of a whole column) along time.
pub fn uptime_item(u: &Uptime, i: usize) -> Option<(&Service, &Bucket)> {
    let n = u.services.len().max(1);
    let s = u.services.get(i % n)?;
    Some((s, s.buckets.get(i / n)?))
}

pub fn row(p: &Plot, i: usize) -> Option<Value> {
    match p {
        Plot::Spans(s) => s.spans.get(i).map(|x| x.row.clone()),
        Plot::Uptime(u) => uptime_item(u, i).map(|(s, b)| {
            json!({"service": s.name, "bucket": b.label, "uptime": b.ratio, "health": b.health.word()})
        }),
        Plot::Map(ps) => ps.get(i).map(|x| x.row.clone()),
        Plot::Flow(f) => f.nodes.get(i).map(|x| x.row.clone()),
    }
}

pub fn caption(p: &Plot, i: usize, fmt: &NumFmt) -> Option<String> {
    Some(match p {
        Plot::Spans(s) => {
            let x = s.spans.get(i)?;
            let lane = x.lane.and_then(|l| s.lanes.get(l)).map(|l| format!("{l} · ")).unwrap_or_default();
            format!("{lane}{} · {} to {} · {}{}", x.label, s.at(x.start, fmt), s.at(x.end, fmt), s.length(x, fmt), state_word(x.state))
        }
        Plot::Uptime(u) => {
            let (s, b) = uptime_item(u, i)?;
            match b.ratio {
                Some(r) => format!("{} · {} · {} {}", s.name, b.label, pct_text(r), b.health.word()),
                None => format!("{} · {} · {}", s.name, b.label, b.health.word()),
            }
        }
        Plot::Map(ps) => {
            let x = ps.get(i)?;
            let v = x.value.map(|v| format!(" · {}", fmt_num(v, fmt))).unwrap_or_default();
            format!("{}{v} · {}{}", x.label, latlon(x.lat, x.lon), state_word(x.state))
        }
        Plot::Flow(f) => {
            let x = f.nodes.get(i)?;
            let needs = if x.needs.is_empty() {
                String::new()
            } else {
                format!(" · after {}", x.needs.iter().map(|&k| f.nodes[k].label.as_str()).collect::<Vec<_>>().join(", "))
            };
            let secs = x.secs.map(|s| format!(" · {}", secs_text(s))).unwrap_or_default();
            format!("{}{}{secs}{needs}", x.label, state_word(x.state))
        }
    })
}

/// "50.1°N 8.7°E".
pub fn latlon(lat: f64, lon: f64) -> String {
    format!(
        "{:.1}°{} {:.1}°{}",
        lat.abs(),
        if lat >= 0.0 { "N" } else { "S" },
        lon.abs(),
        if lon >= 0.0 { "E" } else { "W" }
    )
}

pub fn json(p: &Plot, fmt: &NumFmt) -> Value {
    match p {
        Plot::Spans(s) => json!({
            "lanes": s.lanes,
            "spans": s.spans.iter().map(|x| json!({
                "label": x.label,
                "lane": x.lane.and_then(|l| s.lanes.get(l)),
                "start": x.start,
                "end": x.end,
                "depth": x.depth,
                "state": x.state.map(State::word),
                "text": format!("{} to {} · {}", s.at(x.start, fmt), s.at(x.end, fmt), s.length(x, fmt)),
            })).collect::<Vec<_>>(),
        }),
        Plot::Uptime(u) => json!({
            "window": u.window,
            "services": u.services.iter().map(|s| json!({
                "name": s.name,
                "uptime": s.uptime(),
                "text": s.share_text(),
                "up": s.buckets.iter().filter(|b| b.health == Health::Up).count(),
                "down": s.buckets.iter().filter(|b| b.health == Health::Down).count(),
                "degraded": s.buckets.iter().filter(|b| b.health == Health::Degraded).count(),
                "buckets": s.buckets.iter().map(|b| b.health.word()).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
        Plot::Map(ps) => json!(ps.iter().map(|x| json!({
            "label": x.label, "lat": x.lat, "lon": x.lon, "value": x.value,
            "text": x.value.map(|v| fmt_num(v, fmt)), "state": x.state.map(State::word),
        })).collect::<Vec<_>>()),
        Plot::Flow(f) => json!({
            "steps": f.nodes.iter().map(|x| json!({
                "id": x.id, "label": x.label, "layer": x.layer,
                "needs": x.needs.iter().map(|&k| &f.nodes[k].id).collect::<Vec<_>>(),
                "state": x.state.map(State::word), "secs": x.secs,
            })).collect::<Vec<_>>(),
            "longest": f.longest.iter().map(|&k| &f.nodes[k].id).collect::<Vec<_>>(),
        }),
    }
}

/// States counted, worst first: "1 error · 1 working · 5 done".
pub fn state_counts(states: impl Iterator<Item = Option<State>>) -> Vec<(State, usize)> {
    let mut counts: BTreeMap<u8, (State, usize)> = BTreeMap::new();
    for s in states.flatten() {
        let rank = match s {
            State::Error => 0,
            State::Blocked => 1,
            State::Working => 2,
            State::Todo => 3,
            State::Idle => 4,
            State::Done => 5,
            State::Unknown => 6,
        };
        counts.entry(rank).or_insert((s, 0)).1 += 1;
    }
    counts.into_values().collect()
}

pub fn summary(p: &Plot, fmt: &NumFmt) -> String {
    match p {
        Plot::Spans(s) if s.spans.is_empty() => "no spans".into(),
        Plot::Spans(s) => {
            let (lo, hi) = s.range();
            let total = if s.clock { secs_text(hi - lo) } else { fmt_num(hi - lo, fmt) };
            let slow = s.spans.iter().max_by(|a, b| (a.end - a.start).total_cmp(&(b.end - b.start))).unwrap();
            format!("{} spans over {total}; longest {} {}", s.spans.len(), slow.label, s.length(slow, fmt))
        }
        Plot::Uptime(u) => u
            .services
            .iter()
            .map(|s| format!("{} {}", s.name, s.share_text()))
            .collect::<Vec<_>>()
            .join(", "),
        Plot::Map(ps) => format!("{} places", ps.len()),
        Plot::Flow(f) => {
            let counts: Vec<String> =
                state_counts(f.nodes.iter().map(|n| n.state)).iter().map(|(s, n)| format!("{n} {}", s.word())).collect();
            let longest: Vec<&str> = f.longest.iter().map(|&k| f.nodes[k].label.as_str()).collect();
            format!("{} steps ({}); longest {}", f.nodes.len(), counts.join(", "), longest.join(" → "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::spec::Dashboard;

    fn plot(toml_body: &str, data: Value) -> Plot {
        let src = format!("title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"x\"]\ntool = \"list\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\n{toml_body}\n");
        let d = Dashboard::parse(&src).unwrap();
        let p = &d.panels[0];
        evaluate(p.kind, p.chart.plot.as_ref().unwrap(), &data).unwrap()
    }

    #[test]
    fn uptime_claims_only_what_its_buckets_show() {
        let cfg_of = || {
            let src = "title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"x\"]\ntool = \"list\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\nkind = \"uptime\"\n";
            Dashboard::parse(src).unwrap().panels[0].chart.plot.clone().unwrap()
        };
        let run = |text: &str| evaluate(Kind::Uptime, &cfg_of(), &serde_json::from_str(text).unwrap());
        // 100% needs every bucket measured and every one fully up.
        let Ok(Plot::Uptime(u)) = run(r#"{"services": [
            {"name": "gap", "buckets": ["operational", "no_data", "operational"]},
            {"name": "sliver", "buckets": [1.0, 1.0, 0.9999999999999999]},
            {"name": "full", "buckets": ["operational", 1.0, "maintenance"]}]}"#) else { panic!() };
        let texts: Vec<String> = u.services.iter().map(Service::share_text).collect();
        assert_eq!(texts, ["2/3 up", "99.99%", "100%"]);
        assert_eq!(u.services[0].uptime(), None);
        assert!(u.services[1].uptime().unwrap() < 1.0);
        // Undated services line up by position, the shorter padded on the
        // old side.
        let Ok(Plot::Uptime(u)) = run(r#"{"services": [{"name": "a", "buckets": [1, 1, 1]}, {"name": "b", "buckets": [1]}]}"#) else { panic!() };
        assert_eq!(u.services[1].buckets.iter().map(|b| b.health).collect::<Vec<_>>(), [Health::NoData, Health::NoData, Health::Up]);
        assert_eq!(u.services[1].share_text(), "1/3 up");
        // Dated services share one window; an undated one beside them has
        // no place on it.
        let e = run(r#"{"services": [
            {"name": "api", "days": [{"date": "2026-12-05", "uptime": 0}, {"date": "2026-12-04", "uptime": 100}]},
            {"name": "web", "days": [{"date": "2026-12-03", "uptime": 100}, {"date": "2026-12-04", "uptime": 100}]},
            {"name": "batch", "days": [100, 100]}]}"#).unwrap_err();
        assert!(e.contains("batch") && e.contains("time"), "{e}");
        // "now" only once the newest bucket has begun.
        crate::views::FROZEN_NOW.with(|c| c.set(Some(1_796_500_000))); // Sat 5 Dec 2026 19:46 UTC
        let Ok(Plot::Uptime(u)) = run(r#"{"services": [{"name": "api", "days": [
            {"date": "2026-12-06", "uptime": 100}, {"date": "2026-12-05", "uptime": 100}, {"date": "2026-12-04", "uptime": 100}]}]}"#) else { panic!() };
        crate::views::FROZEN_NOW.with(|c| c.set(None));
        assert_ne!(u.ends.1, "now");
    }

    #[test]
    fn spans_with_parents_draw_as_a_tree_and_lanes_group_the_rest() {
        let data = json!({"spans": [
            {"span_id": "c", "parentSpanId": "b", "name": "db.query", "start": 30, "end": 70, "status": "error"},
            {"span_id": "a", "name": "GET /orders", "start": 0, "end": 120},
            {"span_id": "b", "parentSpanId": "a", "name": "orders.list", "start": 10, "duration": 90},
            {"span_id": "d", "parentSpanId": "a", "name": "render", "start": 100, "end": 118},
        ]});
        let Plot::Spans(s) = plot("kind = \"timeline\"", data) else { panic!() };
        let order: Vec<(&str, usize)> = s.spans.iter().map(|x| (x.label.as_str(), x.depth)).collect();
        assert_eq!(order, [("GET /orders", 0), ("orders.list", 1), ("db.query", 2), ("render", 1)]);
        assert!(!s.clock && s.spans[1].end == 100.0 && s.spans[2].state == Some(State::Error));
        assert!(summary(&Plot::Spans(s), &NumFmt::default()).starts_with("4 spans over 120; longest GET /orders"));

        let data = json!([
            {"lane": "api", "name": "deploy", "start": "2026-12-05T10:00:00Z", "end": "2026-12-05T10:04:30Z"},
            {"lane": "web", "name": "deploy", "start": "2026-12-05T10:02:00Z", "end": "2026-12-05T10:03:00Z"},
            {"lane": "api", "name": "migrate", "start": "2026-12-05T09:58:00Z", "end": "2026-12-05T09:59:00Z"},
        ]);
        let Plot::Spans(s) = plot("kind = \"timeline\"", data) else { panic!() };
        assert_eq!(s.lanes, ["api", "web"]);
        assert!(s.clock && s.length(&s.spans[1], &NumFmt::default()) == "4m 30s");
        assert_eq!(s.spans.iter().map(|x| x.lane).collect::<Vec<_>>(), [Some(0), Some(0), Some(1)]);
    }

    #[test]
    fn uptime_reads_ratios_percents_and_words_and_names_its_window() {
        let data = json!({"services": [
            {"name": "api", "days": [
                {"date": "2026-12-01", "uptime": 100}, {"date": "2026-12-02", "uptime": 99.2},
                {"date": "2026-12-03", "uptime": 0.5}, {"date": "2026-12-04", "uptime": 1.0}]},
            {"name": "web", "days": [
                {"date": "2026-12-02", "status": "operational"}, {"date": "2026-12-03", "status": "partial_outage"},
                {"date": "2026-12-04", "status": "major_outage"}]},
        ]});
        let Plot::Uptime(u) = plot("kind = \"uptime\"", data) else { panic!() };
        assert_eq!(u.width, 4);
        assert_eq!(u.window.as_deref(), Some("4d"));
        let api: Vec<Health> = u.services[0].buckets.iter().map(|b| b.health).collect();
        assert_eq!(api, [Health::Up, Health::Degraded, Health::Down, Health::Up]);
        assert_eq!(pct_text(u.services[0].uptime().unwrap()), "87.3%");
        let web: Vec<Health> = u.services[1].buckets.iter().map(|b| b.health).collect();
        assert_eq!(web, [Health::NoData, Health::Up, Health::Degraded, Health::Down], "no record on the 1st");
        assert_eq!(u.services[1].uptime(), None, "partial_outage has no ratio");
        assert_eq!(u.services[1].share_text(), "1/4 up");
        assert_eq!(caption(&Plot::Uptime(u), 2 * 2, &NumFmt::default()).unwrap(), "api · Thu 3 Dec · 50.0% down");
        assert_eq!(
            [0.9995, 0.99996, 1.0, 0.4, 0.999999999999, 0.0004, 0.98996, 0.0].map(pct_text),
            ["99.95%", "99.99%", "100%", "40.0%", "99.99%", "<0.1%", "98.9%", "0%"]
        );
    }

    #[test]
    fn flows_layer_by_longest_path_and_route_long_edges_through() {
        let data = json!({"jobs": [
            {"name": "deploy", "needs": ["test", "build"], "status": "queued"},
            {"name": "lint", "status": "success", "duration": 20},
            {"name": "build", "needs": "lint", "status": "success", "duration": 140},
            {"name": "test", "needs": ["build"], "status": "in_progress", "duration": 300},
            {"name": "loop", "needs": ["loop2"]},
            {"name": "loop2", "needs": ["loop"]},
        ]});
        let Plot::Flow(f) = plot("kind = \"flow\"", data) else { panic!() };
        let at = |id: &str| f.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!([at("lint").layer, at("build").layer, at("test").layer, at("deploy").layer], [0, 1, 2, 3]);
        assert!(at("loop").layer + at("loop2").layer == 1, "a loop is cut once");
        // build → deploy skips test's layer, so it passes through it.
        let b = f.nodes.iter().position(|n| n.id == "build").unwrap();
        let d = f.nodes.iter().position(|n| n.id == "deploy").unwrap();
        assert!(f.layers[2].contains(&Slot::Pass(b, d)));
        let longest: Vec<&str> = f.longest.iter().map(|&k| f.nodes[k].id.as_str()).collect();
        assert_eq!(longest, ["lint", "build", "test", "deploy"]);
        let line = summary(&Plot::Flow(f), &NumFmt::default());
        assert!(line.starts_with("6 steps (1 working, 1 todo, 2 done); longest lint → build → test → deploy"), "{line}");
    }
}
