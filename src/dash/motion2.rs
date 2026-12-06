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
use super::plots::text;
use super::spec::{Kind, PanelSpec};

pub fn is_motion2(k: Kind) -> bool {
    matches!(k, Kind::Orderbook | Kind::Notifications)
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
        Kind::Notifications => &[
            ("title", "title ?? subject ?? summary ?? what ?? name ?? text"),
            ("detail", "detail ?? body ?? description ?? desc ?? message ?? msg"),
            ("at", "at ?? time ?? ts ?? timestamp ?? date ?? created_at ?? created"),
            ("read", "read ?? seen ?? is_read ?? read_at"),
            ("unread", "unread ?? new ?? is_new"),
            ("type", "type ?? kind ?? category ?? level ?? severity"),
            ("needs", "needs ?? needs_owner ?? action_required ?? urgent"),
        ],
        _ => &[],
    }
}

/// Kinds that read one object (the result, or `items`), not a list of rows.
fn reads_object(kind: Kind) -> bool {
    matches!(kind, Kind::Orderbook)
}

#[derive(Debug, Clone)]
pub struct Config {
    pub items: Option<Expr>,
    pub fields: BTreeMap<&'static str, Expr>,
    /// Order book: bucket prices to this step.
    pub group: Option<f64>,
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
    }))
}

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    Book(Book),
    Notes(Vec<Note>),
}

/// One notification card.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub title: String,
    pub detail: String,
    /// Unix seconds, when the time reads as one; `when` is the time as written.
    pub at: Option<i64>,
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
    let sign = if v < 0.0 && (v * 10f64.powi(dp as i32)).round() != 0.0 {
        "-"
    } else {
        ""
    };
    format!(
        "{sign}{}{}{}",
        fmt.prefix.as_deref().unwrap_or(""),
        fixed(v, dp, false),
        fmt.suffix.as_deref().unwrap_or("")
    )
}

/// Decimals a number is written with in the data (at most `cap`): "0.500"
/// has three, as an exchange writes it; the number 62874.5 has one.
fn decimals(v: &Value, cap: usize) -> usize {
    let frac = |s: &str| {
        s.split_once('.')
            .map_or(0, |(_, f)| f.chars().take_while(char::is_ascii_digit).count())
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
        _ => Err(format!("{kind:?} is not one of these kinds")),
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
                at: super::collab::epoch(&at),
                when: text(&at),
                unread,
                kind: s("type"),
                needs: truthy(&f("needs", &r)).unwrap_or(false),
                row: r,
            }
        })
        .collect();
    // Newest first; cards without a time keep their order at the end.
    out.sort_by_key(|n| std::cmp::Reverse(n.at.unwrap_or(i64::MIN)));
    out
}

fn book(obj: &Value, cfg: &Config, f: &dyn Fn(&str, &Value) -> Value) -> Result<Book, String> {
    let (mut pdp, mut sdp) = (0, 0);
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
            pdp = pdp.max(decimals(&p, 4));
            sdp = sdp.max(decimals(&s, 4));
            // A size of zero is a level the exchange removed.
            if size == 0.0 {
                continue;
            }
            let price = match cfg.group {
                Some(g) if ask => (price / g - 1e-9).ceil() * g,
                Some(g) => (price / g + 1e-9).floor() * g,
                None => price,
            };
            match out.iter_mut().find(|l| (l.price - price).abs() < 1e-9) {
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
        let mut run = 0.0;
        for l in &mut out {
            run += l.size;
            // Off the float noise of a running sum (2.8120000000000003).
            l.total = (run * 1e9).round() / 1e9;
        }
        Ok(out)
    };
    let asks = side("asks", true)?;
    let bids = side("bids", false)?;
    if let Some(g) = cfg.group {
        pdp = decimals(&json!(g), 4);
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
        }
    }

    pub fn row(&self, i: usize) -> Option<Value> {
        match self {
            Data::Book(b) => b.level(i).map(|(_, l)| l.row.clone()),
            Data::Notes(n) => n.get(i).map(|x| x.row.clone()),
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
        }
    }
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
