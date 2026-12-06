//! Metric tabs: a strip of cards, one per series of a chart, each with its
//! number over the chart's window and its change. The chosen card is
//! bracketed and underlined, and its chart shows only that series. `←` `→`
//! or a click choose another: the underline slides to it in four steps and
//! the chart retraces from the left.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use serde_json::{Value, json};

use super::{cells, fit_parts, fit_spans};
use crate::dash::blocks::{self as b, Metric};
use crate::dash::mapping::{Format, NumFmt, fmt_num};
use crate::dash::model::PanelData;
use crate::dash::ui::motion::wipe;
use crate::dash::ui::{Dash, Effect, Hit};
use crate::motion as m;

/// Cards narrower than this stack as rows.
const CARD_MIN: u16 = 14;

/// A number as a card writes it: rounded like the exact value while it
/// settles, so a sum of whole numbers never shows a fraction.
fn write(v: f64, exact: f64, fmt: &NumFmt) -> String {
    let v = if exact.fract() == 0.0 { v.round() } else { v };
    fmt_num(v, fmt)
}

/// The short form a one-line strip uses: 24.8k for big plain numbers.
fn short(v: f64, fmt: &NumFmt) -> String {
    let compact = matches!(fmt.format, Format::Number | Format::Int) && v.abs() >= 10_000.0;
    let fmt = if compact { NumFmt { format: Format::Compact, ..fmt.clone() } } else { fmt.clone() };
    fmt_num(v, &fmt)
}

impl Dash {
    /// The panel metric tabs panel `i` drives, when it is on this board.
    pub(super) fn driven(&self, i: usize) -> Option<usize> {
        let t = self.dash.panels[i].blocks.tabs.as_ref()?;
        (t.drives < self.dash.panels.len() && t.drives != i && self.dash.panels[t.drives].title == t.driven)
            .then_some(t.drives)
    }

    /// The metric tabs panels that drive chart `d`.
    pub(super) fn tabs_of(&self, d: usize) -> Vec<usize> {
        (0..self.dash.panels.len()).filter(|&t| self.driven(t) == Some(d)).collect()
    }

    fn metrics_in(&self, i: usize, d: Option<&PanelData>) -> Vec<Metric> {
        let p = &self.dash.panels[i];
        match (&p.blocks.tabs, d) {
            (Some(t), Some(d)) => b::metrics(t, &p.fmt, d, self.prior_data(i)),
            _ => vec![],
        }
    }

    /// Panel `i`'s cards now and before its last change, reduced once a
    /// revision of its data: a draw reads them and reduces nothing.
    fn with_cards<R>(&self, i: usize, f: impl FnOnce(&[Metric], &[Metric]) -> R) -> R {
        let rev = self.panels[i].rev;
        if self.blocks.cards.borrow().get(&i).is_none_or(|c| c.0 != rev) {
            let now = self.metrics_in(i, self.panels[i].data.as_ref().ok());
            let before = self.metrics_in(i, self.panels[i].before.as_ref());
            self.blocks.cards.borrow_mut().insert(i, (rev, now, before));
        }
        let cards = self.blocks.cards.borrow();
        let (_, now, before) = &cards[&i];
        f(now, before)
    }

    pub(super) fn metrics_of(&self, i: usize) -> Vec<Metric> {
        self.with_cards(i, |now, _| now.to_vec())
    }

    /// Card `k`'s number before the last change.
    fn value_before(&self, i: usize, k: usize) -> Option<f64> {
        self.with_cards(i, |_, before| before.get(k).and_then(|c| c.value))
    }

    fn card_of(&self, i: usize) -> usize {
        self.blocks.tab.get(&i).map_or(0, |t| t.0)
    }

