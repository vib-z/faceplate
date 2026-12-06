//! A cohort table: a heatmap with `cohort = true`. A row per cohort, a
//! column per period; each cell reads as a share of the cohort's first
//! period, so counts and percentages both work. Periods a cohort has not
//! reached yet stay blank.

use serde_json::{Value, json};

use crate::dash::charts_model::{Pick, matrix, parse_day};
use crate::dash::mapping::{NumFmt, fmt_num};
use crate::dash::spec::Panel;

#[derive(Debug, Clone, PartialEq)]
pub struct Cohort {
    pub cohorts: Vec<String>,
    pub periods: Vec<String>,
    /// Each cell's value as given: `cells[cohort][period]`; None where the
    /// cohort has no value yet.
    pub cells: Vec<Vec<Option<f64>>>,
}

pub fn evaluate(panel: &Panel, rows: &[&Value], skip: usize) -> Cohort {
    let m = matrix(panel, rows, skip, Pick::Cell);
    // The first period is the baseline, so the periods go in their own
    // order, not the order the rows happen to name them in.
    let order = period_order(&m.series);
    Cohort {
        cohorts: m.labels,
        periods: order.iter().map(|&c| m.series[c].clone()).collect(),
        cells: m.values.iter().map(|row| order.iter().map(|&c| row.get(c).copied().flatten()).collect()).collect(),
    }
}

/// The order periods run in: by the number in each label when every label
/// is the same words around one number (`W0`, `W1`, `week 12`, `3`), else
/// by date when every label is a date, else as the rows name them.
fn period_order(periods: &[String]) -> Vec<usize> {
    let num = |s: &str| -> Option<(String, i64)> {
        let start = s.find(|c: char| c.is_ascii_digit())?;
        let end = s[start..].find(|c: char| !c.is_ascii_digit()).map_or(s.len(), |e| start + e);
        if s[end..].contains(|c: char| c.is_ascii_digit()) {
            return None;
        }
        Some((format!("{}#{}", &s[..start], &s[end..]), s[start..end].parse().ok()?))
    };
    let mut idx: Vec<usize> = (0..periods.len()).collect();
    let keys: Option<Vec<(String, i64)>> = periods.iter().map(|p| num(p.trim())).collect();
    if let Some(k) = keys.filter(|k| k.iter().all(|x| x.0 == k[0].0)) {
        idx.sort_by_key(|&c| k[c].1);
    } else if let Some(d) = periods.iter().map(|p| parse_day(p.trim())).collect::<Option<Vec<i64>>>() {
        idx.sort_by_key(|&c| d[c]);
    }
    idx
}

impl Cohort {
    /// A cohort's size: its first period's value.
    pub fn size(&self, r: usize) -> Option<f64> {
        self.cells.get(r)?.first().copied().flatten().filter(|v| *v > 0.0)
    }

    /// A cell as a percent of its cohort's size.
    pub fn share(&self, r: usize, c: usize) -> Option<f64> {
        Some(self.cells.get(r)?.get(c).copied().flatten()? / self.size(r)? * 100.0)
    }

    /// A period's share across the cohorts that reached it, weighted by
    /// their sizes: everyone still there over everyone who started.
    pub fn average(&self, c: usize) -> Option<f64> {
        let (mut kept, mut all) = (0.0, 0.0);
        for r in 0..self.cohorts.len() {
            if let (Some(v), Some(n)) = (self.cells[r].get(c).copied().flatten(), self.size(r)) {
                kept += v;
                all += n;
            }
        }
        (all > 0.0).then(|| kept / all * 100.0)
    }

    pub fn len(&self) -> usize {
        self.cohorts.len() * self.periods.len().max(1)
    }

    /// Item `k` as its cohort and period.
    pub fn at(&self, k: usize) -> (usize, usize) {
        let n = self.periods.len().max(1);
        (k / n, k % n)
    }

    /// `W48 · W3 · 41% · 494 of 1,204`.
    pub fn caption(&self, k: usize, fmt: &NumFmt) -> Option<String> {
        let (r, c) = self.at(k);
        let head = format!("{} · {}", self.cohorts.get(r)?, self.periods.get(c)?);
        Some(match (self.share(r, c), self.cells[r].get(c).copied().flatten(), self.size(r)) {
            (Some(s), Some(v), Some(n)) => {
                let odd = match s {
                    s if s < 0.0 => " · below zero",
                    s if s > 100.0 => " · more than the cohort started with",
                    _ => "",
                };
                format!("{head} · {} · {} of {}{odd}", pct(s), fmt_num(v, fmt), fmt_num(n, fmt))
            }
            // No baseline count: the share is unknown, not zero.
            (_, Some(v), None) => format!("{head} · {} · no {} count to compare with", fmt_num(v, fmt), self.periods[0]),
            _ => format!("{head} · not reached yet"),
        })
    }

    /// `W1 62% · W4 41% · W8 18% avg`: the averages at the second period,
    /// the middle one and the last.
    pub fn summary(&self) -> String {
        let n = self.periods.len();
        let mut picks: Vec<usize> = [1, n / 2, n.saturating_sub(1)].into_iter().filter(|&c| c > 0 && c < n).collect();
        picks.dedup();
        let parts: Vec<String> =
            picks.iter().filter_map(|&c| Some(format!("{} {}", self.periods[c], pct(self.average(c)?)))).collect();
        if parts.is_empty() { format!("{} cohorts", self.cohorts.len()) } else { format!("{} avg", parts.join(" · ")) }
    }

    /// Shares as computed, unrounded: 9,999 of 10,000 is 99.99.
    pub fn json(&self) -> Value {
        json!({
            "cohorts": (0..self.cohorts.len()).map(|r| json!({"cohort": self.cohorts[r], "size": self.size(r)})).collect::<Vec<_>>(),
            "periods": self.periods,
            "cells": (0..self.cohorts.len()).map(|r| (0..self.periods.len()).map(|c| self.share(r, c)).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "values": self.cells,
            "average": (0..self.periods.len()).map(|c| self.average(c)).collect::<Vec<_>>(),
        })
    }
}

/// A share as a whole percent, `62%`, that reads 0% or 100% only when it
/// is: 0.01% is `<1%`, 99.99% `>99%`, 100.2% `>100%`, −0.2% `<0%`.
pub fn pct(v: f64) -> String {
    let r = v.round();
    match v {
        v if r == 0.0 && v > 0.0 => "<1%".into(),
        v if r == 0.0 && v < 0.0 => "<0%".into(),
        v if r == 100.0 && v < 100.0 => ">99%".into(),
        v if r == 100.0 && v > 100.0 => ">100%".into(),
        _ => format!("{}%", r as i64),
    }
}

/// The shade for a share: █ from 80%, ▓ from 50%, ▒ from 25%, ░ above 0.
pub fn shade(v: f64) -> char {
    match v {
        v if v >= 80.0 => '█',
        v if v >= 50.0 => '▓',
        v if v >= 25.0 => '▒',
        v if v > 0.0 => '░',
        _ => ' ',
    }
}
