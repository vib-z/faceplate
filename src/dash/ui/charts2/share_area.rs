//! Share area: each series' share of the whole over time, stacked to the
//! full height in its own texture (`█ ▓ ▒ ░`), so every column reads as
//! 100%. A legend gives each series' latest share and which way it moved
//! since the first point.

use super::*;

/// Each label's shares of its shown series, `[label][series]`, from values
/// as `val` gives them; a label with nothing is all zeros. Parts are taken
/// against the largest first, so parts near the top of what a number holds
/// split without their sum running out to infinity. Only a part that is
/// the whole, the one part above zero, is exactly 1: 1e308 beside 1 sums
/// to 1e308 in a float, and is still not the whole.
pub(super) fn shares(m: &Matrix, shown: &[usize], val: impl Fn(usize, usize) -> f64) -> Vec<Vec<f64>> {
    (0..m.labels.len())
        .map(|l| {
            let vs: Vec<f64> = (0..m.series.len()).map(|s| if shown.contains(&s) { val(l, s).max(0.0) } else { 0.0 }).collect();
            let big = vs.iter().copied().fold(0.0, f64::max);
            if !(big > 0.0 && big.is_finite()) {
                return vec![0.0; vs.len()];
            }
            let scaled: Vec<f64> = vs.iter().map(|v| v / big).collect();
            let total: f64 = scaled.iter().sum();
            let alone = vs.iter().filter(|v| **v > 0.0).count() == 1;
            scaled.iter().map(|v| if alone && *v > 0.0 { 1.0 } else { (v / total).min(1.0 - f64::EPSILON) }).collect()
        })
        .collect()
}

/// A share as text, the one form the legend, the last line and the edge
/// all use: whole percents cut, never rounded up, so no share reads more
/// than it is and the shares never add past 100% (29.9% reads 29%). A part
/// above nothing reads `<1%`, and only the whole reads `100%`.
pub(super) fn pct(v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    // To a billionth first, so 0.29 of the whole is 29%, not 28.999…%.
    let p = (v * 100.0 * 1e9).round() / 1e9;
    match p {
        _ if v >= 1.0 => "100%".into(),
        _ if v <= 0.0 => "0%".into(),
        p if p < 1.0 => "<1%".into(),
        p => format!("{}%", p.floor().min(99.0)),
    }
}

/// Each shown series' latest share and its move since the first point, in
/// points: `(series, share, move)`.
fn latest(m: &Matrix, shown: &[usize]) -> Vec<(usize, f64, f64)> {
    let sh = shares(m, shown, |l, s| m.values[l][s].unwrap_or(0.0));
    let last = m.labels.len() - 1;
    shown.iter().map(|&s| (s, sh[last][s], (sh[last][s] - sh[0][s]) * 100.0)).collect()
}

/// `largest Organic 38% · Paid ▲ +10 pts since W1 · 12 points`.
pub(super) fn share_summary(m: &Matrix, shown: &[usize]) -> String {
    let now = latest(m, shown);
    let mut parts = vec![];
    if let Some((s, v, _)) = now.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
        parts.push(format!("largest {} {}", m.series[*s], pct(*v)));
    }
    if m.labels.len() > 1
        && let Some((s, _, d)) = now.iter().max_by(|a, b| a.2.abs().total_cmp(&b.2.abs())).filter(|x| x.2.round() != 0.0)
    {
        parts.push(format!("{} {} {} pts since {}", m.series[*s], updown(*d).0, c2::signed(d.round(), &NumFmt::default()), m.labels[0]));
    }
    parts.push(format!("{} points", m.labels.len()));
    parts.join(" · ")
}

