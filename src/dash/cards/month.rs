//! A month grid: a calendar panel with `month = true` reads its latest month
//! as seven columns of days, each with its value, and a total per week.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::dash::charts_model::{DAY_NAMES, MONTH_NAMES, civil_from_days, days_from_civil, parse_day, weekday};
use crate::dash::mapping::{Format, NumFmt, fmt_num};
use crate::dash::spec::Panel;

#[derive(Debug, Clone, PartialEq)]
pub struct Month {
    /// The 1st, in days since 1970.
    pub first: i64,
    /// Each day's value; None where no row fell on it.
    pub values: Vec<Option<f64>>,
    /// The rows behind each day.
    pub events: Vec<usize>,
    /// Labels written as dates that are none, such as 2025-02-31: left
    /// out, and said so.
    pub bad: Vec<String>,
}

/// Written as YYYY-MM-DD, whether or not it is a real date.
fn date_shaped(s: &str) -> bool {
    s.len() >= 10 && s.bytes().take(10).enumerate().all(|(k, b)| if k == 4 || k == 7 { b == b'-' } else { b.is_ascii_digit() })
}

/// The month of the latest dated row, by the day each falls on in the
/// board's zone. Rows on the same day add up.
pub fn evaluate(panel: &Panel, rows: &[&Value], skip: usize) -> Month {
    let mut by_day: BTreeMap<i64, (f64, usize)> = BTreeMap::new();
    let mut bad = vec![];
    for p in crate::dash::model::series(panel, rows, skip) {
        match parse_day(&p.label) {
            Some(d) if p.value.is_finite() => {
                let e = by_day.entry(d).or_default();
                e.0 += p.value;
                e.1 += p.rows.len().max(1);
            }
            None if date_shaped(&p.label) => bad.push(p.label),
            _ => {}
        }
    }
    let Some(&last) = by_day.keys().next_back() else {
        return Month { first: 0, values: vec![], events: vec![], bad };
    };
    let (y, m, _) = civil_from_days(last);
    let first = days_from_civil(y, m, 1);
    let next = if m == 12 { days_from_civil(y + 1, 1, 1) } else { days_from_civil(y, m + 1, 1) };
    let day = |d: i64| by_day.get(&d);
    Month {
        first,
        values: (first..next).map(|d| day(d).map(|e| e.0)).collect(),
        events: (first..next).map(|d| day(d).map_or(0, |e| e.1)).collect(),
        bad,
    }
}

impl Month {
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Blank cells before the 1st: Monday is the first column.
    pub fn lead(&self) -> usize {
        weekday(self.first)
    }

    pub fn weeks(&self) -> usize {
        (self.lead() + self.len()).div_ceil(7)
    }

    /// The week row and weekday column of day `k` (0 is the 1st).
    pub fn at(&self, k: usize) -> (usize, usize) {
        ((self.lead() + k) / 7, (self.lead() + k) % 7)
    }

    /// The days of week row `w`, as indexes into `values`.
    pub fn days_of(&self, w: usize) -> std::ops::Range<usize> {
        let start = (w * 7).saturating_sub(self.lead());
        let end = ((w + 1) * 7).saturating_sub(self.lead()).min(self.len());
        start..end.max(start)
    }

    /// A month with a loss reads as gains and losses: signs, ▲ and ▼.
    pub fn signed(&self) -> bool {
        self.values.iter().flatten().any(|v| *v < 0.0)
    }

    pub fn total(&self) -> f64 {
        self.values.iter().flatten().sum()
    }

    /// A week's total, None when no day in it has a value.
    pub fn week(&self, w: usize) -> Option<f64> {
        let vals: Vec<f64> = self.days_of(w).filter_map(|k| self.values[k]).collect();
        (!vals.is_empty()).then(|| vals.iter().sum())
    }

    pub fn up(&self) -> usize {
        self.values.iter().flatten().filter(|v| **v > 0.0).count()
    }

    pub fn down(&self) -> usize {
        self.values.iter().flatten().filter(|v| **v < 0.0).count()
    }