    /// Show only the chosen card's series on the chart it drives: a
    /// column chart evaluates that series alone, the others hide the rest.
    /// The card is kept by what it is: a spec card by its place among the
    /// spec's cards (titles may repeat), a card made per series by its
    /// series, so new data that reorders the series keeps it. If its series
    /// is gone, the first card shows and the footer says so.
    pub(super) fn drive(&mut self, i: usize) {
        let Some(d) = self.driven(i) else { return };
        let metrics = self.metrics_of(i);
        let own = self.dash.panels[i].blocks.tabs.as_ref().is_some_and(|t| !t.cards.is_empty());
        let k = match self.blocks.tab.get(&i) {
            Some((k, _)) if own => (*k).min(metrics.len().saturating_sub(1)),
            Some((_, series)) => match metrics.iter().position(|c| &c.series == series) {
                Some(k) => k,
                None => {
                    if let Some(first) = metrics.first() {
                        let note = format!("{}: {series} is no longer in the data, so {} shows", self.dash.panels[i].title, first.title);
                        self.status = Some((note, false));
                    }
                    0
                }
            },
            None => 0,
        };
        let Some(card) = metrics.get(k) else { return };
        self.blocks.tab.insert(i, (k, card.series.clone()));
        let all = self.dash.panels[i].blocks.tabs.as_ref().map_or(vec![], |t| t.all.clone());
        if !all.is_empty() {
            let shown: Vec<_> = all.into_iter().filter(|(_, n)| *n == card.series).collect();
            let names = |s: &[(crate::dash::mapping::Expr, String)]| s.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>();
            if !shown.is_empty() && names(&shown) != names(&self.dash.panels[d].chart.series) {
                self.dash.panels[d].chart.series = shown;
                self.reevaluate(d);
            }
            return;
        }
        // Every series the chart has but the card's, with a card or not.
        let Ok(crate::dash::model::PanelData::Matrix(m)) = &self.panels[d].data else { return };
        let hide = m.series.iter().filter(|s| **s != card.series).cloned().collect();
        self.charts.hidden.insert(d, hide);
    }

    pub(super) fn choose_tab(&mut self, i: usize, k: usize) {
        let from = self.card_of(i);
        if k >= self.metrics_of(i).len() || k == from {
            return;
        }
        let series = self.metrics_of(i)[k].series.clone();
        self.blocks.tab.insert(i, (k, series));
        self.drive(i);
        let chart = self.driven(i);
        self.switched(i, from, chart);
    }

