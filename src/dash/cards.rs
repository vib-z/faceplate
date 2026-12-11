//! Card kinds: data display drawn by `ui/cards.rs`. A stat card reads its
//! value like a KPI (a path, `agg`, `compare`); the others read whole rows by
//! role, like the plots: `items` names the rows (default: the first list in
//! the result) and `fields` maps a role to a path, a role left out guessed
//! from common key names. Pure: data in, data out.

use std::collections::BTreeMap;

mod board;
pub mod tree;
pub mod cohort;
pub mod month;
pub mod compare;
pub mod changelog;
pub mod badges;
pub mod a2ui;
pub mod groups;
pub use board::Entry;

use anyhow::{Result, bail};
use serde_json::{Value, json};

use super::mapping::{Expr, NumFmt, display, fmt_num, to_number};
use super::spec::{Kind, Max, Panel, PanelSpec, Size};

impl Kind {
    /// The kinds this module evaluates and `ui::cards` draws.
    pub fn is_card(self) -> bool {
        matches!(self, Kind::StatCard | Kind::TokenMeter | Kind::Tree | Kind::Changelog | Kind::Badges | Kind::A2ui)
    }
}

pub fn default_size(kind: Kind) -> Size {
    match kind {
        Kind::StatCard => Size::Small,
        Kind::TokenMeter | Kind::Tree | Kind::Changelog => Size::Medium,
        Kind::Badges => Size::Small,
        Kind::A2ui => Size::Medium,
        _ => Size::Large,
    }
}

/// Each kind's roles and the paths tried, in order, when `fields` leaves one out.
fn roles(kind: Kind) -> &'static [(&'static str, &'static str)] {
    match kind {
        Kind::TokenMeter => &[
            ("label", "label ?? name ?? agent ?? model"),
            ("input", "input ?? input_tokens ?? prompt_tokens ?? usage.input_tokens"),
            ("output", "output ?? output_tokens ?? completion_tokens ?? usage.output_tokens"),
            ("reasoning", "reasoning ?? reasoning_tokens ?? usage.reasoning_tokens"),
            ("cache", "cache_read ?? cache_read_tokens ?? cached_tokens ?? cache_read_input_tokens ?? usage.cache_read_input_tokens"),
            ("max", "max ?? context_window ?? context ?? window ?? limit"),
            ("cost", "cost ?? cost_usd ?? total_cost"),
            ("input_cost", "input_cost ?? costs.input"),
            ("output_cost", "output_cost ?? costs.output"),
            ("reasoning_cost", "reasoning_cost ?? costs.reasoning"),
            ("cache_cost", "cache_cost ?? costs.cache_read ?? costs.cache"),
        ],
        Kind::Changelog => &[
            ("version", "version ?? tag_name ?? release"),
            ("date", "date ?? published_at ?? at ?? created_at ?? time"),
            ("tag", "tag ?? label ?? type ?? kind"),
            ("title", "title ?? name ?? summary"),
            ("body", "body ?? notes ?? text ?? description"),
            ("status", "status ?? state"),
        ],
        Kind::Badges => &[
            ("label", "label ?? name ?? word ?? title"),
            ("value", "count ?? value ?? n ?? total"),
            ("state", "state ?? status ?? tone"),
            ("waiting", "waiting ?? needs_owner ?? attention"),
        ],
        _ => &[],
    }
}

