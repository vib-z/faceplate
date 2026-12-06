//! Range bar: where a value sits between a low and a high, a row each:
//! `ACME 176.8 124.2 ├────────●──┊──┤ 198.2 61% of range ▲ +1.2%`. The
//! track is the row's own range, or with `shared` one axis for every row;
//! `bands` shade it; `┊` marks the open or the previous close. It is the
//! bullet's variant for a range instead of a target.

use super::*;
use super::super::motion::State;

/// `▲ +1.2%`: the move from the mark, when there is one.
fn from_mark(x: &c2::Range) -> Option<(&'static str, Role, String)> {
    let m = x.mark.filter(|m| *m != 0.0)?;
    let pct = ((x.value - m) / m.abs() * 1000.0).round() / 10.0;
    let (glyph, role) = updown(pct);
    Some((glyph, role, format!("{glyph} {}%", c2::signed(pct, &NumFmt::default()))))
}

/// Where a row sits, in words: `61% of range`, or `new high` when this
/// change took it past the high it had.
fn place(x: &c2::Range, was: Option<&c2::Range>) -> (String, bool) {
    match was {
        Some(w) if x.value >= x.high && w.value < w.high && x.high > x.low => ("new high".into(), true),
        Some(w) if x.value <= x.low && w.value > w.low && x.high > x.low => ("new low".into(), true),
        _ => (x.place(), false),
    }
}

/// `INITC at its high · HOOLI 8% of range · 6 rows`.
pub(super) fn range_summary(rows: &[c2::Range], fmt: &NumFmt) -> String {
    let mut parts = vec![];
    let ok: Vec<&c2::Range> = rows.iter().filter(|x| x.high > x.low).collect();
    if let Some(hi) = ok.iter().max_by(|a, b| a.at().total_cmp(&b.at())) {
        parts.push(if hi.at() >= 1.0 { format!("{} at its high {}", hi.label, fmt_num(hi.value, fmt)) } else { format!("highest {} {}", hi.label, hi.place()) });
    }
    if let Some(lo) = ok.iter().min_by(|a, b| a.at().total_cmp(&b.at())).filter(|_| ok.len() > 1) {
        parts.push(if lo.at() <= 0.0 { format!("{} at its low {}", lo.label, fmt_num(lo.value, fmt)) } else { format!("lowest {} {}", lo.label, lo.place()) });
    }
    parts.push(format!("{} {}", rows.len(), if rows.len() == 1 { "row" } else { "rows" }));
    parts.join(" · ")
}

/// A track `w` cells wide, `├` at `a` and `┤` at `b` (cells from the left,
/// `a` < `b`), `bands` as shades between them, `┊` at the mark and `●` at
/// the value; `drawn` cells of it so far, from the left.
#[allow(clippy::too_many_arguments)]
fn track(w: usize, a: usize, b: usize, bands: &[usize], mark: Option<usize>, value: Option<usize>, drawn: usize) -> Vec<&'static str> {
    (0..w)
        .map(|c| match c {
            c if c >= drawn => " ",
            c if Some(c) == value => "●",
            c if c == a => "├",
            c if c == b => "┤",
            c if c < a || c > b => " ",
            c if Some(c) == mark => "┊",
            c => ["─", "┄", "═"][bands.iter().filter(|e| **e <= c).count().min(2)],
        })
        .collect()
}

impl Dash {
    /// `ACME 176.8 ├──●───┤ 61% of range`, a row's one-line form.
    pub(super) fn range_bar_line(&self, i: usize, rows: &[c2::Range], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let x = &rows[0];
        let mut head = vec![Span::styled(format!("{} ", x.label), self.st(pal.text))];
        match self.tone(i, x.value) {
            Some((c, word)) => head.push(Span::styled(format!("{} {word}", fmt_num(x.value, fmt)), self.st(c).add_modifier(Modifier::BOLD))),
            None => head.push(Span::styled(fmt_num(x.value, fmt), self.st(self.panel_color(i)).add_modifier(Modifier::BOLD))),
        }
        let mini: String = {
            let at = |v: f64| ((v - x.low) / (x.high - x.low).max(f64::EPSILON) * 9.0).round().clamp(0.0, 9.0) as usize;
            track(10, 0, 9, &[], None, Some(at(x.value)), 10).concat()
        };
        let delta = from_mark(x).map(|(_, role, t)| Span::styled(format!(" {t}"), self.st(role.pick(pal))));
        let mut forms = vec![];
        let mut full = [head.clone(), vec![Span::styled(format!(" {mini}"), self.st(pal.line)), Span::styled(format!(" {}", x.place()), self.st(pal.text))]].concat();
        full.extend(delta.clone());
        forms.push(full);
        let mut words = [head.clone(), vec![Span::styled(format!(" {}", x.place()), self.st(pal.text))]].concat();
        words.extend(delta);
        forms.push(words);
        forms.push(head);
        forms.into_iter().find(|f| f.iter().map(Span::width).sum::<usize>() <= w).unwrap_or_else(|| vec![Span::styled(fmt_num(x.value, fmt), self.st(pal.text))])
    }

