//! Sankey: nodes as columns of `█` per stage, as tall as their
//! throughput, and braille bands between them as thick as each flow.
//! A narrow or short box lists the flows instead, biggest first.

use std::rc::Rc;

use super::*;

/// Where a node sits: its bar's column and rows.
#[derive(Clone, Copy, Default)]
struct Placed {
    x: u16,
    y0: u16,
    rows: u16,
}

/// A band's slice of its source's rows and of its target's, in dots, top
/// to bottom.
type Ends = ((f64, f64), (f64, f64));

/// Where the nodes sit, each band's ends, and the bands' dots cell by
/// cell with the band that owns each cell before any pick: the band with
/// most dots there, so crossings stay whole.
struct Layout {
    placed: Vec<Placed>,
    ends: Vec<Ends>,
    bits: Vec<u8>,
    owner: Vec<Option<usize>>,
}

/// Lays the nodes out stage by stage and draws every band, `trace` of the
/// way across.
#[allow(clippy::too_many_arguments)]
fn layout(s: &c2::Sankey, mut order: Vec<Vec<usize>>, flow: &[f64], value: &[f64], g: Rect, lw_first: u16, per: u16, trace: f64) -> Layout {
    let stages = order.len();
    for st in &mut order {
        st.sort_by(|a, b| value[*b].total_cmp(&value[*a]));
    }
    // Each node's links in and out, found once.
    let (mut ins, mut outs) = (vec![vec![]; s.nodes.len()], vec![vec![]; s.nodes.len()]);
    for (k, l) in s.links.iter().enumerate() {
        outs[l.from].push(k);
        ins[l.to].push(k);
    }
    let mut pos = vec![0.0; s.nodes.len()];
    let place = |order: &Vec<Vec<usize>>, pos: &mut Vec<f64>| {
        for st in order {
            for (k, n) in st.iter().enumerate() {
                pos[*n] = (k as f64 + 0.5) / st.len() as f64;
            }
        }
    };
    place(&order, &mut pos);
    for _ in 0..4 {
        for st in 1..stages {
            let key: Vec<(usize, f64)> = order[st]
                .iter()
                .map(|n| {
                    let (w, sum) = ins[*n].iter().fold((0.0, 0.0), |(w, sum), &k| (w + flow[k], sum + flow[k] * pos[s.links[k].from]));
                    (*n, if w > 0.0 { sum / w } else { pos[*n] })
                })
                .collect();
            let mut key = key;
            key.sort_by(|a, b| a.1.total_cmp(&b.1));
            order[st] = key.into_iter().map(|k| k.0).collect();
            place(&order, &mut pos);
        }
        for st in (0..stages - 1).rev() {
            let mut key: Vec<(usize, f64)> = order[st]
                .iter()
                .map(|n| {
                    let (w, sum) = outs[*n].iter().fold((0.0, 0.0), |(w, sum), &k| (w + flow[k], sum + flow[k] * pos[s.links[k].to]));
                    (*n, if w > 0.0 { sum / w } else { pos[*n] })
                })
                .collect();
            key.sort_by(|a, b| a.1.total_cmp(&b.1));
            order[st] = key.into_iter().map(|k| k.0).collect();
            place(&order, &mut pos);
        }
    }
    // One scale for every stage: rows per unit, with a gap between nodes when it fits.
    let rows_total = f64::from(g.height);
    let scale = |gap: f64| {
        order
            .iter()
            .map(|st| {
                let total: f64 = st.iter().map(|n| value[*n]).sum();
                (rows_total - gap * (st.len() as f64 - 1.0)) / total.max(f64::EPSILON)
            })
            .fold(f64::INFINITY, f64::min)
    };
    // A row between nodes wherever every stage still has a row for each.
    let gap = u16::from(order.iter().all(|st| st.len() * 2 - 1 <= usize::from(g.height)));
    let k = scale(f64::from(gap)).max(0.0);
    let mut placed = vec![Placed::default(); s.nodes.len()];
    for (st, nodes) in order.iter().enumerate() {
        let mut rows: Vec<u16> = nodes.iter().map(|n| ((value[*n] * k).round() as u16).max(1)).collect();
        while rows.iter().sum::<u16>() + gap * (rows.len() as u16).saturating_sub(1) > g.height {
            let Some(big) = (0..rows.len()).filter(|j| rows[*j] > 1).max_by_key(|j| rows[*j]) else { break };
            rows[big] -= 1;
        }
        let used = rows.iter().sum::<u16>() + gap * (rows.len() as u16).saturating_sub(1);
        let mut y = g.y + g.height.saturating_sub(used) / 2;
        let x = g.x + lw_first + 1 + st as u16 * per;
        for (j, n) in nodes.iter().enumerate() {
            placed[*n] = Placed { x, y0: y, rows: rows[j] };
            y += rows[j] + gap;
        }
    }
    // Each link's slice of its source's and its target's rows, in dots, top to bottom.
    let mut ends: Vec<Ends> = vec![((0.0, 0.0), (0.0, 0.0)); s.links.len()];
    for n in 0..s.nodes.len() {
        let p = placed[n];
        let (top, h) = (f64::from(p.y0 - g.y) * 4.0, f64::from(p.rows) * 4.0);
        let mut out = outs[n].clone();
        out.sort_by_key(|k| placed[s.links[*k].to].y0);
        let mut y = top;
        for k in out {
            let t = flow[k] / value[n].max(f64::EPSILON) * h;
            ends[k].0 = (y, y + t);
            y += t;
        }
        let mut into = ins[n].clone();
        into.sort_by_key(|k| placed[s.links[*k].from].y0);
        let mut y = top;
        for k in into {
            let t = flow[k] / value[n].max(f64::EPSILON) * h;
            ends[k].1 = (y, y + t);
            y += t;
        }
    }
    // A band draws into one scratch grid that is cleared where it drew, so
    // the work is the bands' area, not the plot's times the bands'.
    let mut bits = vec![0u8; usize::from(g.width) * usize::from(g.height)];
    let mut best: Vec<Option<(u32, usize)>> = vec![None; bits.len()];
    let (mut own, mut touched) = (Dots::new(g), vec![]);
    // The trace so far, in dot columns.
    let limit = (trace * own.w() as f64).round() as i64;
    // A flow of nothing draws no band.
    for k in (0..s.links.len()).filter(|k| flow[*k] > 0.0) {
        band(s, k, &placed, &ends, g, limit, &mut own, &mut touched);
        for c in touched.drain(..) {
            let b = std::mem::take(&mut own.bits[c]);
            bits[c] |= b;
            if best[c].is_none_or(|(w, _)| b.count_ones() >= w) {
                best[c] = Some((b.count_ones(), k));
            }
        }
    }
    Layout { placed, ends, bits, owner: best.into_iter().map(|b| b.map(|x| x.1)).collect() }
}

