//! Timeline: spans on one time axis. A row per span (indented by depth when
//! spans name their parents: a trace waterfall), or a row per lane.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::super::charts::{axis, put, trunc, width};
use super::super::{Dash, Hit};
use super::ladder;
use crate::dash::collab::{self, State};
use crate::dash::mapping::{NumFmt, fmt_num};
use crate::dash::plots::{Spans, secs_text};
use crate::motion::EIGHTHS_H as HB;

/// A span from cell `a` to cell `b` (fractions of a cell): a half block when
/// it starts mid cell, full blocks, then an eighth block for the end. A span
/// thinner than an eighth still shows as a sliver.
fn bar_cells(a: f64, b: f64) -> Vec<(u16, &'static str)> {
    let a = a.max(0.0);
    let b = b.max(a);
    if b - a < 0.125 {
        return vec![(a.floor() as u16, "▏")];
    }
    let mut out = vec![];
    let x = a.floor();
    let fa = a - x;
    let from = if fa >= 0.75 {
        x + 1.0
    } else if fa >= 0.25 {
        out.push((x as u16, "▐"));
        x + 1.0
    } else {
        x
    };
    let e = b.floor();
    let mut c = from;
    while c < e {
        out.push((c as u16, "█"));
        c += 1.0;
    }
    let eighths = ((b - e) * 8.0).round() as usize;
    if eighths > 0 && e >= from {
        out.push((e as u16, HB[eighths.min(8)]));
    }
    if out.is_empty() {
        out.push((a.floor() as u16, "▏"));
    }
    out
}

fn clock_text(t: f64, pattern: &str) -> String {
    jiff::Timestamp::from_second(t as i64)
        .map(|ts| ts.to_zoned_datetime(collab::local()).strftime(pattern).to_string())
        .unwrap_or_default()
}

/// Ticks over `lo..hi` that fit `cols` columns: clock times on round steps,
/// else numbers on 1-2-5 steps. At most one a column, and none once a step
/// is too small to move the time (far out on the number line).
fn ticks(lo: f64, hi: f64, clock: bool, cols: usize, fmt: &NumFmt) -> Vec<(f64, String)> {
    let along = |st: f64| {
        let first = (lo / st).ceil() * st;
        let n = if first + st > first { cols + 1 } else { 0 };
        (0..n).map(move |k| first + k as f64 * st).take_while(move |t| *t <= hi + st * 1e-9)
    };
    if clock {
        const STEPS: [f64; 20] = [
            1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0, 7200.0, 10800.0,
            21600.0, 43200.0, 86400.0, 172800.0, 604800.0,
        ];
        let st = STEPS
            .into_iter()
            .find(|st| {
                let lw = if *st < 60.0 { 8 } else if *st < 86400.0 { 5 } else { 6 };
                ((hi - lo) / st).floor() as usize * (lw + 3) <= cols
            })
            .unwrap_or(604800.0);
        let pattern = if st < 60.0 { "%H:%M:%S" } else if st < 86400.0 { "%H:%M" } else { "%-d %b" };
        along(st).map(|t| (t, clock_text(t, pattern))).collect()
    } else {
        let raw = (hi - lo).max(1e-9) / (cols / 8).max(2) as f64;
        let mag = 10f64.powf(raw.log10().floor());
        let st = [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag);
        along(st).map(|t| (t, axis(t, fmt))).collect()
    }
}

