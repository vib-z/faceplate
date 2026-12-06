//! Beam: sources in a column on the left, a hub box in the middle and
//! sinks on the right, joined by rounded box-drawing edges with each
//! edge's rate on it. A failing edge is dashed (`╌`) and its node says
//! `✕`. Too small for the drawing, it is a list of edges.
//!
//! Motion: on the way in the nodes and the hub draw, then the edges trace
//! from the sources to the hub and on to the sinks. An edge whose count
//! rose carries one pulse, `•` with a two-cell trail, in five steps, and
//! its rate flashes. An edge that starts failing sends one pulse back
//! from the hub in the bad colour and posts a toast.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
};

use super::super::charts::{put, trunc, width};
use super::super::motion::moves;
use super::super::{Dash, Hit};
use super::ladder;
use crate::dash::motion2::{Beam, Data, Edge, short_rate};

const PULSE: u64 = 5;
/// The most cells a node's name takes.
const NAME: usize = 14;

/// One cell of an edge, in its side's frame: x counts in from the panel's
/// outer edge on that side, so every edge runs from its node to the hub.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Run {
    H,
    V,
    /// Turning down toward the hub (`╮`), and arriving from above (`╰`).
    DownTurn,
    DownLand,
    /// Turning up (`╯`), and arriving from below (`╭`).
    UpTurn,
    UpLand,
    /// Where it meets the hub's border.
    Port,
}

