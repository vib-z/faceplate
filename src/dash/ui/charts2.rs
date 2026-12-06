//! Drawing for the charts2 kinds (`charts2_model`): column chart, diverging
//! bar, combo, waterfall, depth, sankey, radial, share area, radar, range
//! bar, bump, boxplot and icicle.
//!
//! The rules of the other charts hold: terminal colours through the palette,
//! every number in text, a hit per item, a compact form. Each kind also
//! moves (see `motion::grow`): it draws in once, settles in eighths on a
//! change, and rests still.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use super::charts::{axis, cells, fit_parts, put, trunc, width};
use super::motion::grow::{self, Motion};
use super::{Dash, Hit};
use crate::dash::charts_model::{self as cm, Matrix};
use crate::dash::charts2_model as c2;
use crate::dash::mapping::{Format, NumFmt, fmt_num};
use crate::dash::model::{PanelData, Point};
use crate::dash::spec::Kind;
use crate::motion::EIGHTHS_V as VB;

/// One texture per series, so columns read without colour.
const FILLS: [&str; 4] = ["█", "▓", "▒", "░"];
/// The top of a cell filled from above: half resolution, nearest.
fn hang(eighths: usize) -> &'static str {
    match eighths {
        0 => " ",
        1..=2 => "▔",
        3..=5 => "▀",
        _ => "█",
    }
}

/// Kinds whose rows the wheel scrolls.
pub fn scrolls(k: Kind) -> bool {
    matches!(k, Kind::DivergingBar)
}

/// A value's place in the data shown before the change, by label and series.
fn prior(before: Option<&PanelData>, label: &str, series: &str) -> Option<f64> {
    match before? {
        PanelData::Matrix(b) => {
            let l = b.labels.iter().position(|x| x == label)?;
            let s = b.series.iter().position(|x| x == series)?;
            b.values[l][s]
        }
        PanelData::Series(pts) => pts.iter().find(|p| p.label == label).map(|p| p.value),
        _ => None,
    }
}

impl Dash {
    pub(super) fn charts2_height(&self, i: usize) -> u16 {
        let n = self.len(i) as u16;
        match self.dash.panels[i].kind {
            Kind::ColumnChart => 14,
            Kind::DivergingBar => (n + 3).clamp(5, 16),
            _ => (n + 3).clamp(6, 16),
        }
    }

    pub(super) fn draw_charts2(&self, f: &mut Frame, i: usize, r: Rect, d: &PanelData, hovered: Option<usize>) {
        if r.width < 4 || r.height == 0 {
            return;
        }
        if d.len() == 0 {
            return self.nothing(f, r);
        }
        let kind = self.dash.panels[i].kind;
        match d {
            PanelData::Matrix(m) if m.labels.is_empty() || m.series.is_empty() => self.nothing(f, r),
            PanelData::Matrix(m) if kind == Kind::ColumnChart => self.draw_columns(f, i, r, m, hovered),
            PanelData::Series(pts) if kind == Kind::DivergingBar => self.draw_diverging(f, i, r, pts, hovered),
            _ => self.draw_captions(f, i, r, d, hovered),
        }
    }

