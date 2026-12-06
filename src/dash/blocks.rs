//! Dashboard-level blocks, after shadcn's blocks: range toggles on charts,
//! metric tabs that drive a chart, tab groups, board filters, a sidebar,
//! the inspector's history and a bento grid. The spec parts are compiled
//! once here; everything here is pure. Drawing is in `ui/blocks.rs`.

use anyhow::{Result, bail};
use serde_json::Value;

use super::mapping::Expr;
use super::spec::{Kind, PanelSpec};

/// One choice of a range toggle: its name as written (`30d`) and its span
/// in seconds; `None` is `all`.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub name: String,
    pub secs: Option<u64>,
}

impl Span {
    /// "last 30 days", "last 12 hours", "all time": in the unit as written.
    pub fn words(&self) -> String {
        if self.secs.is_none() {
            return "all time".into();
        }
        let (n, unit) = self.name.split_at(self.name.find(|c: char| !c.is_ascii_digit()).unwrap_or(0));
        let unit = match unit {
            "s" => "second",
            "m" => "minute",
            "h" => "hour",
            "d" => "day",
            "w" => "week",
            "mo" => "month",
            _ => "year",
        };
        match n.parse::<u64>().unwrap_or(1) {
            1 => format!("last {unit}"),
            n => format!("last {n} {unit}s"),
        }
    }
}

/// A panel's range toggle: the spans, the time of each row, and the span on
/// show (switched by the owner, so it lives with the compiled panel).
#[derive(Debug, Clone)]
pub struct Range {
    pub spans: Vec<Span>,
    pub by: Expr,
    pub active: usize,
}

impl Range {
    pub fn span(&self) -> &Span {
        &self.spans[self.active]
    }
}

/// The blocks part of a compiled panel.
#[derive(Debug, Clone, Default)]
pub struct PanelCfg {
    pub range: Option<Range>,
}

impl PanelCfg {
    /// The paths a block reads in each row, which walk the panel's rows.
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        self.range.iter().map(|r| &r.by)
    }
}

/// A span name: `90s`, `12h`, `7d`, `4w`, `3mo`, `1y`, or `all`.
pub fn parse_span(s: &str) -> Result<Span> {
    let t = s.trim();
    if t == "all" {
        return Ok(Span { name: t.into(), secs: None });
    }
    let (n, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len()));
    let n: u64 = n.parse().map_err(|_| anyhow::anyhow!("range {s:?}: write a number and a unit, such as 30d"))?;
    let unit = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        "w" => 86_400 * 7,
        "mo" => 86_400 * 30,
        "y" => 86_400 * 365,
        _ => bail!("range {s:?}: the unit is s, m, h, d, w, mo or y (or the range is all)"),
    };
    if n == 0 {
        bail!("range {s:?} is empty");
    }
    Ok(Span { name: t.into(), secs: Some(n * unit) })
}

/// Kinds whose rows can be windowed: the ones evaluated from `[]` rows.
fn windows(kind: Kind) -> bool {
    !kind.is_collab()
        && !matches!(
            kind,
            Kind::Timeline | Kind::Uptime | Kind::Map | Kind::Flow | Kind::Text | Kind::Typewriter | Kind::Image | Kind::Clock
        )
}

pub fn compile(what: &str, p: &PanelSpec) -> Result<PanelCfg> {
    let range = match (&p.range_by, p.ranges.is_empty()) {
        (None, true) if p.range.is_none() => None,
        (None, _) => bail!("{what}: ranges need range_by, the time of each row (days[].date)"),
        (Some(_), true) => bail!("{what}: range_by needs ranges, such as [\"7d\", \"30d\", \"90d\"]"),
        (Some(by), false) => {
            if !windows(p.kind) {
                bail!("{what}: a {:?} panel has no rows to window; ranges work on charts, tables and numbers", p.kind);
            }
            let spans = p.ranges.iter().map(|s| parse_span(s)).collect::<Result<Vec<_>>>().map_err(|e| e.context(what.to_string()))?;
            if spans.len() > 9 {
                bail!("{what}: at most 9 ranges");
            }
            for (k, s) in spans.iter().enumerate() {
                if spans[..k].iter().any(|o| o.name == s.name) {
                    bail!("{what}: range {:?} is listed twice", s.name);
                }
            }
            let active = match &p.range {
                Some(r) => spans
                    .iter()
                    .position(|s| s.name == r.trim())
                    .ok_or_else(|| anyhow::anyhow!("{what}: range {r:?} is not one of ranges"))?,
                None => spans.len() - 1,
            };
            let by = Expr::parse(by).map_err(|e| e.context(what.to_string()))?;
            Some(Range { spans, by, active })
        }
    };
    Ok(PanelCfg { range })
}

