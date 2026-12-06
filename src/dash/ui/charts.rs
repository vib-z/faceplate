//! Drawing for the chart kinds in `charts_model`: histogram, stacked and
//! grouped bars, multi-series line and area, heatmap, calendar, scatter,
//! candles, bullet, waffle, funnel, treemap, scorecard, multiples and image.
//!
//! The same rules as the basic kinds: foreground colours from the palette
//! only (backgrounds stay as they are, except an image's half blocks), every
//! number printed as text somewhere, a compact form at small heights, and a
//! hit region for everything a pointer can select.

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    symbols,
    text::{Line, Span},
    widgets::{
        Axis, Block, BorderType, Chart, Dataset, GraphType, Paragraph, Wrap,
        canvas::{Canvas, Points},
    },
};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::motion::grow::{self, Motion};
use super::{Dash, Hit, nice_bounds};
use crate::dash::charts_model::{
    self as cm, BulletRow, Candle, DAY_NAMES, Dot, MONTH_NAMES, Matrix, Scorecard,
    Event, date_of, day_words, next_event, until_words, when,
};
use crate::dash::mapping::{Format, NumFmt, fmt_num};
use crate::dash::model::{PanelData, Point};
use crate::dash::spec::Kind;

use crate::motion::{EIGHTHS_H as HB, EIGHTHS_V as VB};
/// Shade levels 1 to 4; level 0 (nothing) is a dot in the line colour.
const SHADES: [&str; 5] = ["·", "░", "▒", "▓", "█"];
/// A heatmap cell no row gave a value: not a zero.
const NO_DATA: &str = "╌";
/// One glyph per series or category, so parts read without colour.
const MARKS: [&str; 6] = ["■", "●", "▲", "◆", "▼", "★"];
/// One fill per stacked series, for the same reason.
const FILLS: [&str; 4] = ["█", "▓", "▒", "░"];

/// Chart state that outlives a frame: hidden series and the image picker.
#[derive(Default)]
pub struct ChartsState {
    /// Hidden series by panel, by name (names survive a refresh, indexes may not).
    pub hidden: HashMap<usize, HashSet<String>>,
    /// The terminal's graphics protocol, probed once when a dashboard has an
    /// image; None draws images as text.
    pub picker: Option<ratatui_image::picker::Picker>,
    /// Encoded images by panel: the source and cell size they were made for.
    protocols: RefCell<HashMap<usize, (String, u64, u16, u16, ratatui_image::protocol::Protocol)>>,
    /// Tables and lists the user sorted or filtered, by panel.
    pub arrange: HashMap<usize, super::table::Arrange>,
    /// The panel whose filter is being typed.
    pub typing: Option<usize>,
    /// Histogram bins per drawn column at the last draw, by panel, so the
    /// caption of a merged column names all of its bins.
    merged: RefCell<HashMap<usize, usize>>,
    /// Layout a panel's draw made from its data at a size, by panel: the
    /// data revision and rect it was made for, and the work.
    memo: RefCell<HashMap<usize, (u64, Rect, Rc<dyn Any>)>>,
    /// Layouts `memo` has made, so a test counts work instead of timing it.
    made: Cell<usize>,
    /// Each table row's identity for ticks, by panel, with the data
    /// revision it was made for.
    ids: RefCell<HashMap<usize, (u64, Rc<Vec<String>>)>>,
}

impl Dash {
    /// Work a draw does from a panel's data and size alone, made once per
    /// data revision and size: hovers and ticks redraw from it.
    pub(super) fn memo<T: 'static>(&self, i: usize, r: Rect, make: impl FnOnce() -> T) -> Rc<T> {
        let rev = self.panels[i].rev;
        if let Some((k, at, v)) = self.charts.memo.borrow().get(&i)
            && (*k, *at) == (rev, r)
            && let Ok(v) = v.clone().downcast::<T>()
        {
            return v;
        }
        self.charts.made.set(self.charts.made.get() + 1);
        let v = Rc::new(make());
        self.charts.memo.borrow_mut().insert(i, (rev, r, v.clone()));
        v
    }

    /// Each row's identity for ticks in table panel `i`, once per revision.
    pub(super) fn record_ids(&self, i: usize) -> Rc<Vec<String>> {
        let rev = self.panels[i].rev;
        if let Some((k, v)) = self.charts.ids.borrow().get(&i)
            && *k == rev
        {
            return v.clone();
        }
        let v = Rc::new(match &self.panels[i].data {
            Ok(PanelData::Table { rows, .. }) => super::table::record_ids(rows),
            _ => vec![],
        });
        self.charts.ids.borrow_mut().insert(i, (rev, v.clone()));
        v
    }
}

/// Kinds whose items scroll with the wheel.
pub fn scrolls(k: Kind) -> bool {
    matches!(k, Kind::Stacked | Kind::Grouped | Kind::Bullet | Kind::Funnel | Kind::Multiples | Kind::Agenda | Kind::Timeline)
        || super::charts2::scrolls(k)
}

/// `s` in at most `w` terminal cells: whole letters, then "…" if cut.
pub(super) fn trunc(s: &str, w: usize) -> String {
    if cells(s) <= w {
        return s.to_string();
    }
    if w == 0 {
        return String::new();
    }
    let mut t = String::new();
    let mut used = 0;
    for g in Span::raw(s).styled_graphemes(Style::default()) {
        let gw = cells(g.symbol);
        if used + gw > w - 1 {
            break;
        }
        used += gw;
        t.push_str(g.symbol);
    }
    t.push('…');
    t
}

/// Terminal cells `s` takes: a wide letter is two, an accent none.
pub(super) fn cells(s: &str) -> usize {
    Span::raw(s).width()
}

pub(super) fn width(s: &str) -> u16 {
    u16::try_from(cells(s)).unwrap_or(u16::MAX)
}

/// Write `s` at (x, y), no wider than `max` cells.
pub(super) fn put(buf: &mut Buffer, x: u16, y: u16, s: &str, max: u16, style: Style) {
    if max > 0 && buf.area.contains(ratatui::layout::Position { x, y }) {
        buf.set_stringn(x, y, s, max as usize, style);
    }
}

/// A summary of " · " parts laid on at most `rows` rows of `w` cells: whole
/// parts only, and " · …" after the last that fits when some are left out,
/// so a number is never cut.
pub(super) fn part_rows(s: &str, w: usize, rows: usize) -> Vec<String> {
    let parts: Vec<&str> = s.split(" · ").collect();
    let mut out: Vec<String> = vec![];
    let mut k = 0;
    while k < parts.len() && out.len() < rows {
        let start = k;
        let mut line = String::new();
        while k < parts.len() {
            let next = if k == start { parts[k].to_string() } else { format!("{line} · {}", parts[k]) };
            if cells(&next) > w {
                break;
            }
            line = next;
            k += 1;
        }
        if k == start {
            // A part wider than a row.
            break;
        }
        out.push(line);
    }
    if k < parts.len() && rows > 0 {
        // Drop whole parts from the end of the last row until "· …" fits.
        let last = out.pop().unwrap_or_default();
        let mut kept: Vec<&str> = if last.is_empty() { vec![] } else { last.split(" · ").collect() };
        while !kept.is_empty() && cells(&kept.join(" · ")) + 4 > w {
            kept.pop();
        }
        out.push(if kept.is_empty() { "…".into() } else { format!("{} · …", kept.join(" · ")) });
    }
    out
}

/// One row of `part_rows`.
pub(super) fn fit_parts(s: &str, w: u16) -> String {
    part_rows(s, w as usize, 1).pop().unwrap_or_default()
}

/// Put a one-cell marker where nothing is written yet.
pub(super) fn mark(buf: &mut Buffer, x: u16, y: u16, s: &str, style: Style) {
    if buf.area.contains(ratatui::layout::Position { x, y }) && buf[(x, y)].symbol() == " " {
        buf.set_string(x, y, s, style);
    }
}

/// A horizontal bar `cells` long in eighth blocks, never longer than a
/// terminal is wide: a bar settling from a value far past its new axis
/// stops there for its caller to clip, and one that is not a positive
/// number is empty.
pub(super) fn hbar(cells: f64) -> String {
    let cells = if cells > 0.0 { cells.min(f64::from(u16::MAX)) } else { 0.0 };
    let full = cells.floor() as usize;
    let rem = ((cells - full as f64) * 8.0).round() as usize;
    let mut s = "█".repeat(full);
    if rem > 0 {
        s.push_str(HB[rem.min(8)]);
    }
    s
}

/// A column `eighths` tall, standing on row `bottom`, at most `rows` high.
fn vcol(buf: &mut Buffer, x: u16, bottom: u16, rows: u16, eighths: usize, style: Style) {
    for k in 0..rows {
        let fill = eighths.saturating_sub(k as usize * 8).min(8);
        if fill == 0 {
            break;
        }
        put(buf, x, bottom - k, VB[fill], 1, style);
    }
}

/// One character per value, lowest to highest (the last `w` values).
fn spark(vals: &[f64], w: usize) -> String {
    let vals = &vals[vals.len().saturating_sub(w)..];
    let lo = vals.iter().copied().fold(f64::MAX, f64::min);
    let hi = vals.iter().copied().fold(f64::MIN, f64::max);
    vals.iter()
        .map(|v| {
            if hi <= lo {
                VB[1]
            } else {
                VB[1 + (((v - lo) / (hi - lo)) * 7.0).round().clamp(0.0, 7.0) as usize]
            }
        })
        .collect()
}

/// A shade level 0 to 4 on a linear scale to `max`.
fn level(v: f64, max: f64) -> usize {
    if v <= 0.0 || max <= 0.0 {
        0
    } else {
        ((v / max * 4.0).ceil() as usize).clamp(1, 4)
    }
}

/// A heatmap's shade on its scale `lo..=hi` (zero always inside): from zero
/// up while nothing is negative, so "·" is zero; else darker is higher, from
/// the lowest value up, and every value has a shade.
fn shade(v: f64, lo: f64, hi: f64) -> usize {
    if lo >= 0.0 { level(v, hi) } else { (((v - lo) / (hi - lo) * 4.0).ceil() as usize).clamp(1, 4) }
}

/// Short axis numbers: compact past ten thousand.
pub(super) fn axis(n: f64, fmt: &NumFmt) -> String {
    if n.abs() >= 10_000.0 && fmt.format != Format::Percent {
        let money = fmt.format == Format::Money;
        fmt_num(
            n,
            &NumFmt {
                format: Format::Compact,
                prefix: fmt.prefix.clone().or_else(|| money.then(|| "$".into())),
                suffix: fmt.suffix.clone(),
            },
        )
    } else {
        fmt_num(n, fmt)
    }
}

/// The value at fraction `t` (0..=1) along a series, between its points.
fn interp(vals: &[f64], t: f64) -> f64 {
    match vals.len() {
        0 => 0.0,
        1 => vals[0],
        n => {
            let x = t.clamp(0.0, 1.0) * (n - 1) as f64;
            let (a, b) = (x.floor() as usize, (x.ceil() as usize).min(n - 1));
            vals[a] + (vals[b] - vals[a]) * (x - a as f64)
        }
    }
}

/// Percentiles from histogram bins (the value where the running count
/// crosses), and the line that names them: "n 240 · p50 82 · p90 140 · p99 310".
/// "n 60 · p50 180 · p90 202.8 · p99 569.7": the percentiles are values from
/// the sample, worked out once when the data arrived.
fn hist_stats(pcts: [f64; 3], total: f64, fmt: &NumFmt) -> String {
    format!("n {total} · p50 {} · p90 {} · p99 {}", axis(pcts[0], fmt), axis(pcts[1], fmt), axis(pcts[2], fmt))
}

/// Share `cells` among values by largest remainder, so the counts add up
/// exactly; negative values count as nothing.
fn split(vals: &[f64], cells: usize) -> Vec<usize> {
    let total: f64 = vals.iter().map(|v| v.max(0.0)).sum();
    if total <= 0.0 {
        return vec![0; vals.len()];
    }
    let exact: Vec<f64> = vals.iter().map(|v| v.max(0.0) / total * cells as f64).collect();
    let mut counts: Vec<usize> = exact.iter().map(|e| e.floor() as usize).collect();
    let mut rest: Vec<usize> = (0..vals.len()).collect();
    rest.sort_by(|a, b| (exact[*b] - exact[*b].floor()).total_cmp(&(exact[*a] - exact[*a].floor())));
    let short = cells.saturating_sub(counts.iter().sum());
    for k in rest.into_iter().take(short) {
        counts[k] += 1;
    }
    counts
}

/// Squarified treemap (Bruls, Huizing, van Wijk) of `vals` (largest first)
/// into a w x h box in square units. Returns (x, y, w, h) per value.
fn squarify(vals: &[f64], w: f64, h: f64) -> Vec<(f64, f64, f64, f64)> {
    // Shares of the largest first, so values at either end of f64 neither
    // overflow the scale nor sum to infinity.
    let top = vals.iter().copied().fold(0.0, f64::max);
    let shares: Vec<f64> = vals.iter().map(|v| v / top).collect();
    let total: f64 = shares.iter().sum();
    let mut out = vec![(0.0, 0.0, 0.0, 0.0); vals.len()];
    if !(total > 0.0) || w <= 0.0 || h <= 0.0 {
        return out;
    }
    let areas: Vec<f64> = shares.iter().map(|v| v / total * w * h).collect();
    let (mut x, mut y, mut rw, mut rh) = (0.0, 0.0, w, h);
    let worst = |row: &[f64], side: f64| {
        let s: f64 = row.iter().sum();
        let (mx, mn) = row
            .iter()
            .fold((f64::MIN, f64::MAX), |(a, b), v| (a.max(*v), b.min(*v)));
        (side * side * mx / (s * s)).max(s * s / (side * side * mn))
    };
    let mut i = 0;
    while i < areas.len() {
        let side = rw.min(rh);
        let mut j = i + 1;
        while j < areas.len() && worst(&areas[i..=j], side) <= worst(&areas[i..j], side) {
            j += 1;
        }
        let s: f64 = areas[i..j].iter().sum();
        if rw >= rh {
            // A column on the left.
            let cw = s / rh;
            let mut yy = y;
            for k in i..j {
                let hh = areas[k] / cw;
                out[k] = (x, yy, cw, hh);
                yy += hh;
            }
            x += cw;
            rw -= cw;
        } else {
            let ch = s / rw;
            let mut xx = x;
            for k in i..j {
                let ww = areas[k] / ch;
                out[k] = (xx, y, ww, ch);
                xx += ww;
            }
            y += ch;
            rh -= ch;
        }
        i = j;
    }
    out
}

impl Dash {
    pub(super) fn chart_height(&self, i: usize) -> u16 {
        let p = &self.dash.panels[i];
        let n = self.len(i) as u16;
        let data = self.panels[i].data.as_ref().ok();
        match p.kind {
            Kind::Histogram => 11,
            Kind::Stacked => (n + 3).clamp(5, 14),
            Kind::Grouped | Kind::Bar => {
                let k = match data {
                    Some(PanelData::Matrix(m)) => self.shown(i, m).len().max(1) as u16,
                    _ => 1,
                };
                (n * k + 3).clamp(6, 20)
            }
            Kind::Area => 12,
            Kind::Heatmap => match data {
                Some(PanelData::Matrix(m)) => (m.series.len() as u16 + 4).clamp(6, 20),
                // A cohort table.
                Some(PanelData::Card(_)) => self.card_height(i).clamp(6, 20),
                _ => 8,
            },
            Kind::Calendar => match data {
                // A month grid.
                Some(PanelData::Card(_)) => self.card_height(i),
                _ => 12,
            },
            Kind::Scatter | Kind::Candles => 14,
            Kind::Bullet => (n * 3 + 2).clamp(5, 20),
            Kind::Waffle => 12,
            Kind::Funnel => (n * 2 + 1).clamp(5, 18),
            Kind::Treemap => 14,
            Kind::Scorecard => 10,
            Kind::Multiples => (n.div_ceil(3) * 4 + 2).clamp(6, 20),
            Kind::Image => 16,
            Kind::Agenda => 12,
            Kind::Timeline | Kind::Uptime | Kind::Map | Kind::Flow => self.plot_height(i),
            _ => 8,
        }
    }

    /// The selected item when the panel has focus, and the hovered one.
    pub(super) fn picks(&self, i: usize, hovered: Option<usize>) -> (Option<usize>, Option<usize>) {
        let sel = (i == self.focus).then_some(self.panels[i].selected);
        (sel, hovered)
    }

    pub(super) fn label_style(&self, idx: usize, sel: Option<usize>, hovered: Option<usize>) -> Style {
        let mut s = self.st(self.palette.text);
        if sel == Some(idx) {
            s = s.add_modifier(Modifier::REVERSED);
        }
        if hovered == Some(idx) {
            s = s.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
        }
        s
    }

    pub(super) fn nothing(&self, f: &mut Frame, r: Rect) {
        self.draw_empty(f, r);
    }

