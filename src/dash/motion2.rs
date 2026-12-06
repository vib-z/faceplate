//! Things that move: an order book, notifications, reasoning, a globe,
//! routes, a time-and-sales tape, beams into a hub, a carousel and an
//! orbit. Each reads whole rows by role, like the plots and the
//! collaboration panels: `items` names the rows (default: the first list in
//! the result, or the result itself for the kinds that read one object) and
//! `fields` maps a role to a path; a role left out is guessed from common key
//! names. Pure: `ui/motion2.rs` draws what this returns.

use std::collections::BTreeMap;

use anyhow::{Result, bail};
use serde_json::{Value, json};

use super::mapping::{Expr, NumFmt, fixed, fmt_num, to_number};
use super::collab::State;
use super::plots::text;
use super::spec::{Kind, PanelSpec};

/// Kinds whose wheel does their own thing rather than scroll rows.
pub fn wheels(k: Kind) -> bool {
    matches!(k, Kind::Marquee | Kind::Carousel)
}

pub fn is_motion2(k: Kind) -> bool {
    matches!(
        k,
        Kind::Orderbook
            | Kind::Notifications
            | Kind::Reasoning
            | Kind::Globe
            | Kind::Routes
            | Kind::Trades
            | Kind::Beam
            | Kind::Carousel
            | Kind::Orbit
    )
}

/// Each kind's roles and the paths tried, in order, when `fields` leaves one out.
fn roles(kind: Kind) -> &'static [(&'static str, &'static str)] {
    match kind {
        Kind::Orderbook => &[
            ("bids", "bids ?? bid ?? buy ?? buys ?? b"),
            ("asks", "asks ?? ask ?? sell ?? sells ?? a"),
            ("price", "price ?? px ?? p ?? rate"),
            ("size", "size ?? qty ?? quantity ?? amount ?? volume ?? sz ?? q"),
        ],
        Kind::Beam => &[
            ("hub", "hub ?? center ?? centre ?? app ?? agent"),
            ("name", "name ?? label ?? id ?? title ?? source"),
            ("dir", "dir ?? direction ?? side ?? flow"),
            ("rate", "rate ?? per_min ?? per_sec ?? rps ?? throughput"),
            ("count", "count ?? total ?? events ?? n"),
            ("state", "state ?? status ?? health"),
            ("error", "error ?? last_error ?? err ?? message"),
            ("at", "at ?? last ?? last_event ?? updated ?? time"),
        ],
        Kind::Carousel => &[
            ("label", "label ?? name ?? title ?? metric ?? key"),
            ("value", "value ?? amount ?? total ?? count ?? v"),
            ("delta", "delta ?? change ?? diff ?? trend"),
            ("quote", "quote ?? testimonial ?? text ?? body"),
            ("author", "author ?? by ?? who ?? from"),
            ("detail", "detail ?? note ?? caption ?? description ?? subtitle"),
        ],
        Kind::Orbit => &[
            ("centre", "centre ?? center ?? hub ?? lead ?? service"),
            ("name", "name ?? label ?? id ?? agent ?? title"),
            ("state", "state ?? status"),
            ("message", "message ?? msg ?? task ?? doing ?? detail ?? note"),
            ("at", "at ?? updated ?? since ?? time ?? last"),
        ],
        Kind::Trades => &[
            ("time", "time ?? ts ?? timestamp ?? at ?? t"),
            ("side", "side ?? taker_side ?? direction ?? dir ?? s"),
            ("price", "price ?? px ?? p ?? rate"),
            ("size", "size ?? qty ?? quantity ?? amount ?? volume ?? sz ?? q"),
        ],
        Kind::Notifications => &[
            ("title", "title ?? subject ?? summary ?? what ?? name ?? text"),
            ("detail", "detail ?? body ?? description ?? desc ?? message ?? msg"),
            ("at", "at ?? time ?? ts ?? timestamp ?? date ?? created_at ?? created"),
            ("read", "read ?? seen ?? is_read ?? read_at"),
            ("unread", "unread ?? new ?? is_new"),
            ("type", "type ?? kind ?? category ?? level ?? severity"),
            ("needs", "needs ?? needs_owner ?? action_required ?? urgent"),
        ],
        Kind::Reasoning => &[
            ("text", "text ?? reasoning ?? thinking ?? content ?? output ?? message"),
            ("state", "state ?? status"),
            ("done", "done ?? finished ?? complete ?? is_done"),
            ("started", "started ?? started_at ?? start ?? since"),
            ("ended", "ended ?? ended_at ?? finished_at ?? done_at"),
            ("secs", "secs ?? seconds ?? elapsed ?? duration"),
            ("steps", "steps ?? chain ?? chain_of_thought"),
            ("label", "label ?? title ?? text ?? name ?? step"),
            ("sources", "sources ?? search ?? results ?? links ?? chips"),
        ],
        // Places, and routes between them: a globe reads places as its rows
        // and routes beside them; routes the other way round.
        Kind::Globe | Kind::Routes => &[
            ("label", "name ?? label ?? city ?? title ?? region ?? id"),
            ("lat", "lat ?? latitude"),
            ("lon", "lon ?? lng ?? long ?? longitude"),
            ("value", "value ?? count ?? total"),
            ("state", "state ?? status"),
            ("at", "at ?? time ?? ts ?? last ?? last_seen ?? updated"),
            ("places", "places ?? nodes ?? cities ?? locations"),
            ("routes", "routes ?? arcs ?? links ?? flows"),
            ("from", "from ?? source ?? origin ?? src"),
            ("to", "to ?? target ?? dest ?? destination ?? dst"),
            ("rate", "rate ?? per_sec ?? rps ?? value"),
            ("count", "count ?? total ?? n ?? events"),
        ],
        _ => &[],
    }
}

/// Kinds that read one object (the result, or `items`), not a list of rows.
fn reads_object(kind: Kind) -> bool {
    matches!(kind, Kind::Orderbook | Kind::Reasoning)
}

#[derive(Debug, Clone)]
pub struct Config {
    pub items: Option<Expr>,
    pub fields: BTreeMap<&'static str, Expr>,
    /// Order book: bucket prices to this step.
    pub group: Option<f64>,
    /// Routes: the land as a lattice of dots.
    pub dots: bool,
    /// Trades: the sizes a print is large at, and posts a toast at.
    pub large: Option<f64>,
    pub alert: Option<f64>,
}

pub fn compile(p: &PanelSpec) -> Result<Option<Config>> {
    if !is_motion2(p.kind) {
        return Ok(None);
    }
    let known = roles(p.kind);
    if let Some(bad) = p.fields.keys().find(|k| !known.iter().any(|(r, _)| r == k)) {
        let names: Vec<&str> = known.iter().map(|(r, _)| *r).collect();
        bail!(
            "fields: {bad:?} is not a role of a {:?} panel (roles: {})",
            p.kind,
            names.join(", ")
        );
    }
    let mut fields = BTreeMap::new();
    for (role, default) in known {
        fields.insert(
            *role,
            Expr::parse(p.fields.get(*role).map_or(*default, String::as_str))?,
        );
    }
    if let Some(g) = p.group
        && !(g.is_finite() && g > 0.0)
    {
        bail!("group must be a step above 0, such as group = 0.5");
    }
    Ok(Some(Config {
        items: p.items.as_deref().map(Expr::parse).transpose()?,
        fields,
        group: p.group,
        dots: p.dots.unwrap_or(false),
        large: p.large,
        alert: p.alert,
    }))
}

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    Book(Book),
    Notes(Vec<Note>),
    Thought(Thought),
    /// Places on a globe; the items are the places.
    Globe(Geo),
    /// Routes on a map; the items are the routes, highest rate first.
    Routes(Geo),
    /// Prints, newest first.
    Tape(Tape),
    /// Edges into and out of a hub; the items are the edges, as given.
    Beam(Beam),
    /// A carousel's cards, as given.
    Deck(Vec<Card>),
    /// Satellites around a centre; the items are the satellites, as given.
    Orbit(Orbit),
}

/// Satellites around a centre (a lead, a service), one ring per state.
#[derive(Debug, Clone, PartialEq)]
pub struct Orbit {
    pub centre: String,
    pub sats: Vec<Sat>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sat {
    pub name: String,
    pub state: State,
    pub message: String,
    pub at: Option<i64>,
    pub row: Value,
}

/// An orbit's rings, inside out: working, then blocked (and failed), then
/// idle (and done, to do, unknown).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ring {
    Working,
    Blocked,
    Idle,
}

impl Ring {
    pub const ALL: [Ring; 3] = [Ring::Working, Ring::Blocked, Ring::Idle];

    pub fn word(self) -> &'static str {
        match self {
            Ring::Working => "working",
            Ring::Blocked => "blocked",
            Ring::Idle => "idle",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Ring::Working => "◐",
            Ring::Blocked => "▲",
            Ring::Idle => "○",
        }
    }
}

impl Sat {
    pub fn ring(&self) -> Ring {
        match self.state {
            State::Working => Ring::Working,
            State::Blocked | State::Error => Ring::Blocked,
            _ => Ring::Idle,
        }
    }
}

impl Orbit {
    /// The satellites on ring `r`, in the data's order.
    pub fn on(&self, r: Ring) -> Vec<usize> {
        (0..self.sats.len()).filter(|&k| self.sats[k].ring() == r).collect()
    }

    /// Each ring that has satellites, and how many.
    pub fn counts(&self) -> Vec<(Ring, usize)> {
        Ring::ALL.iter().map(|&r| (r, self.on(r).len())).filter(|x| x.1 > 0).collect()
    }

