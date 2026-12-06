//! Bump: each item's rank over periods, #1 on top. A braille line per item
//! joins its ranks with a mark at each; the names stand at the right by
//! their last rank with their last move (`#1 signup ▲4`). Picking an item
//! draws it in the accent and mutes the rest. Too small, the standings as
//! a list.

use super::*;

/// One mark per item, so lines read apart without colour.
const MARKS: [&str; 6] = ["●", "▲", "◆", "■", "○", "◇"];

/// An item the latest period leaves out, with its rank then: `a #1 in W1`.
fn dated(b: &c2::Bump, s: usize) -> Option<String> {
    let (l, rank) = b.last(s).filter(|_| !b.current(s))?;
    Some(format!("{} #{rank} in {}", b.m.series[s], b.m.labels[l]))
}

/// `▲2`, `▼1` or `=`: an item's last move in places, up being better.
fn moved(b: &c2::Bump, s: usize) -> (String, Role) {
    match b.last_move(s) {
        Some((was, now, _)) if now < was => (format!("▲{}", was - now), Role::Good),
        Some((was, now, _)) => (format!("▼{}", now - was), Role::Bad),
        None => ("=".into(), Role::Muted),
    }
}

/// `leader signup since W6 · biggest climb signup ▲3 in W5 · 5 items over 8 periods`.
pub(super) fn bump_summary(b: &c2::Bump) -> String {
    let m = &b.m;
    let mut parts = vec![];
    if let Some(&top) = b.standing().first().filter(|s| b.current(**s)) {
        let since = (0..b.ranks.len()).rev().take_while(|l| b.ranks[*l][top] == Some(1)).last();
        parts.push(match since {
            Some(l) if l > 0 => format!("leader {} since {}", m.series[top], m.labels[l]),
            _ => format!("leader {}", m.series[top]),
        });
    }
    // The biggest single climb between two periods in a row.
    let climb = (0..m.series.len())
        .flat_map(|s| (1..b.ranks.len()).filter_map(move |l| Some((s, l, b.ranks[l - 1][s]?.checked_sub(b.ranks[l][s]?)?))))
        .filter(|x| x.2 > 0)
        .max_by_key(|x| (x.2, std::cmp::Reverse(x.1)));
    if let Some((s, l, up)) = climb {
        parts.push(format!("biggest climb {} ▲{up} in {}", m.series[s], m.labels[l]));
    }
    parts.push(format!("{} items over {} periods", m.series.len(), m.labels.len()));
    parts.join(" · ")
}

impl Dash {
    /// `#1 signup ▲4 · #2 pricing ▲1 · #3 changelog ▲2`, as many as fit.
    pub(super) fn bump_line(&self, b: &c2::Bump, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let mut out: Vec<Span<'static>> = vec![];
        let mut used = 0;
        for (k, s) in b.standing().into_iter().enumerate() {
            let Some((_, rank)) = b.last(s) else { continue };
            let (mv, role) = match dated(b, s) {
                Some(_) => (String::new(), Role::Muted),
                None => moved(b, s),
            };
            let head = match dated(b, s) {
                Some(t) => format!("{}{t}", if k > 0 { " · " } else { "" }),
                None => format!("{}#{rank} {} ", if k > 0 { " · " } else { "" }, b.m.series[s]),
            };
            if used + width(&head) as usize + width(&mv) as usize > w && k > 0 {
                break;
            }
            used += width(&head) as usize + width(&mv) as usize;
            out.push(Span::styled(head, self.st(pal.text)));
            out.push(Span::styled(mv, self.st(role.pick(pal))));
        }
        out
    }