    /// Every item's caption, a line each: the form a kind takes before it
    /// has a drawing, and the list form of the tight ones.
    fn draw_captions(&self, f: &mut Frame, i: usize, r: Rect, d: &PanelData, hovered: Option<usize>) {
        let (sel, hov) = self.picks(i, hovered);
        let n = d.len();
        let view = r.height as usize;
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(n.saturating_sub(view));
        for (row, k) in (offset..n).take(view).enumerate() {
            let y = r.y + row as u16;
            let text = self.data_caption(i, d, k).unwrap_or_default();
            put(f.buffer_mut(), r.x, y, &fit_parts(&text, r.width), r.width, self.label_style(k, sel, hov));
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
    }

    /// Too short for the drawing: the one-line form, then the summary's
    /// parts on the rows left, whole parts only.
    fn draw_short(&self, f: &mut Frame, i: usize, r: Rect, d: &PanelData, summary: &str) {
        let pal = &self.palette;
        if let Some(line) = self.charts2_line(i, d, r.width as usize) {
            f.buffer_mut().set_line(r.x, r.y, &Line::from(line), r.width);
        }
        let rows = super::charts::part_rows(summary, r.width as usize, r.height.saturating_sub(1) as usize);
        for (k, row) in rows.iter().enumerate() {
            put(f.buffer_mut(), r.x, r.y + 1 + k as u16, row, r.width, self.st(pal.muted));
        }
        self.hit(r, Hit::Item(i, self.panels[i].selected.min(d.len().saturating_sub(1))));
    }

    /// The compact-form hook: the panel as one line. None for other kinds.
    pub(super) fn charts2_line(&self, i: usize, d: &PanelData, w: usize) -> Option<Vec<Span<'static>>> {
        let p = &self.dash.panels[i];
        if !p.kind.is_charts2() {
            return None;
        }
        let pal = &self.palette;
        let fmt = &p.fmt;
        let n = |v: f64| fmt_num(v, fmt);
        let strong = Style::default().fg(self.panel_color(i)).add_modifier(Modifier::BOLD);
        let (text, muted) = (self.st(pal.text), self.st(pal.muted));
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
        if d.len() == 0 {
            return Some(vec![Span::styled("nothing to show", muted)]);
        }
        Some(match d {
            PanelData::Matrix(m) if p.kind == Kind::ColumnChart => {
                let shown = self.shown(i, m);
                let totals: Vec<f64> = (0..m.labels.len()).map(|l| m.total_of(l, &shown)).collect();
                let last = m.labels.len() - 1;
                let (hi, _) = extremes(&totals);
                let room = (w / 4).clamp(3, 12).min(totals.len());
                let spark = Span::styled(super::compact::spark(&totals, room), self.st(self.panel_color(i)));
                let now = vec![Span::styled(format!("{} ", m.labels[last]), text), Span::styled(n(totals[last]), strong)];
                let max = vec![Span::styled(format!(" · max {} ", m.labels[hi]), muted), Span::styled(n(totals[hi]), text)];
                ladder(vec![
                    [vec![spark.clone(), Span::raw(" ")], now.clone(), max.clone()].concat(),
                    [now.clone(), max].concat(),
                    now,
                ])
            }
            PanelData::Series(pts) if p.kind == Kind::DivergingBar => {
                let short = |x: &Point| {
                    format!("{} {} {}", updown(x.value).0, x.label, c2::signed(x.value, &one_decimal(fmt)))
                };
                let (up, down) = (pts.iter().filter(|x| x.value > 0.0).count(), pts.iter().filter(|x| x.value < 0.0).count());
                let best = pts.iter().max_by(|a, b| a.value.total_cmp(&b.value))?;
                let worst = pts.iter().min_by(|a, b| a.value.total_cmp(&b.value))?;
                let tone = |x: &Point| self.st(updown(x.value).1.pick(pal));
                let mut first = vec![Span::styled(short(best), tone(best))];
                let both = worst.value < 0.0 && !std::ptr::eq(best, worst);
                if both {
                    first.push(Span::styled(" · ", self.st(pal.line)));
                    first.push(Span::styled(short(worst), tone(worst)));
                }
                let count = Span::styled(format!(" · {up} up {down} down"), muted);
                ladder(vec![
                    [first.clone(), vec![count]].concat(),
                    first,
                    vec![Span::styled(short(best), tone(best))],
                ])
            }
            _ => {
                let c = self.data_caption(i, d, 0).unwrap_or_default();
                vec![Span::styled(fit_parts(&c, w as u16), text)]
            }
        })
    }

    /// An item's caption where a charts2 kind says more than its data's own.
    pub(super) fn charts2_caption(&self, i: usize, d: &PanelData, item: usize) -> Option<String> {
        let p = &self.dash.panels[i];
        match d {
            PanelData::Series(pts) if p.kind == Kind::DivergingBar => {
                let x = pts.get(item)?;
                let rank = pts.iter().filter(|o| o.value > x.value).count() + 1;
                Some(format!("{} {} {} · {} of {} by change", x.label, updown(x.value).0, c2::signed(x.value, &p.fmt), ordinal(rank), pts.len()))
            }
            _ => None,
        }
    }

    /// Keys a charts2 kind answers, for help.
    pub(super) fn charts2_keys(&self, i: usize) -> Vec<(&'static str, &'static str)> {
        match self.dash.panels.get(i).map(|p| p.kind) {
            Some(Kind::ColumnChart) => vec![("← →", "walk the columns; the edge shows every series at the one picked")],
            Some(Kind::DivergingBar) => vec![("↑ ↓", "walk the rows; the edge gives the exact signed value")],
            _ => vec![],
        }
    }

    // -----------------------------------------------------------------------
    // Column chart
    // -----------------------------------------------------------------------