    pub(super) fn tabs_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        self.dash.panels.get(i)?.blocks.tabs.as_ref()?;
        let at = self.card_of(i);
        let to = match k.code {
            KeyCode::Left => at.checked_sub(1)?,
            KeyCode::Right => at + 1,
            _ => return None,
        };
        self.choose(i, to);
        Some(None)
    }

    /// Card `k`'s number as drawn (settling in eighths on its entrance and
    /// after a change) and exact.
    fn card_value(&self, i: usize, k: usize, now: &Metric) -> Option<(f64, f64)> {
        let v = now.value?;
        if let Some(s) = self.entry(i).filter(|s| *s < m::SETTLE) {
            return Some((m::settle(0.0, v, s), v));
        }
        let before = self.value_before(i, k);
        Some(match (self.since(i, self.tick()), before) {
            (Some(s), Some(b)) if s < m::SETTLE => (m::settle(b, v, s), v),
            _ => (v, v),
        })
    }

    /// The card's number in spans: bold from the first changed digit for
    /// 300 ms after a change; the short form (24.8k) when the whole number
    /// is wider than `room`.
    fn card_spans(&self, i: usize, k: usize, c: &Metric, base: Style, room: u16) -> Vec<Span<'static>> {
        let Some((shown, exact)) = self.card_value(i, k, c) else {
            return vec![Span::styled("—", self.st(self.palette.muted))];
        };
        let old = self.value_before(i, k);
        let mut text = write(shown, exact, &c.fmt);
        let mut was = old.map(|o| write(o, o, &c.fmt));
        if cells(&text) > room {
            text = short(shown, &c.fmt);
            was = old.map(|o| short(o, &c.fmt));
        }
        self.flash(i, was.as_deref(), &text, base)
    }

    fn card_delta(&self, c: &Metric) -> Option<Span<'static>> {
        let (t, o) = b::delta(c.value?, c.prior)?;
        Some(Span::styled(t, self.st(self.tone_of(o))))
    }

    /// The window the cards cover, when their chart has a range.
    fn window_words(&self, i: usize) -> Option<(String, String)> {
        let r = self.dash.panels[i].blocks.range.as_ref()?;
        Some((r.span().words(), r.span().name.clone()))
    }

    /// A card in words: `Desktop · 24,828 · ▲ +8.1% vs prior 30d (22,960)`.
    fn card_words(&self, i: usize, c: &Metric) -> Vec<String> {
        let mut parts = vec![c.title.clone(), c.value.map_or("no value".into(), |v| fmt_num(v, &c.fmt))];
        let window = self.window_words(i);
        if let (Some(v), Some(p)) = (c.value, c.prior)
            && let Some((d, _)) = b::delta(v, Some(p))
        {
            let name = window.as_ref().map_or(String::new(), |w| format!(" {}", w.1));
            parts.push(format!("{d} vs prior{name} ({})", fmt_num(p, &c.fmt)));
        }
        if let Some((words, _)) = window {
            parts.push(words);
        }
        parts
    }

    /// The bottom border: the chosen card in words.
    pub(super) fn tabs_caption(&self, i: usize, width: u16) -> Option<String> {
        let metrics = self.metrics_of(i);
        let c = metrics.get(self.card_of(i))?;
        Some(fit_parts(self.card_words(i, c), width.saturating_sub(6) as usize))
    }

    /// The caption while the pointer is on card `k`.
    pub(super) fn card_caption(&self, i: usize, k: usize, width: u16) -> Option<String> {
        let metrics = self.metrics_of(i);
        let c = metrics.get(k)?;
        let mut parts = self.card_words(i, c);
        parts.push(if k == self.card_of(i) { "on show".into() } else { "click to show".into() });
        Some(fit_parts(parts, width.saturating_sub(6) as usize))
    }

    /// `● Desktop 24.8k ▲ +8.1% · Mobile 25.0k ▼ −2.0%`, then the arrows
    /// alone when every card does not fit with its change, whole cards only.
    pub(super) fn tabs_line(&self, i: usize, w: usize) -> Option<Vec<Span<'static>>> {
        let pal = &self.palette;
        let metrics = self.metrics_of(i);
        let chosen = self.card_of(i);
        let parts = |whole: bool| -> Vec<Vec<Span<'static>>> {
            metrics
                .iter()
                .enumerate()
                .map(|(k, c)| {
                    let mut part = vec![];
                    if k == chosen {
                        part.push(Span::styled("● ", self.st(pal.accent)));
                    }
                    part.push(Span::styled(c.title.clone(), self.st(if k == chosen { pal.text } else { pal.muted })));
                    part.push(Span::raw(" "));
                    let v = c.value.map_or("—".into(), |v| short(v, &c.fmt));
                    part.push(Span::styled(v, self.st(pal.text).add_modifier(if k == chosen { Modifier::BOLD } else { Modifier::empty() })));
                    if let Some(d) = self.card_delta(c) {
                        let change: String = if whole { d.content.to_string() } else { d.content.chars().take(1).collect() };
                        part.push(Span::styled(format!(" {change}"), d.style));
                    }
                    part
                })
                .collect()
        };
        let whole = parts(true);
        let wide = whole.iter().flatten().map(Span::width).sum::<usize>() + 3 * whole.len().saturating_sub(1);
        Some(fit_spans(self, if wide <= w { whole } else { parts(false) }, 1, w))
    }

    pub(super) fn tabs_json(&self, i: usize, o: &mut Value) {
        if self.dash.panels[i].blocks.tabs.is_none() {
            return;
        }
        let metrics = self.metrics_of(i);
        o["cards"] = metrics
            .iter()
            .map(|c| {
                json!({
                    "title": c.title,
                    "series": c.series,
                    "value": c.value,
                    "prior": c.prior,
                    "delta": c.value.and_then(|v| b::delta(v, c.prior)).map(|d| d.0),
                })
            })
            .collect();
        o["selected"] = json!(metrics.get(self.card_of(i)).map(|c| c.title.clone()));
        o["drives"] = json!(self.driven(i).map(|d| self.dash.panels[d].title.clone()));
    }

    /// The strip, in `inner`: cards side by side (title, number and change,
    /// the underline), stacked as rows when they are too narrow, one line
    /// in a one-row box.
    pub(in crate::dash::ui) fn draw_metric_tabs(&self, f: &mut Frame, i: usize, inner: Rect) {
        let metrics = self.metrics_of(i);
        let n = metrics.len() as u16;
        if n == 0 || inner.height == 0 {
            return;
        }
        if inner.height == 1 {
            let line = self.compact_line(i, inner.width);
            f.render_widget(ratatui::widgets::Paragraph::new(line), inner);
            return;
        }
        if inner.width / n < CARD_MIN {
            return self.draw_card_rows(f, i, inner, &metrics);
        }
        let pal = &self.palette;
        let chosen = self.card_of(i);
        let cw = inner.width / n;
        let span = |k: u16| (inner.x + k * cw, if k + 1 == n { inner.width - k * cw } else { cw });
        let strong = self.st(pal.accent).add_modifier(Modifier::BOLD);
        let tall = inner.height >= 3;
        for (k, c) in metrics.iter().enumerate() {
            let (x, w) = span(k as u16);
            let buf = f.buffer_mut();
            if k > 0 {
                for y in 0..if tall { 2 } else { 1 } {
                    buf.set_string(x, inner.y + y, "│", self.st(pal.line));
                }
            }
            let hovered = self.hover == Some(Hit::Choice(i, k));
            let title_style = match () {
                _ if k == chosen => strong,
                _ if hovered => self.st(pal.accent).add_modifier(Modifier::UNDERLINED),
                _ => self.st(pal.muted),
            };
            let room = w.saturating_sub(4) as usize;
            let title = crate::dash::ui::compact::cut_words(&c.title, room);
            let (open, close) = if k == chosen { ("[", "]") } else { (" ", " ") };
            let head = vec![Span::styled(open, strong), Span::styled(title.clone(), title_style), Span::styled(close, strong)];
            let delta = self.card_delta(c).map(|d| vec![Span::raw("  "), d]).unwrap_or_default();
            if tall {
                buf.set_line(x + 1, inner.y, &Line::from(head), w - 1);
                let value = self.card_spans(i, k, c, self.st(pal.text), w.saturating_sub(3));
                buf.set_line(x + 2, inner.y + 1, &fit_line(vec![value, delta], w.saturating_sub(3)), w - 2);
            } else {
                let room = w.saturating_sub(3 + cells(&title) + 2);
                let value = self.card_spans(i, k, c, self.st(pal.text), room);
                buf.set_line(x + 1, inner.y, &fit_line(vec![head, vec![Span::raw(" ")], value, delta], w - 1), w - 1);
            }
            self.hit(Rect::new(x, inner.y, w, inner.height), Hit::Choice(i, k));
        }
        let y = inner.y + if tall { 2 } else { 1 };
        self.chrome_row(Rect::new(inner.x, y, inner.width, 1));
        let bar = |k: usize| {
            let (x, w) = span(k as u16);
            (f64::from(x + 1), f64::from(w.saturating_sub(2)))
        };
        let (x, w) = bar(chosen);
        let pos = |s: u64, from: usize| {
            let (x0, w0) = bar(from);
            let u = wipe::along(Some(s), wipe::SLIDE);
            (x0 + (x - x0) * u, w0 + (w - w0) * u)
        };
        let buf = f.buffer_mut();
        let mut draw = |x: f64, w: f64, st: Style| {
            let (x, w) = (x.round() as u16, w.round() as u16);
            buf.set_string(x, y, "━".repeat(w as usize), st);
        };
        let accent = self.st(pal.accent);
        if let Some(s) = self.entry(i) {
            let shown = wipe::trace(w as usize, wipe::RETRACE, 1, Some(s));
            draw(x, shown as f64, accent);
        } else if let Some((s, from)) = self.since_switch(i, wipe::SLIDE) {
            let (tx, tw) = if s == 0 { bar(from) } else { pos(s - 1, from) };
            draw(tx, tw, self.st(pal.line).add_modifier(Modifier::DIM));
            let (nx, nw) = pos(s, from);
            draw(nx, nw, accent);
        } else {
            draw(x, w, accent);
        }
    }

    /// Cards as rows, for a narrow box: `▌[Desktop]  24,828 ▲ +8.1%`. The
    /// rows scroll to keep the chosen card in sight.
    fn draw_card_rows(&self, f: &mut Frame, i: usize, inner: Rect, metrics: &[Metric]) {
        let pal = &self.palette;
        let chosen = self.card_of(i);
        let rows = inner.height as usize;
        let top = chosen.saturating_sub(rows.saturating_sub(1)).min(metrics.len().saturating_sub(rows));
        let tw = metrics.iter().map(|c| cells(&c.title)).max().unwrap_or(0) + 2;
        let strong = self.st(pal.accent).add_modifier(Modifier::BOLD);
        for (row, (k, c)) in metrics.iter().enumerate().skip(top).take(rows).enumerate() {
            let y = inner.y + row as u16;
            let mark = if k == chosen { Span::styled("▌", self.st(pal.accent)) } else { Span::raw(" ") };
            let title = if k == chosen {
                Span::styled(format!("[{}]", c.title), strong)
            } else {
                Span::styled(format!(" {} ", c.title), self.st(pal.muted))
            };
            let pad = Span::raw(" ".repeat((tw.saturating_sub(cells(&title.content)) + 1) as usize));
            let room = inner.width.saturating_sub(tw + 2);
            let value = self.card_spans(i, k, c, self.st(pal.text), room);
            let delta = self.card_delta(c).map(|d| vec![Span::raw(" "), d]).unwrap_or_default();
            let line = fit_line(vec![vec![mark, title, pad], value, delta], inner.width);
            f.buffer_mut().set_line(inner.x, y, &line, inner.width);
            self.hit(Rect::new(inner.x, y, inner.width, 1), Hit::Choice(i, k));
        }
    }
}