    /// The lines, or the standings; print adds each item's rank in each
    /// period under them, which a page cannot hover for.
    pub(super) fn draw_bump(&self, f: &mut Frame, i: usize, r: Rect, b: &c2::Bump, hovered: Option<usize>) {
        let rows = print_rows(self.print, b.m.series.len() + 1);
        if rows == 0 || r.height < rows + 8 || b.m.labels.is_empty() {
            return self.bump_chart(f, i, r, b, hovered);
        }
        let top = Rect { height: r.height - rows, ..r };
        self.bump_chart(f, i, top, b, hovered);
        self.bump_table(f, Rect { y: top.bottom(), height: rows, ..r }, b);
    }

    /// Ranks by period, the latest at the right and as many as fit, `…`
    /// heading the names when earlier ones are left out:
    /// `      W1  W2  W3` over `A     #1  #2  #1`.
    fn bump_table(&self, f: &mut Frame, r: Rect, b: &c2::Bump) {
        let (pal, m) = (&self.palette, &b.m);
        let order = b.standing();
        let rank_w = width(&format!("#{}", m.series.len())) as usize;
        let cw = m.labels.iter().map(|l| width(l) as usize).max().unwrap_or(0).clamp(rank_w, 10) + 2;
        let nw = order.iter().map(|s| width(&m.series[*s]) as usize).max().unwrap_or(0).min(usize::from(r.width) / 3).max(1);
        let fit = (usize::from(r.width).saturating_sub(nw) / cw).clamp(1, m.labels.len());
        let from = m.labels.len() - fit;
        let cell = |t: &str| format!("{:>cw$}", trunc(t, cw - 2));
        let head: String = (from..m.labels.len()).map(|l| cell(&m.labels[l])).collect();
        let lead = if from > 0 { "…" } else { "" };
        put(f.buffer_mut(), r.x, r.y, &format!("{lead:<nw$}{head}"), r.width, self.st(pal.muted));
        let (shown, more) = print_cut(true, order.len(), usize::from(r.height) - 1);
        for (k, &s) in order.iter().take(shown).enumerate() {
            let ranks: String = (from..m.labels.len()).map(|l| cell(&b.ranks[l][s].map_or("—".into(), |x| format!("#{x}")))).collect();
            let line = format!("{:<nw$}{ranks}", trunc(&m.series[s], nw));
            put(f.buffer_mut(), r.x, r.y + 1 + k as u16, &line, r.width, self.st(pal.text));
        }
        if more > 0 {
            put(f.buffer_mut(), r.x, r.y + 1 + shown as u16, &format!("+{more} more items"), r.width, self.st(pal.muted));
        }
    }