    fn draw_columns(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix, hovered: Option<usize>) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let fmt = &p.fmt;
        let stack = p.chart.c2.as_ref().is_some_and(|c| c.stack);
        let shown = self.shown(i, m);
        let n = m.labels.len();
        let summary = self.column_summary(i, m, &shown);
        if r.height < 7 || r.width < 12 {
            return self.draw_short(f, i, r, &PanelData::Matrix(m.clone()), &summary);
        }
        let lh = if m.series.len() > 1 && r.height >= 8 { self.legend(f, i, r, m, false, 1) } else { 0 };
        let sh = 1;
        let body = Rect::new(r.x, r.y + lh, r.width, r.height.saturating_sub(lh + sh));
        let motion = self.chart_motion(i);
        let before = match motion {
            Motion::Settle(b, _) => Some(b),
            _ => None,
        };
        // Values as drawn this frame: settling from where they were.
        let now = |l: usize, s: usize| -> f64 {
            let v = m.get(l, s);
            motion.settle(prior(before, &m.labels[l], &m.series[s]), v)
        };
        let k = if stack { 1 } else { shown.len().max(1) };
        let tops: Vec<(f64, f64)> = (0..n)
            .map(|l| {
                let vals = shown.iter().map(|s| m.get(l, *s));
                if stack {
                    (0.0, vals.map(|v| v.max(0.0)).sum())
                } else {
                    vals.fold((0.0f64, 0.0f64), |(a, b), v| (a.min(v), b.max(v)))
                }
            })
            .collect();
        let hi = cm::nice_ceil(tops.iter().map(|t| t.1).fold(0.0, f64::max));
        let lo = {
            let low = tops.iter().map(|t| t.0).fold(0.0, f64::min);
            if low < 0.0 { -cm::nice_ceil(-low) } else { 0.0 }
        };
        let ticks = if lo < 0.0 { [hi, 0.0, lo] } else { [hi, hi / 2.0, 0.0] };
        let labels: Vec<String> = ticks.iter().map(|t| axis(*t, fmt)).collect();
        let yw = labels.iter().map(|l| width(l)).max().unwrap_or(1);
        // Plot rows, then a row of x labels.
        let g = Rect::new(body.x + yw + 1, body.y, body.width.saturating_sub(yw + 1), body.height - 1);
        let ph = usize::from(g.height);
        // Cells below zero: zero sits on a cell edge so both sides stay crisp.
        let below = if lo < 0.0 { ((-lo / (hi - lo)) * ph as f64).round().clamp(1.0, ph as f64 - 1.0) as usize } else { 0 };
        let above = ph - below;
        // The widest columns that let every label fit; the newest when none do.
        let k16 = k as u16;
        let gap = |cw: u16| if cw > 3 { 2 } else { 1 };
        let cw = (1..=6u16).rev().find(|cw| (n as u16).saturating_mul(k16 * cw + gap(*cw)) <= g.width + gap(*cw)).unwrap_or(1);
        let gw = k16 * cw + gap(cw);
        let view = usize::from((g.width + gap(cw)) / gw).clamp(1, n);
        self.visible.borrow_mut()[i] = view;
        // Columns that leave room to spare sit in the middle.
        let g = {
            let used = (view as u16 * gw).saturating_sub(gap(cw)).min(g.width);
            let pad = (g.width - used) / 2;
            Rect::new(g.x + pad, g.y, used, g.height)
        };
        let (sel, hov) = self.picks(i, hovered);
        let mut start = n - view;
        if let Some(s) = sel.filter(|s| *s < n) {
            start = start.min(s).max((s + 1).saturating_sub(view));
        }
        let buf = f.buffer_mut();
        for (t, l) in labels.iter().enumerate() {
            let y = match t {
                0 => g.y,
                1 if lo < 0.0 => g.y + above as u16,
                1 => g.y + g.height / 2,
                _ => g.bottom() - 1,
            };
            let y = if t == 1 && lo < 0.0 { y.saturating_sub(1).max(g.y) } else { y };
            put(buf, g.x - yw - 1, y, &format!("{l:>w$}", w = yw as usize), yw, self.st(pal.muted));
            put(buf, g.x - 1, y, "┤", 1, self.st(pal.line));
        }
        // The zero rule: the top edge of the first row under zero.
        if below > 0 {
            let y = g.y + above as u16;
            put(buf, g.x, y, &"▔".repeat(g.width as usize), g.width, self.st(pal.line));
        }
        let colors: Vec<Color> = shown.iter().map(|s| self.series_color(i, m, *s)).collect();
        let entering = motion.entering();
        // Changed values flash only when few changed at once.
        let changed = before.map_or(0, |_| {
            (0..n)
                .flat_map(|l| shown.iter().map(move |s| (l, *s)))
                .filter(|(l, s)| prior(before, &m.labels[*l], &m.series[*s]) != m.values[*l][*s])
                .count()
        });
        let few = grow::few_changed(changed, n * shown.len());
        let tone_last = self.tone(i, m.total_of(n - 1, &shown));
        for (slot, l) in (start..start + view).enumerate() {
            let x0 = g.x + slot as u16 * gw;
            let grow_k = grow::wave(entering, slot, view);
            let buf = f.buffer_mut();
            let mut base = 0.0;
            for (j, s) in shown.iter().enumerate() {
                let v = now(l, *s) * grow_k;
                let (from, to) = if stack { (base, base + v.max(0.0)) } else { (0.0, v) };
                base = to;
                let x = x0 + if stack { 0 } else { j as u16 * cw };
                let fill = FILLS[if m.series.len() > 1 { j % FILLS.len() } else { 0 }];
                let style = self.st(colors[j]);
                if to > 0.0 {
                    let e0 = (from / hi * (above * 8) as f64).round() as usize;
                    let e1 = ((to / hi * (above * 8) as f64).round() as usize).max(usize::from(m.get(l, *s) > 0.0 && grow_k >= 1.0));
                    let bottom = g.y + above as u16 - 1;
                    for row in (e0 / 8)..e1.div_ceil(8).min(above) {
                        let top = (e1 - row * 8).min(8);
                        let glyph = if top >= 8 { fill } else { VB[top] };
                        // A stacked part that starts inside this cell keeps the part below.
                        if row == e0 / 8 && e0 % 8 != 0 && top < 8 {
                            continue;
                        }
                        for dx in 0..cw {
                            put(buf, x + dx, bottom - row as u16, glyph, 1, style);
                        }
                    }
                } else if v < 0.0 && below > 0 {
                    let e = ((-v / -lo) * (below * 8) as f64).round().max(1.0) as usize;
                    for row in 0..e.div_ceil(8).min(below) {
                        let left = (e - row * 8).min(8);
                        let glyph = if left >= 8 { fill } else { hang(left) };
                        for dx in 0..cw {
                            put(buf, x + dx, g.y + above as u16 + row as u16, glyph, 1, style);
                        }
                    }
                }
            }
            // The value over its column, once the column has landed.
            let total = if stack { m.total_of(l, &shown) } else { f64::NAN };
            let group_w = usize::from(gw - gap(cw));
            let tops_here: Vec<(f64, String)> = if stack {
                vec![(total, axis(total, fmt))]
            } else {
                shown.iter().map(|s| (m.get(l, *s), axis(m.get(l, *s), fmt))).collect()
            };
            let text_w: usize = if stack || tops_here.len() == 1 { cells(&tops_here[0].1) } else { usize::MAX };
            if grow_k >= 1.0 && text_w <= group_w {
                let v = tops_here[0].0;
                let rows = if v >= 0.0 { ((v / hi) * above as f64).ceil() as usize } else { 0 };
                if rows < above {
                    let y = g.y + (above - rows - 1) as u16;
                    let was = if stack {
                        before.map(|b| match b {
                            PanelData::Matrix(bm) => bm
                                .labels
                                .iter()
                                .position(|x| *x == m.labels[l])
                                .map(|bl| axis(bm.total_of(bl, &shown.iter().filter_map(|s| bm.series.iter().position(|x| *x == m.series[*s])).collect::<Vec<_>>()), fmt)),
                            _ => None,
                        })
                    } else {
                        Some(prior(before, &m.labels[l], &m.series[shown[0]]).map(|b| axis(b, fmt)))
                    }
                    .flatten();
                    let mut style = self.st(pal.text);
                    if l == n - 1 && tone_last.is_some() {
                        let (c, _) = tone_last.unwrap_or((pal.text, ""));
                        style = self.st(c).add_modifier(self.alarm(i, Some(m.total_of(l, &shown)), None, self.tick()));
                    }
                    let spans = self.flash(i, was.as_deref().filter(|_| few), &tops_here[0].1, style);
                    let tw = text_w as u16;
                    let tx = x0 + (gw - 1).saturating_sub(tw) / 2;
                    let line = Line::from(spans);
                    f.buffer_mut().set_line(tx, y, &line, tw.min(g.right().saturating_sub(tx)));
                }
            }
            self.hit(Rect::new(x0, g.y, gw.min(g.right().saturating_sub(x0)), g.height + 1), Hit::Item(i, l));
        }
        // X labels, thinned so none is cut: every nth, the picked one always.
        let buf = f.buffer_mut();
        let lw = (start..start + view).map(|l| width(&m.labels[l])).max().unwrap_or(1);
        let stride = usize::from((lw + 1).div_ceil(gw)).max(1);
        let ly = g.bottom();
        let picked = hov.or(sel).filter(|p| (start..start + view).contains(p));
        for (slot, l) in (start..start + view).enumerate() {
            let from_end = start + view - 1 - l;
            if from_end % stride != 0 || picked.is_some_and(|p| p != l && p.abs_diff(l) < stride) {
                continue;
            }
            let x = g.x + slot as u16 * gw;
            let room = (stride as u16 * gw - 1).min(g.right().saturating_sub(x));
            put(buf, x, ly, &trunc(&m.labels[l], room as usize), room, self.st(pal.muted));
        }
        if let Some(l) = picked {
            let x = g.x + (l - start) as u16 * gw;
            let room = (lw + 1).min(g.right().saturating_sub(x));
            let label = trunc(&m.labels[l], room as usize);
            put(buf, x, ly, &format!("{label:<w$}", w = room as usize), room, self.label_style(l, sel, hov));
        }
        if sh > 0 {
            let y = r.bottom() - 1;
            let line = self.summary_line(i, &summary, r.width, tone_last.map(|t| t.0), m.total_of(n - 1, &shown));
            f.buffer_mut().set_line(r.x, y, &line, r.width);
        }
    }

    /// `12 columns · last Dec $48.2k · total $512k · max Nov $52.1k · min Feb $31.0k`.
    fn column_summary(&self, i: usize, m: &Matrix, shown: &[usize]) -> String {
        let fmt = &self.dash.panels[i].fmt;
        let n = |v: f64| fmt_num(v, fmt);
        let totals: Vec<f64> = (0..m.labels.len()).map(|l| m.total_of(l, shown)).collect();
        let (hi, lo) = extremes(&totals);
        let last = totals.len() - 1;
        let word = self.tone(i, totals[last]).map_or(String::new(), |t| format!(" {}", t.1));
        format!(
            "{} columns · last {} {}{word} · total {} · max {} {} · min {} {}",
            totals.len(),
            m.labels[last],
            n(totals[last]),
            n(totals.iter().sum()),
            m.labels[hi],
            n(totals[hi]),
            m.labels[lo],
            n(totals[lo]),
        )
    }

    /// A summary of " · " parts on one row, muted, whole parts only; the part
    /// with the latest value takes the alarm when it is past a line.
    fn summary_line(&self, i: usize, s: &str, w: u16, tone: Option<Color>, latest: f64) -> Line<'static> {
        let pal = &self.palette;
        let text = fit_parts(s, w);
        let mut spans = vec![];
        for (k, part) in text.split(" · ").enumerate() {
            if k > 0 {
                spans.push(Span::styled(" · ", self.st(pal.line)));
            }
            let style = match tone {
                Some(c) if part.starts_with("last ") => self.st(c).add_modifier(self.alarm(i, Some(latest), self.was_latest(i), self.tick())),
                _ if k == 0 => self.st(pal.text),
                _ => self.st(pal.muted),
            };
            spans.push(Span::styled(part.to_string(), style));
        }
        Line::from(spans)
    }

    /// The newest label's total before the last change, for the alarm.
    fn was_latest(&self, i: usize) -> Option<f64> {
        let (Some(PanelData::Matrix(b)), Ok(PanelData::Matrix(m))) = (&self.panels[i].before, &self.panels[i].data) else {
            return None;
        };
        let shown: Vec<usize> = self.shown(i, m).iter().filter_map(|s| b.series.iter().position(|x| *x == m.series[*s])).collect();
        b.labels.len().checked_sub(1).map(|l| b.total_of(l, &shown))
    }

    // -----------------------------------------------------------------------
    // Diverging bar
    // -----------------------------------------------------------------------

    fn draw_diverging(&self, f: &mut Frame, i: usize, r: Rect, pts: &[Point], hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let n = pts.len();
        let summary = diverging_summary(pts, fmt);
        if r.height < 3 || r.width < 24 {
            return self.draw_short(f, i, r, &PanelData::Series(pts.to_vec()), &summary);
        }
        let sh = u16::from(r.height >= 4);
        let view = usize::from(r.height - sh).min(n);
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(n - view);
        let (sel, hov) = self.picks(i, hovered);
        let motion = self.chart_motion(i);
        let before = match motion {
            Motion::Settle(b, _) => Some(b),
            _ => None,
        };
        let entering = motion.entering();
        let texts: Vec<String> = pts.iter().map(|p| format!("{} {}", updown(p.value).0, c2::signed(p.value, fmt))).collect();
        let vw = texts.iter().map(|t| width(t)).max().unwrap_or(1);
        let lw = pts.iter().map(|p| width(&p.label)).max().unwrap_or(3).clamp(3, (r.width / 4).max(3));
        // A column for `warn` or `bad` when any row is past a line, so values stay aligned.
        let ww = pts.iter().filter_map(|p| self.tone(i, p.value)).map(|t| width(t.1) + 1).max().unwrap_or(0);
        let bw = r.width.saturating_sub(lw + vw + ww + 2);
        let lo = pts.iter().map(|p| p.value).fold(0.0, f64::min);
        let hi = pts.iter().map(|p| p.value).fold(0.0, f64::max);
        let span = (hi - lo).max(f64::EPSILON);
        // The zero rule at the true zero; each side gets the cells left of or right of it.
        let z = if lo < 0.0 { ((-lo / span) * f64::from(bw)).round().clamp(1.0, f64::from(bw.saturating_sub(2))) as u16 } else { 0 };
        let (left, right) = (z, bw.saturating_sub(z + 1));
        let changed = before.map_or(0, |_| pts.iter().filter(|p| prior(before, &p.label, "") != Some(p.value)).count());
        let few = grow::few_changed(changed, n);
        let x0 = r.x + lw + 1;
        for (slot, k) in (offset..offset + view).enumerate() {
            let p = &pts[k];
            let y = r.y + slot as u16;
            let was = prior(before, &p.label, "");
            let v = motion.settle(was, p.value) * grow::wave(entering, slot, view);
            let buf = f.buffer_mut();
            put(buf, r.x, y, &format!("{:<w$}", trunc(&p.label, lw as usize), w = lw as usize), lw, self.label_style(k, sel, hov));
            put(buf, x0 + z, y, "│", 1, self.st(pal.line));
            let (glyph, role) = updown(v);
            let style = self.st(role.pick(pal));
            if v > 0.0 && hi > 0.0 {
                put(buf, x0 + z + 1, y, &super::charts::hbar(v / hi * f64::from(right)), right, style);
            } else if v < 0.0 && lo < 0.0 {
                let cells_f = (v / lo * f64::from(left)).min(f64::from(left));
                let full = cells_f.floor() as u16;
                let rem = ((cells_f - f64::from(full)) * 8.0).round() as usize;
                put(buf, x0 + z - full, y, &"█".repeat(full as usize), full, style);
                if rem > 0 && full < left {
                    put(buf, x0 + z - full - 1, y, lean(rem), 1, style);
                }
            }
            // The value on its own side of the panel, its glyph from the bar as drawn.
            let tone = self.tone(i, p.value);
            let mut vstyle = self.st(pal.text);
            if let Some((c, _)) = tone {
                vstyle = self.st(c).add_modifier(self.alarm(i, Some(p.value), was, self.tick()));
            }
            let num = c2::signed(p.value, fmt);
            let old = was.map(|w| c2::signed(w, fmt));
            let mut spans = vec![Span::styled(format!("{glyph} "), self.st(role.pick(pal)))];
            spans.extend(self.flash(i, old.as_deref().filter(|_| few), &num, vstyle));
            let line = Line::from(spans);
            let tw = line.width() as u16;
            let tx = r.right().saturating_sub(ww + tw);
            f.buffer_mut().set_line(tx, y, &line, tw);
            if let Some((c, word)) = tone {
                put(f.buffer_mut(), r.right() - ww + 1, y, word, ww, self.st(c).add_modifier(self.alarm(i, Some(p.value), was, self.tick())));
            }
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
        if sh > 0 && r.height as usize > view {
            let line = Line::from(Span::styled(fit_parts(&summary, r.width), self.st(pal.muted)));
            f.buffer_mut().set_line(r.x, r.bottom() - 1, &line, r.width);
        }
    }

    /// What a charts2 panel watches for crossings: (label, now, before).
    pub(super) fn charts2_watch(&self, i: usize) -> Vec<(String, Option<f64>, Option<f64>)> {
        let before = self.panels[i].before.as_ref();
        match &self.panels[i].data {
            Ok(PanelData::Series(pts)) if self.dash.panels[i].kind == Kind::DivergingBar => pts
                .iter()
                .map(|p| (format!("{} ", p.label), Some(p.value), prior(before, &p.label, "")))
                .collect(),
            Ok(PanelData::Matrix(m)) if self.dash.panels[i].kind == Kind::ColumnChart && !m.labels.is_empty() => {
                let shown = self.shown(i, m);
                let l = m.labels.len() - 1;
                vec![(format!("{} ", m.labels[l]), Some(m.total_of(l, &shown)), self.was_latest(i))]
            }
            _ => vec![],
        }
    }
}