/// Parts in order while they fit `w` cells; a part that does not fit goes
/// whole with every part after it, never half a number.
fn fit_line(parts: Vec<Vec<Span<'static>>>, w: u16) -> Line<'static> {
    let mut out = vec![];
    let mut x = 0;
    for part in parts {
        let pw: u16 = part.iter().map(|s| s.width() as u16).sum();
        if x + pw > w {
            break;
        }
        x += pw;
        out.extend(part);
    }
    Line::from(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::ui::blocks::tests::{at, fed, key, problem, visitors};
    use crate::dash::ui::body::tests::screen;
    use serde_json::json;

    const TABS: &str = r#"
[[panel]]
title = "Traffic"
kind = "metric_tabs"
drives = "visitors"
cards = [
  { series = "desktop", title = "Desktop" },
  { series = "mobile", title = "Mobile" },
  { series = "desktop", title = "Busiest day", agg = "max" },
]

[[panel]]
id = "visitors"
title = "Visitors"
source = "s"
kind = "area"
label = "days[].date | day"
series = ["days[].desktop", "days[].mobile"]
ranges = ["7d", "30d", "90d"]
range_by = "days[].date"
range = "30d"
"#;

    fn sum(days: &[Value], key: &str) -> f64 {
        days.iter().map(|r| r[key].as_f64().unwrap()).sum()
    }

    fn hidden(d: &Dash) -> Vec<String> {
        let mut h: Vec<String> = d.charts.hidden.get(&1).into_iter().flatten().cloned().collect();
        h.sort();
        h
    }

    /// Review finding 17: on a metric strip with a previous sample, a draw
    /// reduces no series; the cards' numbers are reduced once a change.
    #[test]
    fn a_draw_reduces_no_series_once_the_data_is_in() {
        let mut d = fed(TABS, visitors(), 100);
        let mut newer = visitors();
        newer["days"][90]["desktop"] = json!(999);
        let result = json!({"content": [{"type": "text", "text": newer.to_string()}]});
        d.set_fetched(0, crate::dash::ui::Fetched { at: crate::views::now(), result });
        assert!(d.panels[0].before.is_some(), "a previous sample");
        screen(&d, 160, 40);
        let runs = || b::REDUCED.with(|n| n.get());
        let before = runs();
        for frame in 101..104 {
            at(&d, frame);
            screen(&d, 160, 40);
        }
        assert_eq!(runs() - before, 0, "three draws reduced again");
    }

    /// Review finding 9: the chosen card is kept by its title, so a refresh
    /// that reorders the cards keeps it; one that drops it falls back to
    /// the first card and says so.
    #[test]
    fn a_refresh_that_reorders_the_cards_keeps_the_chosen_one() {
        let spec = r#"
[[panel]]
title = "Tabs"
kind = "metric_tabs"
drives = "chart"

[[panel]]
id = "chart"
title = "Chart"
source = "s"
kind = "line"
group_by = "rows[].day"
split_by = "rows[].name"
value = "rows[].n"
agg = "sum"
"#;
        let alpha = json!({"day": "a", "name": "Alpha", "n": 2});
        let beta = json!({"day": "a", "name": "Beta", "n": 7});
        let mut d = fed(spec, json!({"rows": [alpha, beta]}), 100);
        key(&mut d, KeyCode::Right);
        let chosen = |d: &Dash| d.metrics_of(0)[d.card_of(0)].title.clone();
        assert_eq!((chosen(&d), hidden(&d)), ("Beta".to_string(), vec!["Alpha".to_string()]));
        let refresh = |d: &mut Dash, rows: Value| {
            let result = json!({"content": [{"type": "text", "text": json!({"rows": rows}).to_string()}]});
            d.set_fetched(0, crate::dash::ui::Fetched { at: crate::views::now(), result });
        };
        refresh(&mut d, json!([beta, alpha]));
        assert_eq!((chosen(&d), hidden(&d)), ("Beta".to_string(), vec!["Alpha".to_string()]));
        assert_eq!(d.status, None);
        refresh(&mut d, json!([alpha]));
        assert_eq!(chosen(&d), "Alpha");
        assert_eq!(d.status, Some(("Tabs: Beta is no longer in the data, so Alpha shows".to_string(), false)));
    }

    /// Review finding 8: the chosen card's series is the only one its chart
    /// shows, a series without a card included, and the chart, the card and
    /// the tabs panel give one total.
    /// Verify finding 4: two cards titled alike stay two cards. Codex's
    /// board: Alpha and Beta both titled "Same"; Right reaches Beta, total
    /// 30, and a refresh keeps it.
    #[test]
    fn cards_with_one_title_are_still_each_reachable() {
        let spec = r#"
[[panel]]
title = "Tabs"
kind = "metric_tabs"
drives = "chart"
cards = [{ series = "alpha", title = "Same" }, { series = "beta", title = "Same" }]

[[panel]]
id = "chart"
title = "Chart"
source = "s"
kind = "line"
label = "rows[].day"
series = ["rows[].alpha", "rows[].beta"]
ranges = ["7d", "all"]
range_by = "rows[].date"
"#;
        let rows = json!({"rows": [
            {"day": "a", "date": "2026-02-04", "alpha": 2, "beta": 10},
            {"day": "b", "date": "2026-02-05", "alpha": 3, "beta": 20},
        ]});
        let mut d = fed(spec, rows.clone(), 100);
        d.focus = 0;
        key(&mut d, KeyCode::Right);
        let total = |d: &Dash| crate::dash::json_view(d)["panels"][1]["range"]["total"].clone();
        assert_eq!((d.card_of(0), hidden(&d), total(&d)), (1, vec!["alpha".to_string()], json!(30.0)));
        let result = json!({"content": [{"type": "text", "text": rows.to_string()}]});
        d.set_fetched(0, crate::dash::ui::Fetched { at: crate::views::now(), result });
        assert_eq!((d.card_of(0), total(&d)), (1, json!(30.0)), "a refresh keeps the second");
    }

    #[test]
    fn a_series_without_a_card_hides_too_and_the_totals_agree() {
        let spec = r#"
[[panel]]
title = "Tabs"
kind = "metric_tabs"
drives = "chart"
cards = [{ series = "alpha", title = "ALPHA" }, { series = "beta", title = "BETA" }]

[[panel]]
id = "chart"
title = "Chart"
source = "s"
kind = "line"
label = "rows[].day"
series = ["rows[].alpha", "rows[].beta", "rows[].gamma"]
ranges = ["7d", "all"]
range_by = "rows[].date"
"#;
        let rows = json!({"rows": [
            {"day": "a", "date": "2026-02-04", "alpha": 2, "beta": 10, "gamma": 90},
            {"day": "b", "date": "2026-02-05", "alpha": 3, "beta": 20, "gamma": 100},
        ]});
        let mut d = fed(spec, rows, 100);
        assert_eq!(hidden(&d), ["beta", "gamma"]);
        let totals = |d: &Dash| {
            let o = crate::dash::json_view(d);
            (d.metrics_of(0)[d.card_of(0)].value, o["panels"][0]["range"]["total"].clone(), o["panels"][1]["range"]["total"].clone())
        };
        assert_eq!(totals(&d), (Some(5.0), json!(5.0), json!(5.0)));
        d.choose_tab(0, 1);
        assert_eq!(hidden(&d), ["alpha", "gamma"]);
        assert_eq!(totals(&d), (Some(30.0), json!(30.0), json!(30.0)));
    }

    #[test]
    fn the_cards_reduce_each_series_over_the_charts_window_and_compare_the_one_before() {
        let d = fed(TABS, visitors(), 100);
        let days = visitors()["days"].as_array().unwrap().clone();
        let cards = d.metrics_of(0);
        assert_eq!(cards.len(), 3);
        assert_eq!(cards[0].value, Some(sum(&days[61..], "desktop")));
        assert_eq!(cards[0].prior, Some(sum(&days[31..61], "desktop")));
        assert_eq!(cards[1].value, Some(sum(&days[61..], "mobile")));
        let max = days[61..].iter().map(|r| r["desktop"].as_f64().unwrap()).fold(0.0, f64::max);
        assert_eq!(cards[2].value, Some(max));
        // The chosen card's series is the only one its chart shows.
        assert_eq!(hidden(&d), ["mobile"]);
        // Without cards, one per series of the chart, summed.
        let plain = TABS.replace("cards = [\n  { series = \"desktop\", title = \"Desktop\" },\n  { series = \"mobile\", title = \"Mobile\" },\n  { series = \"desktop\", title = \"Busiest day\", agg = \"max\" },\n]\n", "");
        let d = fed(&plain, visitors(), 100);
        let titles: Vec<String> = d.metrics_of(0).into_iter().map(|c| c.title).collect();
        assert_eq!(titles, ["desktop", "mobile"]);
    }

    #[test]
    fn tabs_on_a_column_chart_show_one_series_at_a_time() {
        let spec = TABS.replace("kind = \"area\"", "kind = \"column_chart\"");
        let mut d = fed(&spec, visitors(), 100);
        d.hold_still();
        let days = visitors()["days"].as_array().unwrap().clone();
        let shown = |d: &Dash| d.dash.panels[1].chart.series.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>();
        let chart = |d: &Dash| d.panels[1].data.as_ref().map(|x| x.json(&d.dash.panels[1].fmt)).unwrap();
        assert_eq!(shown(&d), ["desktop"], "the chart starts on the first card's series");
        let before = chart(&d);
        // The cards still read every series.
        assert_eq!(d.metrics_of(0)[1].value, Some(sum(&days[61..], "mobile")));
        d.focus = 0;
        key(&mut d, KeyCode::Right);
        assert_eq!(shown(&d), ["mobile"]);
        assert_ne!(chart(&d), before, "the chart evaluates the series chosen");
        assert!(screen(&d, 100, 24).contains("[Mobile"), "the card is bracketed");
        assert!(problem(&spec.replace("series = [\"days[].desktop\", \"days[].mobile\"]", "value = \"days[].desktop\"\nsplit_by = \"days[].date\"")).contains("names its series"));
    }

    #[test]
    fn a_card_chosen_by_key_or_click_swaps_the_chart_and_the_chart_range_moves_the_cards() {
        let mut d = fed(TABS, visitors(), 100);
        d.focus = 0;
        key(&mut d, KeyCode::Right);
        assert_eq!(d.card_of(0), 1);
        assert_eq!(hidden(&d), ["desktop"]);
        key(&mut d, KeyCode::Right);
        key(&mut d, KeyCode::Right);
        assert_eq!(d.card_of(0), 2, "no wrap past the last card");
        d.click(Some(Hit::Choice(0, 0)));
        assert_eq!((d.card_of(0), hidden(&d)), (0, vec!["mobile".to_string()]));
        // The chart's range switches the cards' window too.
        d.click(Some(Hit::Choice(1, 0)));
        let days = visitors()["days"].as_array().unwrap().clone();
        assert_eq!(d.metrics_of(0)[0].value, Some(sum(&days[84..], "desktop")));
    }

    #[test]
    fn the_strip_draws_at_every_size_with_the_chosen_card_bracketed_and_underlined() {
        let mut d = fed(TABS, visitors(), 100);
        d.hold_still();
        let big = screen(&d, 160, 40);
        let rows: Vec<&str> = big.lines().collect();
        assert!(rows[2].contains("[Desktop]") && rows[2].contains(" Mobile ") && rows[2].contains("│"), "{big}");
        assert!(rows[3].contains("7,455  ▲ +9.9%") && rows[3].contains("6,455  ▲ +9.2%"), "{big}");
        let bar = rows[4].find('━').unwrap();
        assert!(bar < 10 && rows[4].matches('━').count() > 40, "underline under the first card: {}", rows[4]);
        assert!(rows[5].contains("Desktop · 7,455 · ▲ +9.9% vs prior 30d (6,785) · last 30 days"), "{big}");
        let mid = screen(&d, 60, 20);
        assert!(mid.contains("│ [Desktop]         │ Mobile"), "{mid}");
        let narrow = screen(&d, 40, 12);
        assert!(narrow.contains("▌[Desktop]") && narrow.contains("Busiest day"), "narrow cards stack as rows: {narrow}");
        let line: String = d.compact_line(0, 100).spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(line, "● Desktop 7,455 ▲ +9.9% · Mobile 6,455 ▲ +9.2% · Busiest day 335 ▲ +14.7%", "every change, with room");
        let line: String = d.compact_line(0, 60).spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(line, "● Desktop 7,455 ▲ · Mobile 6,455 ▲ · Busiest day 335 ▲");
        let line: String = d.compact_line(0, 36).spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(line, "● Desktop 7,455 ▲ · Mobile 6,455 ▲", "whole cards only");
        let line: String = d.compact_line(0, 30).spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(line, "● Desktop 7,455 ▲");
        // Hover names a card's exact numbers.
        d.hover = Some(Hit::Choice(0, 1));
        assert!(screen(&d, 160, 40).contains("Mobile · 6,455 · ▲ +9.2% vs prior 30d (5,909) · last 30 days · click to show"));
    }

    #[test]
    fn the_cards_settle_in_then_the_underline_draws_and_a_choice_slides_it() {
        let d = fed(TABS, visitors(), 100);
        let value = |s: &str| -> f64 { s.lines().nth(3).unwrap().split_whitespace().nth(1).unwrap().replace(',', "").parse().unwrap() };
        let bar = |s: &str| s.lines().nth(4).unwrap().matches('━').count();
        // Entrance, on the board's shared clock: numbers settle up from
        // nothing while the underline waits a frame, then traces in.
        at(&d, 100);
        let first = screen(&d, 160, 40);
        assert!(value(&first) < 7455.0 && bar(&first) == 0, "{first}");
        at(&d, 101);
        let second = screen(&d, 160, 40);
        assert!(bar(&second) > 0 && bar(&second) < 30, "the underline draws in: {second}");
        at(&d, 100 + m::SETTLE);
        assert_eq!(value(&screen(&d, 160, 40)), 7455.0);
        at(&d, 100 + crate::dash::ui::motion::enter::ENTER);
        let rest = screen(&d, 160, 40);
        let whole = bar(&rest);
        assert!(whole > 40, "{rest}");
        // A choice slides the underline in steps with a dim trail, and the
        // chart retraces.
        let mut d = d;
        d.focus = 0;
        key(&mut d, KeyCode::Right);
        let starts: Vec<usize> = (0..5)
            .map(|s| {
                at(&d, 100 + m::SETTLE + wipe::RETRACE + s);
                let shown = screen(&d, 160, 40);
                shown.lines().nth(4).unwrap().chars().position(|c| c == '━').unwrap()
            })
            .collect();
        assert!(starts.windows(2).all(|w| w[0] <= w[1]) && starts[0] < starts[4], "slides right: {starts:?}");
        // Reduced motion: the rest frame at once.
        let mut still = fed(TABS, visitors(), 100);
        still.hold_still();
        still.focus = 0;
        key(&mut still, KeyCode::Right);
        let now = screen(&still, 160, 40);
        assert!(now.lines().nth(2).unwrap().contains("[Mobile]") && bar(&now) == whole, "{now}");
    }

    #[test]
    fn odd_links_and_odd_data_give_words_never_a_panic() {
        for (bad, why) in [
            (TABS.replace("drives = \"visitors\"", "drives = \"nope\""), "no panel has that id"),
            (TABS.replace("drives = \"visitors\"\n", ""), "need drives"),
            (TABS.replace("drives = \"visitors\"", "drives = \"visitors\"\nsource = \"s\""), "give no source"),
            (TABS.replace("{ series = \"mobile\", title = \"Mobile\" }", "{ series = \"tablet\" }"), "names no series"),
            (TABS.replace("series = [\"days[].desktop\", \"days[].mobile\"]", "value = \"days[].desktop\""), "shows one series"),
            (TABS.replace("kind = \"area\"\nlabel = \"days[].date | day\"\nseries = [\"days[].desktop\", \"days[].mobile\"]", "kind = \"kpi\"\nvalue = \"days[].desktop\""), "a line, area"),
        ] {
            let e = problem(&bad);
            assert!(e.contains(why), "{why}: {e}");
        }
        // No rows in the window: every card says so.
        let d = fed(TABS, json!({"days": []}), 100);
        let shown = screen(&d, 160, 40);
        assert!(shown.contains("[Desktop]") && shown.contains("—"), "{shown}");
        assert!(!shown.contains("NaN"));
        // A board cut down to the cards alone (the gallery) still draws them
        // and drives nothing.
        let mut spec = crate::dash::spec::Dashboard::parse(&format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{TABS}")).unwrap();
        spec.panels.truncate(1);
        let mut d = Dash::new(spec, crate::theme::Palette::preset(crate::theme::Preset::Terminal), vec![]);
        let result = json!({"content": [{"type": "text", "text": visitors().to_string()}]});
        d.set_fetched(0, crate::dash::ui::Fetched { at: crate::views::now(), result });
        d.hold_still();
        assert!(screen(&d, 100, 8).contains("7,455"));
        assert!(d.charts.hidden.is_empty());
    }
}