    /// Each ring that has satellites, with their names: `docs (done)` when
    /// a state is not the ring's own.
    pub fn roster(&self) -> Vec<(Ring, Vec<String>)> {
        let names = |r: Ring| {
            self.on(r)
                .iter()
                .map(|&k| match self.sats[k].state {
                    s @ (State::Done | State::Error | State::Todo) => format!("{} ({})", self.sats[k].name, s.word()),
                    _ => self.sats[k].name.clone(),
                })
                .collect()
        };
        self.counts().iter().map(|&(r, _)| (r, names(r))).collect()
    }

    /// "working: core, charts · blocked: motion · idle: docs (done)".
    pub fn rings_text(&self) -> String {
        self.roster().iter().map(|(r, names)| format!("{}: {}", r.word(), names.join(", "))).collect::<Vec<_>>().join(" · ")
    }
}

/// One card of a carousel: a value with its label and change, or a quote
/// with its author.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub label: String,
    pub value: Option<f64>,
    /// The value as written, when it came as text ("$48.2k").
    pub shown: Option<String>,
    pub delta: Option<f64>,
    /// The change as written, when it came as text ("+12%").
    pub delta_shown: Option<String>,
    pub quote: String,
    pub author: String,
    pub detail: String,
    pub row: Value,
}

impl Card {
    pub fn is_quote(&self) -> bool {
        !self.quote.is_empty()
    }

    /// "$48.2k", or the value in the panel's format; "—" without one.
    pub fn value_text(&self, fmt: &NumFmt) -> String {
        self.shown.clone().or_else(|| self.value.map(|v| fmt_num(v, fmt))).unwrap_or_else(|| "—".into())
    }

    /// "▲ 12%" and whether it is a rise; `=` for no change.
    pub fn change(&self, fmt: &NumFmt) -> Option<(String, Option<bool>)> {
        let d = self.delta?;
        let size = match &self.delta_shown {
            Some(s) => s.trim().trim_start_matches(['+', '-', '−']).to_string(),
            None => fmt_num(d.abs(), fmt),
        };
        Some(match d.partial_cmp(&0.0) {
            Some(std::cmp::Ordering::Greater) => (format!("▲ {size}"), Some(true)),
            Some(std::cmp::Ordering::Less) => (format!("▼ {size}"), Some(false)),
            _ => ("= no change".into(), None),
        })
    }

    /// "Revenue $48.2k ▲ 12%", or "“Setup took minutes” — Ana".
    pub fn text(&self, fmt: &NumFmt) -> String {
        if self.is_quote() {
            let by = if self.author.is_empty() { &self.label } else { &self.author };
            return if by.is_empty() { format!("“{}”", self.quote) } else { format!("“{}” — {by}", self.quote) };
        }
        let change = self.change(fmt).map(|c| format!(" {}", c.0)).unwrap_or_default();
        format!("{} {}{change}", self.label, self.value_text(fmt)).trim_start().to_string()
    }
}

/// Sources into a hub and the hub out to sinks.
#[derive(Debug, Clone, PartialEq)]
pub struct Beam {
    pub hub: String,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// The node at the far end from the hub.
    pub name: String,
    /// It leaves the hub (a sink) rather than coming in (a source).
    pub out: bool,
    pub rate: Option<f64>,
    pub count: Option<f64>,
    pub state: Option<super::collab::State>,
    pub error: String,
    /// Unix seconds of its last event.
    pub at: Option<i64>,
    pub row: Value,
}

impl Edge {
    pub fn failed(&self) -> bool {
        self.state == Some(super::collab::State::Error)
    }

    /// What tells an edge from another across refreshes.
    pub fn key(&self) -> (bool, &str) {
        (self.out, &self.name)
    }
}

impl Beam {
    /// "stripe → hub 42/min ✕ failing".
    pub fn edge_text(&self, e: &Edge, fmt: &NumFmt) -> String {
        let rate = e.rate.map(|v| format!(" {}", short_rate(v, fmt))).unwrap_or_default();
        let (a, b) = if e.out { (&self.hub, &e.name) } else { (&e.name, &self.hub) };
        let failed = if e.failed() { " ✕ failing" } else { "" };
        format!("{a} → {b}{rate}{failed}")
    }

    pub fn ins(&self) -> usize {
        self.edges.iter().filter(|e| !e.out).count()
    }
}

/// A rate short, in the panel's suffix: "1.2k/s".
pub fn short_rate(v: f64, fmt: &NumFmt) -> String {
    let short = NumFmt { format: super::mapping::Format::Compact, ..fmt.clone() };
    fmt_num(v, if fmt.format == super::mapping::Format::Number { &short } else { fmt })
}

/// A time-and-sales tape.
#[derive(Debug, Clone, PartialEq)]
pub struct Tape {
    pub prints: Vec<Print>,
    pub price_dp: usize,
    pub size_dp: usize,
    /// The sizes a print is large at (`★`), and posts a toast at.
    pub large: Option<f64>,
    pub alert: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Print {
    /// Unix seconds, to the millisecond.
    pub at: Option<f64>,
    /// The time as the data wrote it, when it is not a time.
    pub when: String,
    pub buy: Option<bool>,
    pub price: f64,
    pub size: f64,
    pub row: Value,
}

impl Print {
    /// What tells one print from another across refreshes: the source's
    /// trade id, else its time, price, size and side.
    pub fn key(&self) -> String {
        match self.row.get("id").filter(|v| !v.is_null()) {
            Some(id) => format!("id {id}"),
            None => format!("{:?} {} {} {:?}", self.at, self.price, self.size, self.buy),
        }
    }

    /// "BUY", "SELL", or "—" when the data does not say.
    pub fn word(&self) -> &'static str {
        match self.buy {
            Some(true) => "BUY",
            Some(false) => "SELL",
            None => "—",
        }
    }
}

impl Tape {
    pub fn price(&self, v: f64, fmt: &NumFmt) -> String {
        tab(v, self.price_dp, fmt)
    }

    pub fn size(&self, v: f64) -> String {
        tab(v, self.size_dp, &NumFmt::default())
    }

    /// The buyers' share of the size traded, 0 to 1.
    pub fn buy_share(&self) -> Option<f64> {
        let (buy, sell) = self.sides();
        (buy + sell > 0.0).then(|| buy / (buy + sell))
    }

    /// The buy and the sell volume, in sizes or, when their sum would
    /// overflow, in shares of the largest size: only their ratio means
    /// anything.
    fn sides(&self) -> (f64, f64) {
        let side = |b: bool, unit: f64| self.prints.iter().filter(|p| p.buy == Some(b)).map(|p| p.size / unit).sum::<f64>();
        let (buy, sell) = (side(true, 1.0), side(false, 1.0));
        if (buy + sell).is_finite() {
            return (buy, sell);
        }
        let top = self.prints.iter().filter(|p| p.buy.is_some()).map(|p| p.size).fold(0.0, f64::max);
        (side(true, top), side(false, top))
    }

    /// Prints a second over the span the tape covers.
    pub fn per_sec(&self) -> Option<f64> {
        let times: Vec<f64> = self.prints.iter().filter_map(|p| p.at).collect();
        let (lo, hi) = times.iter().fold((f64::MAX, f64::MIN), |(a, b), &t| (a.min(t), b.max(t)));
        (times.len() >= 2 && hi > lo).then(|| (times.len() - 1) as f64 / (hi - lo))
    }

    /// The volume-weighted average price. Each size is weighed against the
    /// largest size and each price against the largest price, so neither
    /// price × size nor a sum overflows, and the mean stays among the prices.
    pub fn vwap(&self) -> Option<f64> {
        let top = self.prints.iter().map(|p| p.size).fold(0.0, f64::max);
        let high = self.prints.iter().map(|p| p.price.abs()).fold(0.0, f64::max);
        let mean = |unit: f64| {
            let (sum, weight) = self.prints.iter().fold((0.0, 0.0), |(s, w), p| (s + p.price / unit * (p.size / top), w + p.size / top));
            sum / weight * unit
        };
        // Prices as they are, unless their weighted sum would overflow.
        (top > 0.0).then(|| Some(mean(1.0)).filter(|v| v.is_finite()).unwrap_or_else(|| mean(high)))
    }

    /// "buy 61% · 20/s · vwap 62,871.2".
    pub fn stats(&self, buy: Option<f64>, rate: Option<f64>, vwap: Option<f64>, fmt: &NumFmt) -> String {
        let mut out = vec![];
        if let Some(b) = buy {
            // abs: a sum of no sizes is -0. Short of the whole never reads
            // 100%, above nothing never 0%; and at rest a side that is there
            // keeps the share off either end, however small it is.
            let (buys, sells) = if self.buy_share() == Some(b) { self.sides() } else { (0.0, 0.0) };
            let pct = match super::charts2_model::pct_cut(b.abs(), 1.0) {
                p if p == "100%" && sells > 0.0 => "99%".to_string(),
                p if p == "0%" && buys > 0.0 => "<1%".to_string(),
                p => p,
            };
            out.push(format!("buy {pct}"));
        }
        if let Some(r) = rate {
            out.push(format!("{}/s", fixed(r, if r < 10.0 { 1 } else { 0 }, true)));
        }
        if let Some(v) = vwap {
            out.push(format!("vwap {}", self.price(v, fmt)));
        }
        out.join(" · ")
    }
}

/// Places and the routes between them.
#[derive(Debug, Clone, PartialEq)]
pub struct Geo {
    /// Biggest value first.
    pub places: Vec<Spot>,
    pub routes: Vec<Route>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub label: String,
    pub lat: f64,
    pub lon: f64,
    pub value: Option<f64>,
    pub state: Option<super::collab::State>,
    /// Its last event, in Unix seconds to the millisecond.
    pub at: Option<f64>,
    pub row: Value,
}

impl Spot {
    pub fn down(&self) -> bool {
        self.state == Some(super::collab::State::Error)
    }

    /// Its `id`; a null id is none.
    pub fn id(&self) -> Option<&Value> {
        self.row.get("id").filter(|v| !v.is_null())
    }