/// The rows `items` names, or the first list in the result, or the result
/// itself as one row.
fn items(e: Option<&Expr>, root: &Value) -> Vec<Value> {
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

#[derive(Debug, Clone, Default)]
pub struct Config {
    pub items: Option<Expr>,
    pub fields: BTreeMap<&'static str, Expr>,
    /// What `compare` is: "last month".
    pub period: Option<String>,
    pub note: Option<String>,
    /// Lower is better (`good = "down"`): costs, errors, latency.
    pub good_down: bool,
    /// A bar panel ranked as a leaderboard (`rank = true`).
    pub rank: bool,
    /// A tree with its node values hidden (`bars = false`).
    pub hide_tree_values: bool,
    /// A heatmap read as cohorts (`cohort = true`).
    pub cohort: bool,
    /// A calendar drawn as a month grid (`month = true`).
    pub month: bool,
    /// A table drawn as a compare table (`versus = true`), and the option
    /// it stars.
    pub versus: bool,
    pub recommend: Option<String>,
}

/// A table drawn as a compare table.
pub fn is_versus(p: &Panel) -> bool {
    p.kind == Kind::Table && p.cards.as_ref().is_some_and(|c| c.versus)
}

/// A calendar drawn as a month grid.
pub fn is_month(p: &Panel) -> bool {
    p.kind == Kind::Calendar && p.cards.as_ref().is_some_and(|c| c.month)
}

/// A heatmap drawn as a cohort table.
pub fn is_cohort(p: &Panel) -> bool {
    p.kind == Kind::Heatmap && p.cards.as_ref().is_some_and(|c| c.cohort)
}

/// A bar panel drawn as a leaderboard.
pub fn is_board(p: &Panel) -> bool {
    p.kind == Kind::Bar && p.cards.as_ref().is_some_and(|c| c.rank)
}

pub fn compile(p: &PanelSpec) -> Result<Option<Config>> {
    let good_down = match p.good.as_deref().map(str::trim) {
        None | Some("up") => false,
        Some("down") => true,
        Some(other) => bail!("good is \"up\" or \"down\", not {other:?}"),
    };
    if p.rank.is_some() && p.kind != Kind::Bar {
        bail!("rank works on bar panels");
    }
    if p.bars.is_some() && p.kind != Kind::Tree {
        bail!("bars works on tree panels");
    }
    if p.cohort.is_some() && p.kind != Kind::Heatmap {
        bail!("cohort works on heatmap panels");
    }
    if p.month.is_some() && p.kind != Kind::Calendar {
        bail!("month works on calendar panels");
    }
    if p.kind == Kind::Calendar && p.month == Some(true) {
        return Ok(Some(Config { month: true, ..Config::default() }));
    }
    if p.versus.is_some() && p.kind != Kind::Table {
        bail!("versus works on table panels");
    }
    if p.recommend.is_some() && p.versus != Some(true) {
        bail!("recommend works on a compare table (a table with versus = true)");
    }
    if p.kind == Kind::Table && p.versus == Some(true) {
        if p.columns.len() < 2 {
            bail!("a compare table needs columns: the first names the options, the rest are features");
        }
        let recommend = p.recommend.as_ref().map(|s| clean(s)).filter(|s| !s.is_empty());
        return Ok(Some(Config { versus: true, recommend, ..Config::default() }));
    }
    if p.kind == Kind::Heatmap && p.cohort == Some(true) {
        return Ok(Some(Config { cohort: true, ..Config::default() }));
    }
    if p.kind == Kind::Tree {
        if let Some(bad) = p.fields.keys().find(|k| !["id", "parent", "state"].contains(&k.as_str())) {
            bail!("fields: {bad:?} is not a role of a tree (roles: id, parent, state)");
        }
        // Written from the root, as label is: "nodes[].parent".
        let mut fields = BTreeMap::new();
        for role in ["id", "parent", "state"] {
            if let Some(e) = p.fields.get(role) {
                fields.insert(role, Expr::parse(e)?);
            }
        }
        if fields.contains_key("id") && !fields.contains_key("parent") {
            bail!("fields: id needs parent: a tree reads either paths, or id and parent");
        }
        return Ok(Some(Config { fields, hide_tree_values: p.bars == Some(false), ..Config::default() }));
    }
    if p.kind == Kind::Bar && p.rank == Some(true) {
        if let Some(bad) = p.fields.keys().find(|k| *k != "detail") {
            bail!("fields: {bad:?} is not a role of a leaderboard (roles: detail)");
        }
        // Written from the root, as label is: "leaders[].domain".
        let mut fields = BTreeMap::new();
        if let Some(d) = p.fields.get("detail") {
            fields.insert("detail", Expr::parse(d)?);
        }
        return Ok(Some(Config { fields, rank: true, ..Config::default() }));
    }
    if p.path.is_some() && p.kind != Kind::A2ui {
        bail!("path works on a2ui panels");
    }
    if p.kind == Kind::A2ui {
        if !p.fields.is_empty() || p.items.is_some() {
            bail!("an a2ui panel reads path, not items or fields");
        }
        return Ok(Some(Config { items: p.path.as_deref().map(Expr::parse).transpose()?, ..Config::default() }));
    }
    if !p.kind.is_card() {
        for (set, field) in [(p.period.is_some(), "period"), (p.note.is_some(), "note")] {
            if set {
                bail!("{field} works on stat_card panels");
            }
        }
        if p.good.is_some() {
            bail!("good works on card panels such as stat_card");
        }
        return Ok(None);
    }
    let known = roles(p.kind);
    if let Some(bad) = p.fields.keys().find(|k| !known.iter().any(|(r, _)| r == k)) {
        let names: Vec<&str> = known.iter().map(|(r, _)| *r).collect();
        if names.is_empty() {
            bail!("fields: a {} panel has no roles; it reads value", p.kind.name());
        }
        bail!("fields: {bad:?} is not a role of a {} panel (roles: {})", p.kind.name(), names.join(", "));
    }
    let mut fields = BTreeMap::new();
    for (role, default) in known {
        fields.insert(*role, Expr::parse(p.fields.get(*role).map_or(*default, String::as_str))?);
    }
    if p.kind != Kind::StatCard && (p.period.is_some() || p.note.is_some()) {
        bail!("period and note work on stat_card panels");
    }
    Ok(Some(Config {
        items: p.items.as_deref().map(Expr::parse).transpose()?,
        fields,
        period: p.period.as_ref().map(|s| clean(s)).filter(|s| !s.is_empty()),
        note: p.note.as_ref().map(|s| clean(s)).filter(|s| !s.is_empty()),
        good_down,
        ..Config::default()
    }))
}

/// Text from data or a spec, on one line, without control characters.
fn clean(s: &str) -> String {
    crate::translate::clean(s).replace(['\n', '\t'], " ").trim().to_string()
}

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Card {
    Stat(Stat),
    Tokens(Vec<Tokens>),
    /// A leaderboard: a bar panel with `rank = true`.
    Board(Vec<board::Entry>),
    /// A cohort table: a heatmap with `cohort = true`.
    Cohort(cohort::Cohort),
    Tree(Vec<tree::Node>),
    /// A month grid: a calendar with `month = true`.
    Month(month::Month),
    /// A compare table: a table with `versus = true`.
    Compare(compare::Compare),
    Changelog(Vec<changelog::Entry>),
    Badges(Vec<badges::Badge>),
    /// The UI a source describes, drawn by a2ui-tui; its items are its buttons.
    A2ui(Box<a2ui::Ui>),
}

/// The four kinds of token a context holds, in the bar's order.
pub const PARTS: [&str; 4] = ["input", "output", "reasoning", "cache read"];
/// Their short names, for the cost line.
pub const SHORT: [&str; 4] = ["in", "out", "reasoning", "cache"];

/// One context window: its tokens by part, its size and its cost.
#[derive(Debug, Clone, PartialEq)]
pub struct Tokens {
    pub label: Option<String>,
    pub parts: [f64; 4],
    pub max: Option<f64>,
    pub costs: [Option<f64>; 4],
    /// The total: given, else the parts' costs added.
    pub cost: Option<f64>,
    pub row: Value,
}

impl Tokens {
    pub fn used(&self) -> f64 {
        self.parts.iter().sum()
    }

    pub fn ratio(&self) -> Option<f64> {
        self.max.filter(|m| *m > 0.0).map(|m| self.used() / m)
    }

    /// More used than the window holds: past 100%, or any use of a 0 window.
    pub fn over(&self) -> bool {
        self.max.is_some_and(|m| self.used() > m)
    }

    /// The share alone: "62%", never 100% short of full; past the window
    /// its real size, "120%" (">100%" just past); "0 limit" for a window
    /// of nothing.
    pub fn pct(&self) -> String {
        match self.max {
            None => "—".into(),
            Some(m) if m == 0.0 => "0 limit".into(),
            Some(m) if self.used() > m => match self.used() / m * 100.0 {
                p if p.round() <= 100.0 => ">100%".into(),
                p => format!("{}%", super::collab::amount(p.round(), "")),
            },
            Some(m) => super::charts_model::share_text(self.used(), m),
        }
    }

    /// "62% used", "120% used", "over a 0 limit".
    pub fn share(&self) -> String {
        match self.max {
            None => "—".into(),
            Some(m) if m == 0.0 => if self.used() > 0.0 { "over a 0 limit" } else { "a 0 limit" }.into(),
            Some(_) => format!("{} used", self.pct()),
        }
    }

    /// "high" from 80%, "full" at 100%, "over limit" past it.
    pub fn word(&self) -> &'static str {
        match self.max {
            Some(m) if m == 0.0 => "",
            _ if self.over() => "over limit",
            _ => self.ratio().map_or("", super::collab::meter_word),
        }
    }

    /// 0 fine, 1 high, 2 full or over: what a crossing is measured in.
    pub fn level(&self) -> u8 {
        if self.over() {
            return 2;
        }
        match self.word() {
            "full" => 2,
            "high" => 1,
            _ => 0,
        }
    }

    /// "124k/200k", or "124k" without a window.
    pub fn amounts(&self) -> String {
        let t = |n: f64| super::collab::amount(n, "");
        match self.max {
            Some(m) => format!("{}/{}", t(self.used()), t(m)),
            None => t(self.used()),
        }
    }
}

