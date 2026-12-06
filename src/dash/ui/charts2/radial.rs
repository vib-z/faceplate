//! Radial: concentric rings in braille, each filled clockwise from twelve
//! o'clock to its share of its max over a dim track, outer ring first. One
//! ring carries its percent in the middle. A legend beside them gives each
//! ring's value, max and percent; a narrow box draws a row per ring in
//! `▰▱`.

use super::*;

/// `▰▰▰▰▰▰▰▱▱▱`: a share in `n` cells, cut, so a ring short of its max never
/// reads full.
pub(super) fn pips(frac: f64, n: usize) -> String {
    let on = ((frac.clamp(0.0, 1.0) * n as f64) + 1e-9).floor() as usize;
    "▰".repeat(on) + &"▱".repeat(n - on)
}

/// `3 rings · 1 full · lowest Exercise 45%`.
pub(super) fn radial_summary(rings: &[c2::Ring]) -> String {
    let full = rings.iter().filter(|r| r.max > 0.0 && r.value >= r.max).count();
    let mut parts = vec![format!("{} {}", rings.len(), if rings.len() == 1 { "ring" } else { "rings" })];
    if rings.len() > 1 {
        parts.push(format!("{full} full"));
        if let Some(lo) = rings.iter().min_by(|a, b| a.ratio().total_cmp(&b.ratio())) {
            parts.push(format!("lowest {} {}", lo.label, lo.pct()));
        }
    } else if let Some(r) = rings.first() {
        parts.push(if full > 0 { "full ✓".into() } else { format!("{} to go", r.pct_to_go()) });
    }
    parts.join(" · ")
}

impl c2::Ring {
    /// What is left to the max, in percent, as `30%`.
    fn pct_to_go(&self) -> String {
        c2::pct_cut((self.max - self.value).max(0.0), self.max)
    }
}