    /// What tells it from another place: its id, else its name where it
    /// stands, so two Springfields stay two.
    pub fn identity(&self) -> String {
        match self.id() {
            Some(id) => format!("id {id}"),
            None => format!("{} @ {},{}", self.label, self.lat, self.lon),
        }
    }
}

/// A route between two places (indexes into `places`).
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub from: usize,
    pub to: usize,
    pub rate: Option<f64>,
    pub count: Option<f64>,
    pub state: Option<super::collab::State>,
    pub row: Value,
}

impl Route {
    pub fn failed(&self) -> bool {
        self.state == Some(super::collab::State::Error)
    }
}

impl Geo {
    /// "London → New York 1.2k/s": the rate short, in the panel's suffix.
    pub fn route_text(&self, r: &Route, fmt: &NumFmt) -> String {
        let rate = r.rate.map(|v| format!(" {}", short_rate(v, fmt))).unwrap_or_default();
        format!("{} → {}{rate}", self.places[r.from].label, self.places[r.to].label)
    }

    /// What tells a route from another across refreshes: its ends'
    /// identities.
    pub fn route_key(&self, r: &Route) -> (String, String) {
        (self.places[r.from].identity(), self.places[r.to].identity())
    }

    /// The place with the newest event, if any has a time.
    pub fn newest(&self) -> Option<usize> {
        (0..self.places.len())
            .filter_map(|k| Some((k, self.places[k].at?)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
    }

    pub fn find(&self, label: &str) -> Option<usize> {
        self.places.iter().position(|p| p.label == label)
    }
}

/// A model's reasoning: its text, whether it still streams, how long it
/// took, and the steps of a chain of thought.
#[derive(Debug, Clone, PartialEq)]
pub struct Thought {
    pub text: String,
    pub streaming: bool,
    /// Unix seconds to the millisecond.
    pub started: Option<f64>,
    pub ended: Option<f64>,
    pub secs: Option<f64>,
    pub steps: Vec<Step>,
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub label: String,
    pub state: super::collab::State,
    /// Search results it used, shown as `[source]` chips.
    pub sources: Vec<String>,
    pub row: Value,
}

impl Thought {
    pub fn lines(&self) -> usize {
        self.text.lines().count()
    }

    /// Seconds it took: as the data says, else from its start to its end,
    /// to the millisecond. The panel, its summary and JSON all read this.
    pub fn took(&self) -> Option<f64> {
        // To the microsecond, the most a Unix time in a float holds.
        self.secs.or_else(|| Some(((self.ended? - self.started?) * 1e6).round() / 1e6))
    }

    /// Seconds it thought for, or (while it streams) from its start to `now`.
    pub fn elapsed(&self, now: i64) -> Option<f64> {
        self.took().or_else(|| self.started.filter(|_| self.streaming).map(|s| (now as f64 - s).max(0.0)))
    }
}

/// One notification card.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub title: String,
    pub detail: String,
    /// Unix seconds to the millisecond, when the time reads as one; `when`
    /// is the time as written.
    pub at: Option<f64>,
    pub when: String,
    pub unread: bool,
    /// The data's own word for its type ("payment", "error").
    pub kind: String,
    /// It waits for the owner.
    pub needs: bool,
    pub row: Value,
}

impl Note {
    /// What tells one card from another across refreshes.
    pub fn key(&self) -> String {
        format!("{} {} {}", self.when, self.title, self.detail)
    }
}

/// A flag as data writes it: true, 1, "yes", or a time it happened at.
fn truthy(v: &Value) -> Option<bool> {
    match v {
        Value::Null => None,
        Value::Bool(b) => Some(*b),
        Value::Number(n) => Some(n.as_f64() != Some(0.0)),
        Value::String(s) => Some(!matches!(s.trim().to_lowercase().as_str(), "" | "false" | "0" | "no" | "n")),
        _ => Some(true),
    }
}

/// One price level: its size and the running total from the spread out.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    pub price: f64,
    pub size: f64,
    pub total: f64,
    pub row: Value,
}

/// An order book, best level first on each side.
#[derive(Debug, Clone, PartialEq)]
pub struct Book {
    pub asks: Vec<Level>,
    pub bids: Vec<Level>,
    /// Decimals the prices and sizes are written with, so columns line up.
    pub price_dp: usize,
    pub size_dp: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Ask,
    Bid,
}

impl Side {
    pub fn word(self) -> &'static str {
        match self {
            Side::Ask => "ask",
            Side::Bid => "bid",
        }
    }
}

impl Book {
    pub fn spread(&self) -> Option<f64> {
        Some(self.asks.first()?.price - self.bids.first()?.price)
    }

    pub fn mid(&self) -> Option<f64> {
        Some((self.asks.first()?.price + self.bids.first()?.price) / 2.0)
    }

    /// The spread in basis points of the mid.
    pub fn bp(&self) -> Option<f64> {
        let m = self.mid()?;
        (m.abs() > f64::EPSILON).then(|| self.spread().unwrap_or(0.0) / m * 1e4)
    }

    /// Levels in the order they draw: asks from the far end down to the
    /// best, then bids from the best out.
    pub fn level(&self, k: usize) -> Option<(Side, &Level)> {
        let na = self.asks.len();
        if k < na {
            Some((Side::Ask, &self.asks[na - 1 - k]))
        } else {
            self.bids.get(k - na).map(|l| (Side::Bid, l))
        }
    }

    pub fn len(&self) -> usize {
        self.asks.len() + self.bids.len()
    }

    pub fn price(&self, v: f64, fmt: &NumFmt) -> String {
        tab(v, self.price_dp, fmt)
    }

    pub fn size(&self, v: f64) -> String {
        tab(v, self.size_dp, &NumFmt::default())
    }

    /// "spread 0.5 · 0.8 bp", or "crossed by 0.5" when the bid is over the ask.
    pub fn spread_text(&self, fmt: &NumFmt) -> Option<String> {
        let s = self.spread()?;
        let bp = self
            .bp()
            .map(|b| format!(" · {} bp", fixed(b.abs(), 1, true)))
            .unwrap_or_default();
        let fmt = NumFmt {
            prefix: None,
            suffix: None,
            ..fmt.clone()
        };
        Some(if s < 0.0 {
            format!("crossed by {}{bp}", self.price(-s, &fmt))
        } else {
            format!("spread {}{bp}", self.price(s, &fmt))
        })
    }
}

/// `v` with `dp` decimals, grouped, in the panel's prefix and suffix: every
/// row of a column the same width after the point. A format the spec chose
/// (money, compact, percent...) wins.
pub fn tab(v: f64, dp: usize, fmt: &NumFmt) -> String {
    if !v.is_finite() || v.abs() >= 1e15 || fmt.format != super::mapping::Format::Number {
        return fmt_num(v, fmt);
    }
    // A nonzero value never reads as zero: two significant digits, or past
    // DP decimals, e notation.
    let (pre, suf) = (fmt.prefix.as_deref().unwrap_or(""), fmt.suffix.as_deref().unwrap_or(""));
    let dp = match v != 0.0 && (v * 10f64.powi(dp as i32)).round() == 0.0 {
        true if -v.abs().log10() + 1.0 > DP as f64 => return format!("{pre}{v:.1e}{suf}"),
        true => (-v.abs().log10()).ceil() as usize + 1,
        false => dp,
    };
    let sign = if v < 0.0 && (v * 10f64.powi(dp as i32)).round() != 0.0 {
        "-"
    } else {
        ""
    };
    format!("{sign}{pre}{}{suf}", fixed(v, dp, false))
}

/// The bucket a price falls in when levels group by `g`: up for an ask,
/// down for a bid, so grouping never crosses or locks the spread. It works
/// in whole ticks of the written decimals, so 1.4999999999 stays under 1.5;
/// past what a float holds exactly it divides as floats.
fn bucket(written: &Value, price: f64, g: f64, up: bool) -> f64 {
    let scale = 10f64.powi(decimals(written, 18).max(decimals(&json!(g), 18)) as i32);
    let (p, t) = ((price * scale).round(), (g * scale).round());
    // Whole ticks while they fit an integer; else the float form.
    if p.abs() < 9e15 && (1.0..9e15).contains(&t) {
        let (p, t) = (p as i64, t as i64);
        let n = if up { -(-p).div_euclid(t) } else { p.div_euclid(t) };
        return (n * t) as f64 / scale;
    }
    if up { (price / g).ceil() * g } else { (price / g).floor() * g }
}

/// A duration: tenths below a second, so a short one never reads 0s or
/// 1s; whole seconds, minutes and hours above.
pub fn secs_text(s: f64) -> String {
    if s > 0.0 && s < 0.95 {
        format!("{:.1}s", (s * 10.0).ceil() / 10.0)
    } else {
        super::collab::dur_precise(s.round() as i64)
    }
}

/// A clock time as Unix seconds, as precise as written: sorts and compares use
/// it whole; only an age shown to a person rounds.
fn moment(v: &Value) -> Option<f64> {
    super::plots::instant(v).filter(|t| t.1).map(|t| t.0)
}

/// The most decimals a market price or size keeps as written.
const DP: usize = 12;

/// Decimals a number is written with in the data (at most `cap`): "0.500"
/// has three, as an exchange writes it; the number 62874.5 has one, and
/// 1.5e-7 has eight.
fn decimals(v: &Value, cap: usize) -> usize {
    let frac = |s: &str| {
        let (m, e) = s.split_once(['e', 'E']).unwrap_or((s, "0"));
        let digits = m.split_once('.').map_or(0, |(_, f)| f.chars().take_while(char::is_ascii_digit).count());
        // Saturating: an exponent may be as large as an i64 holds.
        (digits as i64).saturating_sub(e.parse::<i64>().unwrap_or(0)).clamp(0, 400) as usize
    };
    match v {
        Value::String(s) => frac(s.trim()).min(cap),
        Value::Number(n) => frac(&n.to_string()).min(cap),
        _ => 0,
    }
}

