//! Boxplot: a row per group on one shared axis, `├──▒▒▒│▒▒──┤ ·`: whiskers
//! to the furthest samples within 1.5 IQR, the box from p25 to p75, the
//! median as `│` and every outlier past the whiskers as `·`. The median and
//! the box's ends sit beside it as numbers.

use super::*;

/// `p50 180 · IQR 120–240`: a group's middle, in words.
fn middle(x: &c2::Box5, fmt: &NumFmt) -> String {
    format!("p50 {} · IQR {}–{}", fmt_num(x.median, fmt), fmt_num(x.q1, fmt), fmt_num(x.q3, fmt))
}

fn outliers(n: usize) -> String {
    format!("{n} {}", if n == 1 { "outlier" } else { "outliers" })
}

/// `widest db IQR 40–390 · 5 outliers · 4 groups`, or one group's middle.
pub(super) fn box_summary(b: &[c2::Box5], fmt: &NumFmt) -> String {
    let outs: usize = b.iter().map(|x| x.outliers.len()).sum();
    let mut parts = vec![];
    match b {
        [one] => parts.push(format!("{} {}", one.label, middle(one, fmt))),
        _ => {
            if let Some(w) = b.iter().max_by(|a, z| (a.q3 - a.q1).total_cmp(&(z.q3 - z.q1))) {
                parts.push(format!("widest {} IQR {}–{}", w.label, fmt_num(w.q1, fmt), fmt_num(w.q3, fmt)));
            }
            if let Some(h) = b.iter().max_by(|a, z| a.median.total_cmp(&z.median)) {
                parts.push(format!("highest p50 {} {}", h.label, fmt_num(h.median, fmt)));
            }
        }
    }
    parts.push(outliers(outs));
    parts.push(format!("{} samples", b.iter().map(|x| x.n).sum::<usize>()));
    if b.len() > 1 {
        parts.push(format!("{} groups", b.len()));
    }
    parts.join(" · ")
}

impl Dash {
    /// `api p50 180 · IQR 120–240 · 3 outliers`, then shorter.
    pub(super) fn box_line(&self, i: usize, b: &[c2::Box5], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let x = &b[0];
        let forms = [
            format!("{} {} · {}", x.label, middle(x, fmt), outliers(x.outliers.len())),
            format!("{} {}", x.label, middle(x, fmt)),
            format!("{} p50 {}", x.label, fmt_num(x.median, fmt)),
        ];
        let text = forms.iter().find(|t| width(t) as usize <= w).unwrap_or(&forms[2]).clone();
        vec![Span::styled(text, self.st(pal.text))]
    }