/// Band `k`'s dots up to dot column `limit`, into `own`, with the cells it
/// newly marks in `touched`.
#[allow(clippy::too_many_arguments)]
fn band(s: &c2::Sankey, k: usize, placed: &[Placed], ends: &[Ends], g: Rect, limit: i64, own: &mut Dots, touched: &mut Vec<usize>) {
    let l = &s.links[k];
    let (a, b) = (placed[l.from], placed[l.to]);
    let (xa, xb) = (i64::from(a.x - g.x + 1) * 2, i64::from(b.x - g.x) * 2 - 1);
    let ((ya0, ya1), (yb0, yb1)) = ends[k];
    for x in xa..=xb.min(limit) {
        let t = (x - xa) as f64 / (xb - xa).max(1) as f64;
        let sm = t * t * (3.0 - 2.0 * t);
        let top = ya0 + (yb0 - ya0) * sm;
        let bot = ya1 + (yb1 - ya1) * sm;
        // A seam of one dot under each band thick enough to spare it.
        let seam = i64::from(bot - top >= 3.0);
        let (y0, y1) = (top.round() as i64, (bot.round() as i64 - seam).max(top.round() as i64 + 1));
        for y in y0..y1 {
            touched.extend(own.dot(x, y));
        }
    }
}

impl Dash {
    /// The bands, or the ranked flows when bands cannot show them. Print
    /// adds the ranked flows under the bands: the shares a page cannot hover for.
    pub(super) fn draw_sankey(&self, f: &mut Frame, i: usize, r: Rect, s: &c2::Sankey, hovered: Option<usize>) {
        let summary = sankey_summary(s, &self.dash.panels[i].fmt);
        let rows = print_rows(self.print, s.links.len());
        if rows > 0 && r.height >= rows + 8 {
            let plot = Rect { height: r.height - rows, ..r };
            if self.sankey_plot(f, i, plot, s, &summary, hovered) {
                return self.sankey_list(f, i, Rect { y: plot.bottom(), height: rows, ..r }, s, &summary, hovered);
            }
        } else if self.sankey_plot(f, i, r, s, &summary, hovered) {
            return;
        }
        self.sankey_list(f, i, r, s, &summary, hovered)
    }

