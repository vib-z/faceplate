//! A changelog: entries newest first along a rail, a release's notes in
//! Markdown, and an incident's status on its way to resolved.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::dash::charts_model::{DAY_NAMES, MONTH_NAMES, civil_from_days, days_from_civil, weekday};
use crate::dash::collab::{epoch, epoch_ms};
use crate::dash::mapping::{Expr, NumFmt, display};

/// An incident's stages, in order.
pub const STAGES: [&str; 4] = ["investigating", "identified", "monitoring", "resolved"];

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub version: Option<String>,
    /// Unix seconds.
    pub at: Option<i64>,
    /// Unix milliseconds, for `--json`: entries in one second stay apart.
    pub at_ms: Option<i64>,
    pub tag: Option<String>,
    pub title: Option<String>,
    /// Markdown.
    pub body: String,
    /// An incident's stage, as written.
    pub status: Option<String>,
    pub row: Value,
}

pub fn evaluate(items: Vec<Value>, fields: &BTreeMap<&'static str, Expr>) -> Vec<Entry> {
    let text = |role: &str, r: &Value| {
        let v = fields.get(role).map_or(Value::Null, |e| e.at(r, 0));
        Some(crate::translate::clean(&display(&v, &NumFmt::default())).trim().to_string()).filter(|s| !s.is_empty() && s != "—")
    };
    let mut out: Vec<(Option<i64>, Entry)> = items
        .into_iter()
        .map(|r| (fields.get("date").and_then(|e| epoch_ms(&e.at(&r, 0))), r))
        .map(|(ms, r)| (ms, Entry {
            version: text("version", &r).map(|s| s.replace('\n', " ")),
            at: fields.get("date").and_then(|e| epoch(&e.at(&r, 0))),
            at_ms: ms,
            tag: text("tag", &r).map(|s| s.replace('\n', " ")),
            title: text("title", &r).map(|s| s.replace('\n', " ")),
            body: fields.get("body").map(|e| e.at(&r, 0)).and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
            status: text("status", &r).map(|s| s.to_lowercase()),
            row: r,
        }))
        .collect();
    // Newest first, to the millisecond; undated entries keep their order
    // after the dated.
    out.sort_by_key(|(ms, _)| std::cmp::Reverse(ms.unwrap_or(i64::MIN)));
    out.into_iter().map(|(_, e)| e).collect()
}

/// Unix seconds' day on the local calendar, in days since 1970.
pub fn day_of(t: i64) -> i64 {
    match jiff::Timestamp::from_second(t) {
        Ok(ts) => {
            let d = ts.to_zoned_datetime(crate::dash::collab::local()).date();
            days_from_civil(i64::from(d.year()), d.month() as u32, d.day() as u32)
        }
        Err(_) => t.div_euclid(86_400),
    }
}

impl Entry {
    /// Its stage among `STAGES`, when it is an incident.
    pub fn stage(&self) -> Option<usize> {
        let s = self.status.as_deref()?;
        STAGES.iter().position(|x| *x == s)
    }

    /// An incident not yet resolved.
    pub fn open(&self) -> bool {
        self.stage().is_some_and(|s| s < STAGES.len() - 1)
    }

    /// Who it is across a fetch: its name and its day.
    pub fn key(&self) -> String {
        format!("{} {}", self.name(), self.at.map_or(0, day_of))
    }

    /// What it is called: the version, else the title.
    pub fn name(&self) -> String {
        self.version.clone().or_else(|| self.title.clone()).unwrap_or_else(|| "entry".into())
    }

    /// Its changes: the bullets of its notes, or one for notes without.
    pub fn changes(&self) -> usize {
        let bullets = self
            .body
            .lines()
            .map(str::trim_start)
            .filter(|l| l.starts_with("- ") || l.starts_with("* ") || l.starts_with("+ ") || l.split_once(". ").is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())))
            .count();
        if bullets == 0 && !self.body.trim().is_empty() { 1 } else { bullets }
    }

    /// "5 Dec", with the year when it is not `now`'s.
    pub fn day(&self, now: i64) -> Option<String> {
        let (y, m, d) = civil_from_days(day_of(self.at?));
        let this = civil_from_days(day_of(now)).0;
        Some(if y == this { format!("{d} {}", MONTH_NAMES[m as usize - 1]) } else { format!("{d} {} {y}", MONTH_NAMES[m as usize - 1]) })
    }

    /// "Sat 5 Dec 2026"
    pub fn date(&self) -> Option<String> {
        let days = day_of(self.at?);
        let (y, m, d) = civil_from_days(days);
        Some(format!("{} {d} {} {y}", DAY_NAMES[weekday(days)], MONTH_NAMES[m as usize - 1]))
    }

    /// The header's parts: `v4.2`, `5 Dec`, `[New]`.
    pub fn head_parts(&self, now: i64) -> Vec<String> {
        let mut parts = vec![self.name()];
        parts.extend(self.day(now));
        parts.extend(self.tag.as_ref().map(|t| format!("[{t}]")));
        parts
    }

    /// The header: `v4.2 · 5 Dec · [New]`.
    pub fn head(&self, now: i64) -> String {
        self.head_parts(now).join(" · ")
    }
}

/// Hover and the inspector: `v4.2 · Sat 5 Dec 2026 · 6 changes`.
pub fn caption(e: &[Entry], k: usize) -> Option<String> {
    let x = e.get(k)?;
    let mut parts = vec![x.name()];
    parts.extend(x.date());
    match &x.status {
        Some(s) => parts.push(s.clone()),
        None => parts.push(crate::dash::collab::count(x.changes(), "change", "changes")),
    }
    Some(parts.join(" · "))
}

pub fn summary(e: &[Entry]) -> String {
    match e.first() {
        Some(x) => format!("{} entries, the newest {}", e.len(), x.name()),
        None => "no entries".into(),
    }
}

pub fn json(e: &[Entry]) -> Value {
    json!({"entries": e.iter().map(|x| json!({
        "version": x.version,
        "date": x.at.map(|t| {
            let (y, m, d) = civil_from_days(day_of(t));
            format!("{y:04}-{m:02}-{d:02}")
        }),
        "at_ms": x.at_ms,
        "tag": x.tag,
        "title": x.title,
        "body": x.body,
        "status": x.status,
        "changes": x.changes(),
    })).collect::<Vec<_>>()})
}