    pub(super) fn draw_boxes(&self, f: &mut Frame, i: usize, r: Rect, b: &[c2::Box5], hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let n = b.len();
        let summary = box_summary(b, fmt);
        if r.height < 3 || r.width < 24 {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Boxes(b.to_vec())), &summary);
        }
        let motion = self.chart_motion(i);
        let old = match motion {
            Motion::Settle(PanelData::Charts2(Data::Boxes(o)), _) => Some(o),
            _ => None,
        };
        let was = |x: &c2::Box5| old.and_then(|o| o.iter().find(|y| y.label == x.label));
        let (sel, hov) = self.picks(i, hovered);
        // One axis for every group, from a round number under the lowest sample to one over the highest.
        let (lo, hi) = super::super::nice_bounds(b.iter().flat_map(|x| [x.min, x.max]));
        // The axis under the rows, then the summary, as the rows leave room.
        let axis_row = u16::from(usize::from(r.height) > n);
        let sh = u16::from(usize::from(r.height) > n + usize::from(axis_row));
        let view = usize::from(r.height - sh - axis_row).min(n);
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(n - view);
        let lw = b.iter().map(|x| width(&x.label)).max().unwrap_or(0).min(r.width / 4);
        let words: Vec<String> = b.iter().map(|x| middle(x, fmt)).collect();
        let ww = words.iter().map(|t| width(t)).max().unwrap_or(0);
        let show_words = r.width >= lw + 1 + 16 + 1 + ww;
        let tx = r.x + lw + 1;
        let tw = r.width - lw - 1 - if show_words { ww + 1 } else { 0 };
        let cell = |v: f64| (((v - lo) / (hi - lo)) * f64::from(tw - 1)).round().clamp(0.0, f64::from(tw - 1)) as u16;
        // In: each box grows out from its median, then its whiskers reach out.
        let open = grow::stage(motion.entering(), 0.0, 0.6);
        let reach = grow::stage(motion.entering(), 0.5, 1.0);
        let few = grow::few_changed(b.iter().filter(|x| was(x).is_some_and(|w| w.median != x.median)).count(), n);
        let buf = f.buffer_mut();
        for (row, k) in (offset..offset + view).enumerate() {
            let x = &b[k];
            let y = r.y + row as u16;
            let w = was(x);
            let s = |now: f64, then: Option<f64>| motion.settle(then, now);
            let med = s(x.median, w.map(|w| w.median));
            let q1 = med - (med - s(x.q1, w.map(|w| w.q1))) * open;
            let q3 = med + (s(x.q3, w.map(|w| w.q3)) - med) * open;
            let wl = q1 - (q1 - s(x.lo, w.map(|w| w.lo))) * reach;
            let wh = q3 + (s(x.hi, w.map(|w| w.hi)) - q3) * reach;
            let style = self.st(if hov == Some(k) || sel == Some(k) { pal.accent } else { self.panel_color(i) });
            put(buf, r.x, y, &format!("{:<w$}", trunc(&x.label, lw as usize), w = lw as usize), lw, self.label_style(k, sel, hov));
            if reach > 0.0 {
                for c in cell(wl)..=cell(wh) {
                    put(buf, tx + c, y, "─", 1, self.st(pal.line));
                }
                put(buf, tx + cell(wl), y, "├", 1, self.st(pal.line));
                put(buf, tx + cell(wh), y, "┤", 1, self.st(pal.line));
            }
            for c in cell(q1)..=cell(q3) {
                put(buf, tx + c, y, "▒", 1, style);
            }
            put(buf, tx + cell(med), y, "│", 1, self.st(pal.text).add_modifier(Modifier::BOLD));
            if reach >= 1.0 {
                for o in &x.outliers {
                    put(buf, tx + cell(*o), y, "·", 1, self.st(pal.text));
                }
            }
            if show_words {
                let mut spans = vec![Span::styled("p50 ", self.st(pal.muted))];
                spans.extend(self.flash(i, w.map(|w| fmt_num(w.median, fmt)).as_deref().filter(|_| few), &fmt_num(x.median, fmt), self.st(pal.text)));
                spans.push(Span::styled(format!(" · IQR {}–{}", fmt_num(x.q1, fmt), fmt_num(x.q3, fmt)), self.st(pal.muted)));
                put_line(buf, tx + tw + 1, y, &Line::from(spans), ww);
            }
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
        if axis_row > 0 {
            let y = r.y + view as u16;
            // Each tick whole, on the track and clear of the others, or left out.
            let (a, m, z) = (axis(lo, fmt), axis((lo + hi) / 2.0, fmt), axis(hi, fmt));
            let mut taken: Vec<(u16, u16)> = vec![];
            for (x, t) in [(tx, a), ((tx + tw / 2).saturating_sub(width(&m) / 2), m.clone()), ((tx + tw).saturating_sub(width(&z)), z)] {
                if x >= tx && x + width(&t) <= tx + tw && taken.iter().all(|&(p, q)| x + width(&t) < p || x > q) {
                    put(buf, x, y, &t, width(&t), self.st(pal.muted));
                    taken.push((x, x + width(&t)));
                }
            }
        }
        if sh > 0 {
            put(buf, r.x, r.bottom() - 1, &fit_parts(&summary, r.width), r.width, self.st(pal.muted));
        }
    }
}