    /// Draws the bands, or nothing and false when they cannot fit.
    fn sankey_plot(&self, f: &mut Frame, i: usize, r: Rect, s: &c2::Sankey, summary: &str, hovered: Option<usize>) -> bool {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let stages = s.stages();
        if s.links.is_empty() {
            self.nothing(f, r);
            return true;
        }
        if r.height < 4 || r.width < 24 {
            self.draw_short(f, i, r, &PanelData::Charts2(Data::Sankey(s.clone())), summary);
            return true;
        }
        let motion = self.chart_motion(i);
        let old = match motion {
            Motion::Settle(PanelData::Charts2(Data::Sankey(o)), _) => Some(o),
            _ => None,
        };
        // Flows as drawn this frame: settling from where they were.
        let flow: Vec<f64> = s
            .links
            .iter()
            .map(|l| {
                let was = old.and_then(|o| {
                    o.links.iter().find(|x| o.nodes[x.from].same(&s.nodes[l.from]) && o.nodes[x.to].same(&s.nodes[l.to])).map(|x| x.value)
                });
                motion.settle(was, l.value)
            })
            .collect();
        let mut inflow = vec![0.0; s.nodes.len()];
        let mut outflow = vec![0.0; s.nodes.len()];
        for (k, l) in s.links.iter().enumerate() {
            outflow[l.from] += flow[k];
            inflow[l.to] += flow[k];
        }
        let value: Vec<f64> = (0..s.nodes.len()).map(|n| inflow[n].max(outflow[n])).collect();
        let (sel, hov) = self.picks(i, hovered);
        // A node that sends out other than it takes in gives both.
        let names: Vec<String> = s
            .nodes
            .iter()
            .enumerate()
            .map(|(n, x)| if x.unbalanced { format!("{} {} in · {} out", x.name, axis(inflow[n], fmt), axis(outflow[n], fmt)) } else { format!("{} {}", x.name, axis(value[n], fmt)) })
            .collect();
        let lw_first = (0..s.nodes.len()).filter(|n| s.nodes[*n].stage == 0).map(|n| width(&names[n])).max().unwrap_or(0).min(r.width / 4);
        let lw_last = (0..s.nodes.len()).filter(|n| s.nodes[*n].stage + 1 == stages).map(|n| width(&names[n])).max().unwrap_or(0).min(r.width / 4);
        let sh = u16::from(r.height >= 6);
        let g = Rect::new(r.x, r.y, r.width, r.height - sh);
        let span = g.width.saturating_sub(lw_first + lw_last + 3);
        let per = if stages > 1 { span / (stages as u16 - 1) } else { span };
        // Too tight for bands that say anything: the flows, biggest first.
        if stages < 2 || per < 8 || g.height < 3 {
            return false;
        }
        // Order each stage to cut crossings: by value, then toward the
        // middle of what feeds it and of what it feeds.
        let mut order: Vec<Vec<usize>> = vec![vec![]; stages];
        for n in 0..s.nodes.len() {
            order[s.nodes[n].stage].push(n);
        }
        // A stage with more nodes than rows cannot show them all: the list.
        if order.iter().any(|st| st.len() > usize::from(g.height)) {
            return false;
        }
        // In: the nodes grow first, then the bands trace left to right.
        let grow_nodes = grow::stage(motion.entering(), 0.0, 0.4);
        let trace = grow::stage(motion.entering(), 0.3, 1.0);
        let picked = hov.or(sel).filter(|k| *k < s.links.len());
        // At rest the layout and every band's dots hold until the data or
        // the size changes: hovers and ticks redraw from them.
        let make = || layout(s, order, &flow, &value, g, lw_first, per, trace);
        let lay = if matches!(motion, Motion::Rest) { self.memo(i, r, make) } else { Rc::new(make()) };
        let (placed, bits) = (&lay.placed, &lay.bits);
        // The picked band owns every cell it passes through, as far as the
        // trace has drawn it.
        let mut owner = lay.owner.clone();
        if let Some(k) = picked.filter(|k| flow[*k] > 0.0) {
            let (mut own, mut touched) = (Dots::new(g), vec![]);
            let limit = (trace * own.w() as f64).round() as i64;
            band(s, k, placed, &lay.ends, g, limit, &mut own, &mut touched);
            for c in touched {
                owner[c] = Some(k);
            }
        }
        let buf = f.buffer_mut();
        // Only cells with dots are drawn, and only they answer the pointer.
        for (cell, &bits) in bits.iter().enumerate().filter(|(_, b)| **b != 0) {
            if let Some(k) = owner[cell] {
                let color = if picked == Some(k) { pal.accent } else { pal.series(s.links[k].from) };
                let (x, y) = ((cell % usize::from(g.width)) as u16, (cell / usize::from(g.width)) as u16);
                let c = char::from_u32(0x2800 + u32::from(bits)).unwrap_or(' ');
                put(buf, g.x + x, g.y + y, &c.to_string(), 1, self.st(color));
                // The cell is the band's that owns it: hits follow the ink.
                self.hit(Rect::new(g.x + x, g.y + y, 1, 1), Hit::Item(i, k));
            }
        }
        // Nodes are items after the flows, each picked on its own.
        let picked_node = hov.or(sel).and_then(|k| k.checked_sub(s.links.len()));
        for n in 0..s.nodes.len() {
            let p = placed[n];
            let rows = ((f64::from(p.rows) * grow_nodes).ceil() as u16).min(p.rows);
            let style = self.st(if picked_node == Some(n) { pal.accent } else { pal.series(n) });
            for y in 0..rows {
                put(buf, p.x, p.y0 + p.rows - 1 - y, "█", 1, style);
            }
            // Its name and value: left of the first stage, right of the others.
            let label = &names[n];
            let y = p.y0 + p.rows / 2 - u16::from(p.rows % 2 == 0 && p.rows > 1);
            let text_style = if picked_node == Some(n) {
                self.label_style(s.links.len() + n, sel, hov)
            } else {
                self.st(if s.nodes[n].unbalanced { pal.warn } else { pal.text })
            };
            if s.nodes[n].stage == 0 {
                let t = trunc(label, lw_first as usize);
                put(buf, p.x - 1 - width(&t), y, &t, width(&t), text_style);
            } else {
                let room = if s.nodes[n].stage + 1 == stages { lw_last } else { per.saturating_sub(2) };
                let t = trunc(label, room as usize);
                put(buf, p.x + 1, y, &t, width(&t), text_style);
            }
            self.hit(Rect::new(p.x, p.y0, 1, p.rows), Hit::Item(i, s.links.len() + n));
        }
        if sh > 0 {
            let line = Line::from(Span::styled(fit_parts(summary, r.width), self.st(pal.muted)));
            put_line(f.buffer_mut(), r.x, r.bottom() - 1, &line, r.width);
        }
        true
    }