/// Money as a cost line says it: "$0.42", and "<$0.01" for less than a cent
/// rather than a false "$0.00".
pub fn money(c: f64) -> String {
    if c > 0.0 && c < 0.005 { "<$0.01".into() } else { format!("${c:.2}") }
}

/// A stat card: a KPI with its change against a period, as dashboard-01's
/// section cards show it.
#[derive(Debug, Clone, PartialEq)]
pub struct Stat {
    /// A number, a word, or Null when nothing matched.
    pub value: Value,
    /// What the value is measured against: the spec's `compare`, else the
    /// previous fetch's value (see `enrich`).
    pub compare: Option<f64>,
    /// The compare came from the spec, not from the last fetch.
    pub given: bool,
    pub period: Option<String>,
    pub note: Option<String>,
    pub good_down: bool,
}

/// How a value moved against what it is compared with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Move {
    Up(f64),
    Down(f64),
    Flat,
    /// From zero: no percent to give, but a direction: the change.
    New(f64),
}

impl Stat {
    pub fn number(&self) -> Option<f64> {
        to_number(&self.value).filter(|n| n.is_finite())
    }

    /// The change and how it moved; None without both numbers.
    pub fn delta(&self) -> Option<(f64, Move)> {
        let (now, was) = (self.number()?, self.compare.filter(|c| c.is_finite())?);
        let d = now - was;
        // Flat at the values' own scale: 1e-16 to 2e-16 is a doubling.
        let mv = if d.abs() <= 4.0 * f64::EPSILON * now.abs().max(was.abs()) {
            Move::Flat
        } else if was == 0.0 {
            Move::New(d)
        } else {
            // As a ratio when the difference overflows: −1e308 to 1e308
            // is +200%, though the amount itself is too large to hold.
            let pct = if d.is_finite() { d / was.abs() * 100.0 } else { (now / was.abs() - was.signum()) * 100.0 };
            if d > 0.0 { Move::Up(pct) } else { Move::Down(pct) }
        };
        Some((if mv == Move::Flat { 0.0 } else { d }, mv))
    }

    /// Whether the move is the good kind: up, unless lower is better.
    pub fn better(&self, mv: Move) -> Option<bool> {
        match mv {
            Move::Up(_) => Some(!self.good_down),
            Move::New(d) => Some((d > 0.0) != self.good_down),
            Move::Down(_) => Some(self.good_down),
            Move::Flat => None,
        }
    }

    /// "vs last month", or "since last change" for a previous fetch.
    pub fn period_words(&self) -> String {
        match (&self.period, self.given) {
            (Some(p), _) => format!("vs {p}"),
            (None, true) => "vs compare".into(),
            (None, false) => "since last change".into(),
        }
    }
}