impl Run {
    fn glyph(self, right: bool, dashed: bool) -> &'static str {
        match (self, right) {
            (Run::H, _) => if dashed { "╌" } else { "─" },
            (Run::V, _) => if dashed { "╎" } else { "│" },
            (Run::DownTurn, false) | (Run::UpLand, true) => "╮",
            (Run::DownLand, false) | (Run::UpTurn, true) => "╰",
            (Run::UpTurn, false) | (Run::DownLand, true) => "╯",
            (Run::UpLand, false) | (Run::DownTurn, true) => "╭",
            (Run::Port, false) => "┤",
            (Run::Port, true) => "├",
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Elbows made on this thread, to prove a redraw makes none.
    static ELBOWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// An edge's cells from its node at (`sx`, `sy`) to its port at (`ex`,
/// `ey`), turning at column `bx` when the rows differ.
fn elbow(sx: i32, sy: i32, ex: i32, ey: i32, bx: i32) -> Vec<(i32, i32, Run)> {
    #[cfg(test)]
    ELBOWS.with(|c| c.set(c.get() + 1));
    let mut out = vec![];
    if sy == ey {
        out.extend((sx..ex).map(|x| (x, sy, Run::H)));
    } else {
        let down = sy < ey;
        out.extend((sx..bx).map(|x| (x, sy, Run::H)));
        out.push((bx, sy, if down { Run::DownTurn } else { Run::UpTurn }));
        let (a, b) = if down { (sy + 1, ey) } else { (ey + 1, sy) };
        let mut v: Vec<_> = (a..b).map(|y| (bx, y, Run::V)).collect();
        if !down {
            v.reverse();
        }
        out.extend(v);
        out.push((bx, ey, if down { Run::DownLand } else { Run::UpLand }));
        out.extend((bx + 1..ex).map(|x| (x, ey, Run::H)));
    }
    out.push((ex, ey, Run::Port));
    out
}

/// Turning columns for the edges of one side, nodes at rows `ys` and
/// ports at rows `ps`, starting at `sx`, the hub's border at `ex`: the
/// outermost edge turns nearest the hub so none cross. None when they do
/// not fit.
fn bends(ys: &[i32], ps: &[i32], sx: &[i32], ex: i32) -> Option<Vec<i32>> {
    let n = ys.len();
    for step in [2, 1] {
        let mut bx = vec![ex; n];
        let down: Vec<usize> = (0..n).filter(|&k| ys[k] < ps[k]).collect();
        let up: Vec<usize> = (0..n).rev().filter(|&k| ys[k] > ps[k]).collect();
        for list in [down, up] {
            for (j, &k) in list.iter().enumerate() {
                bx[k] = ex - step * (j as i32 + 1);
            }
        }
        if (0..n).all(|k| if ys[k] == ps[k] { sx[k] < ex } else { bx[k] > sx[k] }) {
            return Some(bx);
        }
    }
    None
}

/// Rows for `n` things spread down `h` rows from `top`.
fn spread(n: usize, top: i32, h: i32) -> Vec<i32> {
    (0..n as i32).map(|k| top + (2 * k + 1) * h / (2 * n as i32)).collect()
}

/// Where everything goes in a box: the hub's box, and per edge its side,
/// its node's text and spot, and its cells in screen space from node to
/// hub.
struct Layout {
    hub: Rect,
    edges: Vec<Placed>,
}

struct Placed {
    right: bool,
    node: Rect,
    cells: Vec<(u16, u16, Run)>,
    /// The first and last cell of the run beside the node, for the rate.
    run: (usize, usize),
}

fn layout(r: Rect, b: &Beam) -> Option<Layout> {
    let names: Vec<String> = b.edges.iter().map(|e| trunc(&e.name, NAME)).collect();
    let side = |out: bool| -> Vec<usize> { (0..b.edges.len()).filter(|&k| b.edges[k].out == out).collect() };
    let (ins, outs) = (side(false), side(true));
    let most = ins.len().max(outs.len());
    let (w, h) = (r.width as i32, r.height as i32);
    if most == 0 || h < most as i32 + 2 || h < 3 {
        return None;
    }
    let text_w = |k: usize| width(&names[k]) as i32 + 2;
    let lw = ins.iter().map(|&k| text_w(k)).max().unwrap_or(0);
    let rw = outs.iter().map(|&k| text_w(k)).max().unwrap_or(0);
    let label = trunc(&b.hub, 16);
    let bw = width(&label) as i32 + 4;
    let bh = (most as i32 + 2).max(3).min(h);
    let room = w - lw - rw - bw;
    if room < 6 {
        return None;
    }
    // Centred in the room between the columns.
    let hx = lw + room / 2;
    let hy = (h - bh) / 2;
    let mut edges: Vec<Option<Placed>> = (0..b.edges.len()).map(|_| None).collect();
    for (list, right) in [(&ins, false), (&outs, true)] {
        if list.is_empty() {
            continue;
        }
        let n = list.len();
        let ys = spread(n, 0, h);
        let ps = spread(n, hy + 1, bh - 2);
        // In the side's frame: x counts in from that side's outer edge.
        let ex = if right { w - 1 - (hx + bw - 1) } else { hx };
        let sx: Vec<i32> = list.iter().map(|&k| if right { rw + 1 } else { text_w(k) + 1 }).collect();
        let bx = bends(&ys, &ps, &sx, ex)?;
        for (j, &k) in list.iter().enumerate() {
            let cells = elbow(sx[j], ys[j], ex, ps[j], bx[j]);
            let run_end = cells.iter().position(|c| c.2 != Run::H).unwrap_or(0);
            let to_screen = |x: i32| if right { r.x as i32 + w - 1 - x } else { r.x as i32 + x } as u16;
            let node_x = if right { r.x + (w - rw) as u16 } else { r.x };
            edges[k] = Some(Placed {
                right,
                node: Rect::new(node_x, r.y + ys[j] as u16, text_w(k) as u16, 1),
                cells: cells.iter().map(|&(x, y, run)| (to_screen(x), r.y + y as u16, run)).collect(),
                run: (0, run_end.saturating_sub(1)),
            });
        }
    }
    Some(Layout {
        hub: Rect::new(r.x + hx as u16, r.y + hy as u16, bw as u16, bh as u16),
        edges: edges.into_iter().collect::<Option<Vec<_>>>()?,
    })
}

impl Dash {
    /// The same edge before the last change.
    fn edge_was<'a>(&'a self, i: usize, e: &Edge) -> Option<&'a Edge> {
        match self.before2(i) {
            Some(Data::Beam(old)) => old.edges.iter().find(|x| x.key() == e.key()),
            _ => None,
        }
    }