    /// The flows as a ranked list: `Google → Signup 1,240 · 31%`.
    fn sankey_list(&self, f: &mut Frame, i: usize, r: Rect, s: &c2::Sankey, summary: &str, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let (sel, hov) = self.picks(i, hovered);
        let mut ranked: Vec<usize> = (0..s.links.len()).collect();
        ranked.sort_by(|a, b| s.links[*b].value.total_cmp(&s.links[*a].value));
        let sh = u16::from(usize::from(r.height) > ranked.len());
        let view = usize::from(r.height - sh).min(ranked.len());
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(ranked.len() - view);
        // A page cannot scroll: the last row says how many smaller flows it leaves out.
        let (view, more) = print_cut(self.print, ranked.len(), view);
        if more > 0 {
            put(f.buffer_mut(), r.x, r.y + view as u16, &format!("+{more} smaller flows"), r.width, self.st(pal.muted));
        }
        // In: the rows arrive top down.
        let arrived = (grow::sweep(self.chart_motion(i).entering()) * view as f64).ceil() as usize;
        for (row, k) in ranked.iter().skip(offset).take(view.min(arrived)).enumerate() {
            let l = &s.links[*k];
            let (a, b) = (&s.nodes[l.from], &s.nodes[l.to]);
            let y = r.y + row as u16;
            let text = format!("{} → {} {} · {}", a.name, b.name, fmt_num(l.value, fmt), cm::share_text(l.value, a.outflow));
            put(f.buffer_mut(), r.x, y, &fit_parts(&text, r.width), r.width, self.label_style(*k, sel, hov));
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, *k));
        }
        if sh > 0 {
            put(f.buffer_mut(), r.x, r.bottom() - 1, &fit_parts(summary, r.width), r.width, self.st(pal.muted));
        }
    }
}

/// `12.1k in · 3 stages · 9 flows · top Google → Signup 31%`, and loops left out.
pub(super) fn sankey_summary(s: &c2::Sankey, fmt: &NumFmt) -> String {
    let mut parts = vec![format!("{} in", fmt_num(s.inflow(), fmt)), format!("{} stages", s.stages()), format!("{} flows", s.links.len())];
    if let Some(top) = s.links.iter().max_by(|a, b| a.value.total_cmp(&b.value)).filter(|l| l.value > 0.0) {
        let (a, b) = (&s.nodes[top.from], &s.nodes[top.to]);
        parts.insert(2, format!("top {} → {} {}", a.name, b.name, cm::share_text(top.value, a.outflow)));
    }
    if s.cut > 0 {
        parts.push(format!("{} looping {} left out", s.cut, if s.cut == 1 { "flow" } else { "flows" }));
    }
    // A node sending out other than it takes in leads, so it is never cut.
    let odd: Vec<&c2::Node> = s.nodes.iter().filter(|x| x.unbalanced).collect();
    if let Some(x) = odd.first() {
        if odd.len() > 1 {
            parts.insert(0, format!("+{} more nodes in ≠ out", odd.len() - 1));
        }
        parts.insert(0, format!("{} in {} ≠ out {}", x.name, fmt_num(x.inflow, fmt), fmt_num(x.outflow, fmt)));
    }
    parts.join(" · ")
}