pub fn evaluate(kind: Kind, cfg: &Config, root: &Value) -> Result<Data, String> {
    let f = |role: &str, row: &Value| cfg.fields.get(role).map_or(Value::Null, |e| e.at(row, 0));
    // One object (the result, or `items`), or a list of rows.
    let obj = match &cfg.items {
        Some(e) if reads_object(kind) => e.at(root, 0),
        _ => root.clone(),
    };
    match kind {
        Kind::Orderbook => book(&obj, cfg, &f).map(Data::Book),
        Kind::Notifications => Ok(Data::Notes(notes(cfg, root, &f))),
        Kind::Reasoning => thought(&obj, &f).map(Data::Thought),
        Kind::Globe => geo(kind, cfg, root, &f).map(Data::Globe),
        Kind::Routes => geo(kind, cfg, root, &f).map(Data::Routes),
        Kind::Trades => tape(cfg, root, &f).map(Data::Tape),
        Kind::Beam => Ok(Data::Beam(beam(cfg, root, &f)?)),
        Kind::Carousel => Ok(Data::Deck(deck(cfg, root, &f))),
        Kind::Orbit => Ok(Data::Orbit(orbit(cfg, root, &f))),
        _ => Err(format!("{kind:?} is not one of these kinds")),
    }
}

fn orbit(cfg: &Config, root: &Value, f: &dyn Fn(&str, &Value) -> Value) -> Orbit {
    let centre = match f("centre", root) {
        Value::Object(o) => o.get("name").map(text).unwrap_or_default(),
        v => text(&v),
    };
    let sats = super::plots::items(cfg.items.as_ref(), root)
        .into_iter()
        .filter(|r| r.is_object())
        .enumerate()
        .map(|(k, r)| Sat {
            name: Some(text(&f("name", &r))).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("#{}", k + 1)),
            state: super::plots::state_of(&f("state", &r)).unwrap_or(State::Unknown),
            message: text(&f("message", &r)),
            at: super::collab::epoch(&f("at", &r)),
            row: r.clone(),
        })
        .collect();
    Orbit { centre, sats }
}

fn deck(cfg: &Config, root: &Value, f: &dyn Fn(&str, &Value) -> Value) -> Vec<Card> {
    // A number as a number, a minus sign (−) as a minus; text that reads as
    // one keeps how it was written.
    let num = |v: &Value| {
        let n = match v {
            Value::String(s) => to_number(&Value::String(s.replace('\u{2212}', "-"))),
            v => to_number(v),
        };
        (n.filter(|x| x.is_finite()), matches!(v, Value::String(_)).then(|| text(v)))
    };
    super::plots::items(cfg.items.as_ref(), root)
        .into_iter()
        .filter(|r| r.is_object())
        .enumerate()
        .map(|(k, r)| {
            let (value, shown) = num(&f("value", &r));
            let (delta, delta_shown) = num(&f("delta", &r));
            let quote = text(&f("quote", &r));
            let label = text(&f("label", &r));
            Card {
                label: if label.is_empty() && quote.is_empty() { format!("item {}", k + 1) } else { label },
                value,
                shown: shown.filter(|s| !s.trim().is_empty()),
                delta,
                delta_shown: delta_shown.filter(|_| delta.is_some()),
                quote,
                author: text(&f("author", &r)),
                detail: text(&f("detail", &r)),
                row: r.clone(),
            }
        })
        .collect()
}

