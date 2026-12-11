//! Radar: one spoke per axis from a centre, a muted grid (polygons,
//! circles or none), and each series as a braille polygon with a mark at
//! every vertex (`● ▲ ◆ ■`). Each axis names itself at its spoke's end; a
//! wide box adds a table of every value. Too small, it lists the axes.

use super::*;
use crate::dash::spec::Max;
use std::f64::consts::TAU;

/// `th`'s sine and cosine snapped to a 2^-30 grid. Each system's libm may
/// differ in the last bit, which flips a dot that lands on a half; snapped,
/// every system draws the same web.
fn sin_cos(th: f64) -> (f64, f64) {
    let snap = |v: f64| (v * 1_073_741_824.0).round() / 1_073_741_824.0;
    let (s, c) = th.sin_cos();
    (snap(s), snap(c))
}

/// The outer ring's value: `max` when it is a number, else a round number
/// over the largest value.
fn outer(p: &crate::dash::spec::Panel, m: &Matrix) -> f64 {
    match &p.max {
        Some(Max::Number(n)) if *n > 0.0 => *n,
        _ => cm::nice_ceil(m.values.iter().flatten().flatten().fold(0.0, |a: f64, b| a.max(*b))).max(f64::EPSILON),
    }
}

/// A series' best and worst axes: `best quality 9 · worst cost 3`.
fn best_worst(m: &Matrix, s: usize, fmt: &NumFmt) -> Option<String> {
    let vals: Vec<(usize, f64)> = (0..m.labels.len()).filter_map(|a| m.values[a][s].map(|v| (a, v))).collect();
    let hi = vals.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let lo = vals.iter().min_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(format!("best {} {} · worst {} {}", m.labels[hi.0], fmt_num(hi.1, fmt), m.labels[lo.0], fmt_num(lo.1, fmt)))
}

/// `best quality 9 · worst cost 3 · 6 axes`, per series when there are several.
pub(super) fn radar_summary(m: &Matrix, shown: &[usize], fmt: &NumFmt) -> String {
    let mut parts = vec![];
    for &s in shown {
        if let Some(bw) = best_worst(m, s, fmt) {
            parts.push(if shown.len() > 1 { format!("{} {bw}", m.series[s]) } else { bw });
        }
    }
    parts.push(format!("{} axes", m.labels.len()));
    parts.join(" · ")
}

impl Dash {
    pub(super) fn radar_line(&self, i: usize, m: &Matrix, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let shown = self.shown(i, m);
        let summary = radar_summary(m, &shown, fmt);
        let first = shown.first().and_then(|s| best_worst(m, *s, fmt)).unwrap_or_default();
        let axes = format!("{} axes", m.labels.len());
        let text = [summary, first, axes].into_iter().find(|t| width(t) as usize <= w).unwrap_or_else(|| format!("{} axes", m.labels.len()));
        vec![Span::styled(text, self.st(pal.text))]
    }

