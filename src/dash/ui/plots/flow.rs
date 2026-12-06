//! Flow: a pipeline's steps in boxes, a column per layer, and what each step
//! needs as edges routed between the columns. An edge that skips layers runs
//! through them on a slot of its own. Too big for boxes, steps lose their
//! borders; too big for that, they become a list with what each needs.

use std::collections::HashMap;

use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::Paragraph,
};

use super::super::charts::{put, trunc, width};
use super::super::{Dash, Hit};
use super::ladder;
use crate::dash::plots::{Flow, Slot, secs_text};

const UP: u8 = 1;
const DOWN: u8 = 2;
const LEFT: u8 = 4;
const RIGHT: u8 = 8;
/// Columns between layers: the exit, two channels, the arrow.
const GAP: u16 = 4;
/// The widest a step's name gets.
const NAME: usize = 20;

/// Lines on a grid: each cell keeps the sides a line leaves it by, so where
/// edges meet the glyph shows it (┬ ├ ┼).
#[derive(Default)]
struct Lines {
    cells: HashMap<(u16, u16), (u8, bool)>,
}

impl Lines {
    fn set(&mut self, x: u16, y: u16, sides: u8, lit: bool) {
        let c = self.cells.entry((x, y)).or_default();
        c.0 |= sides;
        c.1 |= lit;
    }

    fn h(&mut self, x0: u16, x1: u16, y: u16, lit: bool) {
        let (a, b) = (x0.min(x1), x0.max(x1));
        for x in a..b {
            self.set(x, y, RIGHT, lit);
            self.set(x + 1, y, LEFT, lit);
        }
        if a == b {
            self.set(a, y, LEFT | RIGHT, lit);
        }
    }

    fn v(&mut self, x: u16, y0: u16, y1: u16, lit: bool) {
        let (a, b) = (y0.min(y1), y0.max(y1));
        for y in a..b {
            self.set(x, y, DOWN, lit);
            self.set(x, y + 1, UP, lit);
        }
    }

    fn glyph(sides: u8) -> &'static str {
        match sides {
            s if s == UP | DOWN => "│",
            s if s == DOWN | RIGHT => "╭",
            s if s == DOWN | LEFT => "╮",
            s if s == UP | RIGHT => "╰",
            s if s == UP | LEFT => "╯",
            s if s == LEFT | RIGHT | DOWN => "┬",
            s if s == LEFT | RIGHT | UP => "┴",
            s if s == UP | DOWN | RIGHT => "├",
            s if s == UP | DOWN | LEFT => "┤",
            s if s == UP | DOWN | LEFT | RIGHT => "┼",
            s if s & (UP | DOWN) != 0 && s & (LEFT | RIGHT) == 0 => "│",
            _ => "─",
        }
    }
}

/// Where everything goes: columns, slot rows, and the box shape.
struct Plan {
    tall: bool,
    /// Steps show their times.
    secs: bool,
    xs: Vec<u16>,
    ws: Vec<u16>,
    ys: Vec<Vec<u16>>,
}

impl Plan {
    fn box_h(&self) -> u16 {
        if self.tall { 3 } else { 1 }
    }

    /// The row an edge leaves or enters a slot by.
    fn mid(&self, l: usize, k: usize) -> u16 {
        self.ys[l][k] + self.box_h() / 2
    }
}

impl Dash {
    fn step_text(&self, fl: &Flow, k: usize, secs: bool) -> (String, String) {
        let n = &fl.nodes[k];
        let g = n.state.map_or(" ".to_string(), |s| self.collab_glyph(s).0);
        let secs = n.secs.filter(|_| secs).map(|s| format!(" {}", secs_text(s))).unwrap_or_default();
        (g, format!("{}{secs}", trunc(&n.label, NAME)))
    }