/// Which window a ranged panel is evaluated in: a range (None: the one on
/// show) and how many windows back from the newest row (0: the window
/// itself, 1: the one before it, for the delta).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct At {
    pub span: Option<usize>,
    pub back: u32,
}

/// The rows inside a range window. Rows without a readable time cannot be
/// placed, so a window leaves them out; `all` keeps every row and has
/// nothing before it. A window before with fewer rows than the window on
/// show is partial (the data starts inside it): it is left empty, so no
/// change is measured against part of a window.
pub fn window<'a>(cfg: &PanelCfg, rows: Vec<&'a Value>, skip: usize, at: At) -> Vec<&'a Value> {
    let Some(r) = &cfg.range else { return rows };
    let back = at.back;
    let span = at.span.and_then(|k| r.spans.get(k)).unwrap_or(r.span());
    let Some(secs) = span.secs else {
        return if back == 0 { rows } else { vec![] };
    };
    let at: Vec<Option<i64>> = rows.iter().map(|row| super::collab::epoch(&r.by.at(row, skip))).collect();
    let Some(newest) = at.iter().flatten().max().copied() else { return vec![] };
    let span = secs as i64;
    let inside = |back: u32, t: &Option<i64>| {
        let end = newest - span * i64::from(back);
        t.is_some_and(|t| t > end - span && t <= end)
    };
    if back > 0 && at.iter().filter(|t| inside(back, t)).count() < at.iter().filter(|t| inside(0, t)).count() {
        return vec![];
    }
    rows.into_iter().zip(at).filter(|(_, t)| inside(back, t)).map(|(row, _)| row).collect()
}

/// The sum a range caption reports: a number's value, a series' points,
/// or every shown cell of a chart with several series.
pub fn total(d: &super::model::PanelData, hidden: &dyn Fn(&str) -> bool) -> Option<f64> {
    use super::model::PanelData;
    let t = match d {
        PanelData::Kpi(v) => super::mapping::to_number(v)?,
        PanelData::Series(pts) => pts.iter().map(|p| p.value).sum(),
        PanelData::Matrix(m) => (0..m.series.len())
            .filter(|s| !hidden(&m.series[*s]))
            .map(|s| (0..m.labels.len()).map(|l| m.values[l][s].unwrap_or(0.0)).sum::<f64>())
            .sum(),
        PanelData::Scorecard(s) => s.value,
        _ => return None,
    };
    t.is_finite().then_some(t)
}

/// A change as glyph, sign and percent: `▲ +8.1%`, `▼ −2.0%`, `■ 0.0% flat`,
/// `▲ new` from nothing; None when there is nothing to compare.
pub fn delta(now: f64, before: Option<f64>) -> Option<(String, std::cmp::Ordering)> {
    use std::cmp::Ordering;
    let b = before.filter(|b| b.is_finite())?;
    if !now.is_finite() {
        return None;
    }
    if b == 0.0 {
        return (now != 0.0).then(|| ("▲ new".to_string(), Ordering::Greater));
    }
    let pct = (now - b) / b.abs() * 100.0;
    Some(match pct {
        p if p.abs() < 0.05 => ("■ 0.0% flat".into(), Ordering::Equal),
        p if p > 0.0 => (format!("▲ +{}", pct_text(p)), Ordering::Greater),
        p => (format!("▼ −{}", pct_text(-p)), Ordering::Less),
    })
}