    /// Lines of text in the panel, wrapped: the compact form of most charts.
    fn text_lines(&self, f: &mut Frame, r: Rect, lines: Vec<Line<'static>>) {
        f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), r);
    }

    // -----------------------------------------------------------------------
    // Series legends
    // -----------------------------------------------------------------------

    fn series_off(&self, i: usize, name: &str) -> bool {
        self.charts.hidden.get(&i).is_some_and(|h| h.contains(name))
    }

    /// The series of a matrix that are not hidden.
    /// The data's caption for item `item`. With series hidden, a label's
    /// caption names the total of the ones shown after the full total.
    pub(super) fn data_caption(&self, i: usize, d: &PanelData, item: usize) -> Option<String> {
        if let Some(c) = self.cards_caption(i, d, item) {
            return Some(c);
        }
        if let Some(c) = self.motion2_caption(i, d, item) {
            return Some(c);
        }
        let fmt = &self.dash.panels[i].fmt;
        // A drawn column that holds several bins: its whole range and count.
        if let PanelData::Histogram { edges, bins, .. } = d
            && let Some(&per) = self.charts.merged.borrow().get(&i).filter(|p| **p > 1)
        {
            let a = (item / per) * per;
            let b = (a + per).min(bins.len());
            let count: f64 = bins[a..b].iter().map(|x| x.value).sum();
            let total: f64 = bins.iter().map(|x| x.value).sum();
            return Some(format!(
                "{}–{} · {count} of {total} ({}) · {} bins",
                fmt_num(edges[a], fmt),
                fmt_num(edges[b], fmt),
                cm::share_text(count, total),
                b - a
            ));
        }
        if let Some(c) = self.charts2_caption(i, d, item) {
            return Some(c);
        }
        let c = d.caption(item, fmt)?;
        if let Some(more) = self.spark_caption(i, d, item) {
            return Some(format!("{c} · {more}"));
        }
        let PanelData::Matrix(m) = d else { return Some(c) };
        let shown = self.shown(i, m);
        if m.pick != cm::Pick::Label || m.series.len() < 2 || shown.len() == m.series.len() {
            return Some(c);
        }
        let l = item.min(m.labels.len().checked_sub(1)?);
        Some(format!("{c} · {} shown", fmt_num(m.total_of(l, &shown), &self.dash.panels[i].fmt)))
    }

    pub(super) fn shown(&self, i: usize, m: &Matrix) -> Vec<usize> {
        (0..m.series.len())
            .filter(|s| !self.series_off(i, &m.series[*s]))
            .collect()
    }

    /// The glyph that names series `s` in the legend and in the chart.
    pub(super) fn series_mark(&self, i: usize, s: usize) -> &'static str {
        if matches!(self.dash.panels[i].kind, Kind::Stacked | Kind::ColumnChart | Kind::ShareArea) {
            FILLS[s % FILLS.len()]
        } else {
            MARKS[s % MARKS.len()]
        }
    }

    pub(super) fn series_color(&self, i: usize, m: &Matrix, s: usize) -> Color {
        if m.series.len() == 1 {
            self.panel_color(i)
        } else {
            self.palette.series(s)
        }
    }

    pub(super) fn toggle_series(&mut self, i: usize, s: usize) {
        let Some(PanelData::Matrix(m)) = self.panels[i].data.as_ref().ok() else {
            return;
        };
        let Some(name) = m.series.get(s).cloned() else {
            return;
        };
        let total = m.series.len();
        let set = self.charts.hidden.entry(i).or_default();
        if !set.remove(&name) {
            // Never hide the last one: an empty chart says nothing.
            if total - set.len() > 1 {
                set.insert(name.clone());
                self.status = Some((format!("{name} hidden; click it or press {} to show it", s + 1), false));
            } else {
                self.status = Some(("the last series stays shown".into(), false));
            }
        } else {
            self.status = Some((format!("{name} shown"), false));
        }
    }

    /// 1 to 9 toggle the focused chart's series.
    pub(super) fn toggle_series_key(&mut self, d: usize) {
        if d >= 1 && matches!(self.panels[self.focus].data, Ok(PanelData::Matrix(_))) {
            self.toggle_series(self.focus, d - 1);
        }
    }

    pub(super) fn legend_caption(&self, i: usize, s: usize) -> Option<(String, Color)> {
        let Some(PanelData::Matrix(m)) = self.panels[i].data.as_ref().ok() else {
            return None;
        };
        let name = m.series.get(s)?;
        let fmt = &self.dash.panels[i].fmt;
        let last = m
            .last(s)
            .map_or(String::new(), |(l, v)| format!(" · last {} ({})", fmt_num(v, fmt), m.labels[l]));
        let verb = if self.series_off(i, name) { "show" } else { "hide" };
        Some((
            format!("{name}{last} · click or {} to {verb}", s + 1),
            self.palette.text,
        ))
    }

    /// Legend entries left to right, wrapping onto at most `rows` rows:
    /// `● name 42` for shown series, `○ name off` for hidden ones. Returns
    /// the rows used.
    pub(super) fn legend(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix, values: bool, rows: u16) -> u16 {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let (mut x, mut y) = (r.x, r.y);
        let mut used = 1;
        for (s, name) in m.series.iter().enumerate() {
            let off = self.series_off(i, name);
            let tail = if off {
                " off".to_string()
            } else if values {
                m.last(s).map_or(String::new(), |(_, v)| format!(" {}", axis(v, fmt)))
            } else {
                String::new()
            };
            let name = trunc(name, 18);
            let w = 2 + width(&name) + width(&tail);
            if x > r.x && x + w > r.right() {
                if used >= rows {
                    put(f.buffer_mut(), x, y, "…", r.right().saturating_sub(x), self.st(pal.muted));
                    break;
                }
                used += 1;
                y += 1;
                x = r.x;
            }
            let hovered = self.hover == Some(Hit::Series(i, s));
            let mut ns = self.st(if off { pal.muted } else { pal.text });
            if hovered {
                ns = ns.add_modifier(Modifier::UNDERLINED | Modifier::BOLD);
            }
            let room = r.right().saturating_sub(x);
            let buf = f.buffer_mut();
            put(
                buf,
                x,
                y,
                &format!("{} ", if off { "○" } else { self.series_mark(i, s) }),
                room,
                self.st(if off { pal.muted } else { self.series_color(i, m, s) }),
            );
            put(buf, x + 2, y, &name, room.saturating_sub(2), ns);
            put(
                buf,
                x + 2 + width(&name),
                y,
                &tail,
                room.saturating_sub(2 + width(&name)),
                self.st(pal.muted),
            );
            self.hit(Rect::new(x, y, w.min(room), 1), Hit::Series(i, s));
            x += w + 2;
        }
        used
    }

    // -----------------------------------------------------------------------
    // Dispatch
    // -----------------------------------------------------------------------

    pub(super) fn draw_chart(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        d: &PanelData,
        color: Color,
        hovered: Option<usize>,
    ) {
        let kind = self.dash.panels[i].kind;
        if r.width < 4 || r.height == 0 {
            return;
        }
        match d {
            PanelData::Matrix(m) if m.labels.is_empty() || m.series.is_empty() => self.nothing(f, r),
            PanelData::Matrix(m) => match kind {
                Kind::Stacked => self.draw_stacked(f, i, r, m, hovered),
                Kind::Grouped | Kind::Bar => self.draw_grouped(f, i, r, m, hovered),
                Kind::Area => self.draw_area(f, i, r, m, hovered),
                Kind::Heatmap => self.draw_heatmap(f, i, r, m, color, hovered),
                Kind::Multiples => self.draw_multiples(f, i, r, m, color, hovered),
                _ => self.draw_lines(f, i, r, m, hovered),
            },
            PanelData::Histogram { edges, bins, pcts } => self.draw_histogram(f, i, r, edges, bins, *pcts, color, hovered),
            PanelData::Scatter(dots) => self.draw_scatter(f, i, r, dots, color, hovered),
            PanelData::Candles(cs) => self.draw_candles(f, i, r, cs, hovered),
            PanelData::Bullets(bs) if kind == Kind::Gauge && bs.len() == 1 => self.draw_target_gauge(f, i, r, &bs[0], color),
            PanelData::Bullets(bs) => self.draw_bullets(f, i, r, bs, color, hovered),
            PanelData::Scorecard(sc) => self.draw_scorecard(f, i, r, sc, color, hovered),
            PanelData::Image { src, alt } => self.draw_image(f, i, r, src, alt),
            PanelData::Agenda { events, days } => self.draw_agenda(f, i, r, events, days, color, hovered),
            PanelData::Plot(pl) => self.draw_plot(f, i, r, pl, color, hovered),
            _ => {}
        }
    }

    /// A scorecard's change: against the compare field, else the previous
    /// point, else the previous fetch.
    fn score_delta(&self, i: usize, sc: &Scorecard) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let against = sc.compare.clone().or_else(|| {
            self.panels[i].prev_number.map(|p| (p, "last change".to_string()))
        });
        let Some((c, name)) = against else { return vec![] };
        let d = sc.value - c;
        if d.abs() <= f64::EPSILON {
            return vec![Span::styled(format!("= same as {name}"), self.st(pal.muted))];
        }
        let (arrow, col) = if d > 0.0 { ("▲", pal.good) } else { ("▼", pal.bad) };
        let pct = if c.abs() > f64::EPSILON { format!(" ({:+.1}%)", d / c.abs() * 100.0) } else { String::new() };
        vec![
            Span::styled(format!("{arrow} {}{}{pct}", if d > 0.0 { "+" } else { "-" }, fmt_num(d.abs(), fmt)), self.st(col)),
            Span::styled(format!(" vs {name}"), self.st(pal.muted)),
        ]
    }

    /// The compact-form hook for chart kinds: the panel as one line of text
    /// (its trend, key number or top items), for the one-line form of a
    /// tight board and for a capture. None for core's kinds.
    pub(super) fn chart_line(&self, i: usize, d: &PanelData, w: usize) -> Option<Vec<Span<'static>>> {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let fmt = &p.fmt;
        let n = |v: f64| fmt_num(v, fmt);
        let color = self.panel_color(i);
        let strong = Style::default().fg(color).add_modifier(Modifier::BOLD);
        if let Some(line) = self.charts2_line(i, d, w) {
            return Some(line);
        }
        let (text, muted) = (self.st(pal.text), self.st(pal.muted));
        let spark = |vals: &[f64], room: usize| Span::styled(super::compact::spark(vals, room), self.st(color));
        // "a 1 · b 2 · +3": names and numbers while they fit, then the rest counted.
        let items = |list: Vec<(String, String)>, used: usize| {
            let mut s = vec![];
            let mut used = used;
            for (k, (name, v)) in list.iter().enumerate() {
                let item = width(name) as usize + 1 + width(v) as usize;
                let rest = list.len() - k;
                let more = if rest > 1 { format!(" · +{}", rest - 1).len() } else { 0 };
                let sep = if k > 0 { 3 } else { 0 };
                if k > 0 && used + sep + item + more > w {
                    s.push(Span::styled(format!(" · +{rest}"), muted));
                    break;
                }
                if k > 0 {
                    s.push(Span::styled(" · ", self.st(pal.line)));
                }
                used += sep + item;
                s.push(Span::styled(format!("{name} "), text));
                s.push(Span::styled(v.clone(), strong));
            }
            s
        };
        let share = cm::share_text;
        let nothing = || vec![Span::styled("nothing to show", muted)];
        // The first form that fits, longest first, so words drop whole.
        let ladder = |forms: Vec<Vec<Span<'static>>>| {
            let last = forms.len().saturating_sub(1);
            forms
                .into_iter()
                .enumerate()
                .find(|(k, f)| *k == last || f.iter().map(Span::width).sum::<usize>() <= w)
                .map(|(_, f)| f)
                .unwrap_or_default()
        };
        Some(match d {
            PanelData::Matrix(m) if m.labels.is_empty() || m.series.is_empty() => nothing(),
            PanelData::Matrix(m) => {
                let shown = self.shown(i, m);
                match p.kind {
                    Kind::Heatmap => {
                        let (l, s, v) = (0..m.labels.len())
                            .flat_map(|l| (0..m.series.len()).map(move |s| (l, s)))
                            .filter_map(|(l, s)| m.values[l][s].map(|v| (l, s, v)))
                            .max_by(|a, b| a.2.total_cmp(&b.2))?;
                        vec![
                            Span::styled("peak ", muted),
                            Span::styled(n(v), strong),
                            Span::styled(format!(" at {} × {}", m.labels[l], m.series[s]), text),
                        ]
                    }
                    Kind::Stacked | Kind::Grouped | Kind::Bar => items(
                        (0..m.labels.len())
                            .map(|l| (m.labels[l].clone(), n(m.total_of(l, &shown))))
                            .collect(),
                        0,
                    ),
                    // Line, area, multiples: the first series' trend, then each one's latest.
                    _ => {
                        let first = *shown.first()?;
                        let room = (w / 3).clamp(4, 20);
                        let mut s = vec![spark(&m.column(first), room), Span::raw(" ")];
                        let last = shown
                            .iter()
                            .filter_map(|k| m.last(*k).map(|(_, v)| (m.series[*k].clone(), n(v))))
                            .collect();
                        s.extend(items(last, room + 1));
                        s
                    }
                }
            }
            PanelData::Histogram { bins, .. } if bins.is_empty() => nothing(),
            PanelData::Histogram { bins, pcts: Some(pcts), .. } => {
                let counts: Vec<f64> = bins.iter().map(|b| b.value).collect();
                let stats = hist_stats(*pcts, counts.iter().sum(), fmt);
                let parts: Vec<&str> = stats.split(" · ").collect();
                let room = (w / 3).clamp(4, 16).min(counts.len());
                let t = |s: String| vec![Span::styled(s, text)];
                ladder(vec![
                    [vec![spark(&counts, room), Span::raw(" ")], t(stats.clone())].concat(),
                    t(stats.clone()),
                    t(parts[1..].join(" · ")),
                    t(format!("{} · {}", parts[1], parts[3])),
                    t(parts[1].to_string()),
                ])
            }
            PanelData::Scatter(dots) => {
                let mut s = vec![Span::styled(format!("{} points", dots.len()), text)];
                if let Some(r) = cm::correlation(dots) {
                    s.push(Span::styled(" · r ", muted));
                    s.push(Span::styled(format!("{r:.2}"), strong));
                }
                s
            }
            PanelData::Candles(cs) => {
                let Some(last) = cs.last() else { return Some(nothing()) };
                let closes: Vec<f64> = cs.iter().map(|c| c.close).collect();
                let room = (w / 3).clamp(4, 20);
                let mut s = vec![spark(&closes, room), Span::raw(" "), Span::styled(n(last.close), strong)];
                if let Some(prev) = cs.len().checked_sub(2).map(|k| cs[k].close).filter(|p| p.abs() > f64::EPSILON) {
                    let d = (last.close - prev) / prev.abs() * 100.0;
                    let (arrow, col) = if d >= 0.0 { ("▲", pal.good) } else { ("▼", pal.bad) };
                    s.push(Span::styled(format!(" {arrow} {d:+.1}%"), self.st(col)));
                }
                s.push(Span::styled(format!(" {}", last.label), muted));
                s
            }
            PanelData::Bullets(bs) if p.kind == Kind::Gauge && bs.len() == 1 => {
                let (value, of, status) = self.gauge_words(i, &bs[0], w.saturating_sub(24) as u16);
                vec![Span::styled(value, strong), Span::styled(of, muted), Span::styled(format!(" · {status}"), text)]
            }
            PanelData::Bullets(bs) => items(
                bs.iter()
                    .map(|b| {
                        let mark = match b.met() {
                            Some(true) => " ✓",
                            Some(false) => " ✕",
                            None => "",
                        };
                        (b.label.clone(), format!("{}{mark}", n(b.value)))
                    })
                    .collect(),
                0,
            ),
            PanelData::Scorecard(sc) => {
                let mut s = vec![Span::styled(n(sc.value), strong), Span::raw(" ")];
                s.extend(self.score_delta(i, sc));
                let vals: Vec<f64> = sc.history.iter().map(|h| h.1).collect();
                let used: usize = s.iter().map(|x| x.width()).sum();
                if !vals.is_empty() && used + 6 <= w {
                    s.push(Span::raw(" "));
                    s.push(spark(&vals, (w - used - 1).min(20)));
                }
                s
            }
            PanelData::Image { src, alt } => vec![Span::styled(
                if alt.is_empty() { cm::short_src(src) } else { alt.clone() },
                text,
            )],
            PanelData::Agenda { events, .. } => {
                let now = crate::views::now();
                match next_event(events, now) {
                    Some(e) => {
                        let head = vec![Span::styled("next ", muted), Span::styled(e.title.clone(), strong)];
                        let tail = |t: String| [head.clone(), vec![Span::styled(t, text)]].concat();
                        let (at, until) = (when(e, now), until_words(e.start - now));
                        ladder(vec![
                            tail(format!(" · {at} · {until}")),
                            tail(format!(" · {at}")),
                            tail(format!(" · {until}")),
                            head[1..].to_vec(),
                        ])
                    }
                    None => vec![Span::styled("nothing coming up", muted)],
                }
            }
            PanelData::Series(pts) if pts.is_empty() && matches!(p.kind, Kind::Calendar | Kind::Funnel | Kind::Treemap | Kind::Waffle) => nothing(),
            PanelData::Series(pts) if p.kind == Kind::Calendar => {
                let vals: Vec<f64> = pts.iter().map(|x| x.value).collect();
                let room = (w / 3).clamp(4, 28);
                let total = vec![
                    Span::styled(n(vals.iter().sum()), strong),
                    Span::styled(format!(" over {} days", pts.len()), muted),
                ];
                ladder(vec![
                    [vec![spark(&vals, room), Span::raw(" ")], total.clone()].concat(),
                    total.clone(),
                    total[..1].to_vec(),
                ])
            }
            PanelData::Series(pts) if p.kind == Kind::Funnel => {
                let (first, last) = (&pts[0], &pts[pts.len() - 1]);
                let pct = cm::conversion_text(first.value, last.value);
                let ends = vec![
                    Span::styled(format!("{} {}", first.label, n(first.value)), text),
                    Span::styled(" → ", muted),
                    Span::styled(format!("{} {}", last.label, n(last.value)), text),
                    Span::styled(" · ", self.st(pal.line)),
                    Span::styled(pct.clone(), strong),
                ];
                ladder(vec![
                    [ends.clone(), vec![Span::styled(format!(" through {} steps", pts.len()), muted)]].concat(),
                    ends,
                    vec![
                        Span::styled(pct, strong),
                        Span::styled(format!(" {} → {}", first.label, last.label), text),
                    ],
                ])
            }
            PanelData::Series(pts) if matches!(p.kind, Kind::Treemap | Kind::Waffle) => {
                let total: f64 = pts.iter().map(|x| x.value.max(0.0)).sum();
                let mut by: Vec<&Point> = pts.iter().collect();
                by.sort_by(|a, b| b.value.total_cmp(&a.value));
                items(by.iter().map(|x| (x.label.clone(), share(x.value, total))).collect(), 0)
            }
            PanelData::Plot(pl) => self.plot_line(i, pl, w),
            _ => return None,
        })
    }

    /// Keys a chart kind or a table answers, for help (after core's).
    pub(super) fn chart_keys(&self, i: usize) -> Vec<(&'static str, &'static str)> {
        let Some(p) = self.dash.panels.get(i) else { return vec![] };
        let mut keys = vec![];
        if p.kind == Kind::Table {
            keys.push(("s, header click", "sort by a column: again for the other way, then unsorted"));
        }
        if matches!(&self.panels[i].data, Ok(PanelData::Matrix(m)) if m.series.len() > 1) {
            keys.push(("1-9, legend click", "hide or show a series (on a dashboard without pages)"));
        }
        if self.grid_stride(i).is_some() {
            keys.push(("← → / ↑ ↓", "across the grid / along it"));
        }
        match p.kind {
            Kind::Timeline => keys.push(("↑ ↓", "walk the spans; the edge shows each one's times")),
            Kind::Map => keys.push(("↑ ↓", "walk the places; the picked one is always named")),
            Kind::Flow => keys.push(("↑ ↓", "walk the steps, column by column; their edges light up")),
            _ => {}
        }
        if p.kind == Kind::Agenda {
            keys.push(("↑ ↓", "walk the events; the month follows"));
            keys.push(("click a day", "a day marked • picks its first event"));
        }
        keys.extend(self.charts2_keys(i));
        keys
    }

    /// Arrow-key strides for grid charts: left and right move this far.
    pub(super) fn grid_stride(&self, i: usize) -> Option<usize> {
        let p = self.dash.panels.get(i)?;
        match (&self.panels[i].data, p.kind) {
            (Ok(PanelData::Matrix(m)), Kind::Heatmap) => Some(m.series.len().max(1)),
            (Ok(PanelData::Series(_)), Kind::Calendar) => Some(7),
            (Ok(PanelData::Plot(crate::dash::plots::Plot::Uptime(u))), Kind::Uptime) => Some(u.services.len().max(1)),
            _ => None,
        }
    }

    pub(super) fn grid_move(&mut self, right: bool) {
        let i = self.focus;
        let Some(stride) = self.grid_stride(i) else {
            return;
        };
        let cur = self.panels[i].selected;
        let next = if right {
            (cur + stride).min(self.len(i).saturating_sub(1))
        } else {
            cur.saturating_sub(stride)
        };
        self.select(i, next);
    }

    // -----------------------------------------------------------------------
    // Histogram
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn draw_histogram(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        edges: &[f64],
        bins: &[Point],
        pcts: Option<[f64; 3]>,
        color: Color,
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        if bins.is_empty() {
            return self.nothing(f, r);
        }
        let (sel, hov) = self.picks(i, hovered);
        let picked = hov.or(sel);
        let counts: Vec<f64> = bins.iter().map(|b| b.value).collect();
        let total: f64 = counts.iter().sum();
        let [p50, p90, p99] = pcts.unwrap_or([f64::NAN; 3]);
        let stats = hist_stats([p50, p90, p99], total, fmt);
        // More bins than columns: neighbours share a column.
        let left = width(&axis(total, &NumFmt::default())) + 1;
        let avail = if r.height <= 3 { r.width } else { r.width.saturating_sub(left) };
        let per = bins.len().div_ceil(usize::from(avail.max(1)));
        let counts: Vec<f64> = counts.chunks(per).map(|c| c.iter().sum()).collect();
        // Update: the columns settle from the counts before; the numbers are new.
        let heights: Vec<f64> = bins
            .chunks(per)
            .map(|c| c.iter().map(|b| self.settle_point(i, &b.label, b.value)).sum())
            .collect();
        let edges: Vec<f64> = (0..counts.len())
            .map(|k| edges[k * per])
            .chain(edges.last().copied())
            .collect();
        let max = counts.iter().copied().fold(0.0, f64::max).max(1.0);
        self.charts.merged.borrow_mut().insert(i, per);
        let picked = picked.map(|p| p / per);
        if r.height <= 3 {
            let w = (r.width as usize).min(counts.len());
            let s = spark(&counts[..w], w);
            let buf = f.buffer_mut();
            for (k, ch) in s.chars().enumerate() {
                let style = self.st(if picked == Some(k) { pal.accent } else { color });
                put(buf, r.x + k as u16, r.y, &ch.to_string(), 1, style);
                self.hit(Rect::new(r.x + k as u16, r.y, 1, 1), Hit::Item(i, k * per));
            }
            let (x, y) = if r.height == 1 { (r.x + w as u16 + 1, r.y) } else { (r.x, r.y + 1) };
            let room = r.right().saturating_sub(x);
            put(f.buffer_mut(), x, y, &fit_parts(&stats, room), room, self.st(pal.muted));
            return;
        }
        let yl = axis(max, &NumFmt::default());
        let left = width(&yl) + 1;
        let bars_h = r.height - 3; // stats, axis line, edge labels
        let x0 = r.x + left;
        let w = r.width.saturating_sub(left);
        let n = counts.len().min(w as usize);
        let bw = (w / n.max(1) as u16).max(1);
        let gap = u16::from(bw >= 3);
        let barw = bw - gap;
        let top = r.y + 1;
        let bottom = top + bars_h - 1;
        put(f.buffer_mut(), r.x, r.y, &fit_parts(&stats, r.width), r.width, self.st(pal.muted));
        let buf = f.buffer_mut();
        put(buf, r.x, top, &format!("{yl:>w$}", w = (left - 1) as usize), left, self.st(pal.muted));
        put(buf, r.x, bottom, &format!("{:>w$}", "0", w = (left - 1) as usize), left, self.st(pal.muted));
        // Bars leave their top row for the count when it fits.
        let room = if bars_h >= 3 { bars_h - 1 } else { bars_h };
        // Entrance: the columns grow from the baseline; the counts are final.
        let grow = super::motion::enter::grown(self.entrance(i));
        for k in 0..n {
            let x = x0 + k as u16 * bw;
            let e = (heights[k] / max * f64::from(room) * 8.0 * grow).round() as usize;
            let style = self.st(if picked == Some(k) { pal.accent } else { color });
            for dx in 0..barw {
                vcol(buf, x + dx, bottom, room, e, style);
            }
            let label = format!("{}", counts[k]);
            if barw >= width(&label) && counts[k] > 0.0 && bars_h >= 3 {
                let ly = bottom - (e as u16).div_ceil(8).min(room);
                let lx = x + (barw - width(&label)) / 2;
                let mut ls = self.st(pal.muted);
                if picked == Some(k) {
                    ls = self.st(pal.text).add_modifier(Modifier::BOLD);
                }
                put(buf, lx, ly, &label, barw, ls);
            }
            self.hit(Rect::new(x, top, bw, bars_h + 2), Hit::Item(i, k * per));
        }
        // Axis line with percentile ticks, then edge labels where they fit.
        let span = (edges[n] - edges[0]).max(f64::EPSILON);
        let ax = bottom + 1;
        let total_w = n as u16 * bw;
        put(buf, x0, ax, &"─".repeat(total_w as usize), total_w, self.st(pal.line));
        for (v, mark) in [(p50, "┬"), (p90, "┬"), (p99, "┬")] {
            let x = x0 + (((v - edges[0]) / span) * f64::from(total_w.saturating_sub(1))).round() as u16;
            put(buf, x.min(x0 + total_w.saturating_sub(1)), ax, mark, 1, self.st(pal.warn));
        }
        let ly = ax + 1;
        let mut next_free = x0;
        let mut last = None;
        for k in 0..=n {
            let label = axis(edges[k], fmt);
            // One bucket of values that all read the same names it once.
            if last.replace(label.clone()).as_ref() == Some(&label) {
                continue;
            }
            let at = x0 + (k as u16 * bw).min(total_w);
            let x = if k == n { at.saturating_sub(width(&label)) } else { at };
            if x >= next_free && x + width(&label) <= r.right() {
                put(buf, x, ly, &label, width(&label), self.st(pal.muted));
                next_free = x + width(&label) + 1;
            }
        }
    }

    // -----------------------------------------------------------------------
    // Stacked and grouped bars
    // -----------------------------------------------------------------------

    fn draw_stacked(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let shown = self.shown(i, m);
        let lh = if r.height >= 3 && m.series.len() > 1 {
            self.legend(f, i, r, m, false, 1)
        } else {
            0
        };
        let body = Rect::new(r.x, r.y + lh, r.width, r.height - lh);
        let n = m.labels.len();
        let view = body.height as usize;
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(n.saturating_sub(view));
        let totals: Vec<f64> = (0..n).map(|l| m.total_of(l, &shown)).collect();
        let max = totals.iter().copied().fold(0.0, f64::max).max(f64::EPSILON);
        let texts: Vec<String> = totals.iter().map(|t| fmt_num(*t, fmt)).collect();
        let vw = texts.iter().map(|t| width(t)).max().unwrap_or(1);
        let label_w = m
            .labels
            .iter()
            .map(|l| width(l))
            .max()
            .unwrap_or(4)
            .clamp(3, (r.width / 3).clamp(4, 24));
        let chart_w = body.width.saturating_sub(label_w + vw + 2);
        let (sel, hov) = self.picks(i, hovered);
        // Entrance: the bars grow from the baseline; the totals are final.
        let grow = super::motion::enter::grown(self.entrance(i));
        for (row, l) in (offset..n).take(view).enumerate() {
            let y = body.y + row as u16;
            let buf = f.buffer_mut();
            put(buf, body.x, y, &format!("{:<w$}", trunc(&m.labels[l], label_w as usize), w = label_w as usize), label_w, self.label_style(l, sel, hov));
            let x0 = body.x + label_w + 1;
            let mut acc = 0.0;
            let mut cell = 0u16;
            for s in &shown {
                acc += self.settle_cell(i, &m.labels[l], &m.series[*s], m.get(l, *s)).max(0.0);
                let end = ((acc / max) * f64::from(chart_w) * grow).round() as u16;
                if end > cell {
                    let style = self.st(self.series_color(i, m, *s));
                    let fill = FILLS[*s % FILLS.len()].repeat((end - cell) as usize);
                    put(buf, x0 + cell, y, &fill, end - cell, style);
                    cell = end;
                }
            }
            let ts = self.st(pal.text).add_modifier(if hov == Some(l) { Modifier::BOLD } else { Modifier::empty() });
            put(buf, body.right().saturating_sub(vw), y, &format!("{:>w$}", texts[l], w = vw as usize), vw, ts);
            self.hit(Rect::new(body.x, y, body.width, 1), Hit::Item(i, l));
        }
    }

    fn draw_grouped(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let shown = self.shown(i, m);
        let k = shown.len().max(1) as u16;
        let lh = if r.height >= k + 2 && m.series.len() > 1 {
            self.legend(f, i, r, m, false, 1)
        } else {
            0
        };
        let body = Rect::new(r.x, r.y + lh, r.width, r.height - lh);
        let n = m.labels.len();
        let (sel, hov) = self.picks(i, hovered);
        let label_w = m
            .labels
            .iter()
            .map(|l| width(l))
            .max()
            .unwrap_or(4)
            .clamp(3, (r.width / 3).clamp(4, 24));
        if body.height < k {
            // Too short for a group: one line of numbers per label.
            let view = body.height as usize;
            self.visible.borrow_mut()[i] = view.max(1);
            let offset = self.panels[i].offset.min(n.saturating_sub(view));
            for (row, l) in (offset..n).take(view).enumerate() {
                let y = body.y + row as u16;
                let nums = shown
                    .iter()
                    .map(|s| format!("{} {}", m.series[*s], axis(m.get(l, *s), fmt)))
                    .collect::<Vec<_>>()
                    .join(" · ");
                let buf = f.buffer_mut();
                put(buf, body.x, y, &trunc(&m.labels[l], label_w as usize), label_w, self.label_style(l, sel, hov));
                put(buf, body.x + label_w + 1, y, &nums, body.width.saturating_sub(label_w + 1), self.st(pal.text));
                self.hit(Rect::new(body.x, y, body.width, 1), Hit::Item(i, l));
            }
            return;
        }
        let view = (body.height / k) as usize;
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(n.saturating_sub(view));
        let max = (0..n)
            .flat_map(|l| shown.iter().map(move |s| (l, *s)))
            .map(|(l, s)| m.get(l, s))
            .fold(0.0, f64::max);
        let vw = (0..n)
            .flat_map(|l| shown.iter().map(move |s| (l, *s)))
            .map(|(l, s)| width(&fmt_num(m.get(l, s), fmt)))
            .max()
            .unwrap_or(1);
        let gut: u16 = if m.series.len() > 1 { 2 } else { 0 };
        let chart_w = body.width.saturating_sub(label_w + vw + 2 + gut);
        for (g, l) in (offset..n).take(view).enumerate() {
            let y0 = body.y + g as u16 * k;
            for (j, s) in shown.iter().enumerate() {
                let y = y0 + j as u16;
                let v = m.get(l, *s);
                let buf = f.buffer_mut();
                if j == 0 {
                    put(buf, body.x, y, &format!("{:<w$}", trunc(&m.labels[l], label_w as usize), w = label_w as usize), label_w, self.label_style(l, sel, hov));
                }
                let drawn = self.settle_cell(i, &m.labels[l], &m.series[*s], v);
                let bar = hbar(drawn.max(0.0) / max * f64::from(chart_w) * super::motion::enter::grown(self.entrance(i)));
                let c = self.st(self.series_color(i, m, *s));
                if gut > 0 {
                    put(buf, body.x + label_w + 1, y, self.series_mark(i, *s), 1, c);
                }
                put(buf, body.x + label_w + 1 + gut, y, &bar, chart_w, c);
                let t = fmt_num(v, fmt);
                put(buf, body.right().saturating_sub(vw), y, &format!("{t:>w$}", w = vw as usize), vw, self.st(pal.text));
            }
            self.hit(Rect::new(body.x, y0, body.width, k), Hit::Item(i, l));
        }
    }

    // -----------------------------------------------------------------------
    // Several lines, and stacked areas
    // -----------------------------------------------------------------------

    /// Too short for a plot: one row per series, `● name ▁▂▅▇ last`.
    fn series_rows(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix) {
        let fmt = &self.dash.panels[i].fmt;
        let shown = self.shown(i, m);
        let name_w = shown.iter().map(|s| width(&m.series[*s])).max().unwrap_or(1).min(12);
        for (row, s) in shown.iter().take(r.height as usize).enumerate() {
            let y = r.y + row as u16;
            let last = m.last(*s).map_or("—".into(), |(_, v)| axis(v, fmt));
            let sw = r.width.saturating_sub(name_w + width(&last) + 4) as usize;
            let c = self.series_color(i, m, *s);
            let buf = f.buffer_mut();
            put(buf, r.x, y, self.series_mark(i, *s), 1, self.st(c));
            put(buf, r.x + 2, y, &format!("{:<w$}", trunc(&m.series[*s], name_w as usize), w = name_w as usize), name_w, self.st(self.palette.text));
            put(buf, r.x + 3 + name_w, y, &spark(&m.column(*s), sw), sw as u16, self.st(c));
            put(buf, r.right().saturating_sub(width(&last)), y, &last, width(&last), self.st(self.palette.text));
            self.hit(Rect::new(r.x, y, name_w + 2, 1), Hit::Series(i, *s));
        }
    }

    fn draw_lines(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let shown = self.shown(i, m);
        let n = m.labels.len();
        let lines: Vec<Vec<(f64, f64)>> = shown
            .iter()
            .map(|s| {
                (0..n)
                    .filter_map(|l| m.values[l][*s].map(|v| (l as f64, v)))
                    .collect()
            })
            .collect();
        let thr = m.target;
        let (lo, hi) = nice_bounds(
            lines
                .iter()
                .flatten()
                .map(|p| p.1)
                .chain(thr),
        );
        // Under five rows a chart cannot be read, and past ratatui's reach
        // it cannot be drawn: each series' last value in words.
        if r.height < 5 || !super::plottable(lo, hi) {
            return self.series_rows(f, i, r, m);
        }
        let lh = self.legend(f, i, r, m, true, 2);
        let body = Rect::new(r.x, r.y + lh, r.width, r.height - lh);
        // Entrance: each line traces left to right on the axes of the whole
        // data; the threshold stays.
        let enter = self.entrance(i);
        let lines: Vec<Vec<(f64, f64)>> = match enter {
            Some(u) => lines.iter().map(|l| super::motion::enter::traced(l, u * (n.max(2) - 1) as f64)).collect(),
            None => lines,
        };
        let ylabels = [fmt_num(lo, fmt), fmt_num((lo + hi) / 2.0, fmt), fmt_num(hi, fmt)];
        let yw = ylabels.iter().map(|l| width(l)).max().unwrap_or(1);
        let xmax = (n.max(2) - 1) as f64;
        let (sel, hov) = self.picks(i, hovered);
        let picked = hov.or(sel);
        let guide: Vec<(f64, f64)> = picked
            .map(|s| vec![(s as f64, lo), (s as f64, hi)])
            .unwrap_or_default();
        let dots: Vec<(f64, f64)> = picked
            .map(|l| {
                shown
                    .iter()
                    .filter_map(|s| m.values.get(l)?[*s].map(|v| (l as f64, v)))
                    .collect()
            })
            .unwrap_or_default();
        let thr_line: Vec<(f64, f64)> = thr.map(|t| vec![(0.0, t), (xmax, t)]).unwrap_or_default();
        let mut datasets = vec![
            Dataset::default()
                .marker(symbols::Marker::Braille)
                .graph_type(GraphType::Line)
                .style(self.st(pal.line))
                .data(&guide),
            Dataset::default()
                .marker(symbols::Marker::Braille)
                .graph_type(GraphType::Line)
                .style(self.st(pal.warn))
                .data(&thr_line),
        ];
        for (k, s) in shown.iter().enumerate() {
            datasets.push(
                Dataset::default()
                    .marker(symbols::Marker::Braille)
                    .graph_type(GraphType::Line)
                    .style(self.st(self.series_color(i, m, *s)))
                    .data(&lines[k]),
            );
        }
        datasets.push(
            Dataset::default()
                .marker(symbols::Marker::Dot)
                .graph_type(GraphType::Scatter)
                .style(self.st(pal.accent))
                .data(&dots),
        );
        let first = trunc(&m.labels[0], 12);
        let last = trunc(&m.labels[n - 1], 12);
        let chart = Chart::new(datasets)
            .x_axis(
                Axis::default()
                    .bounds([0.0, xmax])
                    .style(self.st(pal.line))
                    .labels_alignment(Alignment::Right)
                    .labels([
                        Span::styled(first, self.st(pal.muted)),
                        Span::styled(last, self.st(pal.muted)),
                    ]),
            )
            .y_axis(
                Axis::default()
                    .bounds([lo, hi])
                    .style(self.st(pal.line))
                    .labels(ylabels.into_iter().map(|l| Span::styled(l, self.st(pal.muted)))),
            );
        f.render_widget(chart, body);
        let g = Self::chart_graph(body, yw);
        if let Some(t) = thr {
            // The threshold's value at its right end, so it reads as a number.
            let y = g.y + ((hi - t) / (hi - lo).max(f64::EPSILON) * f64::from(g.height.saturating_sub(1))).round() as u16;
            let label = format!(" {} ", fmt_num(t, fmt));
            put(f.buffer_mut(), g.right().saturating_sub(width(&label)), y.min(g.bottom().saturating_sub(1)), &label, width(&label), self.st(pal.warn));
        }
        if m.series.len() > 1 && g.height > 0 && enter.is_none() {
            for s in &shown {
                if let Some((_, v)) = m.last(*s) {
                    let y = g.y + ((hi - v) / (hi - lo).max(f64::EPSILON) * f64::from(g.height - 1)).round() as u16;
                    let c = self.st(self.series_color(i, m, *s));
                    put(f.buffer_mut(), g.right().saturating_sub(1), y.min(g.bottom() - 1), self.series_mark(i, *s), 1, c);
                }
            }
        }
        self.point_hits(i, g, n);
    }

    fn draw_area(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        if r.height < 5 {
            return self.series_rows(f, i, r, m);
        }
        let lh = if m.series.len() > 1 { self.legend(f, i, r, m, true, 2) } else { 0 };
        let body = Rect::new(r.x, r.y + lh, r.width, r.height - lh);
        let shown = self.shown(i, m);
        let n = m.labels.len();
        let tops: Vec<f64> = (0..n)
            .map(|l| shown.iter().map(|s| m.get(l, *s).max(0.0)).sum())
            .collect();
        let ymax = cm::nice_ceil(tops.iter().copied().fold(0.0, f64::max));
        let ylabels = [fmt_num(ymax, fmt), fmt_num(ymax / 2.0, fmt), fmt_num(0.0, fmt)];
        let yw = ylabels.iter().map(|l| width(l)).max().unwrap_or(1);
        let g = Rect::new(body.x + yw + 1, body.y, body.width.saturating_sub(yw + 1), body.height - 1);
        if g.width < 2 || g.height < 1 {
            return self.series_rows(f, i, r, m);
        }
        let buf = f.buffer_mut();
        for (k, l) in ylabels.iter().enumerate() {
            let y = match k {
                0 => g.y,
                1 => g.y + g.height / 2,
                _ => g.bottom() - 1,
            };
            put(buf, body.x, y, &format!("{l:>w$}", w = yw as usize), yw, self.st(pal.muted));
            put(buf, body.x + yw, y, "┤", 1, self.st(pal.line));
        }
        let (w, h) = (usize::from(g.width) * 2, usize::from(g.height) * 4);
        // A change: each band settles from its values before; the axis is
        // the new one at once.
        let cols: Vec<Vec<f64>> = shown
            .iter()
            .map(|&s| (0..n).map(|l| self.settle_cell(i, &m.labels[l], &m.series[s], m.get(l, s))).collect())
            .collect();
        let mut pts: Vec<Vec<(f64, f64)>> = vec![vec![]; shown.len()];
        for px in 0..w {
            let t = if w > 1 { px as f64 / (w - 1) as f64 } else { 0.0 };
            let mut base = 0.0;
            for (k, col) in cols.iter().enumerate() {
                let top = base + interp(col, t).max(0.0);
                let (b, tp) = (base / ymax * h as f64, top / ymax * h as f64);
                let top_row = (tp.ceil() as usize).min(h).saturating_sub(1);
                for py in (b.round() as usize)..(tp.round() as usize).min(h) {
                    // A solid edge on top and a texture per series below it.
                    let weave = match k % 3 {
                        0 => (px + py) % 2 == 0,
                        1 => px % 2 == 0 && py % 2 == 0,
                        _ => (px + 2 * py) % 4 == 0,
                    };
                    if py == top_row || weave {
                        pts[k].push((px as f64, py as f64));
                    }
                }
                if top > base && tp.round() as usize == b.round() as usize {
                    pts[k].push((px as f64, (b.round() as usize).min(h - 1) as f64));
                }
                base = top;
            }
        }
        let colors: Vec<Color> = shown.iter().map(|s| self.series_color(i, m, *s)).collect();
        let canvas = Canvas::default()
            .marker(symbols::Marker::Braille)
            .x_bounds([0.0, (w - 1).max(1) as f64])
            .y_bounds([0.0, (h - 1).max(1) as f64])
            .paint(|ctx| {
                for (k, p) in pts.iter().enumerate() {
                    ctx.draw(&Points { coords: p, color: colors[k] });
                }
            });
        f.render_widget(canvas, g);
        // First data: the bands trace in left to right on standing axes.
        self.unveil(f, i, g);
        // X labels under the plot; the picked label sits at its place, marked.
        let (sel, hov) = self.picks(i, hovered);
        let ly = g.bottom();
        let buf = f.buffer_mut();
        let first = trunc(&m.labels[0], 12);
        let last = trunc(&m.labels[n - 1], 12);
        put(buf, g.x, ly, &first, g.width, self.st(pal.muted));
        put(buf, g.right().saturating_sub(width(&last)), ly, &last, width(&last), self.st(pal.muted));
        if let Some(l) = hov.or(sel).filter(|l| *l < n) {
            let x = g.x + ((l as f64 / (n.max(2) - 1) as f64) * f64::from(g.width - 1)).round() as u16;
            mark(buf, x, ly, "▲", self.st(pal.accent));
        }
        // The end marks, once the trace has reached the right edge.
        if m.series.len() > 1 && self.entrance(i).is_none() {
            let mut top = 0.0;
            for (k, col) in cols.iter().enumerate() {
                top += col.last().copied().unwrap_or(0.0).max(0.0);
                let rows = ((top / ymax) * f64::from(g.height)).ceil() as u16;
                let y = g.bottom() - rows.clamp(1, g.height);
                put(buf, g.right() - 1, y, self.series_mark(i, shown[k]), 1, self.st(colors[k]));
            }
        }
        self.point_hits(i, g, n);
    }

    // -----------------------------------------------------------------------
    // Heatmap
    // -----------------------------------------------------------------------

    fn draw_heatmap(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let (nx, ny) = (m.labels.len(), m.series.len());
        let cell = |l: usize, s: usize| m.values.get(l).and_then(|r| r.get(s).copied().flatten());
        // Every number here comes from cells a row gave, as on one line.
        let observed = || (0..nx).flat_map(move |l| (0..ny).map(move |s| (l, s))).filter_map(move |(l, s)| cell(l, s).map(|v| (l, s, v)));
        let lo = observed().map(|c| c.2).fold(0.0, f64::min);
        let hi = observed().map(|c| c.2).fold(0.0, f64::max);
        let missing = observed().count() < nx * ny;
        let (sel, hov) = self.picks(i, hovered);
        let picked = hov.or(sel);
        let total: f64 = observed().map(|c| c.2).sum();
        // The peak, then the total beside it, or on a row of its own when
        // there is one: never half a number.
        let (peak, full) = match observed().max_by(|a, b| a.2.total_cmp(&b.2)) {
            Some((l, s, v)) => {
                let peak = format!("max {} at {} · {}", fmt_num(v, fmt), m.labels[l], m.series[s]);
                let full = format!("{peak} · total {}", fmt_num(total, fmt));
                (peak, full)
            }
            None => ("no values".to_string(), "no values".to_string()),
        };
        let (summary, total_text) = if cells(&full) <= r.width as usize {
            (full.clone(), String::new())
        } else {
            (peak.clone(), format!("total {}", fmt_num(total, fmt)))
        };
        // What each shade covers on a scale.
        let scale = |lo: f64, hi: f64| -> Vec<Span<'static>> {
            if lo < 0.0 {
                // A signed scale: lowest to highest, darker higher.
                return vec![
                    Span::styled(format!("{} ", axis(lo, fmt)), self.st(pal.muted)),
                    Span::styled(SHADES[1..].concat(), self.st(color)),
                    Span::styled(format!(" {}", axis(hi, fmt)), self.st(pal.muted)),
                ];
            }
            let mut spans = vec![Span::styled("· 0", self.st(pal.muted))];
            for lv in 1..=4 {
                spans.push(Span::raw("  "));
                spans.push(Span::styled(SHADES[lv], self.st(color)));
                let t = hi * lv as f64 / 4.0;
                let t = if hi.fract() == 0.0 && hi >= 4.0 { t.floor() } else { t };
                spans.push(Span::styled(format!(" ≤{}", axis(t, fmt)), self.st(pal.muted)));
            }
            spans
        };
        let yw = m.series.iter().map(|s| width(s)).max().unwrap_or(1).min(10) + 1;
        let fit_x = r.width.saturating_sub(yw) as usize;
        if r.height < ny as u16 + 1 || fit_x == 0 {
            // Short of a row per series: the columns' totals as one strip,
            // their labels, the series ranked by their totals, then the peak;
            // as many of those as the rows hold, in that order.
            let totals: Vec<Option<f64>> = (0..nx).map(|l| (0..ny).filter_map(|s| cell(l, s)).reduce(|a, b| a + b)).collect();
            let tlo = totals.iter().flatten().copied().fold(0.0, f64::min);
            let thi = totals.iter().flatten().copied().fold(0.0, f64::max);
            let cw = (r.width as usize / nx.max(1)).clamp(1, 3) as u16;
            let gw = if cw >= 3 { cw - 1 } else { cw };
            let start = nx.saturating_sub((r.width / cw) as usize);
            // The peak and the total come first; the rest fills what is left.
            let rows = r.height - u16::from(!total_text.is_empty() && r.height >= 3);
            let mut y = r.y;
            let buf = f.buffer_mut();
            if rows >= 2 {
                for (k, l) in (start..nx).enumerate() {
                    let x = r.x + k as u16 * cw;
                    let (g, c) = match totals[l] {
                        None => (NO_DATA, pal.line),
                        Some(t) => {
                            let lv = shade(t, tlo, thi).min(self.shade_cap(i));
                            (SHADES[lv], if lv == 0 { pal.line } else { color })
                        }
                    };
                    put(buf, x, y, &g.repeat(gw as usize), gw, self.st(c));
                    let best = (0..ny).filter_map(|s| cell(l, s).map(|v| (s, v))).max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |b| b.0);
                    self.hit(Rect::new(x, y, cw, 1), Hit::Item(i, l * ny + best));
                }
                y += 1;
            }
            if rows >= 3 {
                let mut next = r.x;
                for (k, l) in (start..nx).enumerate() {
                    let (x, label) = (r.x + k as u16 * cw, &m.labels[l]);
                    if x >= next && x + width(label) <= r.right() {
                        put(buf, x, y, label, width(label), self.st(pal.muted));
                        next = x + width(label) + 1;
                    }
                }
                y += 1;
            }
            if rows >= 5 {
                f.render_widget(Paragraph::new(Line::from(scale(tlo, thi))), Rect::new(r.x, y, r.width, 1));
                y += 1;
            }
            let buf = f.buffer_mut();
            if rows >= 4 {
                let mut ranked: Vec<(usize, f64)> = (0..ny).filter_map(|s| (0..nx).filter_map(|l| cell(l, s)).reduce(|a, b| a + b).map(|t| (s, t))).collect();
                ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
                // Whole entries only: never half a number.
                let mut line = String::new();
                for (s, t) in ranked {
                    let item = format!("{}{} {}", if line.is_empty() { "" } else { " · " }, m.series[s], fmt_num(t, fmt));
                    if cells(&line) + cells(&item) > r.width as usize {
                        break;
                    }
                    line.push_str(&item);
                }
                put(buf, r.x, y, &line, r.width, self.st(pal.text));
                y += 1;
            }
            put(f.buffer_mut(), r.x, y, &fit_parts(&summary, r.width), r.width, self.st(pal.muted));
            if y + 1 < r.bottom() {
                put(f.buffer_mut(), r.x, y + 1, &total_text, r.width, self.st(pal.muted));
            }
            return;
        }
        let cw = (fit_x / nx).clamp(1, 6) as u16;
        let shown_x = (fit_x / cw as usize).min(nx);
        let start = nx - shown_x;
        let glyph_w = if cw >= 3 { cw - 1 } else { cw };
        let rows_left = r.height - ny as u16;
        let show_xl = rows_left >= 1;
        let show_legend = rows_left >= 2;
        let x0 = r.x + yw;
        let buf = f.buffer_mut();
        for s in 0..ny {
            let y = r.y + s as u16;
            put(buf, r.x, y, &trunc(&m.series[s], (yw - 1) as usize), yw - 1, self.st(pal.muted));
            for (k, l) in (start..nx).enumerate() {
                let x = x0 + k as u16 * cw;
                let idx = l * ny + s;
                let (g, c) = match cell(l, s) {
                    None => (NO_DATA, pal.line),
                    Some(v) => {
                        // First data: the cells develop a shade a frame.
                        let lv = shade(v, lo, hi).min(self.shade_cap(i));
                        (SHADES[lv], if lv == 0 { pal.line } else { color })
                    }
                };
                let c = if picked == Some(idx) { pal.accent } else { c };
                put(buf, x, y, &g.repeat(glyph_w as usize), glyph_w, self.st(c));
                self.hit(Rect::new(x, y, cw, 1), Hit::Item(i, idx));
            }
        }
        if show_xl {
            let y = r.y + ny as u16;
            let mut next = x0;
            for (k, l) in (start..nx).enumerate() {
                let label = &m.labels[l];
                let x = x0 + k as u16 * cw;
                if x >= next && x + width(label) <= r.right() {
                    put(buf, x, y, label, width(label), self.st(pal.muted));
                    next = x + width(label) + 1;
                }
            }
        }
        if show_legend {
            let y = r.y + ny as u16 + 1;
            let mut spans = scale(lo, hi);
            if missing {
                spans.push(Span::raw("  "));
                spans.push(Span::styled(format!("{NO_DATA} no data"), self.st(pal.muted)));
            }
            let fits = |t: &str| Line::from(spans.clone()).width() + 3 + cells(t) <= r.width as usize;
            if fits(&full) {
                spans.push(Span::styled(format!("   {full}"), self.st(pal.muted)));
            } else if rows_left < 3 {
                // No row of its own: the peak if it fits whole, else nothing.
                if fits(&peak) {
                    spans.push(Span::styled(format!("   {peak}"), self.st(pal.muted)));
                }
            } else {
                put(f.buffer_mut(), r.x, y + 1, &fit_parts(&summary, r.width), r.width, self.st(pal.muted));
                if rows_left >= 4 {
                    put(f.buffer_mut(), r.x, y + 2, &total_text, r.width, self.st(pal.muted));
                }
            }
            f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, y, r.width, 1));
        }
    }

    // -----------------------------------------------------------------------
    // Calendar
    // -----------------------------------------------------------------------

    pub(super) fn draw_calendar(&self, f: &mut Frame, i: usize, r: Rect, pts: &[Point], color: Color, hovered: Option<usize>) {
        if r.width < 4 || r.height == 0 {
            return;
        }
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let Some(first) = pts.first().and_then(|p| cm::parse_day(&p.label)) else {
            return self.nothing(f, r);
        };
        let n = pts.len();
        let max = pts.iter().map(|p| p.value).fold(0.0, f64::max);
        let total: f64 = pts.iter().map(|p| p.value).sum();
        let active = pts.iter().filter(|p| p.value > 0.0).count();
        let best = pts
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.value.total_cmp(&b.1.value))
            .map(|(k, _)| k)
            .unwrap_or(0);
        let streak = pts.iter().rev().take_while(|p| p.value > 0.0).count();
        let day_name = |d: i64| {
            let (_, mo, dd) = cm::civil_from_days(d);
            format!("{} {dd} {}", DAY_NAMES[cm::weekday(d)], MONTH_NAMES[mo as usize - 1])
        };
        let summary = format!(
            "{} total · {active} of {n} days active · best {} on {} · streak {streak}",
            fmt_num(total, fmt),
            fmt_num(max, fmt),
            day_name(first + best as i64),
        );
        let (sel, hov) = self.picks(i, hovered);
        let picked = hov.or(sel);
        // First data: the days develop a shade a frame, light ones first.
        let cap = self.shade_cap(i);
        let glyph = |k: usize| SHADES[level(pts[k].value, max).min(cap)];
        let style = |k: usize| {
            self.st(if picked == Some(k) {
                pal.accent
            } else if pts[k].value <= 0.0 {
                pal.line
            } else {
                color
            })
        };
        if r.height < 8 {
            // Short of a row per weekday: the days run in rows, oldest first,
            // with the months over the first row, the legend, then the
            // summary; as many of those as the rows hold.
            let (w, h) = (r.width as usize, r.height as usize);
            let months = h >= 3;
            let legend = h >= 4;
            let strips = h.saturating_sub(1 + usize::from(months) + usize::from(legend)).clamp(1, n.div_ceil(w).max(1));
            let start = n.saturating_sub(strips * w);
            let mut y = r.y;
            let buf = f.buffer_mut();
            if months && h >= 2 {
                let mut next = r.x;
                for x in 0..w.min(n - start) {
                    let (_, mo, dd) = cm::civil_from_days(first + (start + x) as i64);
                    let px = r.x + x as u16;
                    if (x == 0 || dd == 1) && px >= next && px + 3 <= r.right() {
                        put(buf, px, y, MONTH_NAMES[mo as usize - 1], 3, self.st(pal.muted));
                        next = px + 4;
                    }
                }
                y += 1;
            }
            if h >= 2 {
                for k in start..n {
                    let (row, x) = ((k - start) / w, (k - start) % w);
                    let (px, py) = (r.x + x as u16, y + row as u16);
                    put(buf, px, py, glyph(k), 1, style(k));
                    self.hit(Rect::new(px, py, 1, 1), Hit::Item(i, k));
                }
                y += strips as u16;
            }
            if legend {
                let mut spans = vec![Span::styled("less ", self.st(pal.muted))];
                for lv in 0..=4 {
                    spans.push(Span::styled(SHADES[lv], self.st(if lv == 0 { pal.line } else { color })));
                    spans.push(Span::raw(" "));
                }
                spans.push(Span::styled("more", self.st(pal.muted)));
                if start > 0 {
                    spans.push(Span::styled(format!("   the last {} of {n} days", n - start), self.st(pal.muted)));
                }
                f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, y, r.width, 1));
                y += 1;
            }
            let rest = Rect::new(r.x, y, r.width, r.bottom().saturating_sub(y));
            let lines = part_rows(&summary, r.width as usize, rest.height as usize);
            self.text_lines(f, rest, lines.into_iter().map(|l| Line::from(Span::styled(l, self.st(pal.muted)))).collect());
            return;
        }
        // Weeks are columns (Monday on top), months label the first row.
        let left = 4u16;
        let wk0 = first - cm::weekday(first) as i64; // the Monday of the first week
        let last = first + n as i64 - 1;
        let weeks = ((last - wk0) / 7 + 1) as u16;
        let cw: u16 = if (r.width - left) / 2 >= weeks.min(26) { 2 } else { 1 };
        let fit = (r.width - left) / cw;
        let w_start = weeks.saturating_sub(fit);
        let top = r.y + 1;
        let buf = f.buffer_mut();
        for (row, name) in [(0, "Mon"), (2, "Wed"), (4, "Fri")] {
            put(buf, r.x, top + row, name, 3, self.st(pal.muted));
        }
        let mut next_label = r.x + left;
        for w in w_start..weeks {
            let x = r.x + left + (w - w_start) * cw;
            let monday = wk0 + i64::from(w) * 7;
            for wd in 0..7 {
                let d = monday + wd;
                if d < first || d > last {
                    continue;
                }
                let k = (d - first) as usize;
                put(buf, x, top + wd as u16, glyph(k), 1, style(k));
                self.hit(Rect::new(x, top + wd as u16, cw, 1), Hit::Item(i, k));
            }
            // A month name where the week holds its first day (or the first column).
            let starts = (0..7).map(|wd| monday + wd).find(|d| cm::civil_from_days(*d).2 == 1);
            let label_day = starts.or((w == w_start).then_some(monday.max(first)));
            if let Some(d) = label_day {
                let name = MONTH_NAMES[cm::civil_from_days(d).1 as usize - 1];
                if x >= next_label && x + 3 <= r.right() {
                    put(buf, x, r.y, name, 3, self.st(pal.muted));
                    next_label = x + 4;
                }
            }
        }
        if r.height >= 9 {
            let y = top + 7;
            let mut spans = vec![Span::styled("less ", self.st(pal.muted))];
            for lv in 0..=4 {
                spans.push(Span::styled(SHADES[lv], self.st(if lv == 0 { pal.line } else { color })));
                spans.push(Span::raw(" "));
            }
            if r.height >= 10 && 18 + cells(&summary) > r.width as usize {
                spans.push(Span::styled("more", self.st(pal.muted)));
                put(f.buffer_mut(), r.x, y + 1, &fit_parts(&summary, r.width), r.width, self.st(pal.muted));
            } else {
                let room = r.width.saturating_sub(Line::from(spans.clone()).width() as u16 + 7);
                spans.push(Span::styled(format!("more   {}", fit_parts(&summary, room)), self.st(pal.muted)));
            }
            f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, y, r.width, 1));
        }
    }

    // -----------------------------------------------------------------------
    // Scatter
    // -----------------------------------------------------------------------

    fn draw_scatter(&self, f: &mut Frame, i: usize, r: Rect, dots: &[Dot], color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        // The panel's format is for y, the value; x is in units of its own.
        let plain = NumFmt::default();
        if dots.is_empty() {
            return self.nothing(f, r);
        }
        let (xlo, xhi) = nice_bounds(dots.iter().map(|d| d.x));
        let (ylo, yhi) = nice_bounds(dots.iter().map(|d| d.y));
        let corr = cm::correlation(dots).map_or(String::new(), |c| format!(" · r {c:.2}"));
        let stats = format!(
            "{} points · x {}–{} · y {}–{}{corr}",
            dots.len(),
            axis(dots.iter().map(|d| d.x).fold(f64::MAX, f64::min), &plain),
            axis(dots.iter().map(|d| d.x).fold(f64::MIN, f64::max), &plain),
            axis(dots.iter().map(|d| d.y).fold(f64::MAX, f64::min), fmt),
            axis(dots.iter().map(|d| d.y).fold(f64::MIN, f64::max), fmt),
        );
        let ylabels = [axis(yhi, fmt), axis(ylo, fmt)];
        let yw = ylabels.iter().map(|l| width(l)).max().unwrap_or(1);
        // The y labels and their rule take their width first; a plot narrower
        // than 8 columns says nothing a line of text does not.
        let plot_w = r.width.checked_sub(yw + 1).filter(|w| *w >= 8);
        let (Some(plot_w), false) = (plot_w, r.height < 3) else {
            let lines = part_rows(&stats, r.width as usize, r.height as usize);
            return self.text_lines(f, r, lines.into_iter().map(|l| Line::from(Span::styled(l, self.st(pal.muted)))).collect());
        };
        let g = Rect::new(r.x + yw + 1, r.y + 1, plot_w, r.height - 2);
        let buf = f.buffer_mut();
        put(buf, r.x, r.y, &fit_parts(&stats, r.width), r.width, self.st(pal.muted));
        // A one-row plot has no room for both ends; the line above gives them.
        if g.height >= 2 {
            put(buf, r.x, g.y, &format!("{:>w$}", ylabels[0], w = yw as usize), yw, self.st(pal.muted));
            put(buf, r.x, g.bottom() - 1, &format!("{:>w$}", ylabels[1], w = yw as usize), yw, self.st(pal.muted));
        }
        for y in g.y..g.bottom() {
            put(buf, g.x - 1, y, "│", 1, self.st(pal.line));
        }
        // Both ends of the x axis under the plot, or neither: the first line
        // gives the range either way.
        let (xl, xh) = (axis(xlo, &plain), axis(xhi, &plain));
        if width(&xl) + 1 + width(&xh) <= g.width {
            put(buf, g.x, g.bottom(), &xl, g.width, self.st(pal.muted));
            put(buf, g.right() - width(&xh), g.bottom(), &xh, width(&xh), self.st(pal.muted));
        }
        let (w, h) = (f64::from(g.width) * 2.0, f64::from(g.height) * 4.0);
        let sx = |x: f64| ((x - xlo) / (xhi - xlo).max(f64::EPSILON) * (w - 1.0)).round();
        let sy = |y: f64| ((y - ylo) / (yhi - ylo).max(f64::EPSILON) * (h - 1.0)).round();
        let smax = dots.iter().filter_map(|d| d.size).fold(0.0, f64::max);
        let (sel, hov) = self.picks(i, hovered);
        let picked = hov.or(sel);
        let disc = |d: &Dot| -> Vec<(f64, f64)> {
            let rad = match d.size {
                Some(z) if smax > 0.0 => 0.6 + (z.max(0.0) / smax).sqrt() * 3.0,
                _ => 0.6,
            };
            let (cx, cy) = (sx(d.x), sy(d.y));
            let k = rad.ceil() as i64;
            let mut out = vec![];
            for dy in -k..=k {
                for dx in -k..=k {
                    let (x, y) = (cx + dx as f64, cy + dy as f64);
                    if ((dx * dx + dy * dy) as f64).sqrt() <= rad && x >= 0.0 && y >= 0.0 && x < w && y < h {
                        out.push((x, y));
                    }
                }
            }
            out
        };
        let normal: Vec<(f64, f64)> = dots
            .iter()
            .enumerate()
            .filter(|(k, _)| picked != Some(*k))
            .flat_map(|(_, d)| disc(d))
            .collect();
        let chosen: Vec<(f64, f64)> = picked.and_then(|k| dots.get(k)).map(disc).unwrap_or_default();
        let canvas = Canvas::default()
            .marker(symbols::Marker::Braille)
            .x_bounds([0.0, w - 1.0])
            .y_bounds([0.0, h - 1.0])
            .paint(|ctx| {
                ctx.draw(&Points { coords: &normal, color });
                ctx.draw(&Points { coords: &chosen, color: pal.accent });
            });
        f.render_widget(canvas, g);
        // Entrance: the dots arrive left to right along x.
        self.unveil(f, i, g);
        // Every cell a disc covers is its hit; larger discs go first, so a
        // small dot drawn on a big one stays its own.
        let mut by_size: Vec<usize> = (0..dots.len()).collect();
        by_size.sort_by(|&a, &b| dots[b].size.unwrap_or(0.0).total_cmp(&dots[a].size.unwrap_or(0.0)));
        for k in by_size {
            let mut cells: Vec<(u16, u16)> = disc(&dots[k])
                .into_iter()
                .map(|(x, y)| ((g.x + (x / 2.0) as u16).min(g.right() - 1), (g.bottom() - 1 - (y / 4.0) as u16).max(g.y)))
                .collect();
            cells.sort_unstable();
            cells.dedup();
            for (x, y) in cells {
                self.hit(Rect::new(x, y, 1, 1), Hit::Item(i, k));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Candles
    // -----------------------------------------------------------------------

    fn draw_candles(&self, f: &mut Frame, i: usize, r: Rect, cs: &[Candle], hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let Some(last) = cs.last() else {
            return self.nothing(f, r);
        };
        let n = cs.len();
        let prev = if n >= 2 { cs[n - 2].close } else { last.open };
        let ch = last.close - prev;
        let (arrow, c) = if ch >= 0.0 { ("▲", pal.good) } else { ("▼", pal.bad) };
        // No percent from a zero price: it would be infinite.
        let pct = (prev.abs() > f64::EPSILON).then(|| format!(" ({:+.2}%)", ch / prev.abs() * 100.0)).unwrap_or_default();
        let head = vec![
            Span::styled(fmt_num(last.close, fmt), self.st(pal.text).add_modifier(Modifier::BOLD)),
            Span::styled(
                format!(" {arrow} {}{}{pct}", if ch >= 0.0 { "+" } else { "-" }, fmt_num(ch.abs(), fmt)),
                self.st(c),
            ),
            Span::styled(format!("  {}", last.label), self.st(pal.muted)),
        ];
        f.render_widget(Paragraph::new(Line::from(head)), Rect::new(r.x, r.y, r.width, 1));
        if r.height <= 3 || r.width < 16 {
            if r.height >= 2 {
                let closes: Vec<f64> = cs.iter().map(|c| c.close).collect();
                put(f.buffer_mut(), r.x, r.y + 1, &spark(&closes, r.width as usize), r.width, self.st(c));
            }
            return;
        }
        // Prices on the right, one or two columns per candle, newest kept.
        let (sel, hov) = self.picks(i, hovered);
        let picked = hov.or(sel);
        let rows = r.height - 2;
        let probe: Vec<String> = cs.iter().map(|c| fmt_num(c.high, fmt)).collect();
        let aw = probe.iter().map(|l| width(l)).max().unwrap_or(4) + 2;
        let cols = r.width.saturating_sub(aw);
        let cw: u16 = if cols / 2 >= n.min(40) as u16 { 2 } else { 1 };
        let visible = (cols / cw).max(1) as usize;
        let mut start = n.saturating_sub(visible);
        if let Some(p) = picked.filter(|p| *p < start) {
            start = p;
        }
        let shown = &cs[start..(start + visible).min(n)];
        let hi = shown.iter().map(|c| c.high).fold(f64::MIN, f64::max);
        let lo = shown.iter().map(|c| c.low).fold(f64::MAX, f64::min);
        let (lo, hi) = if hi > lo { (lo, hi) } else { (lo - 1.0, hi + 1.0) };
        let step = (hi - lo) / f64::from(rows);
        let top = r.y + 1;
        let buf = f.buffer_mut();
        for (k, cd) in shown.iter().enumerate() {
            let x = r.x + k as u16 * cw;
            let (blo, bhi) = (cd.open.min(cd.close), cd.open.max(cd.close));
            let style = self.st(if cd.up() { pal.good } else { pal.bad });
            for row in 0..rows {
                let ctop = hi - f64::from(row) * step;
                let cbot = ctop - step;
                let mid = (ctop + cbot) / 2.0;
                let body = bhi >= cbot && blo <= ctop;
                // Up bodies are hollow (double line), down bodies solid, so
                // direction reads without colour.
                let g = if body {
                    if cd.up() { "║" } else { "┃" }
                } else {
                    let upper = cd.high >= mid && cd.low <= ctop;
                    let lower = cd.high >= cbot && cd.low <= mid;
                    match (upper, lower) {
                        (true, true) => "│",
                        (true, false) => "╵",
                        (false, true) => "╷",
                        _ => " ",
                    }
                };
                if g != " " {
                    put(buf, x, top + row, g, 1, style);
                }
            }
            self.hit(Rect::new(x, top, cw, rows + 1), Hit::Item(i, start + k));
        }
        // Entrance: the candles arrive left to right, oldest first.
        self.unveil(f, i, Rect::new(r.x, top, (shown.len() as u16 * cw).min(cols), rows));
        let buf = f.buffer_mut();
        // Axis: high, middle, low, and the last close tagged where it sits.
        let ax = (r.right() + 1).saturating_sub(aw);
        for (row, v) in [(0, hi), (rows / 2, (hi + lo) / 2.0), (rows - 1, lo)] {
            put(buf, ax, top + row, &fmt_num(v, fmt), aw - 1, self.st(pal.muted));
        }
        // The last close is tagged where it sits, while that candle is shown.
        if start + shown.len() == n {
            let lrow = (((hi - last.close) / step).floor().max(0.0) as u16).min(rows - 1);
            put(buf, ax.saturating_sub(1), top + lrow, &format!("◀{}", fmt_num(last.close, fmt)), aw, self.st(c));
        }
        let by = top + rows;
        put(buf, r.x, by, &trunc(&shown[0].label, 12), cols, self.st(pal.muted));
        let ll = trunc(&shown[shown.len() - 1].label, 12);
        let lx = (r.x + shown.len() as u16 * cw).saturating_sub(width(&ll)).max(r.x);
        put(buf, lx, by, &ll, width(&ll), self.st(pal.muted));
        if let Some(p) = picked.filter(|p| *p >= start && *p < start + shown.len()) {
            mark(buf, r.x + (p - start) as u16 * cw, by, "▲", self.st(pal.accent));
        }
    }

    // -----------------------------------------------------------------------
    // Bullet
    // -----------------------------------------------------------------------

    fn draw_bullets(&self, f: &mut Frame, i: usize, r: Rect, bs: &[BulletRow], color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        if bs.is_empty() {
            return self.nothing(f, r);
        }
        let texts: Vec<String> = bs
            .iter()
            .map(|b| match b.target {
                Some(t) if b.met() == Some(true) => format!("{} / {} ✓", axis(b.value, fmt), axis(t, fmt)),
                Some(t) => format!("{} / {}", axis(b.value, fmt), axis(t, fmt)),
                None => axis(b.value, fmt),
            })
            .collect();
        let tw = texts.iter().map(|t| width(t)).max().unwrap_or(1);
        let single = bs.len() == 1 && bs[0].label == self.dash.panels[i].title;
        let label_w = if single {
            0
        } else {
            bs.iter().map(|b| width(&b.label)).max().unwrap_or(4).clamp(3, (r.width / 4).clamp(3, 20))
        };
        let bar_w = r.width.saturating_sub(label_w + u16::from(label_w > 0) + tw + 1);
        let bh: u16 = if r.height >= bs.len() as u16 * 3 { 3 } else { 1 };
        let view = (r.height / bh) as usize;
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(bs.len().saturating_sub(view));
        let (sel, hov) = self.picks(i, hovered);
        // First data: the bars grow on their standing bands one after
        // another, and a target lands once its bar is whole. A change:
        // each bar settles from its value before. The numbers are new at once.
        let motion = self.chart_motion(i);
        let before = match motion {
            Motion::Settle(PanelData::Bullets(b), _) => Some(b),
            _ => None,
        };
        let shown = bs.len().saturating_sub(offset).min(view);
        for (row, k) in (offset..bs.len()).take(view).enumerate() {
            let b = &bs[k];
            let grown = grow::wave(motion.entering(), row, shown);
            let was = before.and_then(|w| w.iter().find(|x| x.label == b.label)).map(|x| x.value);
            let drawn = motion.settle(was, b.value) * grown;
            let y0 = r.y + row as u16 * bh;
            let ymid = y0 + bh / 2;
            let x0 = r.x + label_w + u16::from(label_w > 0);
            let at = |v: f64| (v / b.max.max(f64::EPSILON) * f64::from(bar_w)).clamp(0.0, f64::from(bar_w));
            let band = |cell: u16| {
                let v = (f64::from(cell) + 0.5) / f64::from(bar_w) * b.max;
                let region = b.band(v);
                if b.bands.is_empty() {
                    "─"
                } else {
                    ["▓", "▒", "░"][region.min(2)]
                }
            };
            let buf = f.buffer_mut();
            if label_w > 0 {
                put(buf, r.x, ymid, &format!("{:<w$}", trunc(&b.label, label_w as usize), w = label_w as usize), label_w, self.label_style(k, sel, hov));
            }
            for y in y0..y0 + bh {
                for cell in 0..bar_w {
                    put(buf, x0 + cell, y, band(cell), 1, self.st(pal.line));
                }
            }
            let bar = hbar(at(drawn));
            put(buf, x0, ymid, &bar, bar_w, self.st(if hov == Some(k) || sel == Some(k) { pal.accent } else { color }));
            if let Some(t) = b.target.filter(|_| grown >= 1.0) {
                let tx = x0 + (at(t).round() as u16).min(bar_w.saturating_sub(1));
                for y in y0..y0 + bh {
                    put(buf, tx, y, "┃", 1, self.st(pal.text));
                }
            }
            let met = b.met() == Some(true);
            put(buf, r.right().saturating_sub(tw), ymid, &format!("{:>w$}", texts[k], w = tw as usize), tw, self.st(if met { pal.good } else { pal.text }));
            self.hit(Rect::new(r.x, y0, r.width, bh), Hit::Item(i, k));
        }
    }

    // -----------------------------------------------------------------------
    // Agenda: a month and the events coming up
    // -----------------------------------------------------------------------

    /// A month grid (today reversed, days with events marked `•`) beside or
    /// above the upcoming events, and a line naming the next one. The month
    /// follows the selected event.
    #[allow(clippy::too_many_arguments)]
    fn draw_agenda(&self, f: &mut Frame, i: usize, r: Rect, events: &[Event], days: &[i64], color: Color, hovered: Option<usize>) {
        if r.width < 4 || r.height == 0 {
            return;
        }
        let pal = &self.palette;
        let now = crate::views::now();
        let (sel, hov) = self.picks(i, hovered);
        let summary = match next_event(events, now) {
            Some(e) => format!("next: {} · {} · {}", e.title, when(e, now), until_words(e.start - now)),
            None => "nothing coming up".into(),
        };
        let bottom = r.bottom() - 1;
        put(f.buffer_mut(), r.x, bottom, &fit_parts(&summary, r.width), r.width, self.st(pal.text));
        if r.height == 1 {
            return;
        }
        let body = Rect { height: r.height - 1, ..r };
        let (gw, gh) = (20u16, 8u16);
        let side = body.width >= gw + 2 + 18 && body.height >= gh;
        let above = !side && body.width >= gw && body.height >= gh + 3;
        let list = if side {
            Rect::new(body.x + gw + 2, body.y, body.width - gw - 2, body.height)
        } else if above {
            Rect::new(body.x, body.y + gh + 1, body.width, body.height - gh - 1)
        } else {
            body
        };
        if side || above {
            let month = sel
                .or(hov)
                .and_then(|k| events.get(k))
                .and_then(|e| date_of(e.start))
                .or_else(|| date_of(now));
            if let Some(month) = month {
                self.month_grid(f, i, Rect::new(body.x, body.y, gw, gh), month, events, days, color, sel.or(hov));
            }
        }
        // The list: a day's name on its first event, then time and title.
        let view = list.height as usize;
        self.visible.borrow_mut()[i] = view.max(1);
        if events.is_empty() {
            put(f.buffer_mut(), list.x, list.y, "no upcoming events", list.width, self.st(pal.muted));
            return;
        }
        let offset = self.panels[i].offset.min(events.len().saturating_sub(view));
        let shown = &events[offset..(offset + view).min(events.len())];
        let label_w = shown.iter().map(|e| width(&day_words(e.start, now))).max().unwrap_or(5);
        let focused = i == self.focus;
        let arriving = self.arriving(i);
        let buf = f.buffer_mut();
        for (row, e) in shown.iter().enumerate() {
            let k = offset + row;
            let y = list.y + row as u16;
            if arriving.get(k) == Some(&true) {
                continue;
            }
            let first = row == 0 || date_of(shown[row - 1].start) != date_of(e.start);
            let day = if first { day_words(e.start, now) } else { String::new() };
            let at = if e.all_day { "all day".to_string() } else { crate::dash::collab::clock_time(e.start, &crate::dash::collab::local(), false) };
            let line = format!("{day:<w$}  {at:<7}  {}", e.title, w = label_w as usize);
            let past = e.start < now && !e.all_day;
            let mut st = self.st(if past { pal.muted } else { pal.text });
            if focused && sel == Some(k) {
                st = st.add_modifier(Modifier::REVERSED);
                put(buf, list.x, y, &" ".repeat(list.width as usize), list.width, st);
            } else if hov == Some(k) {
                st = st.add_modifier(Modifier::BOLD);
            }
            put(buf, list.x, y, &trunc(&line, list.width as usize), list.width, st);
            self.hit(Rect::new(list.x, y, list.width, 1), Hit::Item(i, k));
        }
    }

    /// One month, Monday first: today reversed, event days bold with `•`,
    /// the picked event's day underlined. A click on a marked day picks its
    /// first event.
    #[allow(clippy::too_many_arguments)]
    fn month_grid(&self, f: &mut Frame, i: usize, r: Rect, month: jiff::civil::Date, events: &[Event], days: &[i64], color: Color, picked: Option<usize>) {
        let pal = &self.palette;
        let today = date_of(crate::views::now());
        let first = month.first_of_month();
        let marked: HashSet<jiff::civil::Date> = days.iter().filter_map(|t| date_of(*t)).collect();
        let picked_day = picked.and_then(|k| events.get(k)).and_then(|e| date_of(e.start));
        let buf = f.buffer_mut();
        let title = first.strftime("%B %Y").to_string();
        put(buf, r.x + r.width.saturating_sub(width(&title)) / 2, r.y, &title, r.width, self.st(pal.text).add_modifier(Modifier::BOLD));
        put(buf, r.x, r.y + 1, "Mo Tu We Th Fr Sa Su", r.width, self.st(pal.muted));
        let lead = first.weekday().to_monday_zero_offset() as u16;
        for d in 1..=first.days_in_month() {
            let Ok(date) = first.with().day(d).build() else { continue };
            let cell = lead + d as u16 - 1;
            let (x, y) = (r.x + cell % 7 * 3, r.y + 2 + cell / 7);
            let has = marked.contains(&date);
            let weekend = cell % 7 >= 5;
            let mut st = self.st(if has { color } else if weekend { pal.muted } else { pal.text });
            if has {
                st = st.add_modifier(Modifier::BOLD);
            }
            if picked_day == Some(date) {
                st = st.add_modifier(Modifier::UNDERLINED);
            }
            if today == Some(date) {
                st = st.add_modifier(Modifier::REVERSED);
            }
            put(buf, x, y, &format!("{d:>2}"), 2, st);
            if has {
                put(buf, x + 2, y, "•", 1, self.st(color));
                if let Some(k) = events.iter().position(|e| date_of(e.start) == Some(date)) {
                    self.hit(Rect::new(x, y, 3, 1), Hit::Item(i, k));
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Composition bar: a pie's form when a donut has no room
    // -----------------------------------------------------------------------

    /// One bar split into the parts of a whole, each in its own colour and
    /// fill (`█ ▓ ▒ ░`), with the names and shares wrapped underneath.
    pub(super) fn draw_parts(&self, f: &mut Frame, i: usize, r: Rect, pts: &[Point], hovered: Option<usize>) {
        let pal = &self.palette;
        let total: f64 = pts.iter().map(|x| x.value.max(0.0)).sum();
        if pts.is_empty() || total <= 0.0 || r.width < 4 || r.height == 0 {
            return self.nothing(f, r);
        }
        let (sel, hov) = self.picks(i, hovered);
        let other = |k: usize| pts[k].label == "Other" && k + 1 == pts.len();
        let fill = |k: usize| if other(k) { "·" } else { FILLS[k % FILLS.len()] };
        let style = |k: usize| {
            self.st(if hov == Some(k) || sel == Some(k) {
                pal.accent
            } else if other(k) {
                pal.muted
            } else {
                pal.series(k)
            })
        };
        let pct = |k: usize| cm::share_text(pts[k].value, total);
        let entry = |k: usize| format!("{} {} {}", fill(k), trunc(&pts[k].label, 24), pct(k));
        // One row: a short bar and the largest part in words.
        let (bar_w, words) = if r.height == 1 {
            let words = format!(" {}{}", entry(0), if pts.len() > 1 { format!(" +{}", pts.len() - 1) } else { String::new() });
            (r.width.saturating_sub(width(&words)).max(r.width / 3), Some(words))
        } else {
            (r.width, None)
        };
        let counts = split(&pts.iter().map(|x| x.value).collect::<Vec<_>>(), bar_w as usize);
        let buf = f.buffer_mut();
        let mut x = r.x;
        for (k, n) in counts.iter().enumerate() {
            put(buf, x, r.y, &fill(k).repeat(*n), *n as u16, style(k));
            if *n > 0 {
                self.hit(Rect::new(x, r.y, *n as u16, 1), Hit::Item(i, k));
            }
            x += *n as u16;
        }
        if let Some(w) = words {
            put(buf, r.x + bar_w, r.y, &w, r.width - bar_w, self.st(pal.text));
            return;
        }
        // The legend flows under the bar; what does not fit is counted.
        let (mut lx, mut ly) = (r.x, r.y + 1 + u16::from(r.height >= 4));
        for k in 0..pts.len() {
            let e = entry(k);
            let w = width(&e);
            if lx > r.x && lx + w > r.right() {
                lx = r.x;
                ly += 1;
            }
            let last_row = ly + 1 >= r.bottom();
            let more = format!("+{} more", pts.len() - k);
            if ly >= r.bottom() || (last_row && k + 1 < pts.len() && lx + w + 2 + width(&more) > r.right()) {
                if ly < r.bottom() {
                    put(buf, lx, ly, &more, r.right().saturating_sub(lx), self.st(pal.muted));
                }
                break;
            }
            put(buf, lx, ly, fill(k), 1, style(k));
            let label_st = self.label_style(k, sel, hov);
            put(buf, lx + 2, ly, &trunc(&pts[k].label, 24), r.right().saturating_sub(lx + 2), label_st);
            let px = lx + 2 + width(&trunc(&pts[k].label, 24)) + 1;
            put(buf, px, ly, &pct(k), r.right().saturating_sub(px), self.st(pal.muted));
            self.hit(Rect::new(lx, ly, w.min(r.right() - lx), 1), Hit::Item(i, k));
            lx += w + 2;
        }
    }

    // -----------------------------------------------------------------------
    // Gauge with a target, bands or a dial
    // -----------------------------------------------------------------------

    /// The gauge's words: the value, the scale, and a status line (share,
    /// band, target) that sheds parts to fit `w`: the band name first, then
    /// the long target words, then the share. Always printed, whatever the shape.
    fn gauge_words(&self, i: usize, b: &BulletRow, w: u16) -> (String, String, String) {
        let fmt = &self.dash.panels[i].fmt;
        let value = fmt_num(b.value, fmt);
        let of = format!(" of {}", fmt_num(b.max, fmt));
        let pct = format!("{:.0}%", b.value / b.max.max(f64::EPSILON) * 100.0);
        // A value already in percent of 100 says the share itself.
        let pct = (pct != value).then_some(pct);
        let band = (!b.bands.is_empty()).then(|| {
            ["poor", "fair", "good"][b.band(b.value).min(2)].to_string()
        });
        let gap = b.target.map(|t| (t - b.value).abs());
        let (long, short) = match (b.met(), b.target, gap) {
            (Some(true), Some(t), _) => (Some(format!("target {} ✓", fmt_num(t, fmt))), Some("target ✓".to_string())),
            (Some(false), Some(t), Some(g)) if b.lower_is_better() => (
                Some(format!("{} over target {}", fmt_num(g, fmt), fmt_num(t, fmt))),
                Some(format!("{} over", axis(g, fmt))),
            ),
            (Some(false), Some(t), Some(g)) => (
                Some(format!("{} to target {}", fmt_num(g, fmt), fmt_num(t, fmt))),
                Some(format!("{} to go", axis(g, fmt))),
            ),
            _ => (None, None),
        };
        let join = |parts: [&Option<String>; 3]| parts.into_iter().flatten().cloned().collect::<Vec<_>>().join(" · ");
        let status = [
            join([&pct, &band, &long]),
            join([&pct, &None, &long]),
            join([&pct, &None, &short]),
            join([&None, &None, &short]),
        ]
        .into_iter()
        .find(|t| width(t) <= w)
        .unwrap_or_else(|| join([&None, &None, &short]));
        (value, of, status)
    }

    fn draw_target_gauge(&self, f: &mut Frame, i: usize, r: Rect, b: &BulletRow, color: Color) {
        if r.width < 4 || r.height == 0 {
            return;
        }
        let pal = &self.palette;
        let (value, of, status) = self.gauge_words(i, b, r.width);
        self.hit(r, Hit::Item(i, 0));
        let met = b.met() == Some(true);
        let status_st = self.st(if met { pal.good } else { pal.muted });
        // Entrance: the bar grows and the needle sweeps up from the left end;
        // the words are final from the first frame.
        // Update: it settles from the reading before.
        let now = if b.max > 0.0 { self.settle_ratio(i, b.value / b.max) * b.max } else { b.value };
        let shown = BulletRow { value: now * super::motion::enter::grown(self.entrance(i)), ..b.clone() };
        let centred = |f: &mut Frame, y: u16, spans: Vec<Span>| {
            f.render_widget(Paragraph::new(Line::from(spans)).alignment(ratatui::layout::Alignment::Center), Rect::new(r.x, y, r.width, 1));
        };
        let big = Style::default().fg(color).add_modifier(Modifier::BOLD);
        let value_line = |w: u16| {
            let mut v = vec![Span::styled(value.clone(), big)];
            if width(&value) + width(&of) <= w {
                v.push(Span::styled(of.clone(), self.st(pal.muted)));
            }
            v
        };
        if r.height == 1 {
            // One line: the bar, then the words.
            let (_, _, status) = self.gauge_words(i, b, r.width.saturating_sub(width(&value) + 2) * 2 / 3);
            let words = format!(" {value} {status}");
            let bar_w = r.width.saturating_sub(width(&words)).max(r.width / 3);
            self.gauge_bar(f, Rect::new(r.x, r.y, bar_w, 1), &shown, color);
            put(f.buffer_mut(), r.x + bar_w, r.y, &words, r.width - bar_w, self.st(pal.text));
            return;
        }
        let dial = self.dash.panels[i].chart.dial && r.height >= 5 && r.width >= 10;
        if dial {
            let dh = r.height - 2;
            self.gauge_dial(f, Rect::new(r.x, r.y, r.width, dh), &shown, color);
            centred(f, r.y + dh, value_line(r.width));
            centred(f, r.y + dh + 1, vec![Span::styled(trunc(&status, r.width as usize), status_st)]);
            return;
        }
        let top = r.y + r.height.saturating_sub(3) / 2;
        centred(f, top, value_line(r.width));
        self.gauge_bar(f, Rect::new(r.x + 1, top + 1, r.width.saturating_sub(2), 1), &shown, color);
        if r.height >= 3 {
            centred(f, top + 2, vec![Span::styled(trunc(&status, r.width as usize), status_st)]);
        }
    }

    /// The bar: the bands as shades along the track, the value in eighths,
    /// the target as ┃.
    fn gauge_bar(&self, f: &mut Frame, r: Rect, b: &BulletRow, color: Color) {
        let pal = &self.palette;
        let w = r.width;
        if w == 0 {
            return;
        }
        let at = |v: f64| (v / b.max.max(f64::EPSILON) * f64::from(w)).clamp(0.0, f64::from(w));
        let buf = f.buffer_mut();
        for cell in 0..w {
            let v = (f64::from(cell) + 0.5) / f64::from(w) * b.max;
            let region = b.band(v);
            let track = if b.bands.is_empty() { "━" } else { ["▓", "▒", "░"][region.min(2)] };
            put(buf, r.x + cell, r.y, track, 1, self.st(pal.line));
        }
        put(buf, r.x, r.y, &hbar(at(b.value)), w, self.st(color));
        if let Some(t) = b.target {
            put(buf, r.x + (at(t) as u16).min(w - 1), r.y, "┃", 1, self.st(pal.text));
        }
    }

    /// A half-circle dial in braille: the value fills the arc from the left,
    /// band edges are gaps in it, a needle points at the value and a tick
    /// marks the target.
    fn gauge_dial(&self, f: &mut Frame, r: Rect, b: &BulletRow, color: Color) {
        let pal = &self.palette;
        let (w, h) = (f64::from(r.width) * 2.0, f64::from(r.height) * 4.0);
        let (cx, cy) = (w / 2.0, 0.0);
        let rad = (h - 0.5).min(cx - 0.5);
        let thick = (rad * 0.25).max(1.5);
        let frac = |v: f64| (v / b.max.max(f64::EPSILON)).clamp(0.0, 1.0);
        let ratio = frac(b.value);
        let edges: Vec<f64> = b.bands.iter().map(|e| frac(*e)).collect();
        let (mut fill, mut track) = (vec![], vec![]);
        for yy in 0..h as usize {
            for xx in 0..w as usize {
                let (x, y) = (xx as f64 + 0.5, yy as f64 + 0.5);
                let d = (x - cx).hypot(y - cy);
                if d > rad || d < rad - thick {
                    continue;
                }
                // 0 at the left end of the arc, 1 at the right.
                let at = 1.0 - (y - cy).atan2(x - cx) / std::f64::consts::PI;
                if edges.iter().any(|e| (at - e).abs() * std::f64::consts::PI * d < 0.9) {
                    continue;
                }
                // The fill is the thick arc, the track a thin outer edge, so
                // the reading shows without colour.
                if at <= ratio {
                    fill.push((x, y));
                } else if d > rad - 1.0 {
                    track.push((x, y));
                }
            }
        }
        let point = |a: f64, d: f64| {
            let t = (1.0 - a) * std::f64::consts::PI;
            (cx + d * t.cos(), cy + d * t.sin())
        };
        let needle = point(ratio, rad - thick - 1.0);
        let tick = b.target.map(|t| (point(frac(t), rad - thick - 1.5), point(frac(t), rad)));
        let canvas = Canvas::default()
            .marker(symbols::Marker::Braille)
            .x_bounds([0.0, w])
            .y_bounds([0.0, h])
            .paint(move |ctx| {
                ctx.draw(&Points { coords: &track, color: pal.line });
                ctx.draw(&Points { coords: &fill, color });
                ctx.draw(&ratatui::widgets::canvas::Line::new(cx, cy + 0.5, needle.0, needle.1, pal.text));
                if let Some((a, z)) = tick {
                    ctx.draw(&ratatui::widgets::canvas::Line::new(a.0, a.1, z.0, z.1, pal.accent));
                }
            });
        f.render_widget(canvas, r);
    }

    // -----------------------------------------------------------------------
    // Waffle
    // -----------------------------------------------------------------------

    /// Rows and columns for a 100-cell grid in this box, and the cell width.
    fn waffle_grid(r: Rect) -> (u16, u16, u16) {
        for (rows, cols) in [(10u16, 10u16), (5, 20), (4, 25), (2, 50)] {
            if r.height >= rows {
                if r.width >= cols * 2 + 8 {
                    return (rows, cols, 2);
                }
                if r.width >= cols {
                    return (rows, cols, 1);
                }
            }
        }
        (1, r.width.max(1), 1)
    }

    pub(super) fn draw_waffle_ratio(&self, f: &mut Frame, i: usize, r: Rect, value: f64, max: f64, color: Color) {
        if r.width < 4 || r.height == 0 {
            return;
        }
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let ratio = if max > 0.0 { (value / max).clamp(0.0, 1.0) } else { 0.0 };
        let pct = format!("{:.0}%", ratio * 100.0);
        let of = format!("{} of {}", fmt_num(value, fmt), fmt_num(max, fmt));
        let (rows, cols, cw) = Self::waffle_grid(Rect::new(r.x, r.y, r.width.saturating_sub(width(&pct) + 1), r.height));
        let cells = u32::from(rows) * u32::from(cols);
        // Entrance: the cells fill in reading order; the words are final.
        let filled = (self.settle_ratio(i, ratio) * f64::from(cells) * super::motion::enter::grown(self.entrance(i))).round() as u32;
        let buf = f.buffer_mut();
        for k in 0..cells {
            let (row, col) = ((k / u32::from(cols)) as u16, (k % u32::from(cols)) as u16);
            let (g, c) = if k < filled { ("■", color) } else { ("□", pal.line) };
            put(buf, r.x + col * cw, r.y + row, g, 1, self.st(c));
        }
        let gx = r.x + cols * cw + 1;
        if rows == 1 {
            put(buf, gx, r.y, &format!("{pct} · {of}"), r.right().saturating_sub(gx), self.st(pal.text));
        } else {
            let y = r.y + rows / 2 - 1;
            put(buf, gx, y, &pct, r.right().saturating_sub(gx), self.st(color).add_modifier(Modifier::BOLD));
            put(buf, gx, y + 1, &of, r.right().saturating_sub(gx), self.st(pal.muted));
        }
    }

    pub(super) fn draw_waffle(&self, f: &mut Frame, i: usize, r: Rect, pts: &[Point], hovered: Option<usize>) {
        if r.width < 4 || r.height == 0 {
            return;
        }
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let total: f64 = pts.iter().map(|p| p.value.max(0.0)).sum();
        if pts.is_empty() || total <= 0.0 {
            return self.nothing(f, r);
        }
        let (sel, hov) = self.picks(i, hovered);
        let picked = hov.or(sel);
        let lw = pts.iter().map(|p| width(&p.label)).max().unwrap_or(4).min(16) + 12;
        let legend_right = r.width >= 20 + lw && r.height >= 4;
        let grid_box = if legend_right {
            Rect::new(r.x, r.y, r.width - lw - 1, r.height)
        } else {
            Rect::new(r.x, r.y, r.width, r.height.saturating_sub(pts.len().min(3) as u16).max(1))
        };
        let (rows, cols, cw) = Self::waffle_grid(grid_box);
        let cells = usize::from(rows) * usize::from(cols);
        // Update: the parts settle from their sizes before.
        let counts = split(&pts.iter().map(|p| self.settle_point(i, &p.label, p.value)).collect::<Vec<_>>(), cells);
        let mark = |k: usize| if pts[k].label == "Other" && k + 1 == pts.len() { "·" } else { MARKS[k % MARKS.len()] };
        let col = |k: usize| {
            if picked == Some(k) {
                pal.accent
            } else if pts[k].label == "Other" && k + 1 == pts.len() {
                pal.muted
            } else {
                pal.series(k)
            }
        };
        // Entrance: the cells fill in reading order, part by part.
        let lit = (cells as f64 * super::motion::enter::grown(self.entrance(i))).ceil() as usize;
        let buf = f.buffer_mut();
        let mut cell = 0usize;
        for (k, c) in counts.iter().enumerate() {
            for _ in 0..*c {
                if cell >= lit {
                    break;
                }
                let (row, cc) = ((cell / usize::from(cols)) as u16, (cell % usize::from(cols)) as u16);
                let (x, y) = (grid_box.x + cc * cw, grid_box.y + row);
                put(buf, x, y, mark(k), 1, self.st(col(k)));
                self.hit(Rect::new(x, y, cw, 1), Hit::Item(i, k));
                cell += 1;
            }
        }
        let legend = if legend_right {
            Rect::new(r.right() - lw, r.y, lw, r.height)
        } else {
            Rect::new(r.x, grid_box.y + rows, r.width, r.bottom().saturating_sub(grid_box.y + rows))
        };
        let view = legend.height as usize;
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(pts.len().saturating_sub(view));
        for (row, k) in (offset..pts.len()).take(view).enumerate() {
            let y = legend.y + row as u16;
            let pct = format!("{:>4}", cm::share_text(pts[k].value, total));
            let v = axis(pts[k].value, fmt);
            let name_w = legend.width.saturating_sub(width(&pct) + width(&v) + 4);
            let buf = f.buffer_mut();
            put(buf, legend.x, y, mark(k), 1, self.st(col(k)));
            put(buf, legend.x + 2, y, &format!("{:<w$}", trunc(&pts[k].label, name_w as usize), w = name_w as usize), name_w, self.label_style(k, sel, hov));
            put(buf, legend.x + 2 + name_w, y, &format!(" {v}"), width(&v) + 1, self.st(pal.text));
            put(buf, legend.right().saturating_sub(width(&pct)), y, &pct, width(&pct), self.st(pal.muted));
            self.hit(Rect::new(legend.x, y, legend.width, 1), Hit::Item(i, k));
        }
    }

    // -----------------------------------------------------------------------
    // Funnel
    // -----------------------------------------------------------------------

    pub(super) fn draw_funnel(&self, f: &mut Frame, i: usize, r: Rect, pts: &[Point], color: Color, hovered: Option<usize>) {
        if r.width < 4 || r.height == 0 {
            return;
        }
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let Some(first) = pts.first().map(|p| p.value) else {
            return self.nothing(f, r);
        };
        let n = pts.len();
        // One rule for every conversion the funnel shows.
        let conv = |k: usize| cm::conversion_text(if k == 0 { first } else { pts[k - 1].value }, pts[k].value);
        let (sel, hov) = self.picks(i, hovered);
        if (r.height as usize) < n {
            if r.height == 1 {
                return f.render_widget(Paragraph::new(self.compact_line(i, r.width)), r);
            }
            // A conversion travels with the step it leads to, so no row ends
            // on an arrow; a long name is cut, never a number; steps past the
            // last row are counted.
            let (w, most) = (r.width as usize, r.height as usize);
            let unit = |k: usize, room: usize| {
                let head = if k == 0 { String::new() } else { format!("→ {} → ", conv(k)) };
                let v = axis(pts[k].value, fmt);
                format!("{head}{} {v}", trunc(&pts[k].label, room.saturating_sub(cells(&head) + 1 + cells(&v))))
            };
            let more = |k: usize| if k < n { format!(" +{}", n - k) } else { String::new() };
            let mut rows: Vec<String> = vec![];
            for k in 0..n {
                // The last row keeps room to count what is left after it.
                let keep = |rows: usize| if rows == most { cells(&more(k + 1)) } else { 0 };
                let fits = rows.last().is_some_and(|row| cells(row) + 1 + cells(&unit(k, w)) + keep(rows.len()) <= w);
                if let (true, Some(row)) = (fits, rows.last_mut()) {
                    row.push(' ');
                    row.push_str(&unit(k, w));
                } else if rows.len() < most {
                    rows.push(unit(k, w - keep(rows.len() + 1)));
                } else {
                    if let Some(row) = rows.last_mut() {
                        row.push_str(&more(k));
                    }
                    break;
                }
            }
            let lines = rows.into_iter().map(|s| Line::from(Span::styled(s, self.st(pal.text)))).collect();
            return self.text_lines(f, r, lines);
        }
        let gaps = r.height as usize >= 2 * n - 1;
        let vals: Vec<String> = pts.iter().map(|p| fmt_num(p.value, fmt)).collect();
        let vw = vals.iter().map(|v| width(v)).max().unwrap_or(1);
        let label_w = pts.iter().map(|p| width(&p.label)).max().unwrap_or(4).clamp(3, (r.width / 4).clamp(3, 20));
        let tail_w = vw + 6;
        let bw = r.width.saturating_sub(label_w + 1 + tail_w + 1);
        self.visible.borrow_mut()[i] = n;
        let grow = super::motion::enter::grown(self.entrance(i));
        for (k, p) in pts.iter().enumerate() {
            let y = r.y + if gaps { 2 * k as u16 } else { k as u16 };
            // Entrance: the stages widen from their centre; the numbers are final.
            // Update: each stage settles from its width before.
            let (v, top) = (self.settle_point(i, &p.label, p.value), self.settle_point(i, &pts[0].label, first));
            let cells = if top > 0.0 { (v.max(0.0) / top * f64::from(bw) * grow).round() as u16 } else { 0 };
            let cells = cells.max(u16::from(p.value > 0.0)).min(bw);
            let x0 = r.x + label_w + 1 + (bw - cells) / 2;
            let picked = hov == Some(k) || sel == Some(k);
            let buf = f.buffer_mut();
            put(buf, r.x, y, &format!("{:<w$}", trunc(&p.label, label_w as usize), w = label_w as usize), label_w, self.label_style(k, sel, hov));
            put(buf, x0, y, &"█".repeat(cells as usize), cells, self.st(if picked { pal.accent } else { color }));
            let tail = format!("{:>w$} {:>5}", vals[k], cm::conversion_text(first, p.value), w = vw as usize);
            put(buf, r.right().saturating_sub(width(&tail)), y, &tail, width(&tail), self.st(pal.text));
            if gaps && k + 1 < n {
                let note = format!("↓ {}", conv(k + 1));
                let cx = r.x + label_w + 1 + bw.saturating_sub(width(&note)) / 2;
                put(buf, cx, y + 1, &note, width(&note), self.st(pal.muted));
            }
            self.hit(Rect::new(r.x, y, r.width, 1 + u16::from(gaps && k + 1 < n)), Hit::Item(i, k));
        }
    }

    // -----------------------------------------------------------------------
    // Treemap
    // -----------------------------------------------------------------------

    pub(super) fn draw_treemap(&self, f: &mut Frame, i: usize, r: Rect, pts: &[Point], hovered: Option<usize>) {
        if r.width < 4 || r.height == 0 {
            return;
        }
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let geo = self.memo(i, r, || treemap_layout(pts, r));
        let (order, total, area, tiles) = (&geo.0, geo.1, geo.2, &geo.3);
        if order.is_empty() {
            return self.nothing(f, r);
        }
        let (sel, hov) = self.picks(i, hovered);
        if r.height < 6 {
            // Each "name value share" whole on its row; a name alone on a row
            // and still too wide is cut, never its numbers. The last row
            // counts what has no room: "· +3".
            let (w, max_rows) = (r.width as usize, r.height as usize);
            let mut lines: Vec<Line<'static>> = vec![];
            let mut row: Vec<Span<'static>> = vec![];
            let mut used = 0;
            let mut n = 0;
            while n < order.len() {
                let k = order[n];
                let tail = format!(" {} {}", axis(pts[k].value, fmt), cm::share_text(pts[k].value, total));
                let left = order.len() - n - 1;
                let last = lines.len() + 1 == max_rows;
                let reserve = if last && left > 0 { cells(&format!(" · +{left}")) } else { 0 };
                let sep = if row.is_empty() { 0 } else { 3 };
                let room = w.saturating_sub(used + sep + reserve);
                let name = &pts[k].label;
                let fits = cells(name) + cells(&tail) <= room;
                if !fits && !row.is_empty() && !last {
                    lines.push(Line::from(std::mem::take(&mut row)));
                    used = 0;
                    continue;
                }
                if !fits && !(row.is_empty() && room > cells(&tail) + 1) {
                    let more = format!("{}+{}", if row.is_empty() { "" } else { " · " }, order.len() - n);
                    row.push(Span::styled(more, self.st(pal.muted)));
                    break;
                }
                let name = if fits { name.clone() } else { trunc(name, room - cells(&tail)) };
                if sep > 0 {
                    row.push(Span::styled(" · ", self.st(pal.muted)));
                }
                used += sep + cells(&name) + cells(&tail);
                row.push(Span::styled(name, self.label_style(k, sel, hov)));
                row.push(Span::styled(tail, self.st(pal.text)));
                n += 1;
            }
            if !row.is_empty() {
                lines.push(Line::from(row));
            }
            f.render_widget(Paragraph::new(lines), r);
            return;
        }
        let labelled = |t: &Rect| t.width >= 5 && t.height >= 2;
        // Parts too small to name, said in words under the map.
        let mut missing: Vec<usize> = vec![];
        // Entrance: the tiles arrive one a step, largest first.
        let lit = super::motion::enter::arrived(order.len(), self.entrance(i));
        for (rank, (k, t)) in order.iter().zip(tiles).enumerate() {
            if t.width == 0 || t.height == 0 {
                missing.push(*k);
                continue;
            }
            let drawn = rank < lit;
            let picked = hov == Some(*k) || sel == Some(*k);
            let c = if picked { pal.accent } else { pal.series(rank) };
            let pct = cm::share_text(pts[*k].value, total);
            if labelled(t) {
                let title = Span::styled(
                    trunc(&pts[*k].label, t.width.saturating_sub(2) as usize),
                    Style::default().fg(if picked { pal.accent } else { pal.text }).add_modifier(Modifier::BOLD),
                );
                let foot = format!("{} {pct}", axis(pts[*k].value, fmt));
                let mut block = Block::bordered()
                    .border_type(BorderType::Rounded)
                    .border_style(self.st(c))
                    .title(Line::from(title));
                if width(&foot) + 2 <= t.width {
                    block = block.title_bottom(Line::from(Span::styled(foot, self.st(pal.muted))).right_aligned());
                } else {
                    missing.push(*k);
                }
                if drawn {
                    f.render_widget(block, *t);
                }
            } else {
                let buf = f.buffer_mut();
                for y in (t.y..t.bottom()).filter(|_| drawn) {
                    put(buf, t.x, y, &"▒".repeat(t.width as usize), t.width, self.st(c));
                }
                missing.push(*k);
            }
            self.hit(*t, Hit::Item(i, *k));
        }
        if area.height < r.height && !missing.is_empty() {
            // Only as many as the line can show.
            let mut text = String::from("also:");
            for (n, k) in missing.iter().enumerate() {
                if cells(&text) > r.width as usize {
                    break;
                }
                text.push_str(if n == 0 { " " } else { " · " });
                text.push_str(&format!("{} {} {}", pts[*k].label, axis(pts[*k].value, fmt), cm::share_text(pts[*k].value, total)));
            }
            put(f.buffer_mut(), r.x, r.bottom() - 1, &text, r.width, self.st(pal.muted));
        }
    }

    // -----------------------------------------------------------------------
    // Scorecard
    // -----------------------------------------------------------------------

    fn draw_scorecard(&self, f: &mut Frame, i: usize, r: Rect, sc: &Scorecard, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let exact = fmt_num(sc.value, fmt);
        let mut delta = self.score_delta(i, sc);
        let target: Vec<Span> = match sc.target {
            Some(t) if t.abs() > f64::EPSILON => {
                let share = sc.value / t * 100.0;
                vec![Span::styled(
                    format!("{share:.0}% of target {}{}", fmt_num(t, fmt), if sc.value >= t { " ✓" } else { "" }),
                    self.st(if sc.value >= t { pal.good } else { pal.muted }),
                )]
            }
            _ => vec![],
        };
        let vals: Vec<f64> = sc.history.iter().map(|h| h.1).collect();
        let value_style = self.st(color).add_modifier(Modifier::BOLD);
        if r.height <= 2 {
            let mut spans = vec![Span::styled(exact, value_style), Span::raw("  ")];
            spans.extend(delta);
            if r.height == 1 {
                spans.push(Span::raw("  "));
                spans.push(Span::styled(spark(&vals, 12), self.st(color)));
                spans.push(Span::raw("  "));
                spans.extend(target);
                f.render_widget(Paragraph::new(Line::from(spans)), r);
            } else {
                f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, r.y, r.width, 1));
                let mut two = vec![Span::styled(spark(&vals, (r.width / 2) as usize), self.st(color)), Span::raw("  ")];
                two.extend(target);
                f.render_widget(Paragraph::new(Line::from(two)), Rect::new(r.x, r.y + 1, r.width, 1));
            }
            return;
        }
        // Big digits when there is room, and the exact number beside them as
        // text, so a reader of the screen's text still gets it.
        let (big, _) = self.kpi_text(i, &serde_json::json!(sc.value), r.width);
        let mut y = r.y;
        if r.height >= 6 && big.len() == 3 {
            let bw = width(&big[0]);
            for row in &big {
                f.render_widget(Paragraph::new(Span::styled(row.clone(), value_style)), Rect::new(r.x, y, r.width, 1));
                y += 1;
            }
            if bw + 2 + width(&exact) <= r.width {
                put(f.buffer_mut(), r.right() - width(&exact), y - 2, &exact, width(&exact), self.st(pal.text));
            } else {
                delta.insert(0, Span::styled(format!("{exact}  "), self.st(pal.text)));
            }
        } else {
            put(f.buffer_mut(), r.x, y, &exact, r.width, value_style);
            y += 1;
        }
        f.render_widget(Paragraph::new(Line::from(delta)), Rect::new(r.x, y, r.width, 1));
        y += 1;
        let tgt_rows = u16::from(!target.is_empty());
        let spark_h = r.bottom().saturating_sub(y + tgt_rows);
        if spark_h > 0 && !vals.is_empty() {
            let w = r.width as usize;
            let start = vals.len().saturating_sub(w);
            let shown = &vals[start..];
            let k = (w / shown.len()).clamp(1, 8) as u16;
            // From a little under the lowest point to the highest (target
            // included), so the shape shows; the lowest bar keeps an eighth.
            let lo = shown.iter().copied().chain(sc.target).fold(f64::MAX, f64::min);
            let hi = shown.iter().copied().chain(sc.target).fold(f64::MIN, f64::max);
            let span = (hi - lo).max(f64::EPSILON);
            let full = f64::from(spark_h) * 8.0 - 1.0;
            let eighths = |v: f64| 1 + ((v - lo) / span * full).round() as usize;
            let (sel, hov) = self.picks(i, hovered);
            let picked = hov.or(sel);
            let bottom = y + spark_h - 1;
            let ty = sc.target.filter(|_| spark_h >= 2).map(|t| {
                let rows = (eighths(t) as u16).div_ceil(8).clamp(1, spark_h);
                bottom + 1 - rows
            });
            // Entrance: the bars grow from the baseline; the target stays.
            let grow = super::motion::enter::grown(self.entrance(i));
            let buf = f.buffer_mut();
            if let Some(ty) = ty {
                put(buf, r.x, ty, &"┈".repeat(r.width as usize), r.width, self.st(pal.muted));
            }
            for (j, v) in shown.iter().enumerate() {
                let x = r.x + j as u16 * k;
                let e = ((eighths(*v) as f64 * grow).round() as usize).max(1);
                let style = self.st(if picked == Some(start + j) { pal.accent } else { color });
                for dx in 0..k {
                    vcol(buf, x + dx, bottom, spark_h, e, style);
                }
                self.hit(Rect::new(x, y, k, spark_h), Hit::Item(i, start + j));
            }
        }
        if tgt_rows == 1 {
            f.render_widget(Paragraph::new(Line::from(target)), Rect::new(r.x, r.bottom() - 1, r.width, 1));
        }
    }

    // -----------------------------------------------------------------------
    // Small multiples
    // -----------------------------------------------------------------------

    fn draw_multiples(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let ns = m.series.len();
        let (sel, hov) = self.picks(i, hovered);
        let last = |s: usize| m.last(s).map_or("—".into(), |(_, v)| axis(v, fmt));
        if r.height <= 2 {
            let mut x = r.x;
            for s in 0..ns {
                let t = format!("{} {}", m.series[s], last(s));
                if x + width(&t) > r.right() {
                    put(f.buffer_mut(), x, r.y, "…", 1, self.st(pal.muted));
                    break;
                }
                put(f.buffer_mut(), x, r.y, &t, width(&t), self.label_style(s, sel, hov));
                self.hit(Rect::new(x, r.y, width(&t), 1), Hit::Item(i, s));
                x += width(&t) + 3;
            }
            return;
        }
        let cols = (r.width / 18).clamp(1, ns as u16);
        let tw = r.width / cols;
        let need_rows = (ns as u16).div_ceil(cols);
        let th = (r.height / need_rows).clamp(3, 6);
        let fit_rows = (r.height / th).max(1);
        self.visible.borrow_mut()[i] = usize::from(fit_rows * cols);
        let first_row = (self.panels[i].offset as u16 / cols).min(need_rows.saturating_sub(fit_rows));
        let (lo, hi) = m
            .values
            .iter()
            .flatten()
            .flatten()
            .fold((0.0_f64, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        let span = (hi - lo).max(f64::EPSILON);
        for s in (usize::from(first_row * cols)..ns).take(usize::from(fit_rows * cols)) {
            let k = s as u16 - first_row * cols;
            let (cx, cy) = (k % cols, k / cols);
            let t = Rect::new(r.x + cx * tw, r.y + cy * th, tw.saturating_sub(1), th);
            let lv = last(s);
            let name_w = t.width.saturating_sub(width(&lv) + 1);
            let buf = f.buffer_mut();
            put(buf, t.x, t.y, &trunc(&m.series[s], name_w as usize), name_w, self.label_style(s, sel, hov));
            put(buf, t.right().saturating_sub(width(&lv)), t.y, &lv, width(&lv), self.st(pal.text).add_modifier(Modifier::BOLD));
            let sh = th - 1 - u16::from(th >= 4);
            let col = m.column(s);
            let w = t.width as usize;
            let shown = &col[col.len().saturating_sub(w)..];
            let bottom = t.y + sh;
            for (j, v) in shown.iter().enumerate() {
                let e = ((v - lo) / span * f64::from(sh) * 8.0).round().max(1.0) as usize;
                vcol(buf, t.x + j as u16, bottom, sh, e, self.st(color));
            }
            self.unveil(f, i, Rect::new(t.x, t.y + 1, t.width, sh));
            self.hit(Rect::new(t.x, t.y, tw, th), Hit::Item(i, s));
        }
    }

    // -----------------------------------------------------------------------
    // Image
    // -----------------------------------------------------------------------

    fn draw_image(&self, f: &mut Frame, i: usize, r: Rect, src: &str, alt: &str) {
        use crate::dash::images::{self, Loaded};
        let pal = &self.palette;
        let key = images::resolve(&self.dash.dir, src);
        // Drawing never loads or decodes: prefetch does, off the frame.
        let (state, generation) = images::get(&key).map_or((None, 0), |(l, g)| (Some(l), g));
        let name = if alt.is_empty() { cm::short_src(src) } else { alt.to_string() };
        let info_y = r.bottom() - 1;
        let img = match &state {
            Some(Loaded::Ready(img)) => img,
            // Nothing to draw: the status goes first, so a narrow panel still
            // says it, and the alt gets its own row above when there is one.
            other => {
                let (status, st) = match other {
                    Some(Loaded::Failed(e)) => (format!("✕ {e}"), self.st(pal.bad)),
                    _ => ("loading image…".to_string(), self.st(pal.muted)),
                };
                let buf = f.buffer_mut();
                put(buf, r.x, info_y, &status, r.width, st);
                if r.height >= 2 {
                    put(buf, r.x, info_y - 1, &trunc(&name, r.width as usize), r.width, self.st(pal.text));
                }
                return;
            }
        };
        let info = format!(
            "{name} · {}×{} · {}",
            img.width(),
            img.height(),
            match &self.charts.picker {
                Some(p) if !self.print => format!("{:?}", p.protocol_type()).to_lowercase(),
                _ => "text".into(),
            }
        );
        put(f.buffer_mut(), r.x, info_y, &info, r.width, self.st(pal.muted));
        let Some(picker) = &self.charts.picker else {
            return;
        };
        if self.print || r.height < 2 {
            return;
        }
        let area = Rect::new(r.x, r.y, r.width, r.height - 1);
        let mut cache = self.charts.protocols.borrow_mut();
        // Drawn again for a new picture, a reloaded one or a new size.
        let fresh = !matches!(cache.get(&i), Some((k, g, w, h, _)) if *k == key && *g == generation && *w == area.width && *h == area.height);
        if fresh {
            match picker.new_protocol(
                (**img).clone(),
                ratatui::layout::Size::new(area.width, area.height),
                // Small pictures grow to fill the panel too.
                ratatui_image::Resize::Scale(Some(image::imageops::FilterType::Triangle)),
            ) {
                Ok(p) => {
                    cache.insert(i, (key.clone(), generation, area.width, area.height, p));
                }
                Err(e) => {
                    put(f.buffer_mut(), r.x, info_y, &format!("✕ {e} · {name}"), r.width, self.st(pal.bad));
                    return;
                }
            }
        }
        if let Some((_, _, _, _, p)) = cache.get(&i) {
            let size = p.size();
            let x = area.x + area.width.saturating_sub(size.width) / 2;
            let y = area.y + area.height.saturating_sub(size.height) / 2;
            f.render_widget(ratatui_image::Image::new(p), Rect::new(x, y, size.width.min(area.width), size.height.min(area.height)));
        }
    }
}

/// A treemap's parts biggest first, their total, the area the tiles fill
/// (a row less when some need naming under it) and each part's tile.
fn treemap_layout(pts: &[Point], r: Rect) -> (Vec<usize>, f64, Rect, Vec<Rect>) {
    let mut order: Vec<usize> = (0..pts.len()).filter(|k| pts[*k].value > 0.0).collect();
    order.sort_by(|a, b| pts[*b].value.total_cmp(&pts[*a].value));
    let total: f64 = order.iter().map(|k| pts[*k].value).sum();
    if order.is_empty() || r.height < 6 {
        return (order, total, r, vec![]);
    }
    let vals: Vec<f64> = order.iter().map(|k| pts[*k].value).collect();
    let layout = |area: Rect| -> Vec<Rect> {
        // Cells are about twice as tall as wide: lay out in square units.
        squarify(&vals, f64::from(area.width), f64::from(area.height) * 2.0)
            .into_iter()
            .map(|(x, y, w, h)| {
                let x0 = area.x + x.round() as u16;
                let x1 = area.x + (x + w).round() as u16;
                let y0 = area.y + (y / 2.0).round() as u16;
                let y1 = area.y + ((y + h) / 2.0).round() as u16;
                Rect::new(x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0))
            })
            .collect()
    };
    let mut area = r;
    let mut tiles = layout(area);
    if tiles.iter().any(|t| t.width < 5 || t.height < 2) {
        area.height -= 1;
        tiles = layout(area);
    }
    (order, total, area, tiles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::spec::{Dashboard, Fetch};
    use crate::dash::ui::Fetched;
    use crate::theme::{Palette, Preset};
    use crossterm::event::{KeyCode, KeyEvent, KeyEventState, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::{Terminal, backend::TestBackend};
    use std::path::Path;

    /// The shared gallery's chart panels, their files read as the runtime
    /// reads them; `keep` picks panels by title (all chart panels when empty).
    fn gallery(keep: &[&str]) -> Dash {
        // The time the gallery's captures use, so agendas and ages match.
        crate::views::FROZEN_NOW.with(|c| c.set(Some(1_796_500_000)));
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("gallery");
        let mut dash = Dashboard::parse(&std::fs::read_to_string(dir.join("gallery.toml")).unwrap()).unwrap();
        dash.dir = dir.clone();
        let wanted: Vec<&str> = if keep.is_empty() { NEEDLES.iter().map(|n| n.0).collect() } else { keep.to_vec() };
        dash.panels.retain(|p| wanted.contains(&p.title.as_str()));
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        for k in 0..d.dash.sources.len() {
            let Fetch::File(p) = &d.dash.sources[k].fetch else { panic!("gallery sources are files") };
            let text = std::fs::read_to_string(dir.join(p)).unwrap();
            let result = serde_json::json!({"content": [{"type": "text", "text": text}]});
            d.set_fetched(k, Fetched { at: crate::views::now(), result });
        }
        // The data is already in place: these draw rest frames, not the entrance.
        d.panels.iter_mut().for_each(|p| p.changed = None);
        crate::dash::images::prefetch(&d, false);
        crate::dash::images::settle(std::time::Duration::from_secs(5));
        d
    }

    /// A dashboard of the given panels on one source `s` holding `data`.
    pub(crate) fn adhoc(panels: &str, data: serde_json::Value) -> Dash {
        crate::views::FROZEN_NOW.with(|c| c.set(Some(1_796_500_000)));
        let spec = format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{panels}");
        let mut d = Dash::new(Dashboard::parse(&spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        let result = serde_json::json!({"content": [{"type": "text", "text": data.to_string()}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
        d.panels.iter_mut().for_each(|p| p.changed = None);
        d
    }

    fn text(t: &Terminal<TestBackend>) -> String {
        let buf = t.backend().buffer();
        (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn find(t: &Terminal<TestBackend>, needle: &str) -> (u16, u16) {
        let buf = t.backend().buffer();
        for y in 0..buf.area.height {
            let cells: Vec<&str> = (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect();
            if let Some(byte) = cells.concat().find(needle) {
                let (mut x, mut acc) = (0, 0);
                while acc < byte {
                    acc += cells[x].len();
                    x += 1;
                }
                return (x as u16, y);
            }
        }
        panic!("{needle:?} not on screen:\n{}", text(t));
    }

    fn mouse(d: &mut Dash, kind: MouseEventKind, (column, row): (u16, u16)) {
        d.mouse(MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE });
    }

    fn key(d: &mut Dash, code: KeyCode) {
        d.key(KeyEvent { code, modifiers: KeyModifiers::NONE, kind: crossterm::event::KeyEventKind::Press, state: KeyEventState::NONE });
    }

    /// One panel filling the screen.
    #[test]
    fn every_chart_has_a_one_line_form_in_words_and_numbers() {
        // What each kind's one-line form (a tight board, a capture) must say.
        let says: HashMap<&str, &str> = HashMap::from([
            ("gauge", "570 ms of 1,000 ms"),
            ("histogram", "p50 180"),
            ("stacked", "Sun 22 Nov 67"),
            ("grouped", "Mon 199"),
            ("line", "p95 569.7"),
            ("area", "web 326"),
            ("heatmap", "peak 39"),
            ("calendar", "554 over 182 days"),
            ("scatter", "r 0.95"),
            ("candles", "$176.83 ▼ -0.1%"),
            ("bullet", "Revenue 87 ✕"),
            ("waffle", "Free 68%"),
            ("funnel", "Paid 107 · 0.9%"),
            ("treemap", "Negotiation 37%"),
            ("scorecard", "150.1 ▲"),
            ("multiples", "web-1 33"),
            ("agenda", "next Deploy window"),
            ("image", "A sunset"),
            ("timeline", "✕ 1 failed"),
            ("uptime", "web 99.89% ✕"),
            ("map", "10 places"),
            ("flow", "✕ 1 error"),
        ]);
        let d = gallery(&[]);
        let line = |i: usize, w: u16| d.compact_line(i, w).spans.iter().map(|s| s.content.to_string()).collect::<String>();
        for i in 0..d.dash.panels.len() {
            let kind = d.dash.panels[i].title.split(" ·").next().unwrap();
            let wide = line(i, 38);
            assert!(wide.contains(says[kind]), "{kind} at 38: {wide}");
            let narrow = line(i, 20);
            assert!(!narrow.is_empty() && width(&narrow) <= 20, "{kind} at 20: {narrow}");
        }
        // A 40x12 pane: the gauge joins the number strip, the rest are one line each.
        let mut t = Terminal::new(TestBackend::new(40, 12)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let s = text(&t);
        assert!(s.contains("570 ms") && s.contains("p50 180 · p99 569.7") && s.contains("554 over 182 days"), "{s}");
    }

    #[test]
    fn plots_draw_boxes_lanes_cells_and_places_and_fall_back_to_lists() {
        let mut d = gallery(&[
            "timeline · today's deploys and jobs on swimlanes",
            "uptime · 90 days per service",
            "map · p95 latency by edge region",
            "flow · a CI run: e2e failed",
        ]);
        // Flow: boxes with times when wide, bare names when not, a list when narrow.
        let s = text(&panel(&d, 3, 160, 40));
        assert!(s.contains("│✕ e2e 4m 12s│") && s.contains("─▸│○ package│"), "{s}");
        let s = text(&panel(&d, 3, 60, 20));
        assert!(s.contains("✓ checkout─┼─▸✓ build") && s.contains("✓ lint──╯") && !s.contains("4m 12s"), "{s}");
        let s = text(&panel(&d, 3, 40, 12));
        assert!(s.contains("✕ e2e 4m 12s ← build, lint") && s.contains("✕ 1 error  ◐ 1  ○ 2  ✓ 5"), "{s}");
        // Swimlanes: a row a lane on a clock axis, failures named, now marked.
        let s = text(&panel(&d, 0, 100, 12));
        assert!(s.contains("10:00") && s.contains("✕ rollback") && s.contains('┊'), "{s}");
        // Uptime: a cell per bucket (or per few), the share as text.
        let s = text(&panel(&d, 1, 60, 8));
        assert!(s.contains("web    ") && s.contains("▁█ 99.89% · 90d") && s.contains("90d ago"), "{s}");
        // Map: labelled markers on a map, a list when small.
        let s = text(&panel(&d, 2, 100, 24));
        assert!(s.contains("● Frankfurt 38 ms") || s.contains("Frankfurt 38 ms ●"), "{s}");
        let s = text(&panel(&d, 2, 28, 6));
        assert!(s.contains("✕ Sydney 142 ms"), "{s}");
        // A click on a step picks it.
        d.focus = 3;
        let t = panel(&d, 3, 160, 40);
        let (x, y) = find(&t, "◐ api");
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
        assert_eq!(d.panels[3].data.as_ref().unwrap().caption(d.panels[3].selected, &Default::default()).unwrap(), "api · working · 3m · after build");
    }

    fn panel(d: &Dash, i: usize, w: u16, h: u16) -> Terminal<TestBackend> {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw_panel(f, i, f.area())).unwrap();
        t
    }

    /// Text each chart shows at every size, so an agent reading the screen gets it.
    const NEEDLES: [(&str, &str); 23] = [
        ("gauge · p95 ms as a dial: lower is better, target 250 ms", "570 ms"),
        ("histogram · p95 latency over the last minute (ms)", "p50"),
        ("stacked · signups by day and plan", "Free"),
        ("grouped · signups by weekday and plan", "Mon"),
        ("line · p50 and p95 latency with a 500 ms threshold", "p95"),
        ("area · requests per hour by service", "web"),
        ("heatmap · activity by hour and weekday", "total"),
        ("calendar · daily activity", " total"),
        ("scatter · deals by days open and value (dot size: seats)", "22 points"),
        ("candles · ACME one-minute bars", "$176.83"),
        ("bullet · quarter goals, % of plan", "87 / 100"),
        ("waffle · signup share by plan", "68%"),
        ("funnel · signup funnel", "Visited"),
        ("treemap · pipeline value by stage", "Negotia"),
        ("scorecard · requests per second against a target of 150", "150.1"),
        ("multiples · CPU % by host", "web-1"),
        ("agenda · this month and what is next", "next: Deploy window"),
        ("timeline · today's deploys and jobs on swimlanes", "web"),
        ("timeline · one request's trace as a waterfall", "GET /api"),
        ("uptime · 90 days per service", "99.96%"),
        ("map · p95 latency by edge region", "Sydney"),
        ("flow · a CI run: e2e failed", "checkout"),
        ("image · a picture from a data URI", "A sunset"),
    ];

    #[test]
    fn every_chart_draws_at_small_medium_and_large_sizes_in_terminal_colours() {
        let d = gallery(&[]);
        assert_eq!(d.dash.panels.len(), NEEDLES.len());
        for (i, (title, needle)) in NEEDLES.iter().enumerate() {
            assert_eq!(d.dash.panels[i].title, *title);
            assert!(d.panels[i].data.is_ok(), "{title}: {:?}", d.panels[i].data.as_ref().err());
            for (w, h) in [(30, 6), (60, 20), (160, 40)] {
                let t = panel(&d, i, w, h);
                let screen = text(&t);
                assert!(screen.contains(needle), "{title} at {w}x{h} lacks {needle:?}:\n{screen}");
                assert!(!screen.contains("nothing to show"), "{title} at {w}x{h}:\n{screen}");
                for cell in t.backend().buffer().content.iter() {
                    assert_eq!(cell.bg, Color::Reset, "{title} at {w}x{h}: {:?}", cell.symbol());
                    assert!(!matches!(cell.fg, Color::Rgb(..)), "{title} at {w}x{h}: {:?}", cell.symbol());
                }
            }
        }
    }

    #[test]
    fn a_narrow_scatter_with_wide_labels_falls_back_to_text() {
        let d = adhoc(
            "[[panel]]\ntitle = \"sc\"\nsource = \"s\"\nkind = \"scatter\"\nx = \"r[].x\"\ny = \"r[].y\"\nsuffix = \" ticks in a deliberately long unit\"\n",
            serde_json::json!({"r": [{"x": 1, "y": 2}, {"x": 3, "y": 4}]}),
        );
        for w in [16, 20, 30, 44] {
            let s = text(&panel(&d, 0, w, 8));
            assert!(s.contains("2 points"), "{w}: {s}");
        }
        // Wide enough for a plot: the x labels stay inside it.
        let t = panel(&d, 0, 120, 10);
        let s = text(&t);
        assert!(s.contains('⠁') || s.contains('⡀') || s.contains('⢀') || s.contains('⠈'), "{s}");
    }

    #[test]
    fn heatmap_gaps_fill_only_a_small_whole_range() {
        let heat = |labels: [&str; 2]| {
            let d = adhoc(
                "[[panel]]\ntitle = \"h\"\nsource = \"s\"\nkind = \"heatmap\"\nlabel = \"r[].h\"\nsplit_by = \"r[].d\"\nvalue = \"r[].n\"\n",
                serde_json::json!({"r": [{"h": labels[0], "d": "Mon", "n": 1}, {"h": labels[1], "d": "Mon", "n": 2}]}),
            );
            let Ok(PanelData::Matrix(m)) = &d.panels[0].data else { panic!("{:?}", d.panels[0].data.as_ref().err()) };
            m.labels.clone()
        };
        // The extremes of i64 keep their own labels rather than overflow.
        assert_eq!(heat(["-9223372036854775808", "9223372036854775807"]), ["-9223372036854775808", "9223372036854775807"]);
        // A short run of hours gets its quiet ones.
        assert_eq!(heat(["08", "11"]), ["08", "09", "10", "11"]);
    }

    #[test]
    fn histogram_bins_are_capped_and_unbinnable_ranges_are_errors() {
        let spec = |bins: &str| {
            format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[panel]]\ntitle = \"h\"\nsource = \"s\"\nkind = \"histogram\"\nvalue = \"v[]\"\n{bins}")
        };
        let err = Dashboard::parse(&spec("bins = 1000000000")).unwrap_err().to_string();
        assert!(err.contains("bins must be 1 to 200"), "{err}");
        assert!(Dashboard::parse(&spec("bins = 200")).is_ok());
        // Finite values whose span is not: an error, not a billion bins.
        let d = adhoc("[[panel]]\ntitle = \"h\"\nsource = \"s\"\nkind = \"histogram\"\nvalue = \"v[]\"\n", serde_json::json!({"v": [-1e308, 1e308]}));
        let err = d.panels[0].data.as_ref().unwrap_err().to_string();
        assert!(err.contains("too far apart"), "{err}");
    }

    #[test]
    fn flows_past_the_step_cap_are_errors_and_long_chains_lay_out() {
        let flow = |jobs: Vec<serde_json::Value>| adhoc("[[panel]]\ntitle = \"f\"\nsource = \"s\"\nkind = \"flow\"\n", serde_json::json!({ "jobs": jobs }));
        // 20,000 steps side by side: a panel error, not a u16 overflow.
        let d = flow((0..20_000).map(|k| serde_json::json!({"name": format!("s{k}")})).collect());
        let err = d.panels[0].data.as_ref().unwrap_err().to_string();
        assert!(err.contains("20000 steps") && err.contains("at most 2000"), "{err}");
        let _ = text(&panel(&d, 0, 60, 20));
        // A chain at the cap lays out column by column and draws as a list.
        let d = flow((0..2000).map(|k| serde_json::json!({"name": format!("s{k}"), "needs": if k > 0 { vec![format!("s{}", k - 1)] } else { vec![] }})).collect());
        let Ok(PanelData::Plot(crate::dash::plots::Plot::Flow(fl))) = &d.panels[0].data else { panic!() };
        assert_eq!(fl.layers.len(), 2000);
        assert!(text(&panel(&d, 0, 60, 20)).contains("s1 ← s0"));
        assert!((6..=30).contains(&d.plot_height(0)));
    }

    #[test]
    fn uptime_shares_are_never_rounder_than_the_buckets() {
        let d = adhoc(
            "[[panel]]\ntitle = \"u\"\nsource = \"s\"\nkind = \"uptime\"\n",
            serde_json::json!({"services": [
                {"name": "pct", "days": ["0.5%", "1%"]},
                {"name": "words", "days": ["operational", "partial_outage"]},
                {"name": "nines", "days": [0.999999999999]},
                {"name": "full", "days": [1.0, "operational"]},
            ]}),
        );
        let data = d.panels[0].data.as_ref().unwrap();
        let json = data.json(&Default::default());
        let got: Vec<(serde_json::Value, serde_json::Value)> =
            json["services"].as_array().unwrap().iter().map(|s| (s["uptime"].clone(), s["text"].clone())).collect();
        use serde_json::json;
        assert_eq!(got, [
            (json!(0.0075), json!("0.7%")),     // explicit percents are percents
            (json!(null), json!("1/2 up")),     // a day known only by a word has no share
            (json!(0.999999999999), json!("99.99%")),
            (json!(1.0), json!("100%")),
        ]);
        let s = text(&panel(&d, 0, 60, 8));
        for line in ["pct ", "0.7%", "words ", "1/2 up", "nines ", "99.99%", "full ", "100%"] {
            assert!(s.contains(line), "{line}: {s}");
        }
    }

    #[test]
    fn a_picture_changed_on_disk_is_drawn_again() {
        use crate::dash::images;
        use base64::Engine;
        let png = |b64: &str| base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
        // 2x2 red, green, blue, white; then 1x1 black.
        let four = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEklEQVR4nGP4z8DAAMIM/4EAAB/uBfsL2WiLAAAAAElFTkSuQmCC";
        let black = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNgAAAAAgABSK+kcQAAAABJRU5ErkJggg==";
        let dir = std::env::temp_dir().join(format!("mcpv-img-draw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pic.png"), png(four)).unwrap();
        let mut d = adhoc("[[panel]]\ntitle = \"img\"\nkind = \"image\"\nsrc = \"pic.png\"\n", serde_json::json!({}));
        d.dash.dir = dir.clone();
        d.charts.picker = Some(ratatui_image::picker::Picker::halfblocks());
        let colours = |d: &Dash| -> std::collections::BTreeSet<String> {
            let t = panel(d, 0, 20, 8);
            t.backend().buffer().content.iter().flat_map(|c| [c.fg, c.bg]).filter(|c| matches!(c, Color::Rgb(..))).map(|c| format!("{c:?}")).collect()
        };
        images::prefetch(&d, false);
        images::settle(std::time::Duration::from_secs(5));
        let before = colours(&d);
        assert!(before.len() >= 3, "{before:?}");
        std::fs::write(dir.join("pic.png"), png(black)).unwrap();
        images::prefetch(&d, false);
        images::settle(std::time::Duration::from_secs(5));
        let after = colours(&d);
        assert_eq!(after.into_iter().collect::<Vec<_>>(), ["Rgb(0, 0, 0)"]);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn histogram_percentiles_are_values_from_the_sample() {
        let hist = |vals: serde_json::Value, bins: &str| {
            adhoc(&format!("[[panel]]\ntitle = \"h\"\nsource = \"s\"\nkind = \"histogram\"\nvalue = \"v[]\"\n{bins}"), serde_json::json!({ "v": vals }))
        };
        for (vals, want) in [
            (serde_json::json!([1]), "n 1 · p50 1 · p90 1 · p99 1"),
            (serde_json::json!([5, 5, 5]), "n 3 · p50 5 · p90 5 · p99 5"),
            (serde_json::json!([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]), "n 10 · p50 5 · p90 9 · p99 10"),
        ] {
            let d = hist(vals.clone(), "");
            let s = text(&panel(&d, 0, 60, 12));
            assert!(s.contains(want), "{vals}: {s}");
            assert!(d.compact_line(0, 60).spans.iter().map(|s| s.content.as_ref()).collect::<String>().contains(want), "{vals}");
        }
        let json = hist(serde_json::json!([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]), "").panels[0].data.as_ref().unwrap().json(&Default::default());
        assert_eq!((json["p50"].clone(), json["p90"].clone(), json["p99"].clone()), (serde_json::json!(5.0), serde_json::json!(9.0), serde_json::json!(10.0)));
        // Extreme but finite: four finite bins, a value in each end.
        let json = hist(serde_json::json!([-8e307, 8e307]), "bins = 4").panels[0].data.as_ref().unwrap().json(&Default::default());
        let bins = json["bins"].as_array().unwrap();
        assert!(bins.iter().all(|b| b["from"].as_f64().is_some_and(f64::is_finite) && b["to"].as_f64().is_some_and(f64::is_finite)), "{json}");
        assert_eq!(bins.iter().map(|b| b["count"].as_f64().unwrap()).collect::<Vec<_>>(), [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn stacked_totals_agree_and_negative_parts_are_errors() {
        let stack = |b: i64| {
            adhoc(
                "[[panel]]\ntitle = \"st\"\nsource = \"s\"\nkind = \"stacked\"\nlabel = \"r[].day\"\nseries = [\"r[].a\", \"r[].b\"]\n",
                serde_json::json!({"r": [{"day": "Mon", "a": 10, "b": b}]}),
            )
        };
        let err = stack(-8).panels[0].data.as_ref().unwrap_err().to_string();
        assert!(err.contains("-8") && err.contains("Mon"), "{err}");
        let mut d = stack(3);
        let caption = |d: &Dash| d.caption_text(0).unwrap();
        assert!(text(&panel(&d, 0, 40, 6)).contains("13│"));
        assert!(caption(&d).ends_with("total 13"), "{}", caption(&d));
        // Hide b: the stack, its number and the one-line form say 10, and the
        // caption keeps the full total, named as such.
        key(&mut d, KeyCode::Char('2'));
        assert!(text(&panel(&d, 0, 40, 6)).contains("10│"));
        assert!(d.compact_line(0, 30).spans.iter().map(|s| s.content.as_ref()).collect::<String>().contains("Mon 10"));
        assert!(caption(&d).ends_with("total 13 · 10 shown"), "{}", caption(&d));
    }

    #[test]
    fn candles_must_be_valid_prices_in_time_order() {
        let candles = |bars: serde_json::Value| {
            adhoc(
                "[[panel]]\ntitle = \"c\"\nsource = \"s\"\nkind = \"candles\"\nlabel = \"b[].t\"\nopen = \"b[].o\"\nhigh = \"b[].h\"\nlow = \"b[].l\"\nclose = \"b[].c\"\n",
                serde_json::json!({ "b": bars }),
            )
        };
        let err = |d: Dash| d.panels[0].data.as_ref().unwrap_err().to_string();
        // A high under its low is not a candle; nothing is made up to fit.
        let e = err(candles(serde_json::json!([{"t": "a", "o": 10, "h": 9, "l": 15, "c": 13}])));
        assert!(e.contains("row 1") && e.contains("high 9") && e.contains("low 15"), "{e}");
        let e = err(candles(serde_json::json!([{"t": "a", "o": "NaN", "h": "Infinity", "l": 1, "c": 2}])));
        assert!(e.contains("row 1") && e.contains("not a finite"), "{e}");
        // Times with offsets sort by the instant, not the text.
        let d = candles(serde_json::json!([
            {"t": "2026-12-05T06:00:00Z", "o": 1, "h": 2, "l": 1, "c": 2},
            {"t": "2026-12-05T10:00:00+05:00", "o": 1, "h": 2, "l": 1, "c": 2},
            {"t": "2026-12-05T04:00:00Z", "o": 1, "h": 2, "l": 1, "c": 2},
        ]));
        let Ok(PanelData::Candles(cs)) = &d.panels[0].data else { panic!() };
        assert_eq!(cs.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["2026-12-05T04:00:00Z", "2026-12-05T10:00:00+05:00", "2026-12-05T06:00:00Z"]);
        // The close tag marks the last candle only when it is on screen.
        let bars: Vec<serde_json::Value> = (0..50).map(|k| serde_json::json!({"t": k, "o": 100 + k, "h": 101 + k, "l": 99 + k, "c": 100 + k})).collect();
        let mut d = candles(serde_json::json!(bars));
        d.panels[0].selected = 49;
        assert!(text(&panel(&d, 0, 40, 10)).contains("◀149"));
        d.panels[0].selected = 0;
        let s = text(&panel(&d, 0, 40, 10));
        assert!(!s.contains('◀'), "{s}");
    }

    #[test]
    fn shares_and_conversions_never_round_to_a_lie() {
        let line = |d: &Dash, i: usize, w: u16| d.compact_line(i, w).spans.iter().map(|s| s.content.to_string()).collect::<String>();
        let panels = |kind: &str| format!("[[panel]]\ntitle = \"{kind}\"\nsource = \"s\"\nkind = \"{kind}\"\nlabel = \"r[].s\"\nvalue = \"r[].n\"\n");
        // Nothing converts from nothing: the conversion is undefined, not 0%.
        let d = adhoc(&panels("funnel"), serde_json::json!({"r": [{"s": "Before", "n": 0}, {"s": "After", "n": 3}]}));
        let s = text(&panel(&d, 0, 40, 6));
        assert!(s.contains("↓ —") && !s.contains("0%"), "{s}");
        assert!(line(&d, 0, 40).contains("After 3 · —"), "{}", line(&d, 0, 40));
        let d = adhoc(&panels("funnel"), serde_json::json!({"r": [{"s": "In", "n": 5}, {"s": "Out", "n": -2}]}));
        let e = d.panels[0].data.as_ref().unwrap_err().to_string();
        assert!(e.contains("Out") && e.contains("-2"), "{e}");
        // A sliver is not 0% and nearly all is not 100%, at every size.
        let all = ["pie", "waffle", "treemap"].map(|k| panels(k)).concat();
        let d = adhoc(&all, serde_json::json!({"r": [{"s": "Big", "n": 999}, {"s": "Tiny", "n": 1}]}));
        for (i, (w, h)) in [(0, (40, 4)), (0, (40, 10)), (1, (40, 14)), (2, (40, 10))] {
            let s = text(&panel(&d, i, w, h));
            assert!(s.contains(">99%") && s.contains("<1%") && !s.contains("100%") && !s.contains(" 0%"), "{i} at {w}x{h}: {s}");
        }
        for i in 0..3 {
            let l = line(&d, i, 40);
            assert!(l.contains(">99%") && !l.contains("100%"), "{i}: {l}");
        }
    }

    #[test]
    fn timelines_and_uptime_put_every_record_on_its_own_time() {
        use crate::dash::plots::{Health, Plot};
        let timeline = |spans: serde_json::Value| adhoc("[[panel]]\ntitle = \"t\"\nsource = \"s\"\nkind = \"timeline\"\n", serde_json::json!({ "spans": spans }));
        // A span without a lane gets a row (and a hit) of its own.
        let mut d = timeline(serde_json::json!([
            {"name": "Build", "lane": "CI", "start": "2026-12-05T10:00:00Z", "end": "2026-12-05T10:20:00Z"},
            {"name": "Unassigned", "start": "2026-12-05T10:30:00Z", "end": "2026-12-05T11:00:00Z"},
        ]));
        let t = panel(&d, 0, 80, 8);
        assert!(text(&t).contains("│—   ") && text(&t).contains("on 2 lanes"), "{}", text(&t));
        let lane = find(&t, "│—");
        mouse(&mut d, MouseEventKind::Down(MouseButton::Left), (60, lane.1));
        assert!(d.caption_text(0).unwrap().contains("Unassigned"), "{:?}", d.caption_text(0));
        // Times and plain offsets on one axis are an error, not a scale.
        let d = timeline(serde_json::json!([
            {"name": "a", "start": "2026-12-05T10:00:00Z", "end": "2026-12-05T10:20:00Z"},
            {"name": "b", "start": 5, "end": 9},
        ]));
        let e = d.panels[0].data.as_ref().unwrap_err().to_string();
        assert!(e.contains("b") && e.contains("times"), "{e}");
        // Uptime: buckets by date, newest right, services aligned by date.
        let d = adhoc("[[panel]]\ntitle = \"u\"\nsource = \"s\"\nkind = \"uptime\"\n", serde_json::json!({"services": [
            {"name": "api", "days": [{"date": "2026-12-05", "uptime": 0}, {"date": "2026-12-04", "uptime": 100}]},
            {"name": "web", "days": [{"date": "2026-12-03", "uptime": 100}, {"date": "2026-12-04", "uptime": 100}]},
        ]}));
        let Ok(PanelData::Plot(Plot::Uptime(u))) = &d.panels[0].data else { panic!() };
        let healths = |s: usize| u.services[s].buckets.iter().map(|b| (b.label.clone(), b.health)).collect::<Vec<_>>();
        assert_eq!(healths(0), [("Thu 3 Dec".into(), Health::NoData), ("Fri 4 Dec".into(), Health::Up), ("Sat 5 Dec".into(), Health::Down)]);
        assert_eq!(healths(1), [("Thu 3 Dec".into(), Health::Up), ("Fri 4 Dec".into(), Health::Up), ("Sat 5 Dec".into(), Health::NoData)]);
        assert_eq!(u.ends, ("3d ago".to_string(), "now".to_string()));
        // A history that ended weeks ago names its last day, not "now".
        let days: Vec<serde_json::Value> = (3..=32).map(|k| serde_json::json!({"date": if k <= 31 { format!("2026-10-{k:02}") } else { "2026-11-01".into() }, "uptime": 100})).collect();
        let d = adhoc("[[panel]]\ntitle = \"u\"\nsource = \"s\"\nkind = \"uptime\"\n", serde_json::json!({"services": [{"name": "old", "days": days}]}));
        let s = text(&panel(&d, 0, 40, 6));
        let axis = s.lines().nth(2).unwrap();
        assert!(axis.contains("Sun 1 Nov") && !axis.contains("now"), "{s}");
    }

    /// Every cell whose topmost hit is `want`, after drawing panel 0 at w x h.
    fn hit_cells(d: &Dash, want: Hit, w: u16, h: u16) -> Vec<(u16, u16)> {
        let _ = panel(d, 0, w, h);
        (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|&(x, y)| d.hit_at(x, y) == Some(want)).collect()
    }

    #[test]
    fn what_the_pointer_is_on_is_what_the_caption_names() {
        let one = |panels: &str, data: serde_json::Value| adhoc(panels, data);
        // Histogram: a column holding several bins names them all.
        let mut vals = vec![0.0];
        vals.extend([3.5; 10]);
        vals.push(199.0);
        let mut d = one("[[panel]]\ntitle = \"h\"\nsource = \"s\"\nkind = \"histogram\"\nvalue = \"v[]\"\nbins = 200\n", serde_json::json!({ "v": vals }));
        let at = hit_cells(&d, Hit::Item(0, 0), 40, 10)[0];
        mouse(&mut d, MouseEventKind::Moved, at);
        let c = d.caption_text(0).unwrap();
        assert!(c.contains("11 of 12") && c.contains("bins"), "{c}");
        // Scatter: a big disc is hit all over, a small dot on it stays its own.
        let d = one(
            "[[panel]]\ntitle = \"sc\"\nsource = \"s\"\nkind = \"scatter\"\nx = \"p[].x\"\ny = \"p[].y\"\nvalue = \"p[].z\"\n",
            serde_json::json!({"p": [{"x": 0, "y": 0, "z": 1}, {"x": 50, "y": 50, "z": 100}, {"x": 100, "y": 100, "z": 1}]}),
        );
        assert!(hit_cells(&d, Hit::Item(0, 1), 60, 20).len() > 4);
        // Map: two places on one cell; the marker is the labelled one's.
        let mut d = one(
            "[[panel]]\ntitle = \"m\"\nsource = \"s\"\nkind = \"map\"\n",
            serde_json::json!({"r": [{"name": "Small", "lat": 10, "lon": 10, "value": 5}, {"name": "Big", "lat": 10, "lon": 10, "value": 50}]}),
        );
        let t = panel(&d, 0, 60, 20);
        assert!(text(&t).contains("Big 50") && !text(&t).contains("Small 5"), "{}", text(&t));
        let marker = find(&t, "●");
        mouse(&mut d, MouseEventKind::Down(MouseButton::Left), marker);
        assert!(d.caption_text(0).unwrap().starts_with("Big"), "{:?}", d.caption_text(0));
        // Swimlanes: a span's name is part of it, and a bar at the edge
        // keeps its name before it.
        let mut d = one("[[panel]]\ntitle = \"t\"\nsource = \"s\"\nkind = \"timeline\"\n", serde_json::json!({"spans": [
            {"name": "Build", "lane": "CI", "start": "2026-12-05T10:00:00Z", "end": "2026-12-05T10:10:00Z"},
            {"name": "Deploy", "lane": "CI", "start": "2026-12-05T10:40:00Z", "end": "2026-12-05T11:00:00Z"},
        ]}));
        let t = panel(&d, 0, 60, 8);
        let s = text(&t);
        assert!(s.contains("Build") && s.contains("Deploy ▐") || s.contains("Deploy █"), "{s}");
        let name = find(&t, "Build");
        mouse(&mut d, MouseEventKind::Down(MouseButton::Left), (name.0 + 2, name.1));
        assert!(d.caption_text(0).unwrap().contains("Build"), "{:?}", d.caption_text(0));
        let name = find(&t, "Deploy");
        mouse(&mut d, MouseEventKind::Down(MouseButton::Left), (name.0 + 2, name.1));
        assert!(d.caption_text(0).unwrap().contains("Deploy"), "{:?}", d.caption_text(0));
    }

    #[test]
    fn wide_letters_keep_their_cells_and_image_errors_stay_in_sight() {
        use crate::dash::images;
        // A wide letter takes two cells, so the value after a name starts
        // after the whole name.
        let d = adhoc(
            "[[panel]]\ntitle = \"l\"\nsource = \"s\"\nkind = \"line\"\nlabel = \"r[].t\"\nseries = [{ path = \"r[].a\", title = \"東京大阪\" }, { path = \"r[].b\", title = \"b\" }]\n",
            serde_json::json!({"r": [{"t": "1", "a": 1, "b": 2}, {"t": "2", "a": 12, "b": 3}]}),
        );
        let s = text(&panel(&d, 0, 60, 12));
        assert!(s.contains("阪  12"), "{s}");
        // Cuts fit the cells they are given and never split a letter.
        assert_eq!(width("東京大阪"), 8);
        assert_eq!(trunc("東京大阪", 5), "東京…");
        assert_eq!(trunc("e\u{301}e\u{301}e\u{301}", 2), "e\u{301}…");
        // A missing picture in a narrow panel: what went wrong comes first,
        // the long alt on its own line, and agents read the failure.
        let dir = std::env::temp_dir().join(format!("mcpv-img-gone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut d = adhoc(
            "[[panel]]\ntitle = \"img\"\nkind = \"image\"\nsrc = \"gone.png\"\nlabel = 'alt ?? \"A long description of a picture that is not there\"'\n",
            serde_json::json!({}),
        );
        d.dash.dir = dir.clone();
        images::prefetch(&d, false);
        images::settle(std::time::Duration::from_secs(5));
        let s = text(&panel(&d, 0, 30, 6));
        let rows: Vec<&str> = s.lines().collect();
        assert!(rows[4].contains("✕"), "{s}");
        assert!(rows[3].contains("A long description"), "{s}");
        let s = text(&panel(&d, 0, 30, 3));
        assert!(s.contains("✕"), "{s}");
        let v = crate::dash::json_view(&d);
        assert_eq!(v["panels"][0]["data"]["status"], "failed", "{v}");
        assert!(v["panels"][0]["error"].as_str().is_some_and(|e| e.contains("gone.png")), "{v}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn heatmaps_tell_missing_from_zero_and_keep_their_sign() {
        let heat = |c: serde_json::Value| {
            adhoc(
                "[[panel]]\ntitle = \"h\"\nsource = \"s\"\nkind = \"heatmap\"\ngroup_by = \"c[].x\"\nsplit_by = \"c[].y\"\nvalue = \"c[].v\"\n",
                serde_json::json!({ "c": c }),
            )
        };
        let line = |d: &Dash| d.compact_line(0, 60).spans.iter().map(|s| s.content.to_string()).collect::<String>();
        // A zero is "·"; a cell no row gave has its own mark, named below.
        let d = heat(serde_json::json!([{"x": "a", "y": "p", "v": 0}, {"x": "a", "y": "q", "v": 5}, {"x": "b", "y": "p", "v": 3}]));
        let s = text(&panel(&d, 0, 40, 8));
        let rows: Vec<&str> = s.lines().collect();
        assert!(rows[1].contains('·') && rows[2].contains('╌') && !rows[2].contains('·'), "{s}");
        assert!(s.contains("╌ no data"), "{s}");
        // Negative measurements are not zeroes, and the peak is a value
        // some row gave, the same in the box and on one line.
        let zeros = text(&panel(&heat(serde_json::json!([{"x": "a", "y": "p", "v": 0}, {"x": "b", "y": "p", "v": 0}])), 0, 40, 6));
        let d = heat(serde_json::json!([{"x": "a", "y": "p", "v": -8}, {"x": "b", "y": "p", "v": -1}, {"x": "a", "y": "q", "v": -3}]));
        let s = text(&panel(&d, 0, 50, 8));
        assert_ne!(zeros.lines().nth(1), s.lines().nth(1), "{s}");
        assert!(s.contains("max -1 at b · p"), "{s}");
        assert!(s.contains("-8 ░▒▓█ 0"), "{s}");
        assert!(line(&d).contains("peak -1 at b × p"), "{}", line(&d));
        // A calendar counts things: a negative day is an error.
        let d = adhoc(
            "[[panel]]\ntitle = \"c\"\nsource = \"s\"\nkind = \"calendar\"\nlabel = \"d[].date\"\nvalue = \"d[].n\"\n",
            serde_json::json!({"d": [{"date": "2026-12-01", "n": 3}, {"date": "2026-12-02", "n": -2}]}),
        );
        let e = d.panels[0].data.as_ref().unwrap_err().to_string();
        assert!(e.contains("2026-12-02") && e.contains("-2"), "{e}");
    }

    #[test]
    fn redraws_reuse_their_layout_and_drawing_never_decodes() {
        use crate::dash::images;
        use serde_json::json;
        let flow = |n: usize| {
            let jobs: Vec<serde_json::Value> = (0..n)
                .map(|k| json!({"name": format!("job {k}"), "needs": if k == 0 { vec![] } else { vec![format!("job {}", (k - 1) / 2)] }, "status": "success", "duration": k % 90}))
                .collect();
            adhoc("[[panel]]\ntitle = \"f\"\nsource = \"s\"\nkind = \"flow\"\n", json!({ "jobs": jobs }))
        };
        let table = |n: usize| {
            let rows: Vec<serde_json::Value> = (0..n).map(|k| json!({"name": format!("row {k}"), "note": "a note", "cost": (k * 13 % 1000) as f64 / 10.0})).collect();
            adhoc(
                "[[panel]]\ntitle = \"tb\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [{ path = \"r[].name\", title = \"Name\" }, { path = \"r[].note\", title = \"Note\" }, { path = \"r[].cost\", title = \"Cost\", format = \"money\", meter = true }]\n",
                json!({ "r": rows }),
            )
        };
        // A hover or a tick redraws what is on screen: the work from the
        // data, however much of it, is made once for its revision and size,
        // and every redraw after reuses it. Counted, not timed, so a busy
        // machine cannot fail it.
        for (name, d) in [("flow", flow(2000)), ("table", table(5000))] {
            let _ = panel(&d, 0, 150, 50);
            let made = d.charts.made.get();
            assert!(made >= 1, "{name}: the first draw makes its layout");
            for t in 0..6 {
                d.clock.set(super::super::motion::Clock { pinned: Some(200 + t), ..d.clock.get() });
                let _ = panel(&d, 0, 150, 50);
            }
            assert_eq!(d.charts.made.get(), made, "{name}: redraws and ticks reuse the layout");
        }
        // A data: picture is decoded off the draw, like a file or a URL.
        let src = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAMAAAABCAIAAACUgoPjAAAADklEQVR4nGP4z8DAAMYADvsC/gkcFjQAAAAASUVORK5CYII=";
        let d = adhoc(&format!("[[panel]]\ntitle = \"img\"\nkind = \"image\"\nsrc = \"{src}\"\n"), json!({}));
        assert!(text(&panel(&d, 0, 30, 6)).contains("loading image…"), "{}", text(&panel(&d, 0, 30, 6)));
        images::prefetch(&d, false);
        images::settle(std::time::Duration::from_secs(5));
        assert!(text(&panel(&d, 0, 60, 6)).contains("3×1"), "{}", text(&panel(&d, 0, 60, 6)));
    }

    /// Every hit a draw of panel `i` at w x h registered lies on the screen.
    fn hits_inside(d: &Dash, i: usize, w: u16, h: u16) {
        d.hits.borrow_mut().clear();
        let _ = panel(d, i, w, h);
        let area = Rect::new(0, 0, w, h);
        for (r, hit) in d.hits.borrow().iter() {
            assert!(r.area() == 0 || area.contains(r.as_position()) && r.right() <= area.right() && r.bottom() <= area.bottom(), "{hit:?} at {r:?} outside {w}x{h}");
        }
    }

    #[test]
    fn a_treemap_text_keeps_each_entry_on_one_line() {
        let title = "treemap · pipeline value by stage";
        let d = gallery(&[title]);
        let inner = |l: &str| l.trim_start_matches('│').trim_end_matches('│').trim().to_string();
        // Every entry, from a box wide enough for all of them on one line.
        let wide = text(&panel(&d, 0, 300, 4));
        let entries: Vec<String> = inner(wide.lines().nth(1).unwrap()).split(" · ").map(str::to_string).collect();
        assert!(entries.len() > 3, "{wide}");
        for w in 20..90 {
            for h in [3, 4, 5] {
                let t = text(&panel(&d, 0, w, h));
                let mut seen = 0;
                for row in t.lines().skip(1).take(h as usize - 2).map(inner).filter(|l| !l.is_empty()) {
                    for part in row.split(" · ") {
                        let whole = entries.contains(&part.to_string());
                        let counted = part.strip_prefix('+').is_some_and(|n| n.parse::<usize>().is_ok());
                        // A name too wide for any row is cut; its numbers never are.
                        let cut = part.split_once("… ").is_some_and(|(_, nums)| entries.iter().any(|e| e.ends_with(&format!(" {nums}"))));
                        assert!(whole || counted || cut, "{w}x{h}: {part:?} is not a whole entry\n{t}");
                        seen += usize::from(whole || cut);
                        if let Some(n) = part.strip_prefix('+') {
                            seen += n.parse::<usize>().unwrap();
                        }
                    }
                }
                assert_eq!(seen, entries.len(), "{w}x{h}: every entry shown or counted\n{t}");
            }
        }
    }

    #[test]
    fn summary_lines_drop_whole_parts_and_say_so() {
        let titles = [
            ("histogram · p95 latency over the last minute (ms)", "n "),
            ("calendar · daily activity", " total · "),
            ("scatter · deals by days open and value (dot size: seats)", " points · "),
        ];
        let d = gallery(&titles.map(|t| t.0));
        let inner = |l: &str| l.trim_start_matches('│').trim_end_matches('│').trim_end().to_string();
        for (k, (title, needle)) in titles.iter().enumerate() {
            // The whole summary, from a box wide enough for it.
            let wide = text(&panel(&d, k, 200, 14));
            let row = wide.lines().map(inner).find(|l| l.contains(needle)).unwrap();
            let at = row.find(needle).unwrap();
            let from = row[..at].char_indices().rev().find(|(_, c)| *c == ' ').map_or(0, |(p, _)| p + 1);
            let full = row[from..].to_string();
            let first = full.split(" · ").next().unwrap().to_string();
            for w in 24..80 {
                let t = text(&panel(&d, k, w, 14));
                let Some(got) = t.lines().map(inner).find_map(|l| l.find(&first).map(|at| l[at..].to_string())) else { continue };
                if got == full {
                    continue;
                }
                let head = got.strip_suffix(" · …").unwrap_or_else(|| panic!("{title} at {w}: {got:?} is cut without …\n{t}"));
                assert!(full.starts_with(&format!("{head} · ")), "{title} at {w}: {got:?} is not whole parts of {full:?}");
            }
        }
        assert_eq!(part_rows("18 points · x 6–57 · y 2,015–43.2k · r 0.42", 38, 1), ["18 points · x 6–57 · y 2,015–43.2k · …"]);
        assert_eq!(part_rows("18 points · x 6–57 · y 2,015–43.2k · r 0.42", 24, 2), ["18 points · x 6–57", "y 2,015–43.2k · r 0.42"]);
        assert_eq!(part_rows("a · b · c", 0, 1), ["…"]);
        assert!(part_rows("a · b · c", 10, 0).is_empty(), "no rows asked, none given");
    }

    #[test]
    fn short_boxes_use_every_row() {
        let titles = ["heatmap · activity by hour and weekday", "calendar · daily activity", "scatter · deals by days open and value (dot size: seats)"];
        let d = gallery(&titles);
        for (i, title) in titles.iter().enumerate() {
            for h in [5, 6, 7] {
                let t = text(&panel(&d, i, 80, h));
                let rows: Vec<&str> = t.lines().collect();
                for (y, row) in rows.iter().enumerate().take(h as usize - 1).skip(1) {
                    assert!(row.trim_matches(|c| c == '│' || c == ' ').chars().count() > 0, "{title} at 80x{h}: row {y} is empty:\n{t}");
                }
            }
        }
    }

    #[test]
    fn a_scatter_formats_only_its_value_axis() {
        let deals: Vec<serde_json::Value> = [(6.0, 1200.0, 3.0), (21.0, 5400.0, 8.0), (57.0, 9800.0, 12.0)]
            .iter()
            .enumerate()
            .map(|(k, (days, amount, seats))| serde_json::json!({"name": format!("d{k}"), "days": days, "amount": amount, "seats": seats}))
            .collect();
        let mut d = adhoc(
            "[[panel]]\ntitle = \"deals\"\nsource = \"s\"\nkind = \"scatter\"\nx = \"deals[].days\"\ny = \"deals[].amount\"\nvalue = \"deals[].seats\"\nlabel = \"deals[].name\"\nprefix = \"$\"\n",
            serde_json::json!({ "deals": deals }),
        );
        let t = text(&panel(&d, 0, 70, 12));
        assert!(t.contains("x 6–57 · y $1,200–$9,800"), "{t}");
        assert!(!t.lines().any(|l| l.contains("$6") || l.contains("$57") || l.contains("$60")), "days are not money:\n{t}");
        let line = d.compact_line(0, 70).to_string();
        assert!(!line.contains("$6") && !line.contains("$57"), "{line}");
        d.panels[0].selected = 0;
        let c = d.caption_text(0).unwrap();
        assert!(c.contains("x 6 · y $1,200 · size 3"), "{c}");
    }

    #[test]
    fn a_target_path_is_read_once_or_must_hold_on_every_row() {
        let line = |target: &str, slo: [f64; 3]| {
            let rows: Vec<serde_json::Value> = [120.0, 180.0, 161.0]
                .iter()
                .zip(slo)
                .enumerate()
                .map(|(k, (v, t))| serde_json::json!({"t": format!("10:0{k}"), "p95_ms": v, "slo": t}))
                .collect();
            adhoc(
                &format!("[[panel]]\ntitle = \"p95\"\nsource = \"s\"\nkind = \"line\"\nvalue = \"series[].p95_ms\"\nlabel = \"series[].t\"\ntarget = \"{target}\"\n"),
                serde_json::json!({ "series": rows, "targets": {"p95_ms": 250} }),
            )
        };
        // Kept once in the result, or the same on every row: one threshold.
        for d in [line("targets.p95_ms", [0.0; 3]), line("series[].slo", [250.0; 3])] {
            let t = text(&panel(&d, 0, 60, 10));
            assert!(t.lines().any(|l| l.contains("⠒⠒⠒ 250")), "{t}");
        }
        // A threshold that changes from row to row is not one line.
        let d = line("series[].slo", [250.0, 250.0, 300.0]);
        let e = d.panels[0].data.as_ref().unwrap_err().to_string();
        assert!(e.contains("slo") && e.contains("250") && e.contains("300"), "{e}");
    }

    #[test]
    fn a_one_series_line_never_names_itself_after_its_panel() {
        let rows: Vec<serde_json::Value> =
            [120.0, 180.0, 140.0, 150.0, 130.0, 161.1].iter().enumerate().map(|(k, v)| serde_json::json!({"t": format!("10:0{k}"), "p95_ms": v})).collect();
        let d = adhoc(
            "[[panel]]\ntitle = \"p95 ms · last minute\"\nsource = \"s\"\nkind = \"line\"\nvalue = \"series[].p95_ms\"\nlabel = \"series[].t\"\ntarget = 250\n",
            serde_json::json!({ "series": rows }),
        );
        for h in [10, 4] {
            let t = text(&panel(&d, 0, 60, h));
            let inside: String = t.lines().skip(1).collect::<Vec<_>>().join("\n");
            assert!(!inside.contains("last min") && inside.contains("p95_ms 161.1"), "{t}");
        }
        let line = d.compact_line(0, 40).to_string();
        assert!(!line.contains("last min") && line.contains("p95_ms 161.1"), "{line}");
        let caption = d.caption_text(0).unwrap();
        assert!(!caption.contains("last min"), "{caption}");
    }

    #[test]
    fn a_flow_line_names_its_states_worst_first() {
        let status = ["success", "success", "failure", "success", "in_progress", "success", "queued", "success"];
        let jobs: Vec<serde_json::Value> =
            status.iter().enumerate().map(|(k, s)| serde_json::json!({"name": format!("job{k}"), "status": s})).collect();
        let d = adhoc("[[panel]]\ntitle = \"ci\"\nsource = \"s\"\nkind = \"flow\"\n", serde_json::json!({ "jobs": jobs }));
        let line = |w: u16| d.compact_line(0, w).to_string();
        assert_eq!(line(60), "✕ 1 error · ◐ 1 working · ○ 1 todo · ✓ 5 done");
        assert_eq!(line(30), "✕ 1 error  ◐ 1  ○ 1  ✓ 5");
        assert_eq!(line(20), "✕ 1  ◐ 1  ○ 1  ✓ 5");
        assert_eq!(line(10), "8 steps");
    }

    #[test]
    fn short_flows_and_traces_keep_what_needs_attention_in_view() {
        use serde_json::json;
        let flow = adhoc(
            "[[panel]]\ntitle = \"ci\"\nsource = \"s\"\nkind = \"flow\"\n",
            json!({"jobs": [
                {"name": "checkout", "status": "success", "duration": 8},
                {"name": "lint", "needs": ["checkout"], "status": "success", "duration": 21},
                {"name": "build", "needs": ["checkout"], "status": "success", "duration": 140},
                {"name": "docs", "needs": ["checkout"], "status": "success", "duration": 15},
                {"name": "unit", "needs": ["build"], "status": "success", "duration": 90},
                {"name": "e2e", "needs": ["build"], "status": "failure", "duration": 300},
                {"name": "preview", "needs": ["build"], "status": "in_progress", "duration": 40},
                {"name": "publish", "needs": ["unit", "e2e"], "status": "queued"},
            ]}),
        );
        // Too small for boxes: four rows of the eight steps.
        let mut d = flow;
        d.focus = 1;
        let s = text(&panel(&d, 0, 34, 6));
        assert!(s.contains("e2e") && s.contains("preview"), "{s}");
        let t = adhoc(
            "[[panel]]\ntitle = \"trace\"\nsource = \"s\"\nkind = \"timeline\"\nsuffix = \" ms\"\n",
            json!({"spans": [
                {"id": "a", "name": "GET /api/orders", "start": 0, "end": 480},
                {"id": "b", "parent": "a", "name": "auth.check", "start": 2, "end": 20},
                {"id": "c", "parent": "a", "name": "db.orders", "start": 22, "end": 60},
                {"id": "d", "parent": "a", "name": "cache.get", "start": 61, "end": 64},
                {"id": "e", "parent": "a", "name": "payments.charge", "start": 65, "end": 440},
                {"id": "f", "parent": "a", "name": "render", "start": 441, "end": 478},
            ]}),
        );
        let mut d = t;
        d.focus = 1;
        let s = text(&panel(&d, 0, 60, 6));
        assert!(s.contains("payments.charge") && s.contains("GET /api/orders"), "{s}");
        // In their own order: the root above its child.
        assert!(s.find("GET /api/orders") < s.find("payments.charge"), "{s}");
    }

    #[test]
    fn tiny_panels_never_panic() {
        let sizes = [(0, 0), (40, 0), (0, 10), (1, 1), (2, 1), (1, 2), (3, 3), (20, 3), (12, 4), (200, 3), (8, 60)];
        let d = gallery(&[]);
        for i in 0..d.dash.panels.len() {
            for (w, h) in sizes {
                hits_inside(&d, i, w, h);
            }
        }
        // Data at its edges: one point, nothing above zero, one step.
        use serde_json::json;
        let edges = [
            ("kind = \"line\"\nlabel = \"r[].t\"\nvalue = \"r[].v\"", json!({"r": [{"t": "a", "v": 1}]})),
            ("kind = \"pie\"\nlabel = \"r[].t\"\nvalue = \"r[].v\"", json!({"r": [{"t": "a", "v": 0}, {"t": "b", "v": 0}]})),
            ("kind = \"treemap\"\nlabel = \"r[].t\"\nvalue = \"r[].v\"", json!({"r": [{"t": "a", "v": 0}]})),
            ("kind = \"funnel\"\nlabel = \"r[].t\"\nvalue = \"r[].v\"", json!({"r": [{"t": "a", "v": 0}, {"t": "b", "v": 0}]})),
            ("kind = \"histogram\"\nvalue = \"r[].v\"", json!({"r": [{"v": 5}]})),
            ("kind = \"heatmap\"\ngroup_by = \"r[].x\"\nsplit_by = \"r[].y\"\nvalue = \"r[].v\"", json!({"r": [{"x": "a", "y": "p", "v": -1}]})),
            ("kind = \"scatter\"\nx = \"r[].x\"\ny = \"r[].y\"", json!({"r": [{"x": 1, "y": 1}]})),
            ("kind = \"flow\"", json!({"jobs": [{"name": "only"}]})),
            ("kind = \"timeline\"", json!({"spans": [{"name": "now", "start": "2026-12-05T10:00:00Z", "end": "2026-12-05T10:00:00Z"}]})),
            ("kind = \"uptime\"", json!({"services": [{"name": "api", "days": [{"date": "2026-12-05", "uptime": 100}]}]})),
            ("kind = \"map\"", json!({"r": [{"name": "Lima", "lat": -12, "lon": -77}]})),
        ];
        for (spec, data) in edges {
            let d = adhoc(&format!("[[panel]]\ntitle = \"e\"\nsource = \"s\"\n{spec}\n"), data);
            assert!(d.panels[0].data.is_ok(), "{spec}: {:?}", d.panels[0].data);
            for (w, h) in sizes {
                hits_inside(&d, 0, w, h);
            }
        }
        // Tiny forms say what they mean, row by row.
        let d = adhoc("[[panel]]\ntitle = \"f\"\nsource = \"s\"\nkind = \"funnel\"\nlabel = \"r[].t\"\nvalue = \"r[].v\"\n", json!({"r": [{"t": "Seen", "v": 1000}, {"t": "Paid", "v": 9}]}));
        assert_eq!(text(&panel(&d, 0, 24, 3)), "╭ f ───────── just now ╮\n│0.9% Seen → Paid      │\n╰ Seen · 1,000 ────────╯");
        let d = adhoc("[[panel]]\ntitle = \"f\"\nsource = \"s\"\nkind = \"funnel\"\nlabel = \"r[].t\"\nvalue = \"r[].v\"\n", json!({"r": [{"t": "Seen", "v": 1000}, {"t": "Tried", "v": 120}, {"t": "Kept", "v": 40}, {"t": "Paid", "v": 9}]}));
        assert_eq!(
            text(&panel(&d, 0, 30, 4)),
            "╭ f ─────────────── just now ╮\n│Seen 1,000 → 12% → Tried 120│\n│→ 33% → Kept 40 +1          │\n╰ Seen · 1,000 ──────────────╯"
        );
        let d = adhoc("[[panel]]\ntitle = \"h\"\nsource = \"s\"\nkind = \"heatmap\"\ngroup_by = \"r[].x\"\nsplit_by = \"r[].y\"\nvalue = \"r[].v\"\n", json!({"r": [{"x": "a", "y": "p", "v": 2}, {"x": "b", "y": "q", "v": 4}]}));
        assert_eq!(text(&panel(&d, 0, 24, 4)), "╭ h ───────── just now ╮\n│▒▒ ██                 │\n│max 4 at b · q        │\n╰ a · p · 2 ───────────╯");
    }

    #[test]
    fn half_block_pictures_paint_only_their_own_cells() {
        use crate::dash::images;
        let d = {
            let mut d = gallery(&["image · a picture from a data URI"]);
            d.charts.picker = Some(ratatui_image::picker::Picker::halfblocks());
            d
        };
        images::prefetch(&d, false);
        images::settle(std::time::Duration::from_secs(5));
        for (w, h) in [(30, 6), (13, 5), (60, 20), (161, 41)] {
            let t = panel(&d, 0, w, h);
            // Inside the border, above the line that names the picture.
            let pic = Rect::new(1, 1, w - 2, h - 3);
            let mut painted = 0;
            let buf = t.backend().buffer();
            for y in 0..h {
                for x in 0..w {
                    let c = &buf[(x, y)];
                    if matches!(c.bg, Color::Rgb(..)) || matches!(c.fg, Color::Rgb(..)) {
                        painted += 1;
                        assert!(pic.contains(ratatui::layout::Position { x, y }), "{w}x{h}: a coloured cell at {x},{y}:\n{}", text(&t));
                    }
                }
            }
            assert!(painted > 0, "{w}x{h}: no picture drawn:\n{}", text(&t));
            assert!(text(&t).lines().nth(h as usize - 2).unwrap().contains("A sunset"), "{}", text(&t));
        }
    }

    #[test]
    fn hot_redraws_of_big_kinds_stay_within_a_frame_budget() {
        use serde_json::json;
        // Debug builds run about ten times slower than release.
        let budget = std::time::Duration::from_millis(if cfg!(debug_assertions) { 20 } else { 3 });
        let parts: Vec<serde_json::Value> = (0..60).map(|k| json!({"g": format!("part {k}"), "v": 1 + (k * 37) % 500})).collect();
        let jobs: Vec<serde_json::Value> = (0..30)
            .map(|k| json!({"name": format!("job {k}"), "needs": if k == 0 { vec![] } else { vec![format!("job {}", (k - 1) / 3)] }, "status": if k == 7 { "running" } else { "success" }, "duration": 10 + k}))
            .collect();
        let rows: Vec<serde_json::Value> = (0..500).map(|k| json!({"name": format!("row {k}"), "note": "a note", "cost": (k * 13 % 1000) as f64 / 10.0})).collect();
        let cases = [
            ("treemap", adhoc("[[panel]]\ntitle = \"t\"\nsource = \"s\"\nkind = \"treemap\"\ngroup_by = \"p[].g\"\nvalue = \"p[].v\"\nagg = \"sum\"\n", json!({ "p": parts }))),
            ("flow", adhoc("[[panel]]\ntitle = \"f\"\nsource = \"s\"\nkind = \"flow\"\n", json!({ "jobs": jobs }))),
            (
                "table",
                adhoc(
                    "[[panel]]\ntitle = \"tb\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [{ path = \"r[].name\", title = \"Name\" }, { path = \"r[].note\", title = \"Note\" }, { path = \"r[].cost\", title = \"Cost\", format = \"money\", meter = true }]\n",
                    json!({ "r": rows }),
                ),
            ),
        ];
        for (name, mut d) in cases {
            let mut t = Terminal::new(TestBackend::new(160, 48)).unwrap();
            t.draw(|f| d.draw(f)).unwrap();
            // A pointer moving over the panel: each frame redraws all of it.
            let best = (0..7)
                .map(|k| {
                    mouse(&mut d, MouseEventKind::Moved, (20 + k * 9, 10 + k * 3));
                    let t0 = std::time::Instant::now();
                    t.draw(|f| d.draw(f)).unwrap();
                    t0.elapsed()
                })
                .min()
                .unwrap();
            assert!(best <= budget, "{name}: a hot redraw took {best:?}, over {budget:?}");
        }
    }

    #[test]
    fn legend_clicks_and_digits_hide_and_show_a_series() {
        let mut d = gallery(&["stacked · signups by day and plan"]);
        let mut t = Terminal::new(TestBackend::new(80, 24)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let pro = find(&t, "Pro");
        mouse(&mut d, MouseEventKind::Moved, pro);
        assert!(d.caption_text(0).unwrap().contains("click or 2 to hide"));
        mouse(&mut d, MouseEventKind::Down(MouseButton::Left), pro);
        t.draw(|f| d.draw(f)).unwrap();
        assert!(text(&t).contains("○ Pro off"), "{}", text(&t));
        let PanelData::Matrix(m) = d.panels[0].data.as_ref().unwrap() else { panic!() };
        let sun = m.get(0, 0) + m.get(0, 2);
        assert!(text(&t).contains(&format!("{sun}│")), "the total drops Pro:\n{}", text(&t));
        key(&mut d, KeyCode::Char('2'));
        t.draw(|f| d.draw(f)).unwrap();
        assert!(!text(&t).contains("Pro off"));
        key(&mut d, KeyCode::Char('1'));
        key(&mut d, KeyCode::Char('3'));
        key(&mut d, KeyCode::Char('2'));
        assert_eq!(d.charts.hidden[&0].len(), 2, "the last series stays shown");
    }

    #[test]
    fn hover_names_the_exact_values_and_arrows_walk_a_heatmap() {
        let mut d = gallery(&["stacked · signups by day and plan", "heatmap · activity by hour and weekday"]);
        let mut t = Terminal::new(TestBackend::new(120, 40)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let row = find(&t, "Sun 22 Nov");
        mouse(&mut d, MouseEventKind::Moved, row);
        let cap = d.caption_text(0).unwrap();
        assert!(cap.starts_with("Sun 22 Nov · Free ") && cap.contains("total 67"), "{cap}");

        d.set_focus(1);
        let PanelData::Matrix(m) = d.panels[1].data.as_ref().unwrap() else { panic!() };
        let ns = m.series.len();
        assert_eq!(ns, 7, "weekdays are the rows");
        assert_eq!(m.labels.len(), 24, "every hour, quiet ones too");
        key(&mut d, KeyCode::Right);
        assert_eq!(d.panels[1].selected, ns, "right is the next hour");
        key(&mut d, KeyCode::Down);
        assert_eq!(d.panels[1].selected, ns + 1, "down is the next weekday");
        let cap = d.caption_text(1).unwrap();
        assert!(cap.starts_with("1 · Tue · "), "{cap}");
    }

    #[test]
    fn bars_end_in_eighths_and_take_several_series() {
        let spec = "title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n\
            [[panel]]\ntitle = \"plain\"\nsource = \"s\"\nkind = \"bar\"\nlabel = \"r[].day\"\nvalue = \"r[].a\"\n\
            [[panel]]\ntitle = \"two\"\nsource = \"s\"\nkind = \"bar\"\nlabel = \"r[].day\"\nseries = [\"r[].a\", \"r[].b\"]\n";
        let mut d = Dash::new(Dashboard::parse(spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        let data = serde_json::json!({"r": [{"day": "Mon", "a": 7, "b": 3}, {"day": "Tue", "a": 3, "b": 5}]});
        let result = serde_json::json!({"content": [{"type": "text", "text": data.to_string()}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
        d.panels.iter_mut().for_each(|p| p.changed = None);
        // 3 of 7 across 32 cells is 13.71: thirteen full cells and a six-eighths end.
        let s = text(&panel(&d, 0, 40, 6));
        assert!(s.contains("Tue █████████████▊ "), "{s}");
        let s = text(&panel(&d, 1, 40, 10));
        assert!(matches!(d.panels[1].data, Ok(PanelData::Matrix(_))), "several series draw grouped");
        assert!(s.contains("■ a") && s.contains("● b") && s.contains("Mon"), "{s}");
    }

    #[test]
    fn narrow_pies_bars_and_word_kpis_keep_their_words() {
        let spec = r#"title = "t"
[[source]]
id = "s"
file = "s.json"
[[panel]]
title = "pie"
source = "s"
kind = "pie"
label = "r[].name"
value = "r[].n"
[[panel]]
title = "bar"
source = "s"
kind = "bar"
label = "r[].file"
value = "r[].n"
[[panel]]
title = "kpi"
source = "s"
kind = "kpi"
value = "status"
"#;
        let mut d = Dash::new(Dashboard::parse(spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        let data = serde_json::json!({"status": "ERROR", "r": [
            {"name": "Refunds", "file": "src/dash/ui.rs", "n": 120},
            {"name": "Errors", "file": "README.md", "n": 30},
        ]});
        let result = serde_json::json!({"content": [{"type": "text", "text": data.to_string()}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
        // 30 wide: the percent goes, the donut and the words stay.
        let s = text(&panel(&d, 0, 30, 8));
        assert!(s.contains("● Refunds   120│") && s.contains('⣿'), "{s}");
        // 22 wide: the donut goes too.
        let s = text(&panel(&d, 0, 22, 8));
        assert!(s.contains("● Refunds        120│") && !s.contains('⣿'), "{s}");
        // Under five rows: a composition bar, its parts named underneath.
        let s = text(&panel(&d, 0, 40, 5));
        assert!(s.contains(&format!("{}{}", "█".repeat(30), "▓".repeat(8))) && s.contains("█ Refunds 80%  ▓ Errors 20%"), "{s}");
        let s = text(&panel(&d, 0, 40, 4));
        assert!(s.contains("█ Refunds 80%  ▓ Errors 20%") && s.contains('▓'), "{s}");
        // Three rows: core's compact line, shares as text.
        let s = text(&panel(&d, 0, 40, 3));
        assert!(s.contains("Refunds 80% · Errors 20%"), "{s}");
        let s = text(&panel(&d, 1, 30, 6));
        assert!(s.contains("src/dash…"), "{s}");
        let s = text(&panel(&d, 2, 30, 6));
        assert!(s.contains("ERROR"), "a word is plain text: {s}");
    }

    #[test]
    fn split_shares_cells_exactly() {
        assert_eq!(split(&[1.0, 1.0, 1.0], 10), [4, 3, 3]);
        assert_eq!(split(&[120.0, 30.0], 38), [30, 8]);
        assert_eq!(split(&[5.0, -2.0], 4), [4, 0]);
        assert_eq!(split(&[0.0], 4), [0]);
    }

    #[test]
    fn helpers_round_and_fit() {
        assert_eq!(hbar(2.5), "██▌");
        assert_eq!(hbar(0.0), "");
        assert_eq!(hbar(f64::NAN), "");
        assert_eq!(hbar(f64::INFINITY).chars().count(), usize::from(u16::MAX));
        assert_eq!(spark(&[0.0, 5.0, 10.0], 2), "▁█");
        assert_eq!(spark(&[3.0, 3.0], 2), "▁▁");
        assert_eq!(level(0.0, 10.0), 0);
        assert_eq!(level(10.0, 10.0), 4);
        assert_eq!(trunc("photographs", 5), "phot…");
        let tiles = squarify(&[6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0], 6.0, 4.0);
        let area: f64 = tiles.iter().map(|t| t.2 * t.3).sum();
        assert!((area - 24.0).abs() < 1e-9, "tiles cover the box");
        assert!(tiles.iter().all(|t| t.0 + t.2 <= 6.0 + 1e-9 && t.1 + t.3 <= 4.0 + 1e-9));
        assert_eq!(interp(&[0.0, 10.0], 0.25), 2.5);
    }
}