    /// Columns and rows for boxes (tall) or bare names (flat), if they fit.
    fn plan(&self, fl: &Flow, r: Rect, tall: bool, secs: bool, vgap: u16) -> Option<Plan> {
        let border = if tall { 2 } else { 0 };
        let ws: Vec<u16> = fl
            .layers
            .iter()
            .map(|slots| {
                slots
                    .iter()
                    .filter_map(|s| if let Slot::Node(k) = s { Some(2 + width(&self.step_text(fl, *k, secs).1) + border) } else { None })
                    .max()
                    .unwrap_or(1)
            })
            .collect();
        // Sizes in usize until they are known to fit the panel.
        let need_w = ws.iter().map(|&w| usize::from(w)).sum::<usize>() + usize::from(GAP) * ws.len().saturating_sub(1);
        let bh: u16 = if tall { 3 } else { 1 };
        let most = fl.layers.iter().map(Vec::len).max().unwrap_or(1);
        let need_h = most * usize::from(bh) + most.saturating_sub(1) * usize::from(vgap);
        if need_w > usize::from(r.width) || need_h > usize::from(r.height) {
            return None;
        }
        let need_w = need_w as u16;
        let x0 = r.x + (r.width - need_w) / 2;
        let xs = ws.iter().scan(x0, |x, w| { let at = *x; *x += w + GAP; Some(at) }).collect();
        let ys = fl
            .layers
            .iter()
            .map(|slots| {
                let n = slots.len() as u16;
                let h = n * bh + n.saturating_sub(1) * vgap;
                let top = r.y + (r.height - h) / 2;
                (0..n).map(|k| top + k * (bh + vgap)).collect()
            })
            .collect();
        Some(Plan { tall, secs, xs, ws, ys })
    }