    fn edge_rate(&self, i: usize, e: &Edge) -> String {
        e.rate.map(|v| short_rate(v, &self.dash.panels[i].fmt)).unwrap_or_default()
    }

    pub(super) fn draw_beam(&self, f: &mut Frame, i: usize, r: Rect, b: &Beam, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        if b.edges.is_empty() {
            f.render_widget(Paragraph::new(format!("no edges into {}", b.hub)).style(self.st(pal.muted)), r);
            return;
        }
        if r.height < 2 {
            f.render_widget(Paragraph::new(Line::from(self.beam_line(i, b, r.width as usize))), r);
            return;
        }
        let old = match self.before2(i) {
            Some(Data::Beam(o)) => Some(o),
            _ => None,
        };
        // Made once per data and box: the paths, and where each edge stood
        // before the last change.
        let made = self.memo(i, r, || {
            let was: Vec<Option<usize>> = match old {
                Some(o) => {
                    let mut at = std::collections::HashMap::new();
                    for (j, x) in o.edges.iter().enumerate() {
                        at.entry(x.key()).or_insert(j);
                    }
                    b.edges.iter().map(|e| at.get(&e.key()).copied()).collect()
                }
                None => vec![None; b.edges.len()],
            };
            (layout(r, b), was)
        });
        let Some(lay) = &made.0 else {
            return self.draw_beam_list(f, i, r, b, color, hovered);
        };
        // The same edge before the last change.
        let edge_was = |k: usize| old.zip(made.1[k]).map(|(o, j)| &o.edges[j]);
        let (sel, hov) = self.picks(i, hovered);
        let entrance = self.entry(i);
        let since = self.since(i, self.tick());

        // The hub, then the nodes: the first frame of the way in.
        let hub = Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).border_style(self.st(pal.text));
        let inner = hub.inner(lay.hub);
        f.render_widget(hub, lay.hub);
        let label = trunc(&b.hub, 16);
        f.render_widget(
            Paragraph::new(label).style(self.st(pal.text).add_modifier(Modifier::BOLD)).centered(),
            Rect::new(inner.x, inner.y + inner.height.saturating_sub(1) / 2, inner.width, 1),
        );
        let buf = f.buffer_mut();
        let mut pulses: Vec<(u16, u16, &'static str, Style)> = vec![];
        // The cells the rates take: a pulse passes under them.
        let mut labels: Vec<Rect> = vec![];
        for (k, (e, p)) in b.edges.iter().zip(&lay.edges).enumerate() {
            let tone = if e.failed() { pal.bad } else { color };
            let mut st = self.st(tone);
            let mut name = self.st(pal.text);
            if sel == Some(k) {
                name = name.add_modifier(Modifier::REVERSED);
                st = st.add_modifier(Modifier::BOLD);
            }
            if hov == Some(k) {
                name = name.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
                st = st.add_modifier(Modifier::BOLD);
            }
            let glyph = if e.failed() { "✕" } else { "●" };
            let text = trunc(&e.name, NAME);
            put(buf, p.node.x, p.node.y, glyph, 1, self.st(tone));
            put(buf, p.node.x + 2, p.node.y, &text, p.node.width.saturating_sub(2), name);
            self.hit(p.node, Hit::Item(i, k));

            // Sources trace on frames 1 and 2, sinks on 2 and 3, each from
            // its upstream end.
            let n = p.cells.len();
            let shown = moves::trace(n, 2, if p.right { 2 } else { 1 }, entrance);
            let along = |j: usize| if p.right { n - 1 - j } else { j };
            for j in 0..shown {
                let (x, y, run) = p.cells[along(j)];
                put(buf, x, y, run.glyph(p.right, e.failed()), 1, st);
                self.hit(Rect::new(x, y, 1, 1), Hit::Item(i, k));
            }
            if shown < n {
                continue;
            }
            // The rate, centred on the run beside the node, if it fits.
            let rate = self.edge_rate(i, e);
            let (a, z) = p.run;
            let run_w = z.saturating_sub(a) + 1;
            let rw = width(&rate) as usize;
            if !rate.is_empty() && run_w >= rw + 4 {
                let xs: Vec<u16> = p.cells[a..=z].iter().map(|c| c.0).collect();
                let left = xs.iter().min().copied().unwrap_or(0) + ((run_w - rw - 2) / 2) as u16;
                let old = edge_was(k).map(|w| self.edge_rate(i, w));
                let spans = self.flash(i, old.as_deref(), &format!(" {rate} "), self.st(pal.text));
                labels.push(Rect::new(left, p.node.y, rw as u16 + 2, 1));
                let mut x = left;
                for sp in spans {
                    let cw = width(&sp.content);
                    put(buf, x, p.node.y, &sp.content, cw, sp.style);
                    x += cw;
                }
            }
            // A pulse along it: forward when its count rose, back from the
            // hub when it has just started failing.
            let was = edge_was(k);
            let rose = !e.failed() && was.is_some_and(|w| e.count.is_some() && w.count < e.count);
            let broke = e.failed() && was.is_some_and(|w| !w.failed());
            if (rose || broke)
                && let Some(h) = moves::travel(n, PULSE, since)
            {
                // Cell by cell, upstream to downstream, or back for a
                // break: the trail sits on the two cells behind the head.
                let at = |j: usize| p.cells[along(if broke { n - 1 - j } else { j })];
                let pst = Style::default().fg(tone);
                for t in moves::trail(h).into_iter().flatten() {
                    let (x, y, _) = at(t);
                    pulses.push((x, y, "·", pst));
                }
                let (x, y, _) = at(h);
                pulses.push((x, y, "•", pst.add_modifier(Modifier::BOLD)));
            }
        }
        for (x, y, g, st) in pulses {
            if !labels.iter().any(|l| l.contains(ratatui::layout::Position { x, y })) {
                put(buf, x, y, g, 1, st);
            }
        }
    }