fn beam(cfg: &Config, root: &Value, f: &dyn Fn(&str, &Value) -> Value) -> Result<Beam, String> {
    let hub = match f("hub", root) {
        Value::Object(o) => o.get("name").map(text).unwrap_or_default(),
        v => text(&v),
    };
    let edges = super::plots::items(cfg.items.as_ref(), root)
        .into_iter()
        .filter(|r| r.is_object())
        .enumerate()
        .map(|(k, r)| {
            let dir = text(&f("dir", &r)).to_lowercase();
            let name = Some(text(&f("name", &r))).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("edge {}", k + 1));
            let read = |role: &str| reading(&f(role, &r), role).map_err(|e| format!("{name}: {e}"));
            Ok(Edge {
                out: ["out", "sink", "to", "egress", "dest", "destination", "downstream", "output", "target"]
                    .iter()
                    .any(|w| dir.starts_with(w)),
                rate: read("rate")?,
                count: read("count")?,
                name,
                state: super::plots::state_of(&f("state", &r)),
                error: text(&f("error", &r)),
                at: super::collab::epoch(&f("at", &r)),
                row: r.clone(),
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Beam { hub: if hub.is_empty() { "hub".into() } else { hub }, edges })
}

/// A rate or a running count: absent is None; present, it is a finite
/// number at or above zero, or an error that says what it was.
fn reading(v: &Value, role: &str) -> Result<Option<f64>, String> {
    match (v, to_number(v)) {
        (Value::Null, _) => Ok(None),
        (_, Some(x)) if x.is_finite() && x >= 0.0 => Ok(Some(x)),
        (_, Some(x)) if x < 0.0 => Err(format!("{role} {} is below zero", text(v))),
        _ => Err(format!("{role} {} is not a finite number", text(v))),
    }
}

fn tape(cfg: &Config, root: &Value, f: &dyn Fn(&str, &Value) -> Value) -> Result<Tape, String> {
    let (mut pdp, mut sdp) = (0, 0);
    let mut prints = vec![];
    for (k, r) in super::plots::items(cfg.items.as_ref(), root).into_iter().enumerate() {
        // A print is a row, or an exchange's [time, price, size, side].
        let get = |role: &str, at: usize| match &r {
            Value::Array(a) => a.get(at).cloned().unwrap_or(Value::Null),
            other => f(role, other),
        };
        let (p, s, t, side) = (get("price", 1), get("size", 2), get("time", 0), get("side", 3));
        let what = |role: &str, v: &Value| match v {
            Value::Null => format!("row {}: {role} is missing", k + 1),
            _ => format!("row {}: {role} {} is not a number", k + 1, text(v)),
        };
        let price = to_number(&p).filter(|x| x.is_finite()).ok_or_else(|| what("price", &p))?;
        let size = to_number(&s).filter(|x| x.is_finite()).ok_or_else(|| what("size", &s))?;
        if size < 0.0 {
            return Err(format!("row {}: size {} is below zero", k + 1, text(&s)));
        }
        pdp = pdp.max(decimals(&p, DP));
        sdp = sdp.max(decimals(&s, DP));
        let buy = match text(&side).to_lowercase().as_str() {
            "buy" | "b" | "bid" | "long" | "up" | "taker_buy" => Some(true),
            "sell" | "s" | "ask" | "short" | "down" | "taker_sell" => Some(false),
            _ => match side {
                Value::Bool(b) => Some(b),
                _ => None,
            },
        };
        prints.push(Print {
            at: super::plots::instant(&t).filter(|t| t.1).map(|t| t.0),
            when: text(&t),
            buy,
            price,
            size,
            row: r.clone(),
        });
    }
    // Newest first; prints without a time keep their order at the end.
    prints.sort_by(|a, b| b.at.unwrap_or(f64::MIN).total_cmp(&a.at.unwrap_or(f64::MIN)));
    Ok(Tape { prints, price_dp: pdp, size_dp: sdp, large: cfg.large, alert: cfg.alert })
}

fn geo(kind: Kind, cfg: &Config, root: &Value, f: &dyn Fn(&str, &Value) -> Value) -> Result<Geo, String> {
    let list = |v: Value| match v {
        Value::Array(a) => a,
        _ => vec![],
    };
    let rows = super::plots::items(cfg.items.as_ref(), root);
    let (place_rows, route_rows) = match kind {
        Kind::Globe => (rows, list(f("routes", root))),
        _ => (list(f("places", root)), rows),
    };
    let spot = |r: &Value| -> Option<Spot> {
        let (lat, lon) = (to_number(&f("lat", r))?, to_number(&f("lon", r))?);
        ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then(|| Spot {
            label: text(&f("label", r)),
            lat,
            lon,
            value: to_number(&f("value", r)).filter(|v| v.is_finite()),
            state: super::plots::state_of(&f("state", r)),
            at: moment(&f("at", r)),
            row: r.clone(),
        })
    };
    // A row without a place on Earth is left out, as the map does.
    let mut places: Vec<Spot> = place_rows.iter().filter_map(spot).collect();
    places.sort_by(|a, b| b.value.unwrap_or(f64::MIN).total_cmp(&a.value.unwrap_or(f64::MIN)));
    let mut routes = vec![];
    for (k, r) in route_rows.iter().enumerate() {
        let mut end = |role: &str| -> Result<usize, String> {
            match f(role, r) {
                Value::Null => Err(format!("routes row {}: {role} is missing", k + 1)),
                // A place written out is the same place only by its id, or
                // its name and coordinates both.
                v @ Value::Object(_) => {
                    let s = spot(&v).ok_or_else(|| format!("routes row {}: {role} has no lat and lon", k + 1))?;
                    // Its id first; else a place of its name and
                    // coordinates without an id of its own, which then
                    // takes this id, so later routes can name it.
                    let here = |p: &Spot| p.label == s.label && p.lat == s.lat && p.lon == s.lon;
                    let at = match s.id() {
                        Some(id) => places.iter().position(|p| p.id() == Some(id)).or_else(|| places.iter().position(|p| p.id().is_none() && here(p))),
                        None => places.iter().position(here),
                    };
                    Ok(match at {
                        Some(at) => {
                            let anonymous = places[at].id().is_none();
                            if let (true, Some(id), Some(row)) = (anonymous, s.id().cloned(), places[at].row.as_object_mut()) {
                                row.insert("id".into(), id);
                            }
                            at
                        }
                        None => {
                            places.push(s);
                            places.len() - 1
                        }
                    })
                }
                // A name must be one place's id or name: two of a name is
                // an error, not the first.
                v => {
                    let name = text(&v);
                    let by_id: Vec<usize> = (0..places.len()).filter(|&j| places[j].id().is_some_and(|id| text(id) == name)).collect();
                    let named: Vec<usize> = (0..places.len()).filter(|&j| places[j].label.eq_ignore_ascii_case(&name)).collect();
                    match (by_id.as_slice(), named.as_slice()) {
                        ([one], _) | ([], [one]) => Ok(*one),
                        ([], []) => Err(format!("routes row {}: no place called {name}", k + 1)),
                        (_, many) => Err(format!(
                            "routes row {}: {} places are called {name}; give each an id, or the {role} its lat and lon",
                            k + 1,
                            many.len().max(by_id.len())
                        )),
                    }
                }
            }
        };
        let (from, to) = (end("from")?, end("to")?);
        routes.push(Route {
            from,
            to,
            rate: reading(&f("rate", r), "rate").map_err(|e| format!("routes row {}: {e}", k + 1))?,
            count: reading(&f("count", r), "count").map_err(|e| format!("routes row {}: {e}", k + 1))?,
            state: super::plots::state_of(&f("state", r)),
            row: r.clone(),
        });
    }
    if kind == Kind::Routes {
        routes.sort_by(|a, b| b.rate.unwrap_or(f64::MIN).total_cmp(&a.rate.unwrap_or(f64::MIN)));
    }
    Ok(Geo { places, routes })
}

fn thought(obj: &Value, f: &dyn Fn(&str, &Value) -> Value) -> Result<Thought, String> {
    // A bare string is the text of a finished thought.
    if let Value::String(s) = obj {
        return Ok(Thought { text: s.clone(), streaming: false, started: None, ended: None, secs: None, steps: vec![], row: obj.clone() });
    }
    let raw = |role: &str| f(role, obj);
    let (started, ended) = (moment(&raw("started")), moment(&raw("ended")));
    if let (Some(s), Some(e)) = (started, ended)
        && e < s
    {
        return Err(format!("ended {} is before started {}", text(&raw("ended")), text(&raw("started"))));
    }
    let streaming = match (truthy(&raw("done")), super::plots::state_of(&raw("state"))) {
        (Some(done), _) => !done,
        (None, Some(st)) => st == super::collab::State::Working,
        (None, None) => false,
    } && ended.is_none();
    let secs = match raw("secs") {
        Value::Null => None,
        v => Some(to_number(&v).filter(|s| s.is_finite() && *s >= 0.0).ok_or_else(|| format!("secs {} is not a number of seconds", text(&v)))?),
    };
    let steps = match raw("steps") {
        Value::Array(a) => a,
        Value::Null => vec![],
        v => return Err(format!("steps {} is not a list", text(&v))),
    };
    let steps = steps
        .into_iter()
        .map(|r| {
            let label = match &r {
                Value::String(s) => s.clone(),
                _ => text(&f("label", &r)),
            };
            let sources = match f("sources", &r) {
                Value::Array(a) => a.iter().map(|s| match s {
                    Value::Object(_) => text(&s.get("title").or(s.get("name")).or(s.get("url")).cloned().unwrap_or(Value::Null)),
                    other => text(other),
                }).filter(|s| !s.is_empty()).collect(),
                Value::Null => vec![],
                one => vec![text(&one)],
            };
            let state = super::plots::state_of(&f("state", &r)).unwrap_or(if streaming {
                super::collab::State::Todo
            } else {
                super::collab::State::Done
            });
            Step { label, state, sources, row: r }
        })
        .collect();
    Ok(Thought {
        text: text_keep_lines(&raw("text")),
        streaming,
        started,
        ended,
        secs,
        steps,
        row: obj.clone(),
    })
}

/// Text with its line breaks, unlike `text`, which joins them.
fn text_keep_lines(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim_end().to_string(),
        other => text(other),
    }
}

fn notes(cfg: &Config, root: &Value, f: &dyn Fn(&str, &Value) -> Value) -> Vec<Note> {
    let mut out: Vec<Note> = super::plots::items(cfg.items.as_ref(), root)
        .into_iter()
        .map(|r| {
            let s = |role: &str| text(&f(role, &r));
            let (title, detail) = match (s("title"), s("detail")) {
                (t, d) if t.is_empty() => (d, String::new()),
                (t, d) if t == d => (t, String::new()),
                pair => pair,
            };
            let at = f("at", &r);
            // Unread when it says so, or when a read flag says it is not.
            let unread = match (truthy(&f("unread", &r)), truthy(&f("read", &r))) {
                (Some(u), _) => u,
                (None, Some(read)) => !read,
                (None, None) => false,
            };
            Note {
                title,
                detail,
                at: moment(&at),
                when: text(&at),
                unread,
                kind: s("type"),
                needs: truthy(&f("needs", &r)).unwrap_or(false),
                row: r,
            }
        })
        .collect();
    // Newest first; cards without a time keep their order at the end.
    out.sort_by(|a, b| b.at.unwrap_or(f64::MIN).total_cmp(&a.at.unwrap_or(f64::MIN)));
    out
}

fn book(obj: &Value, cfg: &Config, f: &dyn Fn(&str, &Value) -> Value) -> Result<Book, String> {
    // Decimals shown (capped), and the sizes' own decimals, uncapped, for
    // the running totals.
    let (mut pdp, mut sdp, mut tdp) = (0, 0, 0);
    let mut side = |name: &str, ask: bool| -> Result<Vec<Level>, String> {
        let list = match f(name, obj) {
            Value::Array(a) => a,
            Value::Null => vec![],
            _ => return Err(format!("{name} is not a list of levels")),
        };
        let mut out: Vec<Level> = vec![];
        for (k, row) in list.into_iter().enumerate() {
            // A level is {price, size} or an exchange's [price, size].
            let (p, s) = match &row {
                Value::Array(a) => (
                    a.first().cloned().unwrap_or(Value::Null),
                    a.get(1).cloned().unwrap_or(Value::Null),
                ),
                other => (f("price", other), f("size", other)),
            };
            let what = |role: &str, v: &Value| match v {
                Value::Null => format!("{name} row {}: {role} is missing", k + 1),
                _ => format!("{name} row {}: {role} {} is not a number", k + 1, text(v)),
            };
            let price = to_number(&p)
                .filter(|x| x.is_finite())
                .ok_or_else(|| what("price", &p))?;
            let size = to_number(&s)
                .filter(|x| x.is_finite())
                .ok_or_else(|| what("size", &s))?;
            if size < 0.0 {
                return Err(format!("{name} row {}: size {} is below zero", k + 1, text(&s)));
            }
            pdp = pdp.max(decimals(&p, DP));
            sdp = sdp.max(decimals(&s, DP));
            tdp = tdp.max(decimals(&s, 300));
            // A size of zero is a level the exchange removed.
            if size == 0.0 {
                continue;
            }
            let price = match cfg.group {
                Some(g) => bucket(&p, price, g, ask),
                None => price,
            };
            match out.iter_mut().find(|l| l.price == price) {
                Some(l) => l.size += size,
                None => out.push(Level {
                    price,
                    size,
                    total: 0.0,
                    row,
                }),
            }
        }
        // Best first: the lowest ask, the highest bid.
        out.sort_by(|a, b| {
            if ask {
                a.price.total_cmp(&b.price)
            } else {
                b.price.total_cmp(&a.price)
            }
        });
        // Off the float noise of a running sum (2.8120000000000003), at the
        // sizes' own decimals, never fewer; the raw sum where that scale
        // would overflow.
        let scale = 10f64.powi(tdp as i32);
        let mut run = 0.0;
        for l in &mut out {
            run += l.size;
            l.total = if (run * scale).abs() < 9e15 { (run * scale).round() / scale } else { run };
        }
        if !run.is_finite() {
            return Err(format!("{name}: the depth adds up past the largest number"));
        }
        Ok(out)
    };
    let asks = side("asks", true)?;
    let bids = side("bids", false)?;
    if let Some(g) = cfg.group {
        pdp = decimals(&json!(g), DP);
    }
    Ok(Book {
        asks,
        bids,
        price_dp: pdp,
        size_dp: sdp,
    })
}

// ---------------------------------------------------------------------------
// Items: what a click selects, its caption, its row and the JSON view
// ---------------------------------------------------------------------------

impl Data {
    pub fn len(&self) -> usize {
        match self {
            Data::Book(b) => b.len(),
            Data::Notes(n) => n.len(),
            // The header, then each step.
            Data::Thought(t) => 1 + t.steps.len(),
            Data::Globe(g) => g.places.len(),
            Data::Routes(g) => g.routes.len(),
            Data::Tape(t) => t.prints.len(),
            Data::Beam(b) => b.edges.len(),
            Data::Deck(d) => d.len(),
            Data::Orbit(o) => o.sats.len(),
        }
    }

    /// What the kind tells item `i` from the others by, across refreshes
    /// (`PanelData::identity` asks the row's `id` first).
    pub fn key(&self, i: usize) -> Option<String> {
        match self {
            Data::Book(b) => b.level(i).map(|(side, l)| format!("{side:?} {}", l.price)),
            Data::Notes(n) => n.get(i).map(Note::key),
            Data::Thought(t) => match i {
                0 => Some(String::new()),
                k => t.steps.get(k - 1).map(|s| s.label.clone()),
            },
            Data::Globe(g) => g.places.get(i).map(|p| p.label.clone()),
            Data::Routes(g) => g.routes.get(i).map(|r| format!("{:?}", g.route_key(r))),
            Data::Tape(t) => t.prints.get(i).map(Print::key),
            Data::Beam(b) => b.edges.get(i).map(|e| format!("{:?}", e.key())),
            Data::Deck(d) => d.get(i).map(|c| c.label.clone()),
            Data::Orbit(o) => o.sats.get(i).map(|s| s.name.clone()),
        }
    }

    pub fn row(&self, i: usize) -> Option<Value> {
        match self {
            Data::Book(b) => b.level(i).map(|(_, l)| l.row.clone()),
            Data::Notes(n) => n.get(i).map(|x| x.row.clone()),
            Data::Thought(t) => match i {
                0 => Some(t.row.clone()),
                k => t.steps.get(k - 1).map(|s| s.row.clone()),
            },
            Data::Globe(g) => g.places.get(i).map(|p| p.row.clone()),
            Data::Routes(g) => g.routes.get(i).map(|r| r.row.clone()),
            Data::Tape(t) => t.prints.get(i).map(|p| p.row.clone()),
            Data::Beam(b) => b.edges.get(i).map(|e| e.row.clone()),
            Data::Deck(d) => d.get(i).map(|c| c.row.clone()),
            Data::Orbit(o) => o.sats.get(i).map(|s| s.row.clone()),
        }
    }

    pub fn caption(&self, i: usize, fmt: &NumFmt) -> Option<String> {
        match self {
            Data::Book(b) => b.level(i).map(|(side, l)| {
                let from_mid = match b.mid() {
                    Some(m) if m.abs() > f64::EPSILON => {
                        format!(" · {} bp from mid", fixed((l.price - m).abs() / m.abs() * 1e4, 1, true))
                    }
                    _ => String::new(),
                };
                format!(
                    "{} {} · {} · cum {}{from_mid}",
                    side.word(),
                    b.price(l.price, fmt),
                    b.size(l.size),
                    b.size(l.total)
                )
            }),
            // The whole detail, which the card cuts.
            Data::Notes(n) => n.get(i).map(|x| match x.detail.as_str() {
                "" => x.title.clone(),
                d => format!("{} · {d}", x.title),
            }),
            Data::Thought(t) => match i {
                0 => Some(super::collab::count(t.lines(), "line", "lines")),
                k => t.steps.get(k - 1).map(|s| {
                    let src = if s.sources.is_empty() { String::new() } else { format!(" · {}", s.sources.join(", ")) };
                    format!("{} {}{src}", s.state.word(), s.label)
                }),
            },
            Data::Globe(g) => g.places.get(i).map(|p| {
                let v = p.value.map(|v| format!(" · {}", fmt_num(v, fmt))).unwrap_or_default();
                let down = if p.down() { " · down" } else { "" };
                format!("{}{v} · {}{down}", p.label, super::plots::latlon(p.lat, p.lon))
            }),
            Data::Routes(g) => g.routes.get(i).map(|r| {
                let mut s = g.route_text(r, fmt);
                if let Some(c) = r.count {
                    s.push_str(&format!(" · {} so far", fmt_num(c, &NumFmt::default())));
                }
                if r.failed() {
                    s.push_str(" · failed");
                }
                s
            }),
            // "stripe → hub 42/min · 1,204 events · last 19:46:39 · ✕ 401".
            Data::Beam(b) => b.edges.get(i).map(|e| {
                let mut s = b.edge_text(e, fmt).replace(" ✕ failing", "");
                if let Some(c) = e.count {
                    s.push_str(&format!(" · {} events", fixed(c, 0, true)));
                }
                if let Some(at) = e.at {
                    s.push_str(&format!(" · last {}", stamp(at as f64, "%H:%M:%S")));
                }
                if e.failed() {
                    s.push_str(if e.error.is_empty() { " · ✕ failing" } else { " · ✕ " });
                    s.push_str(&e.error);
                }
                s
            }),
            // "motion · blocked · waiting on review · since 19:46:19".
            Data::Orbit(o) => o.sats.get(i).map(|s| {
                let mut out = format!("{} · {}", s.name, s.state.word());
                if !s.message.is_empty() {
                    out.push_str(&format!(" · {}", s.message));
                }
                if let Some(at) = s.at {
                    out.push_str(&format!(" · since {}", stamp(at as f64, "%H:%M:%S")));
                }
                out
            }),
            // "2/4 Revenue $48.2k ▲ 12% · since last month".
            Data::Deck(d) => d.get(i).map(|c| {
                let detail = if c.detail.is_empty() { String::new() } else { format!(" · {}", c.detail) };
                format!("{}/{} {}{detail}", i + 1, d.len(), c.text(fmt))
            }),
            // "BUY 0.512 @ 62,874.5 · 32,191.7 notional · 19:46:39.120".
            Data::Tape(t) => t.prints.get(i).map(|p| {
                let when = p.at.map(|a| format!(" · {}", stamp(a, "%Y-%m-%d %H:%M:%S%.3f"))).unwrap_or_else(|| {
                    if p.when.is_empty() { String::new() } else { format!(" · {}", p.when) }
                });
                let notional = p.price * p.size;
                let notional = match notional.is_finite() {
                    true => fmt_num(notional, &NumFmt { format: super::mapping::Format::Number, ..fmt.clone() }),
                    false => "past the largest number in".into(),
                };
                format!("{} {} @ {} · {notional} notional{when}", p.word(), t.size(p.size), t.price(p.price, fmt))
            }),
        }
    }

    /// What `dash check` says the panel shows.
    pub fn summary(&self, fmt: &NumFmt) -> String {
        match self {
            Data::Book(b) => format!(
                "{} asks, {} bids{}",
                b.asks.len(),
                b.bids.len(),
                b.spread_text(fmt).map(|s| format!(" · {s}")).unwrap_or_default()
            ),
            Data::Notes(n) => format!(
                "{} · {} unread",
                super::collab::count(n.len(), "notification", "notifications"),
                n.iter().filter(|x| x.unread).count()
            ),
            Data::Thought(t) => format!(
                "{} · {}{}",
                if t.streaming { "thinking" } else { "thought" },
                super::collab::count(t.lines(), "line", "lines"),
                t.took().map(|s| format!(" · {}", secs_text(s))).unwrap_or_default()
            ),
            // "lead · 4 working · 2 blocked · 1 idle · working: core, …".
            Data::Orbit(o) => {
                let counts: Vec<String> = o.counts().iter().map(|(r, n)| format!("{n} {}", r.word())).collect();
                let mut out = vec![if o.centre.is_empty() { "centre".to_string() } else { o.centre.clone() }];
                if counts.is_empty() {
                    out.push("no satellites".into());
                } else {
                    out.push(counts.join(" · "));
                    out.push(o.rings_text());
                }
                out.join(" · ")
            }
            // "4 items · Revenue $48.2k ▲ 12%, Users 1,204 ▲ 3%, …".
            Data::Deck(d) => {
                let head = super::collab::count(d.len(), "item", "items");
                let all: Vec<String> = d.iter().map(|c| c.text(fmt)).collect();
                if all.is_empty() { head } else { format!("{head} · {}", all.join(", ")) }
            }
            // "2 in → hub → 1 out · stripe → hub 42/min ✕ failing, …".
            Data::Beam(b) => {
                let head = format!("{} in → {} → {} out", b.ins(), b.hub, b.edges.len() - b.ins());
                let edges: Vec<String> = b.edges.iter().map(|e| b.edge_text(e, fmt)).collect();
                if edges.is_empty() { head } else { format!("{head} · {}", edges.join(", ")) }
            }
            // "40 prints · buy 61% · 20/s · vwap 62,871.2 · newest BUY 0.512 @ 62,874.5, …".
            Data::Tape(t) => {
                let mut out = vec![super::collab::count(t.prints.len(), "print", "prints")];
                let stats = t.stats(t.buy_share(), t.per_sec(), t.vwap(), fmt);
                if !stats.is_empty() {
                    out.push(stats);
                }
                let newest: Vec<String> = t
                    .prints
                    .iter()
                    .take(3)
                    .map(|p| format!("{} {} @ {}", p.word(), t.size(p.size), t.price(p.price, fmt)))
                    .collect();
                if !newest.is_empty() {
                    out.push(format!("newest {}", newest.join(", ")));
                }
                out.join(" · ")
            }
            Data::Routes(g) => {
                let failed = g.routes.iter().filter(|r| r.failed()).count();
                let mut s = super::collab::count(g.routes.len(), "route", "routes");
                if let Some(top) = g.routes.first() {
                    s.push_str(&format!(" · top {}", g.route_text(top, fmt)));
                }
                if failed > 0 {
                    s.push_str(&format!(" · {failed} failed"));
                }
                s
            }
            Data::Globe(g) => {
                let down = g.places.iter().filter(|p| p.down()).count();
                let mut s = super::collab::count(g.places.len(), "place", "places");
                if !g.routes.is_empty() {
                    s.push_str(&format!(" · {}", super::collab::count(g.routes.len(), "route", "routes")));
                }
                if down > 0 {
                    s.push_str(&format!(" · {down} down"));
                }
                s
            }
        }
    }

    pub fn json(&self, fmt: &NumFmt) -> Value {
        match self {
            Data::Book(b) => {
                let side = |ls: &[Level]| {
                    ls.iter()
                        .map(|l| json!({"price": l.price, "size": l.size, "total": l.total, "text": format!("{} × {}", b.price(l.price, fmt), b.size(l.size))}))
                        .collect::<Vec<_>>()
                };
                json!({
                    "asks": side(&b.asks),
                    "bids": side(&b.bids),
                    "spread": b.spread(),
                    "spread_bp": b.bp(),
                    "mid": b.mid(),
                    "text": b.spread_text(fmt),
                })
            }
            Data::Notes(n) => json!({
                "unread": n.iter().filter(|x| x.unread).count(),
                "notes": n.iter().map(|x| json!({
                    "title": x.title,
                    "detail": x.detail,
                    "at": x.at,
                    "when": x.when,
                    "unread": x.unread,
                    "type": x.kind,
                    "needs": x.needs,
                })).collect::<Vec<_>>(),
            }),
            Data::Thought(t) => json!({
                "text": t.text,
                "streaming": t.streaming,
                "lines": t.lines(),
                "secs": t.took(),
                "started": t.started,
                "ended": t.ended,
                "steps": t.steps.iter().map(|s| json!({"label": s.label, "state": s.state.word(), "sources": s.sources})).collect::<Vec<_>>(),
            }),
            Data::Globe(g) | Data::Routes(g) => geo_json(g, fmt),
            Data::Beam(b) => json!({
                "hub": b.hub,
                "edges": b.edges.iter().map(|e| json!({
                    "name": e.name,
                    "dir": if e.out { "out" } else { "in" },
                    "rate": e.rate,
                    "count": e.count,
                    "state": e.state.map(|s| s.word()),
                    "error": Some(&e.error).filter(|x| !x.is_empty()),
                    "at": e.at,
                    "text": b.edge_text(e, fmt),
                })).collect::<Vec<_>>(),
            }),
            Data::Orbit(o) => json!({
                "centre": o.centre,
                "rings": o.counts().iter().map(|(r, n)| (r.word().to_string(), json!(n))).collect::<serde_json::Map<_, _>>(),
                "satellites": o.sats.iter().map(|s| json!({
                    "name": s.name,
                    "state": s.state.word(),
                    "ring": s.ring().word(),
                    "message": Some(&s.message).filter(|x| !x.is_empty()),
                    "at": s.at,
                })).collect::<Vec<_>>(),
            }),
            Data::Deck(d) => json!({
                "items": d.iter().map(|c| json!({
                    "label": c.label,
                    "value": c.value,
                    "shown": c.value_text(fmt),
                    "delta": c.delta,
                    "change": c.change(fmt).map(|x| x.0),
                    "quote": Some(&c.quote).filter(|x| !x.is_empty()),
                    "author": Some(&c.author).filter(|x| !x.is_empty()),
                    "detail": Some(&c.detail).filter(|x| !x.is_empty()),
                    "text": c.text(fmt),
                })).collect::<Vec<_>>(),
            }),
            Data::Tape(t) => json!({
                "prints": t.prints.iter().map(|p| json!({
                    "at": p.at,
                    "time": p.at.map(|a| stamp(a, "%H:%M:%S%.3f")).unwrap_or_else(|| p.when.clone()),
                    "side": p.buy.map(|b| if b { "buy" } else { "sell" }),
                    "price": p.price,
                    "size": p.size,
                    "text": format!("{} {} @ {}", p.word(), t.size(p.size), t.price(p.price, fmt)),
                })).collect::<Vec<_>>(),
                "buy_share": t.buy_share(),
                "per_sec": t.per_sec(),
                "vwap": t.vwap(),
                "text": t.stats(t.buy_share(), t.per_sec(), t.vwap(), fmt),
            }),
        }
    }
}

/// A time to the millisecond, in the local zone: "19:46:39.120".
pub fn stamp(secs: f64, form: &str) -> String {
    jiff::Timestamp::from_millisecond((secs * 1000.0).round() as i64)
        .map(|t| t.to_zoned_datetime(super::collab::local()).strftime(form).to_string())
        .unwrap_or_default()
}

fn geo_json(g: &Geo, fmt: &NumFmt) -> Value {
    json!({
        "places": g.places.iter().map(|p| json!({
            "name": p.label,
            "id": p.id(),
            "lat": p.lat,
            "lon": p.lon,
            "value": p.value,
            "text": p.value.map(|v| fmt_num(v, fmt)),
            "state": p.state.map(|s| s.word()),
            "at": p.at,
        })).collect::<Vec<_>>(),
        "routes": g.routes.iter().map(|r| json!({
            "from": g.places[r.from].label,
            "to": g.places[r.to].label,
            // Each end's index in `places`, which carries its id and where
            // it stands.
            "from_place": r.from,
            "to_place": r.to,
            "rate": r.rate,
            "count": r.count,
            "state": r.state.map(|s| s.word()),
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::spec::Dashboard;

    fn data(body: &str, result: Value) -> Result<Data, String> {
        let spec = format!(
            "title = \"T\"\n[[source]]\nid = \"s\"\nfile = \"x.json\"\n\n[[panel]]\ntitle = \"P\"\nsource = \"s\"\n{body}"
        );
        let d = Dashboard::parse(&spec).map_err(|e| format!("{e:#}"))?;
        let p = &d.panels[0];
        evaluate(p.kind, p.motion2.as_ref().expect("config"), &result)
    }

    #[test]
    fn an_order_book_sorts_each_side_best_first_and_runs_totals() {
        let book = json!({
            "bids": [["62873.5", "0.40"], ["62874.0", "1.2"], ["62870", "0"]],
            "asks": [{"price": 62875.5, "size": 2.0}, {"price": 62874.5, "size": 0.812}],
        });
        let Data::Book(b) = data("kind = \"orderbook\"", book).unwrap() else { panic!("a book") };
        let prices: Vec<f64> = (0..b.len()).map(|k| b.level(k).unwrap().1.price).collect();
        assert_eq!(
            prices,
            [62875.5, 62874.5, 62874.0, 62873.5],
            "asks far to best, then bids best out; size 0 dropped"
        );
        assert_eq!((b.asks[1].total, b.bids[1].total), (2.812, 1.6));
        assert_eq!(b.spread(), Some(0.5));
        assert_eq!((b.price_dp, b.size_dp), (1, 3), "as written: 0.40 has two, 0.812 three");
        assert_eq!(b.spread_text(&NumFmt::default()).unwrap(), "spread 0.5 · 0.1 bp");
        assert_eq!(b.size(1.2), "1.200");
        let d = Data::Book(b);
        assert_eq!(
            d.caption(2, &NumFmt::default()).unwrap(),
            "bid 62,874.0 · 1.200 · cum 1.200 · 0 bp from mid"
        );
        assert_eq!(d.json(&NumFmt::default())["asks"][0]["text"], "62,874.5 × 0.812");
    }

    #[test]
    fn notifications_sort_newest_first_and_read_flags_every_way() {
        let rows = json!({"notifications": [
            {"title": "Old", "at": "2026-12-05T10:00:00Z", "read": true},
            {"subject": "Paid", "body": "Invoice 12 · $49", "time": 1796500000, "unread": true, "type": "payment"},
            {"title": "Deploy failed", "at": "2026-12-05T11:00:00Z", "read_at": null, "seen": false, "needs": "yes"},
            {"message": "no title, only a message"},
            "a bare string",
        ]});
        let d = data("kind = \"notifications\"", rows).unwrap();
        let Data::Notes(n) = &d else { panic!() };
        let titles: Vec<&str> = n.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(titles, ["Paid", "Deploy failed", "Old", "no title, only a message", ""]);
        assert_eq!(n.iter().map(|x| x.unread).collect::<Vec<_>>(), [true, true, false, false, false]);
        assert!(n[1].needs && !n[0].needs);
        assert_eq!(n[0].kind, "payment");
        assert_eq!(d.caption(0, &NumFmt::default()).unwrap(), "Paid · Invoice 12 · $49");
        assert_eq!(d.summary(&NumFmt::default()), "5 notifications · 2 unread");
        assert_eq!(d.json(&NumFmt::default())["unread"], 2);
        assert!(data("kind = \"notifications\"", json!(null)).is_ok_and(|d| d.len() == 0));
    }

    #[test]
    fn reasoning_reads_its_state_steps_and_time_every_way() {
        let r = |body: Value| data("kind = \"reasoning\"", body);
        let streaming = json!({"reasoning": "a\nb\n", "status": "running", "started_at": 1796499990,
            "steps": [{"title": "Search", "status": "complete", "sources": [{"title": "docs.rs"}, "github"]}, "Read the code"]});
        let Ok(Data::Thought(t)) = r(streaming) else { panic!() };
        assert!(t.streaming && t.lines() == 2);
        assert_eq!(t.elapsed(1796500002), Some(12.0));
        assert_eq!(t.steps[0].sources, ["docs.rs", "github"]);
        assert_eq!(t.steps[0].state, crate::dash::collab::State::Done);
        assert_eq!(t.steps[1].label, "Read the code");
        assert_eq!(t.steps[1].state, crate::dash::collab::State::Todo, "a step without a state waits while it streams");
        let Ok(Data::Thought(done)) = r(json!({"text": "x", "done": true, "secs": 14})) else { panic!() };
        assert!(!done.streaming && done.elapsed(0) == Some(14.0));
        let Ok(Data::Thought(ended)) = r(json!({"text": "x", "state": "working", "started": 1796499900, "ended": 1796499930})) else { panic!() };
        assert!(!ended.streaming, "an end time means done");
        assert!(matches!(r(json!("just text")), Ok(Data::Thought(t)) if t.text == "just text" && !t.streaming));
        assert_eq!(r(json!({"steps": 3})).unwrap_err(), "steps 3 is not a list");
        assert_eq!(r(json!({"secs": "soon"})).unwrap_err(), "secs soon is not a number of seconds");
        assert!(r(json!(null)).is_ok());
    }

    #[test]
    fn a_globe_reads_places_and_the_routes_between_them() {
        let body = json!({
            "places": [
                {"name": "Tokyo", "lat": 35.7, "lon": 139.7, "count": 120, "last_seen": 1796499998},
                {"city": "London", "latitude": 51.5, "lng": -0.1, "value": 300, "status": "down"},
                {"name": "Nowhere"},
                {"name": "Off the map", "lat": 95, "lon": 0},
            ],
            "routes": [{"from": "london", "to": "Tokyo", "rate": 1200}, {"from": "Tokyo", "to": {"name": "Sydney", "lat": -33.9, "lon": 151.2}}],
        });
        let Ok(Data::Globe(g)) = data("kind = \"globe\"\nitems = \"places\"", body.clone()) else { panic!() };
        let names: Vec<&str> = g.places.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(names, ["London", "Tokyo", "Sydney"], "biggest first; rows off the Earth left out; route ends added");
        assert!(g.places[0].down() && g.newest() == Some(1));
        assert_eq!((g.routes[0].from, g.routes[0].to, g.routes[0].rate), (0, 1, Some(1200.0)));
        let d = Data::Globe(g);
        assert_eq!(d.caption(0, &NumFmt::default()).unwrap(), "London · 300 · 51.5°N 0.1°W · down");
        assert_eq!(d.summary(&NumFmt::default()), "3 places · 2 routes · 1 down");
        let mut bad = body;
        bad["routes"][0]["from"] = json!("Paris");
        assert_eq!(data("kind = \"globe\"\nitems = \"places\"", bad).unwrap_err(), "routes row 1: no place called Paris");
    }

    #[test]
    fn routes_read_rows_of_pairs_highest_rate_first() {
        let body = json!({
            "places": [{"name": "London", "lat": 51.5, "lon": -0.1}, {"name": "New York", "lat": 40.7, "lon": -74.0}],
            "routes": [
                {"from": "London", "to": "New York", "rate": 1200, "count": 5000},
                {"from": "New York", "to": "London", "rate": 4500, "status": "failed"},
            ],
        });
        let Ok(d) = data("kind = \"routes\"\nitems = \"routes\"\nsuffix = \"/s\"", body) else { panic!() };
        let Data::Routes(g) = &d else { panic!() };
        assert_eq!(g.routes[0].rate, Some(4500.0));
        assert!(g.routes[0].failed());
        let fmt = NumFmt { suffix: Some("/s".into()), ..NumFmt::default() };
        assert_eq!(d.caption(1, &fmt).unwrap(), "London → New York 1.2k/s · 5,000 so far");
        assert_eq!(d.summary(&fmt), "2 routes · top New York → London 4.5k/s · 1 failed");
    }

    #[test]
    fn an_orbit_puts_each_satellite_on_its_state_ring() {
        let body = json!({"lead": "lead", "agents": [
            {"name": "core", "status": "working", "task": "rebuilding the index"},
            {"name": "motion", "state": "blocked", "message": "waiting on review", "at": 1796499979},
            {"name": "charts", "state": "running"},
            {"name": "docs", "state": "done"},
            {"name": "ci", "state": "failed"},
            {"state": "idle"},
            "not a row",
        ]});
        let Ok(d) = data("kind = \"orbit\"\nitems = \"agents\"", body) else { panic!() };
        let Data::Orbit(o) = &d else { panic!() };
        assert_eq!(o.centre, "lead");
        assert_eq!(o.on(Ring::Working), [0, 2]);
        assert_eq!(o.on(Ring::Blocked), [1, 4], "a failure waits on the blocked ring");
        assert_eq!(o.on(Ring::Idle), [3, 5]);
        assert_eq!(o.rings_text(), "working: core, charts · blocked: motion, ci (error) · idle: docs (done), #6");
        let fmt = NumFmt::default();
        assert_eq!(d.caption(1, &fmt).unwrap(), "motion · blocked · waiting on review · since 19:46:19");
        assert!(d.summary(&fmt).starts_with("lead · 2 working · 2 blocked · 2 idle · working: core"));
        let Ok(Data::Orbit(none)) = data("kind = \"orbit\"", json!(null)) else { panic!() };
        assert!(none.sats.is_empty() && none.counts().is_empty());
    }

    #[test]
    fn a_carousel_reads_values_as_written_and_quotes() {
        let body = json!([
            {"name": "Revenue", "value": "$48.2k", "change": "+12%", "note": "since last month"},
            {"label": "Users", "value": 1204, "delta": -31},
            {"quote": "Setup took minutes.", "author": "A customer"},
            {"value": null},
            "not a row",
        ]);
        let Ok(d) = data("kind = \"carousel\"", body) else { panic!() };
        let Data::Deck(cards) = &d else { panic!() };
        let fmt = NumFmt::default();
        assert_eq!(cards.len(), 4);
        assert_eq!((cards[0].value, cards[0].delta), (None, Some(12.0)), "text that is not a number stays text");
        assert_eq!(cards[0].text(&fmt), "Revenue $48.2k ▲ 12%");
        assert_eq!(cards[1].text(&fmt), "Users 1,204 ▼ 31");
        assert_eq!(cards[2].text(&fmt), "“Setup took minutes.” — A customer");
        assert_eq!(cards[3].text(&fmt), "item 4 —");
        assert_eq!(d.caption(0, &fmt).unwrap(), "1/4 Revenue $48.2k ▲ 12% · since last month");
        assert!(d.summary(&fmt).starts_with("4 items · Revenue $48.2k ▲ 12%, Users 1,204 ▼ 31, “Setup"));
        let Ok(Data::Deck(none)) = data("kind = \"carousel\"", json!(null)) else { panic!() };
        assert!(none.is_empty());
    }

    #[test]
    fn a_beam_reads_edges_in_and_out_of_its_hub() {
        let body = json!({"hub": "agent", "edges": [
            {"name": "stripe", "rate": 42, "count": 1204, "status": "error", "error": "401 Unauthorized", "at": 1796499979},
            {"name": "github", "rate": 3},
            {"name": "slack", "dir": "out", "rate": 12},
            "not a row",
        ]});
        let Ok(d) = data("kind = \"beam\"\nitems = \"edges\"\nsuffix = \"/min\"", body) else { panic!() };
        let Data::Beam(b) = &d else { panic!() };
        assert_eq!((b.hub.as_str(), b.edges.len(), b.ins()), ("agent", 3, 2));
        let fmt = NumFmt { suffix: Some("/min".into()), ..NumFmt::default() };
        assert_eq!(b.edge_text(&b.edges[0], &fmt), "stripe → agent 42/min ✕ failing");
        assert_eq!(b.edge_text(&b.edges[2], &fmt), "agent → slack 12/min");
        assert_eq!(d.caption(0, &fmt).unwrap(), "stripe → agent 42/min · 1,204 events · last 19:46:19 · ✕ 401 Unauthorized");
        assert!(d.summary(&fmt).starts_with("2 in → agent → 1 out · stripe → agent 42/min ✕ failing, github"));
        let Ok(Data::Beam(none)) = data("kind = \"beam\"", json!(null)) else { panic!() };
        assert_eq!((none.hub.as_str(), none.edges.len()), ("hub", 0));
    }

    #[test]
    fn trades_read_rows_or_exchange_arrays_and_sum_up() {
        let body = json!({"trades": [
            {"ts": 1796499999120i64, "side": "buy", "price": "62874.5", "qty": "0.512"},
            [1796499998.5, 62870.0, 1.5, "sell"],
            {"time": "2026-12-05T19:46:39.900Z", "side": "B", "price": 62875, "size": 0.25},
        ]});
        let Ok(d) = data("kind = \"trades\"", body) else { panic!() };
        let Data::Tape(t) = &d else { panic!() };
        assert_eq!(t.prints.iter().map(|p| p.price).collect::<Vec<_>>(), [62875.0, 62874.5, 62870.0], "newest first");
        assert_eq!((t.price_dp, t.size_dp), (1, 3));
        assert!((t.buy_share().unwrap() - 0.762 / 2.262).abs() < 1e-9);
        assert!((t.per_sec().unwrap() - 2.0 / 1.4).abs() < 1e-6);
        assert_eq!(d.caption(1, &NumFmt::default()).unwrap(), "BUY 0.512 @ 62,874.5 · 32,191.74 notional · 2026-12-05 19:46:39.120");
        assert_eq!(t.stats(Some(0.61), Some(20.4), Some(62871.2), &NumFmt::default()), "buy 61% · 20/s · vwap 62,871.2");
        let bad = json!([{"price": 1, "size": "lots"}]);
        assert_eq!(data("kind = \"trades\"", bad).unwrap_err(), "row 1: size lots is not a number");
    }

    #[test]
    fn an_order_book_groups_prices_and_names_odd_rows() {
        let book = json!({"bids": [[100.2, 1], [100.4, 2], [99.9, 1]], "asks": [[100.6, 1], [100.9, 3]]});
        let Data::Book(b) = data("kind = \"orderbook\"\ngroup = 0.5", book).unwrap() else { panic!("a book") };
        let bids: Vec<(f64, f64)> = b.bids.iter().map(|l| (l.price, l.size)).collect();
        assert_eq!(bids, [(100.0, 3.0), (99.5, 1.0)], "bids round down to the step");
        assert_eq!(
            b.asks.iter().map(|l| l.price).collect::<Vec<_>>(),
            [101.0],
            "asks round up"
        );
        assert_eq!(b.asks[0].size, 4.0);
        let bad = data("kind = \"orderbook\"", json!({"bids": [[1, "lots"]], "asks": []})).unwrap_err();
        assert_eq!(bad, "bids row 1: size lots is not a number");
        let neg = data("kind = \"orderbook\"", json!({"asks": [[1, -2]]})).unwrap_err();
        assert_eq!(neg, "asks row 1: size -2 is below zero");
        let inf = data("kind = \"orderbook\"", json!({"asks": [{"price": null, "size": 1}]})).unwrap_err();
        assert_eq!(inf, "asks row 1: price is missing");
        let Data::Book(empty) = data("kind = \"orderbook\"", json!({})).unwrap() else { panic!("a book") };
        assert_eq!((empty.len(), empty.spread_text(&NumFmt::default())), (0, None));
        let crossed = json!({"bids": [[101, 1]], "asks": [[100.5, 1]]});
        let Data::Book(x) = data("kind = \"orderbook\"", crossed).unwrap() else { panic!("a book") };
        assert_eq!(x.spread_text(&NumFmt::default()).unwrap(), "crossed by 0.5 · 49.6 bp");
        assert!(data("kind = \"orderbook\"\ngroup = 0", json!({})).is_err());
        assert!(data("kind = \"orderbook\"\nfields = { prize = \"p\" }", json!({})).is_err());
    }
}