/// `4 up · 2 down · best INITC +15.34% · worst HOOLI −4.3%`.
fn diverging_summary(pts: &[Point], fmt: &NumFmt) -> String {
    let up = pts.iter().filter(|x| x.value > 0.0).count();
    let down = pts.iter().filter(|x| x.value < 0.0).count();
    let flat = pts.len() - up - down;
    let mut parts = vec![format!("{up} up"), format!("{down} down")];
    if flat > 0 {
        parts.push(format!("{flat} flat"));
    }
    if let Some(b) = pts.iter().max_by(|a, b| a.value.total_cmp(&b.value)).filter(|b| b.value > 0.0) {
        parts.push(format!("best {} {}", b.label, c2::signed(b.value, fmt)));
    }
    if let Some(w) = pts.iter().min_by(|a, b| a.value.total_cmp(&b.value)).filter(|w| w.value < 0.0) {
        parts.push(format!("worst {} {}", w.label, c2::signed(w.value, fmt)));
    }
    parts.join(" · ")
}

/// Which way a change goes: its glyph and role.
#[derive(Clone, Copy)]
enum Role {
    Good,
    Bad,
    Muted,
}

impl Role {
    fn pick(self, pal: &crate::theme::Palette) -> Color {
        match self {
            Role::Good => pal.good,
            Role::Bad => pal.bad,
            Role::Muted => pal.muted,
        }
    }
}