    fn bump_chart(&self, f: &mut Frame, i: usize, r: Rect, b: &c2::Bump, hovered: Option<usize>) {
        let pal = &self.palette;
        let m = &b.m;
        let (n, items) = (m.labels.len(), m.series.len());
        let summary = bump_summary(b);
        if r.height < 4 || r.width < 24 {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Bump(b.clone())), &summary);
        }
        let (sel, hov) = self.picks(i, hovered);
        let picked = hov.or(sel).filter(|s| *s < items);
        let order = b.standing();
        // Names at the right by their rank now (`signup ▲4`); one the latest
        // period leaves out, dated, on a row below them (`a #1 in W1`).
        let names: Vec<String> = (0..items).map(|s| dated(b, s).unwrap_or_else(|| format!("{} {}", m.series[s], moved(b, s).0))).collect();
        let nw = (names.iter().map(|t| width(t)).max().unwrap_or(0) + 2).min(r.width / 3);
        let rw = width(&format!("#{items}"));
        let sh = u16::from(r.height >= 6);
        let g = Rect::new(r.x + rw + 1, r.y, r.width.saturating_sub(rw + 2 + nw + 1), r.height - sh - 1);
        // One row per rank at least, two columns per period, and every
        // dated name whole, or the list.
        let cut = (0..items).any(|s| dated(b, s).is_some_and(|t| width(&t) + 2 > nw));
        if usize::from(g.height) < items || usize::from(g.width) < n * 2 || n < 2 || cut {
            return self.bump_list(f, i, r, b, &order, &summary, hovered);
        }
        let motion = self.chart_motion(i);
        let old = match motion {
            Motion::Settle(PanelData::Charts2(Data::Bump(o)), _) => Some(o),
            _ => None,
        };
        let was = |l: usize, s: usize| -> Option<f64> {
            let o = old?;
            let (ol, os) = (o.m.labels.iter().position(|x| *x == m.labels[l])?, o.m.series.iter().position(|x| *x == m.series[s])?);
            o.ranks[ol][os].map(|r| r as f64)
        };
        // Rank r's row, in dots from the top; columns in dots per period.
        let step = if items > 1 { (f64::from(g.height) - 1.0) / (items - 1) as f64 } else { 0.0 };
        let y_of = |rank: f64| ((rank - 1.0) * step * 4.0 + 1.5).round() as i64;
        let x_of = |l: usize| ((l as f64) / (n - 1) as f64 * (f64::from(g.width) * 2.0 - 2.0)).round() as i64;
        let colour = |s: usize| match picked {
            Some(p) if p == s => pal.accent,
            Some(_) => pal.muted,
            None => self.series_color(i, m, s),
        };
        let mut lines: Vec<(usize, Dots)> = vec![];
        let mut marks: Vec<(usize, u16, u16)> = vec![];
        for s in 0..items {
            let pts: Vec<(i64, i64)> = (0..n).filter_map(|l| b.ranks[l][s].map(|r| (x_of(l), y_of(motion.settle(was(l, s), r as f64))))).collect();
            let mut dots = Dots::new(g);
            for w in pts.windows(2) {
                dots.line(w[0], w[1]);
            }
            for &(x, y) in &pts {
                marks.push((s, g.x + (x / 2) as u16, g.y + (y / 4) as u16));
            }
            lines.push((s, dots));
        }
        // The picked item on top of the rest.
        lines.sort_by_key(|(s, _)| picked == Some(*s));
        let buf = f.buffer_mut();
        for cell in 0..usize::from(g.width) * usize::from(g.height) {
            let bits = lines.iter().fold(0u8, |a, (_, d)| a | d.bits[cell]);
            if bits == 0 {
                continue;
            }
            let owner = lines.iter().rev().find(|(_, d)| d.bits[cell] != 0).map_or(0, |x| x.0);
            let (x, y) = ((cell % usize::from(g.width)) as u16, (cell / usize::from(g.width)) as u16);
            let c = char::from_u32(0x2800 + u32::from(bits)).unwrap_or(' ');
            put(buf, g.x + x, g.y + y, &c.to_string(), 1, self.st(colour(owner)));
            self.hit(Rect::new(g.x + x, g.y + y, 1, 1), Hit::Item(i, owner));
        }
        marks.sort_by_key(|(s, _, _)| picked == Some(*s));
        for (s, x, y) in marks {
            put(buf, x.min(g.right() - 1), y.min(g.bottom() - 1), MARKS[s % MARKS.len()], 1, self.st(colour(s)));
        }
        // Ranks down the left; names and moves down the right, by last rank.
        for rank in 1..=items {
            let y = g.y + ((y_of(rank as f64) / 4) as u16).min(g.height - 1);
            let t = format!("{:>w$}", format!("#{rank}"), w = rw as usize);
            put(buf, r.x, y, &t, rw, self.st(pal.muted));
        }
        let now = order.iter().filter(|s| b.current(**s)).count();
        for (k, &s) in order.iter().enumerate() {
            let Some((_, rank)) = b.last(s) else { continue };
            let nx = g.right() + 1;
            let mark = Span::styled(format!("{} ", MARKS[s % MARKS.len()]), self.st(colour(s)));
            let (y, line) = match dated(b, s) {
                // Rows below the ranked ones are free: one per item left out.
                Some(t) => {
                    let y = g.y + ((y_of((now + 1 + k - now) as f64) / 4) as u16).min(g.height - 1);
                    let t = trunc(&t, usize::from(nw).saturating_sub(2));
                    (y, Line::from(vec![mark, Span::styled(t, self.label_style(s, sel, hov).patch(self.st(pal.muted)))]))
                }
                None => {
                    let y = g.y + ((y_of(motion.settle(was(n - 1, s), rank as f64)) / 4) as u16).min(g.height - 1);
                    let (mv, role) = moved(b, s);
                    let name = trunc(&m.series[s], usize::from(nw).saturating_sub(width(&mv) as usize + 3));
                    (y, Line::from(vec![mark, Span::styled(format!("{name} "), self.label_style(s, sel, hov)), Span::styled(mv, self.st(role.pick(pal)))]))
                }
            };
            put_line(f.buffer_mut(), nx, y, &line, r.right().saturating_sub(nx));
            self.hit(Rect::new(nx, y, r.right().saturating_sub(nx), 1), Hit::Item(i, s));
        }
        // Periods under the plot: the first and the last.
        let ly = g.bottom();
        let buf = f.buffer_mut();
        // Each in at most half the plot, so the two never meet.
        let half = usize::from(g.width.saturating_sub(1) / 2);
        let (first, last) = (trunc(&m.labels[0], half), trunc(&m.labels[n - 1], half));
        put(buf, g.x, ly, &first, width(&first), self.st(pal.muted));
        if n > 1 {
            put(buf, g.right() - width(&last), ly, &last, width(&last), self.st(pal.muted));
        }
        // In: the lines trace period by period, left to right.
        self.unveil(f, i, g);
        if sh > 0 {
            let line = Line::from(Span::styled(fit_parts(&summary, r.width), self.st(pal.muted)));
            put_line(f.buffer_mut(), r.x, r.bottom() - 1, &line, r.width);
        }
    }

    /// The standings as rows: `#1 signup ▲4 · was #4 in W1`.
    #[allow(clippy::too_many_arguments)]
    fn bump_list(&self, f: &mut Frame, i: usize, r: Rect, b: &c2::Bump, order: &[usize], summary: &str, hovered: Option<usize>) {
        let pal = &self.palette;
        let (sel, hov) = self.picks(i, hovered);
        let sh = u16::from(usize::from(r.height) > order.len());
        let view = usize::from(r.height - sh).min(order.len());
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(order.len() - view);
        let (view, more) = print_cut(self.print, order.len(), view);
        if more > 0 {
            put(f.buffer_mut(), r.x, r.y + view as u16, &format!("+{more} more items"), r.width, self.st(pal.muted));
        }
        let arrived = (grow::sweep(self.chart_motion(i).entering()) * view as f64).ceil() as usize;
        for (row, &s) in order.iter().skip(offset).take(view.min(arrived)).enumerate() {
            let y = r.y + row as u16;
            let Some((_, rank)) = b.last(s) else { continue };
            let line = match dated(b, s) {
                Some(t) => Line::from(Span::styled(t, self.label_style(s, sel, hov).patch(self.st(pal.muted)))),
                None => {
                    let (mv, role) = moved(b, s);
                    let first = (0..b.ranks.len()).find_map(|l| b.ranks[l][s].map(|r| (l, r)));
                    let from = first.filter(|(l, _)| *l + 1 < b.ranks.len()).map_or(String::new(), |(l, r0)| format!(" · was #{r0} in {}", b.m.labels[l]));
                    Line::from(vec![
                        Span::styled(format!("#{rank} {} ", b.m.series[s]), self.label_style(s, sel, hov)),
                        Span::styled(mv, self.st(role.pick(pal))),
                        Span::styled(from, self.st(pal.muted)),
                    ])
                }
            };
            put_line(f.buffer_mut(), r.x, y, &Line::from(fit_spans(line.spans, r.width)), r.width);
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, s));
        }
        if sh > 0 {
            put(f.buffer_mut(), r.x, r.bottom() - 1, &fit_parts(summary, r.width), r.width, self.st(pal.muted));
        }
    }
}