    /// The day with the highest value; the first of equals.
    pub fn best(&self) -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        for (k, v) in self.values.iter().enumerate() {
            if let Some(v) = *v
                && best.is_none_or(|b| v > b.1)
            {
                best = Some((k, v));
            }
        }
        best.map(|b| b.0)
    }

    /// The latest day with a value.
    pub fn latest(&self) -> Option<usize> {
        self.values.iter().rposition(Option::is_some)
    }

    pub fn day(&self, k: usize) -> i64 {
        self.first + k as i64
    }

    /// "Dec"
    pub fn name(&self) -> &'static str {
        MONTH_NAMES[civil_from_days(self.first).1 as usize - 1]
    }

    /// "Wed 9 Dec"
    pub fn date(&self, k: usize) -> String {
        format!("{} {} {}", DAY_NAMES[weekday(self.day(k))], k + 1, self.name())
    }

    /// "2026-12-09"
    pub fn iso(&self, k: usize) -> String {
        let (y, m, d) = civil_from_days(self.day(k));
        format!("{y:04}-{m:02}-{d:02}")
    }

    /// Hover: `Wed 9 Dec · +$1,100.00 · 3 events`.
    pub fn caption(&self, k: usize, fmt: &NumFmt) -> Option<String> {
        if k >= self.len() {
            return None;
        }
        Some(match self.values[k] {
            Some(v) => {
                let n = self.events[k];
                format!("{} · {} · {n} {}", self.date(k), exact(v, fmt, self.signed()), if n == 1 { "event" } else { "events" })
            }
            None => format!("{} · no data", self.date(k)),
        })
    }

    /// The footer and the one line, whole parts:
    /// `Dec +$4.2k · 14 up · 6 down · best 9 Dec +$1.1k`.
    pub fn parts(&self, fmt: &NumFmt) -> Vec<String> {
        if self.len() == 0 {
            return self.invalid().into_iter().collect();
        }
        let s = self.signed();
        let mut out = vec![format!("{} {}", self.name(), short(self.total(), fmt, s))];
        out.extend(self.invalid());
        if s {
            out.push(format!("{} up", self.up()));
            out.push(format!("{} down", self.down()));
        } else {
            let n = self.values.iter().flatten().filter(|v| **v > 0.0).count();
            out.push(format!("{n} {}", if n == 1 { "day" } else { "days" }));
        }
        if let Some(b) = self.best() {
            out.push(format!("best {} {} {}", b + 1, self.name(), short(self.values[b].unwrap_or(0.0), fmt, s)));
        }
        out
    }

    /// `2025-02-31 is no date, left out`, or how many.
    pub fn invalid(&self) -> Option<String> {
        match self.bad.as_slice() {
            [] => None,
            [one] => Some(format!("{} is no date, left out", one.get(..10).unwrap_or(one))),
            many => Some(format!("{} invalid dates left out", many.len())),
        }
    }

    pub fn summary(&self, fmt: &NumFmt) -> String {
        match self.parts(fmt) {
            p if p.is_empty() => "no dated rows".into(),
            p => p.join(" · "),
        }
    }

    pub fn json(&self) -> Value {
        let (y, m, _) = civil_from_days(self.first);
        let days: Vec<Value> = (0..self.len())
            .filter_map(|k| Some(json!({"date": self.iso(k), "value": self.values[k]?, "events": self.events[k]})))
            .collect();
        json!({
            "month": format!("{y:04}-{m:02}"),
            "days": days,
            "weeks": (0..self.weeks()).map(|w| self.week(w)).collect::<Vec<_>>(),
            "total": self.total(),
            "up": self.up(),
            "down": self.down(),
            "best": self.best().map(|b| json!({"date": self.iso(b), "value": self.values[b]})),
            "invalid_dates": self.bad,
        })
    }
}

/// A value in the panel's format, with `+` before a gain in a signed month
/// and `−` before a loss.
pub fn exact(v: f64, fmt: &NumFmt, signed: bool) -> String {
    sign(fmt_num(v, fmt), v, signed)
}

/// A value short, for a cell: `+1.1k`, `−340`, `$12k`.
pub fn short(v: f64, fmt: &NumFmt, signed: bool) -> String {
    if fmt.format == Format::Percent {
        return exact(v, fmt, signed);
    }
    let money = fmt.format == Format::Money;
    let compact = NumFmt { format: Format::Compact, prefix: fmt.prefix.clone().or(money.then(|| "$".into())), suffix: fmt.suffix.clone() };
    sign(fmt_num(v, &compact), v, signed)
}

fn sign(s: String, v: f64, signed: bool) -> String {
    match s.strip_prefix('-') {
        Some(rest) => format!("−{rest}"),
        None if signed && v > 0.0 => format!("+{s}"),
        None => s,
    }
}