impl Dash {
    pub(super) fn draw_radial(&self, f: &mut Frame, i: usize, r: Rect, rings: &[c2::Ring], hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let n = rings.len();
        let summary = radial_summary(rings);
        if r.height < 4 || r.width < 20 {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Rings(rings.to_vec())), &summary);
        }
        let motion = self.chart_motion(i);
        let old = match motion {
            Motion::Settle(PanelData::Charts2(Data::Rings(o)), _) => Some(o),
            _ => None,
        };
        let was = |k: usize| old.and_then(|o| o.iter().find(|x| x.label == rings[k].label));
        // Each ring's share as drawn: in, a sweep from twelve in 24 steps of
        // the clock; on a change, settling from where it was.
        let into = grow::sweep(motion.entering());
        let shown: Vec<f64> = (0..n)
            .map(|k| {
                let frac = rings[k].frac();
                if motion.entering() < grow::ENTRANCE {
                    return grow::clock24(frac * into);
                }
                motion.settle(was(k).map(c2::Ring::frac), frac)
            })
            .collect();
        let (sel, hov) = self.picks(i, hovered);
        let colour = |k: usize| if n == 1 { self.panel_color(i) } else { pal.series(k) };
        let sh = u16::from(r.height >= 6);
        let body = Rect::new(r.x, r.y, r.width, r.height - sh);
        // The disk: as tall as the box, square in dots (a cell is two dots
        // across and four down), leaving the legend its room: each ring's
        // value, max and percent, or only its percent when that is too wide.
        let says = |whole: bool| -> Vec<String> {
            rings.iter().map(|x| if whole { format!("{} / {} {}", fmt_num(x.value, fmt), fmt_num(x.max, fmt), x.pct()) } else { x.pct() }).collect()
        };
        let fit = |legend: &[String]| {
            let lw = (0..n).map(|k| width(&rings[k].label) + 1 + width(&legend[k]) + 4).max().unwrap_or(0);
            body.height.min(r.width.saturating_sub(lw + 2) / 2)
        };
        let whole = fit(&says(true)) >= body.height.min(6);
        let legend = says(whole);
        let rows = fit(&legend);
        // Rings need dots to read apart; too few, and a row per ring says more.
        if rows < if n == 1 { 3 } else { 5 } {
            return self.radial_rows(f, i, r, rings, &shown, &summary, hovered);
        }
        let disk = Rect::new(body.x, body.y + (body.height - rows) / 2, rows * 2, rows);
        let d = f64::from(rows) * 4.0;
        let (cx, cy) = (d / 2.0, d / 2.0);
        let outer = d / 2.0;
        let hole = if n == 1 { outer * 0.55 } else { outer * 0.25 };
        let band = ((outer - hole) / n as f64).max(1.0);
        let thick = (band - 1.0).max(1.0);
        let picked = hov.or(sel).filter(|k| *k < n);
        let mut fill: Vec<Dots> = (0..n).map(|_| Dots::new(disk)).collect();
        let mut track = Dots::new(disk);
        for y in 0..(rows as i64 * 4) {
            for x in 0..(rows as i64 * 4) {
                let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                let rad = dx.hypot(dy);
                let k = ((outer - rad) / band).floor();
                if rad > outer || k < 0.0 || k as usize >= n || outer - rad - k * band >= thick {
                    continue;
                }
                let k = k as usize;
                // Clockwise from twelve: 0 at the top, ½ at the bottom.
                let turn = (dx.atan2(-dy) / std::f64::consts::TAU).rem_euclid(1.0);
                // A dot is half a cell across and a quarter down: square, as a cell is twice as tall as wide.
                if turn < shown[k] {
                    fill[k].set(x, y);
                } else {
                    track.set(x, y);
                }
            }
        }
        let buf = f.buffer_mut();
        for cell in 0..usize::from(disk.width) * usize::from(disk.height) {
            let (x, y) = ((cell % usize::from(disk.width)) as u16, (cell / usize::from(disk.width)) as u16);
            let owner = (0..n).filter(|k| fill[*k].bits[cell] != 0).max_by_key(|k| (picked == Some(*k), fill[*k].bits[cell].count_ones()));
            let (bits, style) = match owner {
                Some(k) => (
                    (0..n).fold(0u8, |b, j| b | fill[j].bits[cell]),
                    self.st(if picked == Some(k) { pal.accent } else { colour(k) }),
                ),
                None => (track.bits[cell], self.st(pal.line)),
            };
            if bits != 0 {
                let c = char::from_u32(0x2800 + u32::from(bits)).unwrap_or(' ');
                put(buf, disk.x + x, disk.y + y, &c.to_string(), 1, style);
                if let Some(k) = owner {
                    self.hit(Rect::new(disk.x + x, disk.y + y, 1, 1), Hit::Item(i, k));
                }
            }
        }
        // One ring: its percent in the middle.
        if n == 1 {
            let pct = rings[0].pct();
            let my = disk.y + disk.height / 2 - u16::from(disk.height % 2 == 0);
            let mx = (disk.x + disk.width / 2).saturating_sub(width(&pct) / 2);
            if width(&pct) + 2 <= (hole / 2.0) as u16 * 2 {
                put(buf, mx, my, &pct, width(&pct), self.st(colour(0)).add_modifier(Modifier::BOLD));
            }
        }
        // The legend, a row per ring, centred on the disk.
        let lx = disk.right() + 2;
        let room = r.right().saturating_sub(lx);
        let ly = body.y + body.height.saturating_sub(n as u16) / 2;
        let few = old.is_some_and(|o| grow::few_changed((0..n).filter(|k| was(*k).map(|x| x.value) != Some(rings[*k].value)).count(), o.len().max(n)));
        for (k, ring) in rings.iter().enumerate().take(usize::from(body.height)) {
            let y = ly + k as u16;
            let mut spans = vec![Span::styled("● ", self.st(if picked == Some(k) { pal.accent } else { colour(k) })), Span::styled(if ring.label.is_empty() { String::new() } else { format!("{} ", ring.label) }, self.label_style(k, sel, hov))];
            let before = was(k).map(|x| if whole { format!("{} / {} {}", fmt_num(x.value, fmt), fmt_num(x.max, fmt), x.pct()) } else { x.pct() });
            spans.extend(self.flash(i, before.as_deref().filter(|_| few), &legend[k], self.st(pal.text)));
            if ring.max > 0.0 && ring.value >= ring.max {
                spans.push(Span::styled(" ✓", self.st(pal.good)));
            }
            put_line(f.buffer_mut(), lx, y, &Line::from(fit_spans(spans, room)), room);
            self.hit(Rect::new(lx, y, room, 1), Hit::Item(i, k));
        }
        if sh > 0 {
            let line = Line::from(Span::styled(fit_parts(&summary, r.width), self.st(pal.muted)));
            put_line(f.buffer_mut(), r.x, r.bottom() - 1, &line, r.width);
        }
    }

    /// A row per ring: `Move ▰▰▰▰▰▰▰▱▱▱ 420 / 600 70%`.
    #[allow(clippy::too_many_arguments)]
    fn radial_rows(&self, f: &mut Frame, i: usize, r: Rect, rings: &[c2::Ring], shown: &[f64], summary: &str, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let n = rings.len();
        let (sel, hov) = self.picks(i, hovered);
        let sh = u16::from(usize::from(r.height) > n);
        let view = usize::from(r.height - sh).min(n);
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(n - view);
        let lw = rings.iter().map(|x| width(&x.label)).max().unwrap_or(0).min(r.width / 3);
        // One bar length for every row: each ring's value, max and percent
        // after it, or only the percent when the bar would be too short.
        let tails = |whole: bool| -> Vec<String> {
            rings.iter().map(|x| if whole { format!(" {} / {} {}", fmt_num(x.value, fmt), fmt_num(x.max, fmt), x.pct()) } else { format!(" {}", x.pct()) }).collect()
        };
        let room = |t: &[String]| usize::from(r.width.saturating_sub(lw + 1 + t.iter().map(|s| width(s)).max().unwrap_or(0))).min(20);
        let whole = room(&tails(true)) >= 6;
        let tails = tails(whole);
        let cells = room(&tails);
        // A changed number flashes from its first changed digit.
        let old = match self.chart_motion(i) {
            Motion::Settle(PanelData::Charts2(Data::Rings(o)), _) => Some(o),
            _ => None,
        };
        let was = |k: usize| old.and_then(|o| o.iter().find(|x| x.label == rings[k].label));
        let few = old.is_some_and(|o| grow::few_changed((0..n).filter(|k| was(*k).map(|x| x.value) != Some(rings[*k].value)).count(), o.len().max(n)));
        for (row, k) in (offset..offset + view).enumerate() {
            let x = &rings[k];
            let y = r.y + row as u16;
            let tail = &tails[k];
            let buf = f.buffer_mut();
            put(buf, r.x, y, &format!("{:<w$}", trunc(&x.label, lw as usize), w = lw as usize), lw, self.label_style(k, sel, hov));
            let colour = if n == 1 { self.panel_color(i) } else { pal.series(k) };
            put(buf, r.x + lw + 1, y, &pips(shown[k], cells), cells as u16, self.st(colour));
            let tx = r.x + lw + 1 + cells as u16;
            let before = was(k).map(|o| if whole { format!(" {} / {} {}", fmt_num(o.value, fmt), fmt_num(o.max, fmt), o.pct()) } else { format!(" {}", o.pct()) });
            let spans = self.flash(i, before.as_deref().filter(|_| few), tail, self.st(pal.text));
            put_line(buf, tx, y, &Line::from(spans), r.right().saturating_sub(tx));
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
        if sh > 0 {
            put(f.buffer_mut(), r.x, r.bottom() - 1, &fit_parts(summary, r.width), r.width, self.st(pal.muted));
        }
    }
}
