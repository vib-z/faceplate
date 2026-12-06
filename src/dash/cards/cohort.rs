//! A cohort table: a heatmap with `cohort = true`. A row per cohort, a
//! column per period; each cell reads as a share of the cohort's first
//! period, so counts and percentages both work. Periods a cohort has not
//! reached yet stay blank.

use serde_json::{Value, json};

use crate::dash::charts_model::{Pick, matrix};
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
    Cohort { cohorts: m.labels, periods: m.series, cells: m.values }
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
            (Some(s), Some(v), Some(n)) => format!("{head} · {} · {} of {}", pct(s), fmt_num(v, fmt), fmt_num(n, fmt)),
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

    pub fn json(&self) -> Value {
        let round = |v: Option<f64>| v.map(|v| (v * 10.0).round() / 10.0);
        json!({
            "cohorts": (0..self.cohorts.len()).map(|r| json!({"cohort": self.cohorts[r], "size": self.size(r)})).collect::<Vec<_>>(),
            "periods": self.periods,
            "cells": (0..self.cohorts.len()).map(|r| (0..self.periods.len()).map(|c| round(self.share(r, c))).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "values": self.cells,
            "average": (0..self.periods.len()).map(|c| round(self.average(c))).collect::<Vec<_>>(),
        })
    }
}

/// A share as a whole percent: `62%`.
pub fn pct(v: f64) -> String {
    format!("{}%", v.round() as i64)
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