    /// Too small to draw: an edge a row, "✕ stripe → hub 42/min".
    fn draw_beam_list(&self, f: &mut Frame, i: usize, r: Rect, b: &Beam, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let (sel, hov) = self.picks(i, hovered);
        let fmt = &self.dash.panels[i].fmt;
        let h = r.height as usize;
        let more = b.edges.len().saturating_sub(h);
        let fit = if more > 0 { h - 1 } else { h };
        for (k, e) in b.edges.iter().enumerate().take(fit) {
            let mut st = self.st(pal.text);
            if sel == Some(k) {
                st = st.add_modifier(Modifier::REVERSED);
            }
            if hov == Some(k) {
                st = st.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
            }
            let (g, tone) = if e.failed() { ("✕ ", pal.bad) } else { ("● ", color) };
            let line = Line::from(vec![
                Span::styled(g, self.st(tone)),
                Span::styled(b.edge_text(e, fmt).replace(" ✕ failing", " failing"), st),
            ]);
            let at = Rect::new(r.x, r.y + k as u16, r.width, 1);
            f.render_widget(Paragraph::new(line), at);
            self.hit(at, Hit::Item(i, k));
        }
        if more > 0 {
            let at = Rect::new(r.x, r.y + fit as u16, r.width, 1);
            f.render_widget(Paragraph::new(format!("+{} more", b.edges.len() - fit)).style(self.st(pal.muted)), at);
        }
    }