/// A percent with one decimal, or none from 1,000% up.
fn pct_text(p: f64) -> String {
    if p >= 1000.0 {
        format!("{}%", super::mapping::fmt_num(p.round(), &super::mapping::NumFmt::default()))
    } else {
        format!("{p:.1}%")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cfg(ranges: &[&str], active: usize) -> PanelCfg {
        PanelCfg {
            range: Some(Range {
                spans: ranges.iter().map(|s| parse_span(s).unwrap()).collect(),
                by: Expr::parse("days[].date").unwrap(),
                active,
            }),
        }
    }

    #[test]
    fn spans_read_their_units_and_say_their_window_in_words() {
        assert_eq!(parse_span("7d").unwrap().secs, Some(7 * 86_400));
        assert_eq!(parse_span("3mo").unwrap().secs, Some(90 * 86_400));
        assert_eq!(parse_span("all").unwrap().secs, None);
        assert_eq!(parse_span("30d").unwrap().words(), "last 30 days");
        assert_eq!(parse_span("7d").unwrap().words(), "last 7 days", "not a week: the unit as written");
        assert_eq!(parse_span("3mo").unwrap().words(), "last 3 months");
        assert_eq!(parse_span("1w").unwrap().words(), "last week");
        assert_eq!(parse_span("12h").unwrap().words(), "last 12 hours");
        assert_eq!(parse_span("all").unwrap().words(), "all time");
        for bad in ["", "d", "0d", "7x", "-1d", "7 d"] {
            assert!(parse_span(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_window_ends_at_the_newest_row_and_the_one_before_follows_it() {
        let days: Vec<Value> = (1..=20).map(|d| json!({"date": format!("2026-06-{d:02}"), "n": d})).collect();
        let rows: Vec<&Value> = days.iter().collect();
        let n = |c: &PanelCfg, back| -> Vec<i64> {
            window(c, rows.clone(), 2, At { span: None, back }).iter().map(|r| r["n"].as_i64().unwrap()).collect()
        };
        assert_eq!(n(&cfg(&["7d", "all"], 0), 0), (14..=20).collect::<Vec<_>>());
        assert_eq!(n(&cfg(&["7d", "all"], 0), 1), (7..=13).collect::<Vec<_>>());
        assert_eq!(n(&cfg(&["7d", "all"], 0), 3), Vec::<i64>::new(), "before the data starts");
        assert_eq!(n(&cfg(&["14d"], 0), 1), Vec::<i64>::new(), "6 rows before 14: partial, no change");
        assert_eq!(n(&cfg(&["7d", "all"], 1), 0).len(), 20, "all keeps every row");
        assert!(n(&cfg(&["7d", "all"], 1), 1).is_empty(), "all has nothing before it");
        // Newest-first data and rows with no time: the window is by time.
        let mut mixed = days.clone();
        mixed.reverse();
        mixed.push(json!({"date": "not a date", "n": 99}));
        let rows: Vec<&Value> = mixed.iter().collect();
        let got: Vec<i64> = window(&cfg(&["3d"], 0), rows.clone(), 2, At::default()).iter().map(|r| r["n"].as_i64().unwrap()).collect();
        assert_eq!(got, [20, 19, 18]);
        // Another range than the one on show, for its total.
        let other = window(&cfg(&["3d", "7d"], 0), rows, 2, At { span: Some(1), back: 0 });
        assert_eq!(other.len(), 7);
    }

    #[test]
    fn deltas_carry_a_glyph_a_sign_and_never_divide_by_nothing() {
        assert_eq!(delta(108.1, Some(100.0)).unwrap().0, "▲ +8.1%");
        assert_eq!(delta(98.0, Some(100.0)).unwrap().0, "▼ −2.0%");
        assert_eq!(delta(100.0, Some(100.0)).unwrap().0, "■ 0.0% flat");
        assert_eq!(delta(5.0, Some(0.0)).unwrap().0, "▲ new");
        assert_eq!(delta(0.0, Some(0.0)), None);
        assert_eq!(delta(5.0, None), None);
        assert_eq!(delta(f64::NAN, Some(1.0)), None);
        assert_eq!(delta(1.0, Some(f64::INFINITY)), None);
        assert_eq!(delta(-50.0, Some(-100.0)).unwrap().0, "▲ +50.0%", "against the size of the base");
        assert_eq!(delta(30_000.0, Some(1.0)).unwrap().0, "▲ +2,999,900%");
    }
}