fn updown(v: f64) -> (&'static str, Role) {
    if v > 0.0 {
        ("▲", Role::Good)
    } else if v < 0.0 {
        ("▼", Role::Bad)
    } else {
        ("=", Role::Muted)
    }
}

/// The panel's format with one decimal at most, for the one-line forms.
fn one_decimal(fmt: &NumFmt) -> NumFmt {
    match fmt.format {
        Format::Number | Format::Percent => NumFmt { format: Format::Compact, ..fmt.clone() },
        _ => fmt.clone(),
    }
}

/// The left part of a cell filled from the right: half resolution.
fn lean(eighths: usize) -> &'static str {
    match eighths {
        0 => " ",
        1..=2 => "▕",
        3..=5 => "▐",
        _ => "█",
    }
}

/// 1st, 2nd, 3rd, 4th, 11th, 21st.
fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// The places of the largest and smallest values (the first of equals).
fn extremes(v: &[f64]) -> (usize, usize) {
    let mut hi = 0;
    let mut lo = 0;
    for (k, x) in v.iter().enumerate() {
        if *x > v[hi] {
            hi = k;
        }
        if *x < v[lo] {
            lo = k;
        }
    }
    (hi, lo)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::dash::spec::Dashboard;
    use crate::dash::ui::Fetched;
    use crate::dash::ui::motion::Clock;
    use crate::theme::{Palette, Preset};
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::{Value, json};

    /// One panel on a source holding `data`, its first data at frame 100.
    pub(crate) fn one(panel: &str, data: Value) -> Dash {
        crate::views::FROZEN_NOW.with(|c| c.set(Some(1_796_500_000)));
        let spec = format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\n{panel}");
        let mut d = Dash::new(Dashboard::parse(&spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        d.clock.set(Clock { pinned: Some(100), ..Clock::default() });
        feed(&mut d, data);
        d
    }

    pub(crate) fn feed(d: &mut Dash, data: Value) {
        let result = json!({"content": [{"type": "text", "text": data.to_string()}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
    }

    pub(crate) fn at(d: &Dash, frame: u64) {
        d.clock.set(Clock { pinned: Some(frame), ..d.clock.get() });
    }

    /// The panel alone in a w×h box, as text; every background stays the
    /// terminal's own.
    pub(crate) fn draw(d: &Dash, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw_panel(f, 0, f.area())).unwrap();
        let buf = t.backend().buffer();
        assert!(buf.content().iter().all(|c| c.bg == Color::Reset), "a background was set");
        crate::dash::print_buffer(buf)
    }

    /// The gallery panel titled `title`, at rest on its data.
    pub(crate) fn gallery(title: &str) -> Dash {
        crate::dash::ui::motion::tests::load("gallery/gallery.toml", 100, &[title])
    }

    /// The drawing without its title row, where the ping shows.
    pub(crate) fn body(s: &str) -> String {
        s.lines().skip(1).collect::<Vec<_>>().join("\n")
    }

    /// Cells drawn with any of `glyphs`.
    pub(crate) fn count(s: &str, glyphs: &str) -> usize {
        s.chars().filter(|c| glyphs.contains(*c)).count()
    }

    const BLOCKS: &str = "▁▂▃▄▅▆▇█▓▒░▀▔";

    #[test]
    fn columns_draw_at_three_sizes_with_their_numbers_in_text() {
        let d = gallery("column_chart · revenue by month");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("$48.2k"), "{w}x{h}:\n{s}");
        }
        let big = draw(&d, 160, 20);
        for needle in ["$52.1k", "$31k", "Jan", "Dec", "max Nov $52.1k", "total $506.1k"] {
            assert!(big.contains(needle), "{needle}:\n{big}");
        }
        let mid = draw(&d, 60, 20);
        assert!(mid.contains("Jan") && mid.contains("$60k┤") && count(&mid, BLOCKS) > 40, "{mid}");
        // A stack: three textures, a legend, the total over each column when it fits.
        let st = draw(&gallery("column_chart · signups by plan, stacked"), 100, 16);
        assert!(st.contains("▓ pro") && st.contains("▒ team") && st.contains('▓') && st.contains('▒'), "{st}");
        // Short and one-row boxes: the one-line form, whole words.
        let one_row = draw(&d, 40, 3);
        assert!(one_row.contains("Dec $48.2k"), "{one_row}");
    }

    #[test]
    fn negative_columns_hang_from_a_zero_rule_and_odd_data_never_lies() {
        let spec = "kind = \"column_chart\"\nlabel = \"m[].k\"\nvalue = \"m[].v\"";
        let d = one(spec, json!({"m": [{"k": "a", "v": 5}, {"k": "b", "v": -3}, {"k": "c", "v": 2}]}));
        d.hold_still();
        let s = draw(&d, 40, 12);
        assert!(s.contains('▔') && s.contains("0┤") && s.contains("-3"), "{s}");
        // Empty, not numbers, huge and wide letters.
        let empty = one(spec, json!({"m": []}));
        assert!(draw(&empty, 40, 10).contains("nothing to show"));
        let bad = one(spec, json!({"m": [{"k": "a", "v": "inf"}]}));
        let s = draw(&bad, 40, 10);
        assert!(s.contains("✕") || s.contains('—'), "{s}");
        let huge = one(spec, json!({"m": [{"k": "東京", "v": 1e300}, {"k": "大阪", "v": 1}]}));
        huge.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            let s = draw(&huge, w, h);
            assert!(!s.contains("NaN") && !s.contains("inf"), "{s}");
        }
    }

    #[test]
    fn diverging_bars_grow_both_ways_from_a_true_zero_with_signed_values() {
        let d = gallery("diverging_bar · movers, change %");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("INITC") && s.contains("+15.34%"), "{w}x{h}:\n{s}");
        }
        let s = draw(&d, 60, 12);
        assert!(s.contains("▼ −4.3% warn") && s.contains("▲ +0.95%") && s.contains("4 up · 2 down"), "{s}");
        let rule: Vec<usize> = s.lines().filter(|l| l.contains('│') && (l.contains('▲') || l.contains('▼'))).map(|l| l.chars().skip(1).position(|c| c == '│').unwrap()).collect();
        assert!(rule.windows(2).all(|w| w[0] == w[1]), "one zero rule: {s}");
        // The one-line form keeps glyph, name and sign.
        assert!(draw(&d, 60, 3).contains("▲ INITC +15.3% · ▼ HOOLI −4.3%"), "{}", draw(&d, 60, 3));
        // Odd data: empty, zero, not a number, all negative, wide letters.
        let spec = "kind = \"diverging_bar\"\nlabel = \"m[].k\"\nvalue = \"m[].v\"";
        assert!(draw(&one(spec, json!({"m": []})), 40, 8).contains("nothing to show"));
        let s = draw(&one(spec, json!({"m": [{"k": "a", "v": 0}]})), 40, 8);
        assert!(s.contains("= 0") && s.contains("1 flat"), "{s}");
        let s = draw(&one(spec, json!({"m": [{"k": "a", "v": "x"}, {"k": "b", "v": 1}]})), 40, 8);
        assert!(!s.contains("NaN"), "{s}");
        let all_down = one(spec, json!({"m": [{"k": "東京", "v": -3}, {"k": "b", "v": -1e300}]}));
        all_down.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            let s = draw(&all_down, w, h);
            assert!(!s.contains("inf") && !s.contains('▲'), "{s}");
        }
    }

    #[test]
    fn a_bar_crossing_zero_shrinks_to_the_rule_and_flips_its_glyph_there() {
        let spec = "kind = \"diverging_bar\"\nlabel = \"m[].k\"\nvalue = \"m[].v\"\nsort = \"label\"";
        let rows = |a: f64| json!({"m": [{"k": "a", "v": a}, {"k": "b", "v": 6}, {"k": "c", "v": -6}, {"k": "d", "v": 3}, {"k": "e", "v": 2}]});
        let mut d = one(spec, rows(-4.0));
        at(&d, 1000);
        let rest = draw(&d, 40, 8);
        // In: bars grow out of the rule, lands on the rest frame.
        let filled: Vec<usize> = (100..=106).map(|f| { at(&d, f); count(&draw(&d, 40, 8), "█▏▎▍▌▋▊▉▕▐") }).collect();
        assert!(filled[0] < filled[6] && filled.windows(2).all(|w| w[0] <= w[1]), "{filled:?}");
        at(&d, 106);
        assert_eq!(draw(&d, 40, 8), rest);
        // Update across zero: the glyph follows the bar, the number is the new one.
        at(&d, 200);
        feed(&mut d, rows(4.0));
        let row_a = |d: &Dash| draw(d, 40, 8).lines().nth(1).unwrap().to_string();
        assert!(row_a(&d).contains("▼ +4"), "{}", row_a(&d));
        at(&d, 203);
        assert!(row_a(&d).contains("▲ +4"), "{}", row_a(&d));
        // Reduced motion: the rest frame at once.
        let still = one(spec, rows(-4.0));
        still.hold_still();
        assert_eq!(body(&draw(&still, 40, 8)), body(&rest));
    }

    #[test]
    fn columns_grow_in_from_the_baseline_and_settle_in_steps() {
        let spec = "kind = \"column_chart\"\nlabel = \"m[].k\"\nvalue = \"m[].v\"";
        let rows = |v: [f64; 4]| {
            let m: Vec<Value> = ["a", "b", "c", "d"].iter().zip(v).map(|(k, v)| json!({"k": k, "v": v})).collect();
            json!({ "m": m })
        };
        let mut d = one(spec, rows([4.0, 8.0, 6.0, 2.0]));
        let rest = {
            at(&d, 1000);
            draw(&d, 40, 14)
        };
        // Entrance: a little at first, more each frame, never back, then the rest frame.
        let filled: Vec<usize> = (100..=106)
            .map(|f| {
                at(&d, f);
                count(&draw(&d, 40, 14), BLOCKS)
            })
            .collect();
        assert!(filled[0] > 0 && filled[0] < filled[6], "{filled:?}");
        assert!(filled.windows(2).all(|w| w[0] <= w[1]), "one direction: {filled:?}");
        at(&d, 106);
        assert_eq!(draw(&d, 40, 14), rest, "the entrance lands on the rest frame");
        // An update: only the changed column moves, in steps, and lands.
        at(&d, 200);
        feed(&mut d, rows([4.0, 8.0, 6.0, 8.0]));
        at(&d, 1200);
        let after = draw(&d, 40, 14);
        let tall: Vec<usize> = (200..=203)
            .map(|f| {
                at(&d, f);
                count(&draw(&d, 40, 14), BLOCKS)
            })
            .collect();
        assert!(tall.windows(2).all(|w| w[0] <= w[1]) && tall[0] < tall[3], "{tall:?}");
        at(&d, 203);
        assert_eq!(body(&draw(&d, 40, 14)), body(&after));
        // Reduced motion: the rest frame at once.
        let mut still = one(spec, rows([4.0, 8.0, 6.0, 2.0]));
        still.hold_still();
        assert_eq!(draw(&still, 40, 14), rest);
        feed(&mut still, rows([4.0, 8.0, 6.0, 8.0]));
        assert_eq!(draw(&still, 40, 14), after);
    }
}