impl Dash {
    /// `Organic 38% ▼ · Paid 30% ▲ · …`, with each series' texture when `marks`.
    pub(super) fn share_legend(&self, i: usize, m: &Matrix, marks: bool, moves: bool) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let shown = self.shown(i, m);
        let now = latest(m, &shown);
        // Shares as they read before a change, when few of them moved: those flash.
        let was: Option<Vec<String>> = match &self.panels[i].before {
            Some(PanelData::Matrix(o)) if !o.labels.is_empty() && o.series == m.series => {
                let old: Vec<String> = latest(o, &shown).iter().map(|x| pct(x.1)).collect();
                let moved = now.iter().zip(&old).filter(|(x, o)| pct(x.1) != **o).count();
                grow::few_changed(moved, now.len()).then_some(old)
            }
            _ => None,
        };
        let mut out = vec![];
        for (k, (s, v, d)) in now.into_iter().enumerate() {
            if k > 0 {
                out.push(Span::styled(" · ", self.st(pal.line)));
            }
            let colour = self.series_color(i, m, s);
            if marks {
                out.push(Span::styled(format!("{} ", self.series_mark(i, s)), self.st(colour)));
            }
            out.push(Span::styled(format!("{} ", m.series[s]), self.st(pal.text)));
            out.extend(self.flash(i, was.as_ref().map(|w| w[k].as_str()), &pct(v), self.st(colour)));
            if moves && m.labels.len() > 1 {
                let (glyph, role) = updown(d.round());
                out.push(Span::styled(format!(" {glyph}"), self.st(role.pick(pal))));
            }
        }
        out
    }

    pub(super) fn draw_share_area(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix, hovered: Option<usize>) {
        let pal = &self.palette;
        let n = m.labels.len();
        let shown = self.shown(i, m);
        let summary = share_summary(m, &shown);
        if r.height < 5 || r.width < 20 || shown.is_empty() {
            return self.draw_short(f, i, r, &PanelData::Matrix(m.clone()), &summary);
        }
        let motion = self.chart_motion(i);
        let before = match motion {
            Motion::Settle(b, _) => Some(b),
            _ => None,
        };
        let sh = shares(m, &shown, |l, s| m.values[l][s].map_or(0.0, |v| motion.settle(prior(before, &m.labels[l], &m.series[s]), v)));
        // The legend, latest shares and their moves, flashing the shares that changed.
        let legend = Line::from(fit_spans(self.share_legend(i, m, true, true), r.width));
        put_line(f.buffer_mut(), r.x, r.y, &legend, r.width);
        // Each entry hides its series when clicked.
        let said: String = legend.spans.iter().map(|s| s.content.as_ref()).collect();
        for &s in &shown {
            let entry = format!("{} {} ", self.series_mark(i, s), m.series[s]);
            if let Some(at) = said.find(&entry) {
                self.hit(Rect::new(r.x + width(&said[..at]), r.y, width(&entry), 1), Hit::Series(i, s));
            }
        }
        let foot = u16::from(r.height >= 8);
        let yw = 4;
        let g = Rect::new(r.x + yw + 1, r.y + 1, r.width - yw - 1, r.height - 2 - foot);
        let ph = usize::from(g.height);
        let (sel, hov) = self.picks(i, hovered);
        let at = |x: u16| if n == 1 || g.width < 2 { 0.0 } else { f64::from(x) / f64::from(g.width - 1) * (n - 1) as f64 };
        let buf = f.buffer_mut();
        for (t, label) in ["100%", "50%", "0%"].iter().enumerate() {
            let y = [g.y, g.y + g.height / 2, g.bottom() - 1][t];
            put(buf, r.x, y, &format!("{label:>4}"), yw, self.st(pal.muted));
            put(buf, g.x - 1, y, "┤", 1, self.st(pal.line));
        }
        // A point with no total has no shares: the columns nearest it stay
        // empty, however few fall to it, so the gap never rounds away.
        // Denser than the columns, a column passes over points: each empty
        // one keeps the column nearest it, and names it there.
        let empty: Vec<bool> = (0..n).map(|l| shown.iter().all(|&s| sh[l][s] <= 0.0)).collect();
        let mut gap_at: Vec<Option<usize>> = vec![None; usize::from(g.width)];
        if n > 1 {
            for l in (0..n).filter(|l| empty[*l]) {
                let x = (l as f64 / (n - 1) as f64 * f64::from(g.width - 1)).round() as usize;
                gap_at[x] = gap_at[x].or(Some(l));
            }
        }
        for x in 0..g.width {
            let t = at(x);
            let near = t.round() as usize;
            let gap = if empty[near] { Some(near) } else { gap_at[usize::from(x)] };
            self.hit(Rect::new(g.x + x, g.y, 1, g.height), Hit::Item(i, gap.unwrap_or(near)));
            if gap.is_some() {
                continue;
            }
            let (l0, fr) = (t.floor() as usize, t.fract());
            let l1 = (l0 + 1).min(n - 1);
            // Bottom to top in the series' order, each cell to the series
            // under its middle, so every column fills the height exactly.
            let mut cum = vec![0.0];
            for &s in &shown {
                let v = sh[l0][s] + (sh[l1][s] - sh[l0][s]) * fr;
                cum.push(cum.last().copied().unwrap_or(0.0) + v);
            }
            let total = cum.last().copied().unwrap_or(0.0);
            if total <= 0.0 {
                continue;
            }
            for row in 0..ph {
                let mid = (row as f64 + 0.5) / ph as f64 * total;
                let Some(k) = (0..shown.len()).find(|k| mid < cum[k + 1]) else { continue };
                let s = shown[k];
                let style = self.st(self.series_color(i, m, s));
                put(buf, g.x + x, g.y + (ph - 1 - row) as u16, self.series_mark(i, s), 1, style);
            }
        }
        // Labels under the plot: the first, the last and the one picked.
        let ly = g.bottom();
        let x_of = |l: usize| if n == 1 { g.x } else { g.x + ((l as f64 / (n - 1) as f64) * f64::from(g.width - 1)).round() as u16 };
        let picked = hov.or(sel).filter(|l| *l < n);
        let mut taken: Vec<(u16, u16)> = vec![];
        for l in picked.into_iter().chain([0, n - 1]) {
            // A label wider than the plot is cut to it first.
            let text = &trunc(&m.labels[l], usize::from(g.width));
            let tw = width(text);
            let x = x_of(l).saturating_sub(tw / 2).clamp(g.x, g.right() - tw);
            if taken.iter().any(|(a, z)| x < *z + 1 && x + tw + 1 > *a) {
                continue;
            }
            taken.push((x, x + tw));
            put(buf, x, ly, text, tw, self.label_style(l, sel, hov));
        }
        // In: the bands trace left to right together.
        self.unveil(f, i, g);
        if foot > 0 {
            let line = Line::from(Span::styled(fit_parts(&summary, r.width), self.st(pal.muted)));
            put_line(f.buffer_mut(), r.x, r.bottom() - 1, &line, r.width);
        }
    }
}