impl Dash {
    pub(super) fn draw_spans(&self, f: &mut Frame, i: usize, r: Rect, s: &Spans, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        if s.spans.is_empty() {
            return self.nothing(f, r);
        }
        let (sel, hov) = self.picks(i, hovered);
        let focused = i == self.focus;
        let lanes = !s.lanes.is_empty();
        // A row per lane, or per span.
        let rows: Vec<Vec<usize>> = if lanes {
            (0..s.lanes.len()).map(|l| (0..s.spans.len()).filter(|&k| s.spans[k].lane == Some(l)).collect()).collect()
        } else {
            (0..s.spans.len()).map(|k| vec![k]).collect()
        };
        let row_of = |k: usize| rows.iter().position(|m| m.contains(&k));
        let label = |row: usize| -> String {
            if lanes {
                s.lanes[row].clone()
            } else {
                let x = &s.spans[rows[row][0]];
                format!("{}{}", "  ".repeat(x.depth.min(8)), x.label)
            }
        };
        let head = r.height >= 3;
        let summary = r.height >= 6;
        let body = Rect::new(r.x, r.y + u16::from(head), r.width, r.height - u16::from(head) - u16::from(summary));
        let glyphs = !lanes && s.spans.iter().any(|x| x.state.is_some());
        let gw: u16 = if glyphs { 2 } else { 0 };
        let lw = (0..rows.len()).map(|k| width(&label(k))).max().unwrap_or(4).clamp(4, (r.width / 3).max(8));
        let dw = if lanes { 0 } else { s.spans.iter().map(|x| width(&s.length(x, fmt))).max().unwrap_or(0) };
        let fixed = gw + lw + 1 + if dw > 0 { dw + 1 } else { 0 };
        let cw = r.width.saturating_sub(fixed);
        let bars = cw >= 6;
        let cx = r.x + fixed;
        let (lo, hi) = s.range();
        let x_of = |t: f64| (t - lo) / (hi - lo) * f64::from(cw);
        // Rows scroll to keep the picked span in view.
        let view = body.height as usize;
        self.visible.borrow_mut()[i] = view.max(1);
        let picked_row = sel.or(hov).and_then(row_of);
        let mut offset = self.panels[i].offset.min(rows.len().saturating_sub(view));
        if let Some(pr) = picked_row {
            if pr < offset {
                offset = pr;
            } else if pr >= offset + view {
                offset = pr + 1 - view;
            }
        }
        // Focused or scrolled, rows follow the window; else a short box shows
        // the rows that fail or run, then the longest, in their own order.
        let window = (focused || self.panels[i].offset > 0).then_some(offset);
        let shown = super::rows_in_view(rows.len(), view, window, |row| {
            let need = rows[row].iter().map(|&k| super::attention(s.spans[k].state)).max().unwrap_or(0);
            let long = rows[row].iter().map(|&k| s.spans[k].end - s.spans[k].start).fold(0.0, f64::max);
            (need, long)
        });
        let line_spans = summary.then(|| self.spans_line(i, s, r.width as usize));
        let buf = f.buffer_mut();
        if head && bars {
            let mut free = cx;
            for (t, l) in ticks(lo, hi, s.clock, cw as usize, fmt) {
                let x = cx + x_of(t).round() as u16;
                if x >= free && x + width(&l) <= cx + cw {
                    put(buf, x, r.y, &l, width(&l), self.st(pal.muted));
                    free = x + width(&l) + 2;
                }
            }
        }
        for (pos, &row) in shown.iter().enumerate() {
            let members = &rows[row];
            let y = body.y + pos as u16;
            let first = &s.spans[members[0]];
            let mut ls = self.st(pal.text);
            if focused && sel.is_some_and(|k| members.contains(&k)) {
                ls = ls.add_modifier(Modifier::REVERSED);
                put(buf, r.x, y, &" ".repeat((gw + lw) as usize), gw + lw, ls);
            } else if hov.is_some_and(|k| members.contains(&k)) {
                ls = ls.add_modifier(Modifier::BOLD);
            }
            if let (true, Some(st)) = (glyphs, first.state) {
                let (g, c) = self.collab_glyph(st);
                put(buf, r.x, y, &g, 1, self.st(c));
            }
            put(buf, r.x + gw, y, &trunc(&label(row), lw as usize), lw, ls);
            if dw > 0 {
                let d = s.length(first, fmt);
                let st = self.st(if first.state == Some(State::Error) { pal.bad } else { pal.text });
                put(buf, r.x + gw + lw + 1 + dw - width(&d), y, &d, dw, st);
            }
            if !lanes {
                self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, members[0]));
            }
            if !bars {
                continue;
            }
            // How far the lane is already drawn, so a name never covers one.
            let mut used = 0u16;
            for (n, &k) in members.iter().enumerate() {
                let x = &s.spans[k];
                let failed = x.state == Some(State::Error);
                let mut st = self.st(if failed { pal.bad } else { color });
                if lanes && hov.or(sel.filter(|_| focused)) == Some(k) {
                    st = st.add_modifier(Modifier::REVERSED);
                }
                let cells = bar_cells(x_of(x.start), x_of(x.end));
                for (dx, g) in &cells {
                    if *dx < cw {
                        buf.set_string(cx + dx, y, *g, st);
                    }
                }
                if lanes {
                    let x0 = cells[0].0.min(cw - 1);
                    let x1 = (cells[cells.len() - 1].0 + 1).min(cw);
                    self.hit(Rect::new(cx + x0, y, (x1 - x0).max(1), 1), Hit::Item(i, k));
                    // The span's name after its bar where the lane is clear, else
                    // before it; either way the name is part of the span.
                    let name = format!("{}{}", if failed { "✕ " } else { "" }, x.label);
                    let nw = width(&name) + 1;
                    let room = members.get(n + 1).map_or(cw, |&m| x_of(s.spans[m].start).floor() as u16);
                    let ns = self.st(if failed { pal.bad } else { pal.muted });
                    if x1 + nw <= room {
                        put(buf, cx + x1 + 1, y, &name, nw - 1, ns);
                        self.hit(Rect::new(cx + x1, y, nw, 1), Hit::Item(i, k));
                        used = x1 + nw;
                    } else if x0 >= used + nw {
                        put(buf, cx + x0 - nw, y, &name, nw - 1, ns);
                        self.hit(Rect::new(cx + x0 - nw, y, nw, 1), Hit::Item(i, k));
                        used = x1;
                    } else {
                        used = x1;
                    }
                }
            }
        }
        // Entrance: the bars draw in left to right along the time axis.
        if bars {
            self.unveil(f, i, Rect::new(cx, body.y, cw, shown.len() as u16));
        }
        let buf = f.buffer_mut();
        // Now, on a clock axis that spans it.
        let now = crate::views::now() as f64;
        if bars && s.clock && now > lo && now < hi {
            let xn = cx + x_of(now) as u16;
            for y in body.y..body.y + shown.len() as u16 {
                super::super::charts::mark(buf, xn, y, "┊", self.st(pal.line));
            }
            if head && (xn..xn + 3).all(|x| x < r.right() && buf[(x, r.y)].symbol() == " ") {
                put(buf, xn, r.y, "now", 3, self.st(pal.accent));
            }
        }
        if let Some(spans) = line_spans {
            f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, r.bottom() - 1, r.width, 1));
        }
    }

    /// "12 spans · 840 ms · longest db.query 410 ms · ✕ 1 failed".
    pub(super) fn spans_line(&self, i: usize, s: &Spans, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let Some(slow) = s.spans.iter().max_by(|a, b| (a.end - a.start).total_cmp(&(b.end - b.start))) else {
            return vec![Span::styled("no spans", self.st(pal.muted))];
        };
        let (lo, hi) = s.range();
        let total = if s.clock { secs_text(hi - lo) } else { fmt_num(hi - lo, fmt) };
        let count = if s.lanes.is_empty() {
            format!("{} spans", s.spans.len())
        } else {
            format!("{} spans on {} lanes", s.spans.len(), s.lanes.len())
        };
        let sep = || Span::styled(" · ", self.st(pal.line));
        let head = vec![Span::styled(count.clone(), self.st(pal.text)), sep(), Span::styled(total, self.strong(i))];
        let longest = vec![
            Span::styled(" · longest ", self.st(pal.muted)),
            Span::styled(format!("{} {}", slow.label, s.length(slow, fmt)), self.st(pal.text)),
        ];
        let failed = s.spans.iter().filter(|x| x.state == Some(State::Error)).count();
        let err = if failed > 0 { vec![sep(), Span::styled(format!("✕ {failed} failed"), self.st(pal.bad))] } else { vec![] };
        ladder(
            vec![
                [head.clone(), longest, err.clone()].concat(),
                [head.clone(), err].concat(),
                head,
                vec![Span::styled(count, self.st(pal.text))],
            ],
            w,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyphs(a: f64, b: f64) -> String {
        bar_cells(a, b).iter().map(|c| c.1).collect()
    }

    #[test]
    fn bars_start_on_a_half_block_and_end_in_eighths() {
        assert_eq!(glyphs(0.0, 3.5), "███▌");
        assert_eq!(glyphs(1.5, 4.0), "▐██");
        assert_eq!(glyphs(2.0, 2.05), "▏", "a sliver for a sliver");
        assert_eq!(bar_cells(1.9, 4.0)[0].0, 2, "a start in the last quarter waits for the next cell");
    }

    #[test]
    fn ticks_land_on_round_clock_steps_and_fit() {
        let lo = 1_796_500_000.0; // 19:46:40 UTC
        let t = ticks(lo, lo + 3600.0, true, 60, &NumFmt::default());
        let labels: Vec<&str> = t.iter().map(|x| x.1.as_str()).collect();
        assert_eq!(labels, ["19:50", "20:00", "20:10", "20:20", "20:30", "20:40"]);
        let t = ticks(0.0, 120.0, false, 60, &NumFmt::default());
        assert_eq!(t.iter().map(|x| x.0).collect::<Vec<_>>(), [0.0, 20.0, 40.0, 60.0, 80.0, 100.0, 120.0]);
    }
}
