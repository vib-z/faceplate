//! Badges: pills of a glyph, a word and a count, on lines that wrap.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::dash::mapping::{Expr, NumFmt, display, fmt_num, to_number};

#[derive(Debug, Clone, PartialEq)]
pub struct Badge {
    /// The word: `open`, `blocked`.
    pub label: Option<String>,
    pub value: Option<f64>,
    /// The count as it reads: `12`, `+12%`.
    pub text: String,
    /// A state word apart from the label, lowercased.
    pub state: Option<String>,
    /// Waiting on the owner.
    pub waiting: bool,
    pub row: Value,
}

pub fn evaluate(items: Vec<Value>, fields: &BTreeMap<&'static str, Expr>, fmt: &NumFmt) -> Vec<Badge> {
    // An object of counts, `{"open": 12, "blocked": 2}`, is a badge a key.
    let items = match items.as_slice() {
        [Value::Object(o)] if !o.is_empty() && o.values().all(Value::is_number) => {
            o.iter().map(|(k, v)| json!({"label": k, "count": v})).collect()
        }
        _ => items,
    };
    let word = |v: &Value| {
        Some(crate::translate::clean(&display(v, &NumFmt::default())).trim().replace('\n', " ")).filter(|s| !s.is_empty() && s != "—")
    };
    items
        .into_iter()
        .map(|r| {
            let at = |role: &str| fields.get(role).map_or(Value::Null, |e| e.at(&r, 0));
            let v = at("value");
            let value = to_number(&v).filter(|n| n.is_finite());
            let text = match (&v, value) {
                (Value::String(s), _) if !s.trim().is_empty() => crate::translate::clean(s).trim().replace('\n', " "),
                (_, Some(n)) => fmt_num(n, fmt),
                _ => "—".into(),
            };
            let waiting = match at("waiting") {
                Value::Bool(b) => b,
                Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0),
                Value::String(s) => matches!(s.trim().to_lowercase().as_str(), "yes" | "true" | "1"),
                _ => false,
            };
            Badge { label: word(&at("label")), value, text, state: word(&at("state")).map(|s| s.to_lowercase()), waiting, row: r }
        })
        .collect()
}

impl Badge {
    /// Who it is across a fetch.
    pub fn key(&self) -> String {
        self.label.clone().unwrap_or_else(|| format!("#{}", self.text))
    }

    /// A count written with a sign: true for up, false for down.
    pub fn sign(&self) -> Option<bool> {
        match self.text.chars().next() {
            Some('+') => Some(true),
            Some('-' | '−') if self.value != Some(0.0) => Some(false),
            _ => None,
        }
    }

    /// Nothing counted.
    pub fn zero(&self) -> bool {
        self.value == Some(0.0) && self.sign().is_none()
    }
}

/// Hover: `blocked 2 · waiting on you`.
pub fn caption(b: &[Badge], k: usize) -> Option<String> {
    let x = b.get(k)?;
    let mut s = match &x.label {
        Some(l) => format!("{l} {}", x.text),
        None => x.text.clone(),
    };
    if let Some(st) = x.state.as_ref().filter(|st| Some(*st) != x.label.as_ref()) {
        s.push_str(&format!(" · {st}"));
    }
    if x.waiting {
        s.push_str(" · waiting on you");
    }
    Some(s)
}

pub fn summary(b: &[Badge]) -> String {
    b.iter().map(|x| x.label.as_ref().map_or(x.text.clone(), |l| format!("{l} {}", x.text))).collect::<Vec<_>>().join(" · ")
}

pub fn json(b: &[Badge]) -> Value {
    json!({"badges": b.iter().map(|x| json!({
        "label": x.label,
        "value": x.value,
        "text": x.text,
        "state": x.state,
        "waiting": x.waiting,
    })).collect::<Vec<_>>()})
}