    pub(super) fn draw_flow(&self, f: &mut Frame, i: usize, r: Rect, fl: &Flow, hovered: Option<usize>) {
        let pal = &self.palette;
        if fl.nodes.is_empty() {
            return self.nothing(f, r);
        }
        let summary = r.height >= 4;
        let area = Rect { height: r.height - u16::from(summary), ..r };
        let line_spans = summary.then(|| self.flow_line(i, fl, r.width as usize));
        // The plan, each slot's place in its layer and how far a bare name
        // reaches, made once for this data at this size.
        let geo = self.memo(i, r, || {
            // Times go before borders, borders before the spacing, and that
            // before the picture.
            let plan = [(true, true, 1), (true, false, 1), (false, true, 1), (false, false, 1), (false, true, 0), (false, false, 0)]
                .into_iter()
                .find_map(|(tall, secs, vgap)| self.plan(fl, area, tall, secs, vgap));
            let pos: Vec<HashMap<Slot, usize>> = fl.layers.iter().map(|ls| ls.iter().enumerate().map(|(k, s)| (*s, k)).collect()).collect();
            let names: Vec<u16> = match &plan {
                Some(p) if !p.tall => (0..fl.nodes.len()).map(|k| 2 + width(&self.step_text(fl, k, p.secs).1)).collect(),
                _ => vec![],
            };
            (plan, pos, names)
        });
        let (plan, slots, names) = (&geo.0, &geo.1, &geo.2);
        let Some(plan) = plan else {
            self.draw_step_list(f, i, area, fl, hovered);
            if let Some(spans) = line_spans {
                f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, r.bottom() - 1, r.width, 1));
            }
            return;
        };
        let (sel, hov) = self.picks(i, hovered);
        let focused = i == self.focus;
        let picked = sel.filter(|_| focused).or(hov);
        let pos = |slot: Slot, l: usize| slots[l].get(&slot).copied().unwrap_or(0);
        // Edges, layer gap by layer gap; the picked step's edges are lit.
        let mut lines = Lines::default();
        let mut arrows = vec![];
        for (k, n) in fl.nodes.iter().enumerate() {
            for &p in &n.needs {
                let lit = picked == Some(k) || picked == Some(p);
                let mut from = (Slot::Node(p), fl.nodes[p].layer);
                for l in fl.nodes[p].layer + 1..=n.layer {
                    let to = if l == n.layer { Slot::Node(k) } else { Slot::Pass(p, k) };
                    let (la, lb) = (from.1, l);
                    let ya = plan.mid(la, pos(from.0, la));
                    let yb = plan.mid(lb, pos(to, lb));
                    let exit = plan.xs[la] + plan.ws[la];
                    // A bare name shorter than its column reaches the exit by line.
                    if let (false, Slot::Node(q)) = (plan.tall, from.0) {
                        let end = plan.xs[la] + names[q];
                        if end < exit {
                            lines.h(end, exit, ya, lit);
                        }
                    }
                    let entry = plan.xs[lb] - 1;
                    // Two channels: a step's edges share one, its neighbour's the other.
                    let ch = exit + 1 + (pos(from.0, la) % 2) as u16;
                    if ya == yb {
                        lines.h(exit, entry, ya, lit);
                    } else {
                        lines.h(exit, ch, ya, lit);
                        lines.v(ch, ya, yb, lit);
                        lines.h(ch, entry, yb, lit);
                    }
                    if let Slot::Pass(..) = to {
                        lines.h(entry, plan.xs[lb] + plan.ws[lb], yb, lit);
                    } else {
                        arrows.push((entry, yb, lit));
                    }
                    from = (to, l);
                }
            }
        }
        let buf = f.buffer_mut();
        for (&(x, y), &(sides, lit)) in &lines.cells {
            put(buf, x, y, Lines::glyph(sides), 1, self.st(if lit { pal.accent } else { pal.line }));
        }
        for (x, y, lit) in arrows {
            put(buf, x, y, "▸", 1, self.st(if lit { pal.accent } else { pal.line }));
        }
        // Steps on top.
        for (l, slots) in fl.layers.iter().enumerate() {
            for (s, slot) in slots.iter().enumerate() {
                let Slot::Node(k) = *slot else { continue };
                let (x, y, w) = (plan.xs[l], plan.ys[l][s], plan.ws[l]);
                let (g, text) = self.step_text(fl, k, plan.secs);
                let gc = fl.nodes[k].state.map_or(pal.muted, |st| self.collab_glyph(st).1);
                let mut ts = self.st(pal.text);
                let mut bs = self.st(pal.line);
                if picked == Some(k) {
                    bs = self.st(pal.accent);
                    ts = ts.add_modifier(if sel.is_some() && focused { Modifier::REVERSED } else { Modifier::BOLD });
                }
                let (tx, ty) = if plan.tall {
                    let inner = (w - 2) as usize;
                    put(buf, x, y, &format!("╭{}╮", "─".repeat(inner)), w, bs);
                    put(buf, x, y + 1, "│", 1, bs);
                    put(buf, x + w - 1, y + 1, "│", 1, bs);
                    put(buf, x, y + 2, &format!("╰{}╯", "─".repeat(inner)), w, bs);
                    (x + 1, y + 1)
                } else {
                    (x, y)
                };
                let tw = if plan.tall { w - 2 } else { 2 + width(&text) };
                put(buf, tx, ty, &" ".repeat(tw as usize), tw, ts);
                put(buf, tx, ty, &g, 1, self.st(gc));
                put(buf, tx + 2, ty, &text, tw.saturating_sub(2), ts);
                self.hit(Rect::new(x, y, w, plan.box_h()), Hit::Item(i, k));
            }
        }
        // Entrance: the pipeline draws in left to right, a layer at a time.
        self.unveil(f, i, area);
        if let Some(spans) = line_spans {
            f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, r.bottom() - 1, r.width, 1));
        }
    }

    /// The flow as a list in layer order: each step, then what it needs.
    fn draw_step_list(&self, f: &mut Frame, i: usize, r: Rect, fl: &Flow, hovered: Option<usize>) {
        let pal = &self.palette;
        let (sel, hov) = self.picks(i, hovered);
        let focused = i == self.focus;
        let view = r.height as usize;
        self.visible.borrow_mut()[i] = view.max(1);
        // Focused, the list follows the selection; else it shows what fails
        // or runs, then the slowest.
        let offset = (focused && sel.is_some()).then(|| sel.unwrap_or(0).saturating_sub(view.saturating_sub(1)));
        let shown = super::rows_in_view(fl.nodes.len(), view, offset, |k| (super::attention(fl.nodes[k].state), fl.nodes[k].secs.unwrap_or(0.0)));
        let buf = f.buffer_mut();
        for (row, &k) in shown.iter().enumerate() {
            let n = &fl.nodes[k];
            let y = r.y + row as u16;
            let (g, text) = self.step_text(fl, k, true);
            let gc = n.state.map_or(pal.muted, |st| self.collab_glyph(st).1);
            let mut ts = self.st(pal.text);
            if focused && sel == Some(k) {
                ts = ts.add_modifier(Modifier::REVERSED);
                put(buf, r.x, y, &" ".repeat(r.width as usize), r.width, ts);
            } else if hov == Some(k) {
                ts = ts.add_modifier(Modifier::BOLD);
            }
            put(buf, r.x, y, &g, 1, self.st(gc));
            put(buf, r.x + 2, y, &text, r.width.saturating_sub(2), ts);
            if !n.needs.is_empty() {
                let after = format!(" ← {}", n.needs.iter().map(|&p| fl.nodes[p].label.as_str()).collect::<Vec<_>>().join(", "));
                let x = r.x + 2 + width(&text);
                put(buf, x, y, &after, r.right().saturating_sub(x), self.st(pal.muted));
            }
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
    }

    /// "✕ 1 error · ◐ 1 working · ● 5 done · longest build → test → deploy 7m 40s".
    pub(super) fn flow_line(&self, i: usize, fl: &Flow, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let _ = i;
        let states = self.state_spans(fl.nodes.iter().map(|n| n.state));
        let count = vec![Span::styled(format!("{} steps", fl.nodes.len()), self.st(pal.text))];
        let names: Vec<&str> = fl.longest.iter().map(|&k| fl.nodes[k].label.as_str()).collect();
        let total: f64 = fl.longest.iter().filter_map(|&k| fl.nodes[k].secs).sum();
        let longest = (fl.longest.len() > 1).then(|| {
            let t = if total > 0.0 { format!(" {}", secs_text(total)) } else { String::new() };
            vec![Span::styled(" · longest ", self.st(pal.muted)), Span::styled(format!("{}{t}", names.join(" → ")), self.st(pal.text))]
        });
        let head = if states.is_empty() { count.clone() } else { states };
        // Then every state as a glyph and its number, the worst named while
        // it fits: "✕ 1 error  ◐ 1  ✓ 6", "✕ 1  ◐ 1  ✓ 6".
        let counts = crate::dash::plots::state_counts(fl.nodes.iter().map(|n| n.state));
        let glyphs = |named: bool| -> Vec<Span<'static>> {
            let mut out = vec![];
            for (k, (s, n)) in counts.iter().enumerate() {
                let (g, c) = self.collab_glyph(*s);
                out.push(Span::styled(format!("{}{g} ", if k > 0 { "  " } else { "" }), self.st(c)));
                let words = if named && k == 0 { format!("{n} {}", s.word()) } else { n.to_string() };
                out.push(Span::styled(words, self.st(pal.text)));
            }
            out
        };
        let mut forms = vec![[head.clone(), longest.unwrap_or_default()].concat(), head.clone()];
        if counts.len() > 1 {
            forms.extend([glyphs(true), glyphs(false)]);
        }
        // Fewer states, worst kept, then the count. A state is a glyph and its
        // words, after a separator from the second on: k states, 3k - 1 spans.
        let groups = (head.len() + 1) / 3;
        for keep in (1..groups).rev() {
            let mut f = head[..keep * 3 - 1].to_vec();
            f.push(Span::styled(" · ", self.st(pal.line)));
            f.extend(count.clone());
            forms.push(f);
        }
        forms.push(count);
        ladder(forms, w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meeting_lines_join_with_the_right_glyph() {
        let mut l = Lines::default();
        l.h(0, 4, 2, false); // ─────
        l.v(2, 0, 2, false); // down into the middle
        l.v(4, 2, 4, false); // and on down at the end
        let g = |x, y| Lines::glyph(l.cells[&(x, y)].0);
        assert_eq!([g(0, 2), g(2, 2), g(4, 2), g(2, 0), g(4, 4)], ["─", "┴", "╮", "│", "│"]);
    }
}