    /// "6 in → hub → 3 out · ✕ 1 failing (stripe)", dropping words to fit.
    pub(super) fn beam_line(&self, _i: usize, b: &Beam, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let (ins, outs) = (b.ins(), b.edges.len() - b.ins());
        let flow = Span::styled(format!("{ins} in → {} → {outs} out", b.hub), self.st(pal.text));
        let failed: Vec<&str> = b.edges.iter().filter(|e| e.failed()).map(|e| e.name.as_str()).collect();
        let bad = |s: String| Span::styled(s, self.st(pal.bad));
        let mut forms = vec![];
        if let Some(first) = failed.first() {
            forms.push(vec![flow.clone(), bad(format!(" · ✕ {} failing ({first})", failed.len()))]);
            forms.push(vec![flow.clone(), bad(format!(" · ✕ {} failing", failed.len()))]);
            forms.push(vec![Span::styled(format!("{ins} in → {outs} out"), self.st(pal.text)), bad(format!(" · ✕ {}", failed.len()))]);
        }
        forms.push(vec![flow]);
        forms.push(vec![Span::styled(format!("{ins} in → {outs} out"), self.st(pal.text))]);
        ladder(forms, w)
    }

    /// Toasts for edges that have just started failing.
    pub(super) fn beam_news(&self, i: usize, b: &Beam) -> Vec<String> {
        let fmt = &self.dash.panels[i].fmt;
        b.edges
            .iter()
            .filter(|e| e.failed() && self.edge_was(i, e).is_some_and(|w| !w.failed()))
            .map(|e| {
                let t = b.edge_text(e, fmt).replace(" ✕ failing", "");
                let t = t.rsplit_once(' ').filter(|_| e.rate.is_some()).map_or(t.clone(), |(a, _)| a.to_string());
                if e.error.is_empty() { format!("{t} failing") } else { format!("{t} failing: {}", e.error) }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::kit::*;
    use super::*;

    const BEAM: &str = "kind = \"beam\"\nitems = \"edges\"\nsuffix = \"/min\"";

    #[test]
    fn a_redraw_makes_no_elbows_until_the_data_or_the_box_changes() {
        let mut d = board(BEAM);
        feed(&mut d, 0, feed_of(10, "ok"));
        shot(&d, 40, 80, 14);
        feed(&mut d, 100, feed_of(11, "ok"));
        shot(&d, 100, 80, 14);
        let made = ELBOWS.with(|c| c.get());
        for f in [101, 102, 103, 110, 140] {
            shot(&d, f, 80, 14);
        }
        assert_eq!(ELBOWS.with(|c| c.get()), made, "redraws, moving or at rest, reuse the paths");
        shot(&d, 140, 100, 14);
        assert!(ELBOWS.with(|c| c.get()) > made, "a new box makes them again");
    }

    #[test]
    fn an_impossible_rate_or_count_says_so() {
        let mut d = board(BEAM);
        d.hold_still();
        for (edge, says) in [
            (json!({"name": "api", "rate": -5, "count": 10}), "api: rate -5 is below zero"),
            (json!({"name": "api", "rate": 5, "count": -10}), "api: count -10 is below zero"),
            (json!({"name": "api", "rate": "Infinity", "count": 1}), "api: rate Infinity is not a finite number"),
            (json!({"name": "api", "rate": 1, "count": "NaN"}), "api: count NaN is not a finite number"),
        ] {
            feed(&mut d, 0, json!({"edges": [edge]}));
            let s = shot(&d, 0, 80, 10);
            assert!(s.contains(says) && !s.contains("-5/min"), "{s}");
        }
        // Absent is not invalid.
        feed(&mut d, 0, json!({"edges": [{"name": "api"}]}));
        assert!(d.panels[0].data.is_ok());
    }

    fn edge(name: &str, out: bool, count: i64, state: &str) -> Value {
        json!({"name": name, "dir": if out { "out" } else { "in" }, "rate": count / 10, "count": count, "status": state, "error": if state == "error" { "401 Unauthorized" } else { "" }})
    }

    fn feed_of(stripe: i64, state: &str) -> Value {
        json!({"hub": "agent", "edges": [
            edge("github", false, 300, "ok"),
            edge("stripe", false, stripe, state),
            edge("linear", false, 90, "ok"),
            edge("slack", true, 420, "ok"),
            edge("postgres", true, 1200, "ok"),
        ]})
    }

    #[test]
    fn an_elbow_turns_once_each_way_and_ends_on_a_port() {
        let down = elbow(2, 0, 8, 3, 6);
        let runs: Vec<Run> = down.iter().map(|c| c.2).collect();
        assert_eq!(runs.first(), Some(&Run::H));
        assert_eq!(runs.last(), Some(&Run::Port));
        assert_eq!(runs.iter().filter(|r| **r == Run::V).count(), 2);
        assert!(down.contains(&(6, 0, Run::DownTurn)) && down.contains(&(6, 3, Run::DownLand)));
        assert_eq!(elbow(1, 2, 4, 2, 0).len(), 4, "straight across");
        assert_eq!(Run::DownTurn.glyph(false, false), "╮");
        assert_eq!(Run::DownTurn.glyph(true, false), "╭", "mirrored on the right");
        assert_eq!(Run::H.glyph(false, true), "╌");
        assert!(bends(&[0, 6], &[2, 4], &[3, 3], 4).is_none(), "no room to turn");
        assert_eq!(bends(&[0, 6], &[2, 4], &[3, 3], 5), Some(vec![4, 4]), "one apart when two is too far");
        assert_eq!(bends(&[0, 6], &[2, 4], &[3, 3], 9), Some(vec![7, 7]));
    }

    #[test]
    fn the_beam_draws_sources_hub_and_sinks_with_rates_at_three_sizes() {
        let mut d = board(BEAM);
        d.hold_still();
        feed(&mut d, 0, feed_of(500, "ok"));
        let big = shot(&d, 0, 80, 14);
        for want in ["● github", "● stripe", "● slack", "agent", "30/min", "120/min", "╭", "╯", "┤", "├"] {
            assert!(big.contains(want), "{want}:\n{big}");
        }
        let row = |s: &str, w: &str| s.lines().find(|l| l.contains(w)).unwrap().find(w).unwrap();
        assert!(row(&big, "github") < row(&big, "agent") && row(&big, "agent") < row(&big, "slack"), "{big}");
        let small = shot(&d, 0, 30, 6);
        assert!(small.contains("github → agent"), "the list when small:\n{small}");
        let huge = shot(&d, 0, 160, 40);
        assert!(huge.contains("● postgres") && huge.contains("┤"), "{huge}");
    }

    #[test]
    fn the_entrance_draws_nodes_then_traces_in_then_out() {
        let mut d = board(BEAM);
        feed(&mut d, 0, feed_of(500, "ok"));
        let lines = |f: u64| shot(&d, f, 80, 14).matches(['─', '│', '╮', '╯', '╭', '╰']).count();
        let f0 = shot(&d, 0, 80, 14);
        assert!(f0.contains("● github") && f0.contains("agent") && !f0.contains("┤"), "nodes first:\n{f0}");
        let ink: Vec<usize> = (0..5).map(lines).collect();
        assert!(ink.windows(2).all(|w| w[0] <= w[1]) && ink[1] < ink[3], "{ink:?}");
        let (f1, f2) = (shot(&d, 1, 80, 14), shot(&d, 2, 80, 14));
        assert!(!f1.contains("┤") && !f1.contains("├") && f1.contains("─"), "sources start first:\n{f1}");
        assert!(f2.contains("┤") && f2.contains("├") && !f2.contains("● slack\u{2502}"), "they land as the sinks start:\n{f2}");
        let mut still = board(BEAM);
        still.hold_still();
        feed(&mut still, 0, feed_of(500, "ok"));
        assert_eq!(shot(&still, 0, 80, 14), shot(&d, 6, 80, 14), "reduced motion draws the rest frame at once");
    }

    #[test]
    fn a_pulse_steps_along_an_edge_whose_count_rose_then_rests() {
        let mut d = board(BEAM);
        feed(&mut d, 0, feed_of(500, "ok"));
        let rest = shot(&d, 50, 80, 14);
        assert!(!rest.contains('•'));
        feed(&mut d, 100, feed_of(560, "ok"));
        let frames: Vec<String> = (100..107).map(|f| shot(&d, f, 80, 14)).collect();
        // A pulse on each step, but for one passing under the rate.
        let seen = frames[..PULSE as usize].iter().filter(|s| s.contains('•')).count();
        assert!(seen >= 3, "a pulse on the steps: {seen}\n{}", frames[0]);
        let spot = |s: &str| s.lines().enumerate().find_map(|(y, l)| l.chars().position(|c| c == '•').map(|x| (y, x)));
        let spots: Vec<_> = frames[..5].iter().filter_map(|s| spot(s)).collect();
        assert!(spots.windows(2).all(|w| w[0] != w[1]), "it moves every step: {spots:?}");
        assert!(!frames[6].contains('•'), "then rests");
        assert!(frames[6].contains("56/min"), "{}", frames[6]);
    }

    #[test]
    fn the_pulse_passes_under_the_rate_with_its_trail_close_behind() {
        let mut d = board(BEAM);
        feed(&mut d, 0, feed_of(500, "ok"));
        let rest = shot(&d, 50, 80, 14);
        let row = |s: &str| s.lines().find(|l| l.contains("● stripe")).unwrap().to_string();
        feed(&mut d, 100, feed_of(560, "ok"));
        for f in 100..105 {
            let s = shot(&d, f, 80, 14);
            assert!(row(&s).contains(" 56/min ") || row(&s).contains(" 50/min "), "the rate reads whole while the pulse passes:\n{}", row(&s));
            // On a straight run the trail is the two cells behind the head.
            if let Some(l) = s.lines().find(|l| l.contains('•') && l.contains("stripe")) {
                assert!(l.contains("··•") || l.contains("•··") || !l.contains('·'), "a close trail, not a dashed one:\n{l}");
            }
        }
        assert_eq!(row(&shot(&d, 140, 80, 14)), row(&rest).replace("50/min", "56/min"));
    }

    #[test]
    fn a_failing_edge_goes_dashed_with_a_cross_and_toasts() {
        let mut d = board(BEAM);
        feed(&mut d, 0, feed_of(500, "ok"));
        feed(&mut d, 100, feed_of(500, "error"));
        let s = shot(&d, 140, 80, 14);
        assert!(s.contains("✕ stripe") && s.contains('╌'), "{s}");
        assert!(d.toasts.iter().any(|t| t.text.contains("stripe → agent failing: 401 Unauthorized")), "{:?}", d.toasts);
        assert!((100..105).any(|f| shot(&d, f, 80, 14).contains('•')), "one pulse back from the hub");
        let Ok(crate::dash::model::PanelData::Motion2(Data::Beam(b))) = &d.panels[0].data else { panic!() };
        let line = |w: usize| d.beam_line(0, b, w).iter().map(|s| s.content.to_string()).collect::<String>();
        assert_eq!(line(80), "3 in → agent → 2 out · ✕ 1 failing (stripe)");
        assert_eq!(line(36), "3 in → agent → 2 out · ✕ 1 failing");
        assert_eq!(line(20), "3 in → 2 out · ✕ 1");
    }

    #[test]
    fn odd_data_draws_or_says_so() {
        let mut d = board(BEAM);
        d.hold_still();
        let many: Vec<Value> = (0..30).map(|k| edge(&format!("a very long source name {k}"), k % 3 == 0, k, "ok")).collect();
        for (k, v) in [
            json!(null),
            json!({"edges": "text"}),
            json!({"edges": [null, 3, {"rate": "lots"}]}),
            json!({"edges": many}),
            json!({"hub": {"name": "core"}, "edges": [{"name": "only", "dir": "out"}]}),
        ]
        .into_iter()
        .enumerate()
        {
            feed(&mut d, k as u64, v);
            for (w, h) in [(30, 6), (60, 20), (160, 40), (12, 3)] {
                assert_eq!(shot(&d, k as u64, w, h).lines().count(), h as usize);
            }
        }
        assert!(shot(&d, 4, 60, 12).contains("core") && shot(&d, 4, 60, 12).contains("● only"), "{}", shot(&d, 4, 60, 12));
    }
}
