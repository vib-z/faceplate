//! A leaderboard: a bar panel with `rank = true`. Rows ranked high to low,
//! each with how it moved since the order last changed, initials, a muted
//! second field and its bar.

use serde_json::{Value, json};

use super::super::mapping::{Expr, NumFmt, fmt_num};
use super::super::spec::Panel;
use super::text;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub label: String,
    /// Who it is across a fetch: the row's `id` (or `key`, `uuid`) as typed,
    /// else its label and detail as written; a repeat counts on, so two of
    /// one name stay two.
    pub key: String,
    pub detail: Option<String>,
    pub value: f64,
    /// 1 for the top row.
    pub rank: usize,
    /// The rank it held before the order last changed; None until it has.
    pub was: Option<usize>,
    /// It joined the board when the order last changed.
    pub new: bool,
    pub row: Value,
}

impl Entry {
    /// How it moved: "▲2", "▼1", "═", "new", or "" before any change.
    pub fn moved(&self) -> String {
        match self.was {
            _ if self.new => "new".into(),
            Some(w) if w > self.rank => format!("▲{}", w - self.rank),
            Some(w) if w < self.rank => format!("▼{}", self.rank - w),
            Some(_) => "═".into(),
            None => String::new(),
        }
    }

    /// Two letters for the avatar: the first of two words, else the first
    /// two of one ("Acme Ltd" AL, "Globex" GL).
    pub fn initials(&self) -> String {
        let words: Vec<&str> = self.label.split_whitespace().filter(|w| w.chars().next().is_some_and(char::is_alphanumeric)).collect();
        let s: String = match words.as_slice() {
            [] => "··".into(),
            [one] => one.chars().filter(|c| c.is_alphanumeric()).take(2).collect(),
            [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
        };
        s.to_uppercase()
    }
}

/// The rows ranked high to low by value, ties by label; `limit` keeps the top.
pub fn evaluate(panel: &Panel, rows: &[&Value], skip: usize, detail: Option<&Expr>) -> Vec<Entry> {
    let mut pts = super::super::model::series(panel, rows, skip);
    pts.sort_by(|a, b| b.value.total_cmp(&a.value).then_with(|| a.label.cmp(&b.label)));
    if let Some(l) = panel.limit {
        pts.truncate(l);
    }
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    pts.into_iter()
        .enumerate()
        .map(|(k, p)| {
            let row = p.rows.first().cloned().unwrap_or(Value::Null);
            let detail = detail.map(|d| text(&d.at(&row, skip))).filter(|s| !s.is_empty());
            let base = match ["id", "key", "uuid"].iter().find_map(|f| row.get(*f).filter(|v| !v.is_null())) {
                Some(id) => format!("id {id}"),
                None => format!("{} {}", json!(p.label), json!(detail)),
            };
            let n = seen.entry(base.clone()).or_default();
            *n += 1;
            let key = if *n == 1 { base } else { format!("{base} #{n}") };
            Entry { label: p.label, key, detail, value: p.value, rank: k + 1, was: None, new: false, row }
        })
        .collect()
}

/// Moves since the order last changed: from what the panel showed, kept
/// while the order holds, so `▲2` stays until the next reorder.
pub fn carry(now: &mut [Entry], shown: Option<&[Entry]>) {
    let Some(old) = shown else { return };
    let same = old.len() == now.len() && old.iter().zip(now.iter()).all(|(a, b)| a.key == b.key);
    for e in now.iter_mut() {
        match old.iter().find(|o| o.key == e.key) {
            Some(o) if same => (e.was, e.new) = (o.was, o.new),
            Some(o) => (e.was, e.new) = (Some(o.rank), false),
            None => (e.was, e.new) = (None, true),
        }
    }
}

/// "#1 Acme Ltd · acme.example · $12.4k · ▲2, was #3".
pub fn caption(e: &Entry, fmt: &NumFmt) -> String {
    let mut parts = vec![format!("#{} {}", e.rank, e.label)];
    parts.extend(e.detail.clone());
    parts.push(fmt_num(e.value, fmt));
    match (e.new, e.was) {
        (true, _) => parts.push("new".into()),
        (_, Some(w)) if w != e.rank => parts.push(format!("{}, was #{w}", e.moved())),
        (_, Some(_)) => parts.push("═ same place".into()),
        _ => {}
    }
    parts.join(" · ")
}

pub fn json(e: &Entry) -> Value {
    json!({"rank": e.rank, "prev_rank": e.was, "new": e.new, "moved": e.moved(), "label": e.label, "detail": e.detail, "value": e.value})
}