/// The badge: "▲ +12.5%", "▼ −3.1%", "■ 0.0% flat", "▲ new", "—".
pub fn badge(mv: Option<Move>) -> String {
    match mv {
        None => "—".into(),
        Some(Move::Flat) => "■ 0.0% flat".into(),
        Some(Move::New(d)) => if d > 0.0 { "▲ new" } else { "▼ new" }.into(),
        Some(Move::Up(p)) if !p.is_finite() => "▲ too large to show".into(),
        Some(Move::Down(p)) if !p.is_finite() => "▼ too large to show".into(),
        // "<0.1%" carries no sign: the arrow already says which way.
        Some(Move::Up(p)) => format!("▲ {}{}", if p.abs() < 0.05 { "" } else { "+" }, pct(p)),
        Some(Move::Down(p)) => format!("▼ {}{}", if p.abs() < 0.05 { "" } else { "−" }, pct(p)),
    }
}

/// A percent change: one decimal, and never rounded to 0.0 when it moved.
pub fn pct(p: f64) -> String {
    let a = p.abs();
    if !a.is_finite() {
        "—".into()
    } else if a >= 1e6 {
        format!("{}%", fmt_num(a, &NumFmt { format: super::mapping::Format::Compact, ..Default::default() }))
    } else if a < 0.05 {
        "<0.1%".into()
    } else {
        let tenths = (a * 10.0).round();
        let int = NumFmt { format: super::mapping::Format::Int, ..Default::default() };
        format!("{}.{}%", fmt_num((tenths / 10.0).trunc(), &int), (tenths % 10.0) as u8)
    }
}

/// A signed amount: "+$138.89", "−$12.00".
pub fn signed(d: f64, fmt: &NumFmt) -> String {
    let body = fmt_num(d.abs(), fmt);
    if d > 0.0 {
        format!("+{body}")
    } else if d < 0.0 {
        format!("−{body}")
    } else {
        body
    }
}

// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

pub fn evaluate(panel: &Panel, root: &Value, rows: &[&Value], skip: usize) -> Result<Card, String> {
    let cfg = panel.cards.as_ref().ok_or("not a card panel")?;
    match panel.kind {
        Kind::StatCard => {
            let value = super::model::reduce(panel, panel.value.as_ref().ok_or("a stat card needs value")?, rows, skip);
            let compare = match &panel.chart.compare {
                None => None,
                Some(Max::Number(n)) => Some(*n),
                Some(Max::Expr(e)) => match to_number(&super::model::reduce(panel, e, rows, skip)) {
                    Some(n) => Some(n),
                    None => return Err(format!("compare {} is not a number", e.src)),
                },
            };
            let _ = root;
            Ok(Card::Stat(Stat {
                value,
                given: compare.is_some(),
                compare,
                period: cfg.period.clone(),
                note: cfg.note.clone(),
                good_down: cfg.good_down,
            }))
        }
        Kind::TokenMeter => {
            let f = |role: &str, r: &Value| cfg.fields.get(role).map_or(Value::Null, |e| e.at(r, 0));
            // A field that is there but no number ("n/a") is the panel's
            // error, not a zero.
            let num = |role: &str, r: &Value| -> Result<Option<f64>, String> {
                let v = f(role, r);
                match to_number(&v) {
                    None if v.is_null() || v == "" => Ok(None),
                    None => Err(format!("{role} is not a number: {v}")),
                    Some(n) if !n.is_finite() => Err(format!("{role} is not a number: {n}")),
                    Some(n) if n < 0.0 => Err(format!("{role} is {n}: a count of tokens is not negative")),
                    Some(n) => Ok(Some(n)),
                }
            };
            let window = match &panel.max {
                Some(Max::Number(n)) => Some(*n),
                _ => None,
            };
            let mut out = vec![];
            for r in items(cfg.items.as_ref(), root) {
                let mut parts = [0.0; 4];
                let mut any = false;
                for (k, role) in ["input", "output", "reasoning", "cache"].iter().enumerate() {
                    if let Some(n) = num(role, &r)? {
                        parts[k] = n;
                        any = true;
                    }
                }
                if !any {
                    continue;
                }
                if !parts.iter().sum::<f64>().is_finite() {
                    return Err("the token counts add up past what a number holds".into());
                }
                let mut costs = [None; 4];
                for (k, role) in ["input_cost", "output_cost", "reasoning_cost", "cache_cost"].iter().enumerate() {
                    costs[k] = num(role, &r)?;
                }
                // Added to twelve significant digits: a sum has no float
                // noise, and a cost of 0.00000004 stays above nothing.
                let sum = || {
                    let s = costs.iter().flatten().sum::<f64>();
                    format!("{s:.11e}").parse::<f64>().unwrap_or(s)
                };
                let cost = num("cost", &r)?.or_else(|| costs.iter().any(Option::is_some).then(sum));
                if cost.is_some_and(|c| !c.is_finite()) {
                    return Err("the costs add up past what a number holds".into());
                }
                let label = Some(text(&f("label", &r))).filter(|s| !s.is_empty());
                out.push(Tokens { label, parts, max: num("max", &r)?.or(window), costs, cost, row: r });
            }
            // A row per agent, the fullest first.
            if out.len() > 1 {
                out.sort_by(|a, b| {
                    let key = |t: &Tokens| t.ratio().unwrap_or(t.used());
                    key(b).total_cmp(&key(a))
                });
            }
            Ok(Card::Tokens(out))
        }
        Kind::Bar if cfg.rank => Ok(Card::Board(board::evaluate(panel, rows, skip, cfg.fields.get("detail")))),
        Kind::Heatmap if cfg.cohort => Ok(Card::Cohort(cohort::evaluate(panel, rows, skip))),
        Kind::Tree => Ok(Card::Tree(tree::evaluate(panel, rows, skip, &cfg.fields))),
        Kind::Changelog => Ok(Card::Changelog(changelog::evaluate(items(cfg.items.as_ref(), root), &cfg.fields))),
        Kind::Badges => Ok(Card::Badges(badges::evaluate(items(cfg.items.as_ref(), root), &cfg.fields, &panel.fmt))),
        Kind::Calendar if cfg.month => Ok(Card::Month(month::evaluate(panel, rows, skip))),
        Kind::Table if cfg.versus => compare::evaluate(panel, rows, skip, cfg.recommend.as_deref()).map(Card::Compare),
        k => Err(format!("{} is not a card", k.name())),
    }
}