    pub(super) fn draw_radar(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix, hovered: Option<usize>) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let fmt = &p.fmt;
        let grid = p.chart.c2.as_ref().map_or(c2::Grid::Polygon, |c| c.grid);
        let n = m.labels.len();
        let shown = self.shown(i, m);
        let summary = radar_summary(m, &shown, fmt);
        if r.height < 4 || r.width < 20 {
            return self.draw_short(f, i, r, &PanelData::Matrix(m.clone()), &summary);
        }
        let motion = self.chart_motion(i);
        let before = match motion {
            Motion::Settle(b, _) => Some(b),
            _ => None,
        };
        let top = outer(p, m);
        let (sel, hov) = self.picks(i, hovered);
        let picked = hov.or(sel).filter(|a| *a < n);
        let mark = |k: usize| LINE_MARKS[k % LINE_MARKS.len()];
        // A table of every value from 60 columns: an axis a row, a series a column.
        let cols: Vec<u16> = shown.iter().map(|s| (width(&m.series[*s]) + 2).max(m.values.iter().filter_map(|row| row[*s]).map(|v| width(&fmt_num(v, fmt))).max().unwrap_or(1)) + 2).collect();
        let aw = m.labels.iter().map(|l| width(l)).max().unwrap_or(0).min(14);
        let table_w = aw + cols.iter().sum::<u16>() + 2;
        // Axis names at the spokes' ends, with the value when one series shows.
        let one = shown.len() == 1;
        let names: Vec<String> = (0..n)
            .map(|a| match (one, shown.first().and_then(|s| m.values[a][*s])) {
                (true, Some(v)) => format!("{} {}", m.labels[a], fmt_num(v, fmt)),
                _ => m.labels[a].clone(),
            })
            .collect();
        let lw = names.iter().map(|t| width(t)).max().unwrap_or(0).min(14);
        // The table only beside a web of at least three rows.
        let table = r.width >= 60 && usize::from(r.height) > n && r.width >= table_w + 2 * lw + 8;
        let sh = u16::from(r.height >= 6);
        // Several series and no table: a legend row on top.
        let lg = u16::from(!table && shown.len() > 1 && r.height >= 8);
        let body = Rect::new(r.x, r.y + lg, r.width - if table { table_w } else { 0 }, r.height - sh - lg);
        let rows = body.height.saturating_sub(2).min(body.width.saturating_sub(2 * lw + 2) / 2);
        if rows < 3 || n < 3 {
            return self.draw_captions(f, i, r, &PanelData::Matrix(m.clone()), hovered);
        }
        let web = Rect::new(body.x + (body.width - rows * 2) / 2, body.y + 1 + (body.height - 2 - rows) / 2, rows * 2, rows);
        let d = f64::from(rows) * 4.0;
        let (cx, cy, rad) = (d / 2.0, d / 2.0, d / 2.0 - 1.0);
        let at = |a: usize, frac: f64| {
            let th = a as f64 / n as f64 * TAU;
            let (sin, cos) = sin_cos(th);
            ((cx + rad * frac * sin).round() as i64, (cy - rad * frac * cos).round() as i64)
        };
        // The grid, muted and dotted so the shapes read over it: spokes, and
        // rings at a third, two thirds and the outside.
        let mut lines = Dots::new(web);
        let dotted = |dots: &mut Dots, (x0, y0): (i64, i64), (x1, y1): (i64, i64)| {
            let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
            for k in (0..=steps).step_by(2) {
                let t = k as f64 / steps as f64;
                dots.set(x0 + ((x1 - x0) as f64 * t).round() as i64, y0 + ((y1 - y0) as f64 * t).round() as i64);
            }
        };
        for a in 0..n {
            dotted(&mut lines, at(a, 0.0), at(a, 1.0));
        }
        for level in [1.0 / 3.0, 2.0 / 3.0, 1.0] {
            match grid {
                c2::Grid::Polygon => {
                    for a in 0..n {
                        dotted(&mut lines, at(a, level), at((a + 1) % n, level));
                    }
                }
                c2::Grid::Circle => {
                    let steps = (rad * level * TAU / 2.0).ceil() as usize;
                    for k in 0..steps {
                        let th = k as f64 / steps as f64 * TAU;
                        let (sin, cos) = sin_cos(th);
                        lines.set((cx + rad * level * sin).round() as i64, (cy - rad * level * cos).round() as i64);
                    }
                }
                c2::Grid::None => {}
            }
        }
        // In: the grid stands from the first frame; the shapes grow from the centre.
        let grow_out = grow::stage(motion.entering(), 0.2, 1.0);
        let shapes: Vec<(usize, Dots, Vec<(i64, i64)>)> = shown
            .iter()
            .map(|&s| {
                let pts: Vec<(i64, i64)> = (0..n)
                    .map(|a| {
                        let v = m.values[a][s].map_or(0.0, |v| motion.settle(prior(before, &m.labels[a], &m.series[s]), v));
                        at(a, (v / top).clamp(0.0, 1.0) * grow_out)
                    })
                    .collect();
                let mut dots = Dots::new(web);
                for a in 0..n {
                    dots.line(pts[a], pts[(a + 1) % n]);
                }
                (s, dots, pts)
            })
            .collect();
        let colour = |s: usize| self.series_color(i, m, s);
        let buf = f.buffer_mut();
        for cell in 0..usize::from(web.width) * usize::from(web.height) {
            let owner = shapes.iter().rev().find(|(_, d, _)| d.bits[cell] != 0);
            let bits = shapes.iter().fold(lines.bits[cell], |b, (_, d, _)| b | d.bits[cell]);
            if bits == 0 {
                continue;
            }
            let style = match owner {
                Some((s, _, _)) => self.st(colour(*s)),
                None => self.st(pal.line),
            };
            let (x, y) = ((cell % usize::from(web.width)) as u16, (cell / usize::from(web.width)) as u16);
            let c = char::from_u32(0x2800 + u32::from(bits)).unwrap_or(' ');
            put(buf, web.x + x, web.y + y, &c.to_string(), 1, style);
        }
        // Marks at the vertices, once the shapes have grown.
        if grow_out >= 1.0 {
            for (k, (s, _, pts)) in shapes.iter().enumerate() {
                for &(x, y) in pts {
                    let (px, py) = (web.x + (x.max(0) / 2) as u16, web.y + (y.max(0) / 4) as u16);
                    if px < web.right() && py < web.bottom() {
                        put(buf, px, py, mark(k), 1, self.st(colour(*s)));
                    }
                }
            }
        }
        // Names at the spokes' ends, outside the web.
        for a in 0..n {
            let th = a as f64 / n as f64 * TAU;
            let (sin, cos) = sin_cos(th);
            let (sx, sy) = (sin, -cos);
            let px = f64::from(web.x) + (cx + (rad + 2.0) * sx) / 2.0;
            let py = (f64::from(web.y) + (cy + (rad + 3.0) * sy) / 4.0).floor().clamp(f64::from(body.y), f64::from(body.bottom() - 1)) as u16;
            let t = trunc(&names[a], lw as usize);
            let tw = width(&t);
            let x = if sx > 0.3 {
                px.ceil() as u16
            } else if sx < -0.3 {
                (px.floor() as u16).saturating_sub(tw)
            } else {
                (px.round() as u16).saturating_sub(tw / 2)
            };
            let x = x.clamp(body.x, body.right().saturating_sub(tw));
            put(buf, x, py, &t, tw, self.label_style(a, sel, hov));
            self.hit(Rect::new(x, py, tw, 1), Hit::Item(i, a));
        }
        // Hovering inside the web picks the nearest spoke.
        for y in 0..web.height {
            for x in 0..web.width {
                let (dx, dy) = (f64::from(x) * 2.0 + 1.0 - cx, f64::from(y) * 4.0 + 2.0 - cy);
                let a = ((dx.atan2(-dy) / TAU).rem_euclid(1.0) * n as f64).round() as usize % n;
                self.hit(Rect::new(web.x + x, web.y + y, 1, 1), Hit::Item(i, a));
            }
        }
        if table {
            let tx = r.right() - table_w + 2;
            let ty = r.y + (body.height.saturating_sub(n as u16 + 1)) / 2;
            let mut x = tx + aw;
            for (k, &s) in shown.iter().enumerate() {
                let head = format!("{} {}", mark(k), m.series[s]);
                put(buf, x + cols[k] - width(&head).min(cols[k]), ty, &head, cols[k], self.st(colour(s)));
                x += cols[k];
            }
            for a in 0..n {
                let y = ty + 1 + a as u16;
                put(buf, tx, y, &trunc(&m.labels[a], aw as usize), aw, self.label_style(a, sel, hov));
                let mut x = tx + aw;
                for (k, &s) in shown.iter().enumerate() {
                    let v = m.values[a][s].map_or("—".into(), |v| fmt_num(v, fmt));
                    let style = if picked == Some(a) { self.st(pal.text).add_modifier(Modifier::BOLD) } else { self.st(pal.text) };
                    put(buf, x + cols[k] - width(&v), y, &v, width(&v), style);
                    x += cols[k];
                }
                self.hit(Rect::new(tx, y, table_w - 2, 1), Hit::Item(i, a));
            }
        } else if lg > 0 {
            // A legend in the top row: each series' mark and name.
            let mut spans = vec![];
            for (k, &s) in shown.iter().enumerate() {
                spans.push(Span::styled(format!("{} {}  ", mark(k), m.series[s]), self.st(colour(s))));
            }
            put_line(f.buffer_mut(), r.x, r.y, &Line::from(fit_spans(spans, r.width)), r.width);
        }
        if sh > 0 {
            let line = Line::from(Span::styled(fit_parts(&summary, r.width), self.st(pal.muted)));
            put_line(f.buffer_mut(), r.x, r.bottom() - 1, &line, r.width);
        }
    }
}