    /// New highs and lows since the last change, for toasts.
    pub(in crate::dash::ui) fn charts2_news(&self, i: usize) -> Vec<(State, String)> {
        let p = &self.dash.panels[i];
        match (&self.panels[i].data, &self.panels[i].before) {
            (Ok(PanelData::Charts2(Data::Ranges(now))), Some(PanelData::Charts2(Data::Ranges(old)))) => now
                .iter()
                .filter_map(|x| {
                    let (word, new) = place(x, old.iter().find(|o| o.label == x.label));
                    new.then(|| (State::Done, format!("{}: {} {} {word}", p.title, x.label, fmt_num(x.value, &p.fmt))))
                })
                .collect(),
            _ => vec![],
        }
    }

    pub(super) fn draw_range_bars(&self, f: &mut Frame, i: usize, r: Rect, rows: &[c2::Range], hovered: Option<usize>) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let fmt = &p.fmt;
        let shared = p.chart.c2.as_ref().is_some_and(|c| c.shared);
        let n = rows.len();
        let summary = range_summary(rows, fmt);
        if r.height < 2 || r.width < 24 {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Ranges(rows.to_vec())), &summary);
        }
        let motion = self.chart_motion(i);
        let old = match motion {
            Motion::Settle(PanelData::Charts2(Data::Ranges(o)), _) => Some(o),
            _ => self.panels[i].before.as_ref().and_then(|b| match b {
                PanelData::Charts2(Data::Ranges(o)) => Some(o),
                _ => None,
            }),
        };
        let was = |x: &c2::Range| old.and_then(|o| o.iter().find(|y| y.label == x.label));
        let (sel, hov) = self.picks(i, hovered);
        // An axis over the rows when they share one and there is room.
        let (lo, hi) = rows.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x.low).min(x.value), b.max(x.high).max(x.value)));
        let head = u16::from(shared && usize::from(r.height) > n + 1);
        let sh = u16::from(usize::from(r.height) > n + usize::from(head));
        let view = usize::from(r.height - sh - head).min(n);
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(n - view);
        // Columns: label, value, own ends (unless shared), the track, where it sits and its move.
        let lw = rows.iter().map(|x| width(&x.label)).max().unwrap_or(0).min(r.width / 4);
        // A column for `warn` or `bad` when any row is past a line, so values stay aligned.
        let ww = rows.iter().filter_map(|x| self.tone(i, x.value)).map(|t| width(t.1) + 1).max().unwrap_or(0);
        let vw = rows.iter().map(|x| width(&fmt_num(x.value, fmt))).max().unwrap_or(1) + ww;
        let ends = |x: &c2::Range| (fmt_num(x.low, fmt), fmt_num(x.high, fmt));
        let ew = if shared { (0, 0) } else { rows.iter().map(|x| ends(x)).fold((0, 0), |(a, b), (l, h)| (a.max(width(&l)), b.max(width(&h)))) };
        let places: Vec<(String, bool)> = rows.iter().map(|x| place(x, was(x))).collect();
        let pw = places.iter().map(|x| width(&x.0)).max().unwrap_or(0);
        let dw = rows.iter().filter_map(|x| from_mark(x).map(|d| width(&d.2))).max().unwrap_or(0);
        let fixed = |e: bool, pl: bool, d: bool| lw + 1 + vw + 1 + if e && !shared { ew.0 + ew.1 + 2 } else { 0 } + if pl { pw + 1 } else { 0 } + if d && dw > 0 { dw + 1 } else { 0 };
        // Numbers too wide to leave a track of ten cells: the short form.
        let Some((show_ends, show_place, show_delta)) = [(true, true, true), (false, true, true), (false, true, false), (false, false, false)]
            .into_iter()
            .find(|(e, pl, d)| r.width >= fixed(*e, *pl, *d) + 10)
        else {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Ranges(rows.to_vec())), &summary);
        };
        let tw = usize::from(r.width.saturating_sub(fixed(show_ends, show_place, show_delta))).min(48);
        let tx = r.x + lw + 1 + vw + 1 + if show_ends && !shared { ew.0 + 1 } else { 0 };
        let cell = |v: f64, a: f64, b: f64| (c2::along(v, a, b) * (tw - 1) as f64).round().clamp(0.0, (tw - 1) as f64) as usize;
        // In: the tracks trace left to right, then the markers slide from the low to their value.
        let drawn = (grow::stage(motion.entering(), 0.0, 0.6) * tw as f64).ceil() as usize;
        let slide = grow::stage(motion.entering(), 0.4, 1.0);
        let buf = f.buffer_mut();
        if head > 0 {
            let (l, h) = (fmt_num(lo, fmt), fmt_num(hi, fmt));
            put(buf, tx, r.y, &l, width(&l), self.st(pal.muted));
            put(buf, (tx + tw as u16).saturating_sub(width(&h)), r.y, &h, width(&h), self.st(pal.muted));
        }
        let few = grow::few_changed(rows.iter().filter(|x| was(x).is_some_and(|w| w.value != x.value)).count(), n);
        for (row, k) in (offset..offset + view).enumerate() {
            let x = &rows[k];
            let y = r.y + head + row as u16;
            let (a, b) = if shared { (lo, hi) } else { (x.low, x.high) };
            let shown = if motion.entering() < grow::ENTRANCE {
                x.low * (1.0 - slide) + x.value * slide
            } else {
                motion.settle(was(x).map(|w| w.value), x.value)
            };
            let marker = (slide > 0.0 || motion.entering() >= grow::ENTRANCE).then(|| cell(shown, a, b));
            let bands: Vec<usize> = p.chart.bands.iter().map(|e| cell(*e, a, b)).collect();
            let cells = track(tw, cell(x.low, a, b), cell(x.high, a, b), &bands, x.mark.map(|m| cell(m, a, b)), marker, drawn.min(tw));
            put(buf, r.x, y, &format!("{:<w$}", trunc(&x.label, lw as usize), w = lw as usize), lw, self.label_style(k, sel, hov));
            let value = fmt_num(x.value, fmt);
            // Past a line: the value in its colour, the word beside it, held at rest.
            let tone = self.tone(i, x.value).map(|(c, word)| (self.st(c).add_modifier(self.alarm(i, Some(x.value), was(x).map(|w| w.value), self.tick())), word));
            let mut spans = vec![Span::raw(" ".repeat(usize::from(vw - ww - width(&value))))];
            spans.extend(self.flash(i, was(x).map(|w| fmt_num(w.value, fmt)).as_deref().filter(|_| few), &value, tone.map_or(self.st(pal.text), |t| t.0)));
            if let Some((style, word)) = tone {
                spans.push(Span::styled(format!(" {word:<w$}", w = usize::from(ww - 1)), style));
            }
            put_line(buf, r.x + lw + 1, y, &Line::from(spans), vw);
            if show_ends && !shared {
                let (l, h) = ends(x);
                put(buf, tx - 1 - width(&l), y, &l, width(&l), self.st(pal.muted));
                put(buf, tx + tw as u16 + 1, y, &h, width(&h), self.st(pal.muted));
            }
            for (c, g) in cells.iter().enumerate() {
                let style = match *g {
                    "●" if hov == Some(k) || sel == Some(k) => self.st(pal.accent),
                    "●" => self.st(self.panel_color(i)),
                    "┊" => self.st(pal.text),
                    _ => self.st(pal.line),
                };
                put(buf, tx + c as u16, y, g, 1, style);
            }
            let mut ax = tx + tw as u16 + 1 + if show_ends && !shared { ew.1 + 1 } else { 0 };
            if show_place {
                let (word, new) = &places[k];
                let style = if *new { self.st(pal.accent).add_modifier(self.event_pulse(i)) } else { self.st(pal.text) };
                put(buf, ax, y, word, width(word), style);
                ax += pw + 1;
            }
            if show_delta && let Some((_, role, t)) = from_mark(x) {
                put(buf, ax, y, &t, width(&t), self.st(role.pick(pal)));
            }
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
        if sh > 0 {
            put(f.buffer_mut(), r.x, r.bottom() - 1, &fit_parts(&summary, r.width), r.width, self.st(pal.muted));
        }
    }
}