/// A value as one line of text, empty for nothing.
fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        other => clean(&display(other, &NumFmt::default())),
    }
}

/// A panel's data with what its previous result showed: see `enrich`.
pub fn enrich_data(
    mut d: super::model::PanelData,
    before: Option<&super::model::PanelData>,
    shown: Option<&super::model::PanelData>,
) -> super::model::PanelData {
    use super::model::PanelData;
    if let PanelData::Card(c) = &mut d {
        let b = match before {
            Some(PanelData::Card(b)) => Some(b),
            _ => None,
        };
        enrich(c, b);
        // A leaderboard's moves come from what the panel showed.
        if let (Card::Board(now), Some(PanelData::Card(Card::Board(old)))) = (c, shown) {
            board::carry(now, Some(old));
        }
    }
    d
}

/// What the previous fetch showed fills what the spec left out: a stat
/// card without `compare` measures against it.
pub fn enrich(c: &mut Card, before: Option<&Card>) {
    match (c, before) {
        (Card::Stat(s), Some(Card::Stat(b))) if !s.given => s.compare = b.number(),
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Items, captions and JSON
// ---------------------------------------------------------------------------

impl Card {
    pub fn len(&self) -> usize {
        match self {
            Card::Stat(_) => 1,
            Card::Tokens(t) => t.len(),
            Card::Board(b) => b.len(),
            Card::Cohort(c) => c.len(),
            Card::Tree(t) => t.len(),
            Card::Month(m) => m.len(),
            Card::Compare(c) => c.len(),
            Card::Changelog(e) => e.len(),
            Card::Badges(b) => b.len(),
            Card::A2ui(u) => u.buttons.len(),
        }
    }

    /// The card's one number, for the change line and the strip.
    pub fn number(&self) -> Option<f64> {
        match self {
            Card::Stat(s) => s.number(),
            Card::Tokens(t) => t.first().map(Tokens::used),
            Card::Board(b) => b.first().map(|e| e.value),
            Card::Cohort(c) => c.average(1),
            Card::Tree(t) => t.first().map(|n| n.value),
            Card::Month(m) => Some(m.total()).filter(|_| m.len() > 0),
            Card::Compare(_) => None,
            Card::Changelog(_) => None,
            Card::Badges(_) => None,
            Card::A2ui(_) => None,
        }
    }

    /// The row an action or the inspector reads.
    pub fn row(&self, i: usize, fmt: &NumFmt) -> Option<Value> {
        match self {
            Card::Stat(_) if i == 0 => Some(self.json(fmt)),
            Card::Stat(_) => None,
            Card::Tokens(t) => t.get(i).map(tokens_json),
            Card::Board(b) => b.get(i).map(board::json),
            Card::Cohort(c) => {
                let (r, p) = c.at(i);
                Some(json!({
                    "cohort": c.cohorts.get(r)?,
                    "period": c.periods.get(p)?,
                    "share": c.share(r, p),
                    "value": c.cells[r].get(p).copied().flatten(),
                    "size": c.size(r),
                }))
            }
            Card::Tree(t) => t.get(i).map(|n| {
                json!({"path": n.path, "value": n.value, "state": n.word, "row": n.row})
            }),
            Card::Month(m) => (i < m.len()).then(|| json!({"date": m.iso(i), "value": m.values[i], "events": m.events[i]})),
            Card::Compare(c) => {
                let (f, o) = c.at(i);
                let ft = c.features.get(f)?;
                Some(json!({"option": c.options.get(o)?, "feature": ft.name, "value": ft.cells.get(o)?.text(), "best": ft.best.contains(&o), "note": ft.notes.get(o)?}))
            }
            Card::Changelog(e) => e.get(i).map(|x| x.row.clone()),
            Card::Badges(b) => b.get(i).map(|x| x.row.clone()),
            Card::A2ui(u) => u.buttons.get(i).map(|x| x.row.clone()),
        }
    }

    /// A row's identity, so new rows cascade in and old ones keep their place.
    pub fn key(&self, k: usize) -> Option<String> {
        match self {
            Card::Stat(_) => None,
            Card::Tokens(t) => t.get(k).map(|t| t.label.clone().unwrap_or_default()),
            Card::Board(b) => b.get(k).map(|e| e.key.clone()),
            Card::Cohort(c) => {
                let (r, p) = c.at(k);
                Some(format!("{} {}", c.cohorts.get(r)?, c.periods.get(p)?))
            }
            Card::Tree(t) => t.get(k).map(|n| n.key.clone()),
            Card::Month(m) => (k < m.len()).then(|| m.iso(k)),
            Card::Compare(c) => {
                let (f, o) = c.at(k);
                Some(format!("{} {}", c.features.get(f)?.name, c.options.get(o)?))
            }
            Card::Changelog(e) => e.get(k).map(changelog::Entry::key),
            Card::Badges(b) => b.get(k).map(badges::Badge::key),
            Card::A2ui(u) => u.buttons.get(k).map(|b| format!("{} {}", b.id, b.name)),
        }
    }

    pub fn caption(&self, i: usize, fmt: &NumFmt) -> Option<String> {
        match self {
            Card::Stat(s) if i == 0 => {
                let v = stat_text(s, fmt);
                Some(match s.compare {
                    Some(c) => {
                        let was = fmt_num(c, fmt);
                        match &s.period {
                            Some(p) => format!("{v} vs {was} {p}"),
                            None if s.given => format!("{v} vs {was}"),
                            None => format!("{v} vs {was} before the last change"),
                        }
                    }
                    None => v,
                })
            }
            Card::Stat(_) => None,
            Card::Tokens(t) => t.get(i).map(|t| {
                let parts: Vec<String> = (0..4)
                    .filter(|&k| t.parts[k] > 0.0)
                    .map(|k| {
                        let c = t.costs[k].map(|c| format!(" {}", money(c))).unwrap_or_default();
                        format!("{} {}{c}", SHORT[k], super::collab::amount(t.parts[k], ""))
                    })
                    .collect();
                let head = match (&t.label, t.max) {
                    (l, Some(m)) => format!("{}{} of {} tokens ({})", l.as_ref().map_or(String::new(), |l| format!("{l} · ")), super::collab::amount(t.used(), ""), super::collab::amount(m, ""), if m == 0.0 { t.share() } else { [t.pct(), t.word().to_string()].join(" ").trim_end().to_string() }),
                    (l, None) => format!("{}{} tokens", l.as_ref().map_or(String::new(), |l| format!("{l} · ")), super::collab::amount(t.used(), "")),
                };
                let cost = t.cost.map(|c| format!(" · {} in all", money(c))).unwrap_or_default();
                format!("{head} · {}{cost}", parts.join(" · "))
            }),
            Card::Board(b) => b.get(i).map(|e| board::caption(e, fmt)),
            Card::Cohort(c) => c.caption(i, fmt),
            Card::Tree(t) => tree::caption(t, i, fmt),
            Card::Month(m) => m.caption(i, fmt),
            Card::Compare(c) => c.caption(i),
            Card::Changelog(e) => changelog::caption(e, i),
            Card::Badges(b) => badges::caption(b, i),
            Card::A2ui(u) => u.caption(i),
        }
    }

    /// What `dash check` says the panel shows.
    pub fn summary(&self, fmt: &NumFmt) -> String {
        match self {
            Card::Stat(s) => {
                let d = s.delta().map(|d| d.1);
                format!("shows {} {}", stat_text(s, fmt), badge(d))
            }
            Card::Tokens(t) => match t.as_slice() {
                [one] => format!("{} {}{}", one.amounts(), one.share(), one.cost.map(|c| format!(" · {}", money(c))).unwrap_or_default()),
                many => format!("{} contexts, the fullest {}", many.len(), many.first().map_or(String::new(), |t| t.share())),
            },
            Card::Board(b) => match b.first() {
                Some(e) => format!("{} ranked, #1 {} {}", b.len(), e.label, fmt_num(e.value, fmt)),
                None => "nothing to rank".into(),
            },
            Card::Cohort(c) => format!("{} cohorts: {}", c.cohorts.len(), c.summary()),
            Card::Tree(t) => tree::summary(t, fmt),
            Card::Month(m) => m.summary(fmt),
            Card::Compare(c) => c.parts().join(" · "),
            Card::Changelog(e) => changelog::summary(e),
            Card::Badges(b) => badges::summary(b),
            Card::A2ui(u) => u.summary(),
        }
    }

    pub fn json(&self, fmt: &NumFmt) -> Value {
        match self {
            Card::Stat(s) => {
                let d = s.delta();
                // Nine significant digits: the float noise of a subtraction
                // is not data, but 1e-16 is.
                let r9 = |x: f64| format!("{x:.8e}").parse::<f64>().unwrap_or(x);
                json!({
                    "value": s.value,
                    "text": stat_text(s, fmt),
                    "compare": s.compare,
                    "delta": d.map(|x| x.0).filter(|x| x.is_finite()).map(r9),
                    // A change too large for a number: said, not null alone.
                    "delta_overflow": d.is_some_and(|x| !x.0.is_finite()),
                    "delta_pct": d.and_then(|x| match x.1 {
                        Move::Up(p) | Move::Down(p) => Some(r9(p)).filter(|p| p.is_finite()),
                        Move::Flat => Some(0.0),
                        Move::New(_) => None,
                    }),
                    "badge": badge(d.map(|x| x.1)),
                    "better": d.and_then(|x| s.better(x.1)),
                    "period": s.period,
                    "note": s.note,
                })
            }
            Card::Tokens(t) => match t.as_slice() {
                [one] => tokens_json(one),
                many => json!({"rows": many.iter().map(tokens_json).collect::<Vec<_>>()}),
            },
            Card::Board(b) => json!({"rows": b.iter().map(board::json).collect::<Vec<_>>()}),
            Card::Cohort(c) => c.json(),
            Card::Tree(t) => tree::json(t),
            Card::Month(m) => m.json(),
            Card::Compare(c) => c.json(),
            Card::Changelog(e) => changelog::json(e),
            Card::Badges(b) => badges::json(b),
            Card::A2ui(u) => u.json(),
        }
    }
}

/// A context as `--json` gives it: `{used, max, parts, cost}` and the rest.
fn tokens_json(t: &Tokens) -> Value {
    let by = |xs: [Option<f64>; 4]| -> serde_json::Map<String, Value> {
        ["input", "output", "reasoning", "cache_read"].iter().zip(xs).map(|(k, v)| (k.to_string(), json!(v))).collect()
    };
    json!({
        "label": t.label,
        "used": t.used(),
        "max": t.max,
        "share": t.ratio(),
        "over": t.over(),
        "word": t.word(),
        "parts": by(t.parts.map(Some)),
        "costs": by(t.costs),
        "cost": t.cost,
    })
}

/// The value as a person reads it: the number in the panel's format, a
/// word as it is, `—` for nothing (or a number that is not finite).
pub fn stat_text(s: &Stat, fmt: &NumFmt) -> String {
    match (&s.value, to_number(&s.value)) {
        (_, Some(n)) if n.is_finite() => fmt_num(n, fmt),
        (Value::Number(_), _) | (Value::Null, _) => "—".into(),
        (v, _) => display(v, fmt),
    }
}

// ---------------------------------------------------------------------------
// Table column options: spark, delta and range (a spark table)
// ---------------------------------------------------------------------------

/// The name of the variant a panel is, when it is one: a table with spark,
/// delta or range columns is a spark table.
pub fn variant(p: &Panel) -> Option<&'static str> {
    match p.kind {
        Kind::Table if is_versus(p) => Some("compare_table"),
        Kind::Table if groups::is_grouped(p) => Some("grouped_table"),
        Kind::Table if !p.facets.is_empty() || p.select => Some("data_table"),
        Kind::Calls if p.collab.as_ref().is_some_and(|c| c.tool_calls) => Some("tool_calls"),
        Kind::Bar if is_board(p) => Some("leaderboard"),
        Kind::Heatmap if is_cohort(p) => Some("cohort"),
        Kind::Calendar if is_month(p) => Some("month_grid"),
        Kind::Table if p.columns.iter().any(|c| c.spark.is_some() || c.delta || c.range) => Some("spark_table"),
        _ => None,
    }
}

/// The word a tool call's state reads as: working, awaiting approval,
/// done, error, denied.
pub fn tool_word(c: &super::collab::Call) -> String {
    use super::collab::State;
    match c.state {
        State::Working => "working".into(),
        State::Blocked => "awaiting approval".into(),
        State::Done => "done".into(),
        State::Error => "error".into(),
        State::Idle if c.word.contains("denied") => "denied".into(),
        _ => c.word.clone(),
    }
}

/// A tool call's input on one line: `query: "shadcn charts" · limit: 5`.
pub fn fold(v: &Value) -> String {
    match v {
        Value::Object(m) => m.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(" · "),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

/// A data table's facet columns, by title or path; only tables have them.
pub fn facets(p: &PanelSpec, columns: &[super::spec::Column]) -> Result<Vec<usize>> {
    if p.kind != Kind::Table && (!p.facets.is_empty() || p.select.is_some()) {
        bail!("facets and select work on table panels");
    }
    p.facets
        .iter()
        .map(|f| {
            columns
                .iter()
                .position(|c| c.title.eq_ignore_ascii_case(f) || c.expr.src == *f)
                .ok_or_else(|| {
                    let names: Vec<&str> = columns.iter().map(|c| c.title.as_str()).collect();
                    anyhow::anyhow!("facets: {f:?} is not a column (columns: {})", names.join(", "))
                })
        })
        .collect()
}

/// A change as a table cell: "▲ +2.4%", "▼ −1.2%", "■ 0.0%"; text as it
/// is. A change its format would show as zero reads "▲ <1%": the arrow
/// says which way, and the number never says none.
pub fn delta_text(v: &Value, fmt: &NumFmt) -> String {
    let some = |sign: &str, n: f64| above_zero(&fmt_num(n, fmt)).unwrap_or_else(|| format!("{sign}{}", fmt_num(n, fmt)));
    match to_number(v).filter(|n| n.is_finite()) {
        Some(n) if n > 0.0 => format!("▲ {}", some("+", n)),
        Some(n) if n < 0.0 => format!("▼ {}", some("−", -n)),
        Some(n) => format!("■ {}", fmt_num(n, fmt)),
        None => display(v, fmt),
    }
}

/// A nonzero amount whose text has no digit above 0 ("0%", "$0.00"), as
/// the least its format shows: "<1%", "<$0.01". None when it reads fine.
fn above_zero(t: &str) -> Option<String> {
    if t.chars().any(|c| c.is_ascii_digit() && c != '0') {
        return None;
    }
    let k = t.rfind('0')?;
    Some(format!("<{}1{}", &t[..k], &t[k + 1..]))
}

/// A series in place: each sample a number, or None where it has none
/// (null, a word), so a gap keeps its place.
pub fn series(v: &Value) -> Vec<Option<f64>> {
    match v {
        Value::Array(xs) => xs.iter().map(|x| to_number(x).filter(|n| n.is_finite())).collect(),
        _ => vec![],
    }
}

/// What `--json` adds to a table with spark columns: each row's series by
/// column title, in the rows' shown order.
pub fn table_json(p: &Panel, d: &super::model::PanelData) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    let super::model::PanelData::Table { rows, cells, .. } = d else { return out };
    if let Some(v) = variant(p) {
        out.insert("variant".into(), json!(v));
    }
    if groups::is_grouped(p) {
        out.extend(groups::json(cells, rows));
    }
    let skip = p.rows.as_ref().map_or(0, Vec::len);
    let by: serde_json::Map<String, Value> = p
        .columns
        .iter()
        .filter_map(|c| {
            let e = c.spark.as_ref()?;
            Some((c.title.clone(), Value::Array(rows.iter().map(|r| json!(series(&e.at(r, skip)))).collect())))
        })
        .collect();
    if !by.is_empty() {
        out.insert("series".into(), Value::Object(by));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::model::{PanelData, evaluate as eval};
    use crate::dash::spec::Dashboard;

    pub fn panel(body: &str) -> Panel {
        let text = format!(
            "title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\n{body}"
        );
        Dashboard::parse(&text).unwrap_or_else(|e| panic!("{e:#}")).panels.remove(0)
    }

    pub fn result(v: Value) -> Value {
        json!({"content": [{"type": "text", "text": v.to_string()}]})
    }

    pub fn card(body: &str, v: Value) -> Card {
        match eval(&panel(body), Some(&result(v))) {
            Ok(PanelData::Card(c)) => c,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_stat_card_measures_against_compare_and_names_its_period() {
        let body = "kind = \"stat_card\"\nvalue = \"now\"\ncompare = \"before\"\nperiod = \"last month\"\nformat = \"money\"";
        let c = card(body, json!({"now": 1250, "before": 1111.11}));
        let Card::Stat(s) = &c else { panic!() };
        let (d, mv) = s.delta().unwrap();
        assert!((d - 138.89).abs() < 1e-9);
        assert_eq!(badge(Some(mv)), "▲ +12.5%");
        assert_eq!(s.period_words(), "vs last month");
        let fmt = NumFmt { format: crate::dash::mapping::Format::Money, ..Default::default() };
        assert_eq!(c.caption(0, &fmt).unwrap(), "$1,250.00 vs $1,111.11 last month");
        let j = c.json(&fmt);
        assert_eq!(j["text"], "$1,250.00");
        assert_eq!(j["badge"], "▲ +12.5%");
        assert_eq!(j["better"], true);
        assert_eq!(j["period"], "last month");
        // Costs: lower is better, so a rise is the bad kind.
        let cost = card(&format!("{body}\ngood = \"down\""), json!({"now": 1250, "before": 1111.11}));
        assert_eq!(cost.json(&fmt)["better"], false);
    }

    #[test]
    fn a_stat_card_says_flat_new_and_dash_instead_of_a_wrong_number() {
        let body = "kind = \"stat_card\"\nvalue = \"now\"\ncompare = \"before\"";
        let mv = |now: Value, before: Value| {
            let Card::Stat(s) = card(body, json!({"now": now, "before": before})) else { panic!() };
            badge(s.delta().map(|d| d.1))
        };
        assert_eq!(mv(json!(5), json!(5)), "■ 0.0% flat");
        assert_eq!(mv(json!(5), json!(0)), "▲ new");
        assert_eq!(mv(json!(4), json!(5)), "▼ −20.0%");
        assert_eq!(mv(json!(100.01), json!(100)), "▲ <0.1%");
        assert_eq!(mv(json!(null), json!(5)), "—");
        assert_eq!(mv(json!("n/a"), json!(5)), "—");
        let Card::Stat(s) = card(body, json!({"now": 1e301, "before": 5})) else { panic!() };
        assert_eq!(stat_text(&s, &NumFmt::default()), "1.0e301", "huge stays exact in form");
        let nan = Stat { value: json!(null), compare: Some(f64::NAN), given: true, period: None, note: None, good_down: false };
        assert_eq!(badge(nan.delta().map(|d| d.1)), "—");
        // A compare path that is not a number is the panel's error, not a zero.
        let p = panel(body);
        assert!(eval(&p, Some(&result(json!({"now": 5, "before": "soon"})))).unwrap_err().contains("not a number"));
    }

    #[test]
    fn without_compare_the_last_fetch_is_the_baseline() {
        let body = "kind = \"stat_card\"\nvalue = \"now\"";
        let mut c = card(body, json!({"now": 12}));
        let before = card(body, json!({"now": 10}));
        enrich(&mut c, Some(&before));
        let Card::Stat(s) = &c else { panic!() };
        assert_eq!(s.compare, Some(10.0));
        assert_eq!(s.period_words(), "since last change");
        assert_eq!(badge(s.delta().map(|d| d.1)), "▲ +20.0%");
    }

    #[test]
    fn card_fields_are_checked_when_the_spec_loads() {
        let parse = |body: &str| {
            let text = format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\n{body}");
            Dashboard::parse(&text).map(|_| ()).map_err(|e| format!("{e:#}"))
        };
        assert!(parse("kind = \"stat_card\"\nvalue = \"x\"\ngood = \"sideways\"").unwrap_err().contains("good is"));
        assert!(parse("kind = \"kpi\"\nvalue = \"x\"\nperiod = \"last month\"").unwrap_err().contains("period works on stat_card"));
        assert!(parse("kind = \"stat_card\"").unwrap_err().contains("needs value"));
        assert!(parse("kind = \"stat_card\"\nvalue = \"x\"\ncompare = 10\nperiod = \"May\"").is_ok());
    }

    #[test]
    fn percents_keep_one_decimal_and_never_claim_zero() {
        assert_eq!(pct(12.5), "12.5%");
        assert_eq!(pct(20.0), "20.0%");
        assert_eq!(pct(0.04), "<0.1%");
        assert_eq!(pct(1234.56), "1,234.6%");
        assert_eq!(pct(f64::NAN), "—");
        assert_eq!(signed(-12.0, &NumFmt::default()), "−12");
    }
}
