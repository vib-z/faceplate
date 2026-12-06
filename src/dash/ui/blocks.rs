//! Dashboard blocks, drawn (the model is `dash/blocks.rs`).
//!
//! A range toggle sits in a chart's top border, ` 7d · 30d ·[90d]`. `<` and
//! `>` or a click switch it: the bracket slides to the new range in four
//! steps, the chart retraces from the left and the window total settles in
//! the bottom border.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier},
    text::{Line, Span},
};
use serde_json::{Value, json};

use super::motion::wipe;
use super::{Dash, Effect, Hit, next_rev};
use crate::dash::blocks::{self as b, At};
use crate::dash::mapping::fmt_num;
use crate::dash::model::{PanelData, evaluate, evaluate_at};
use crate::motion as m;

/// The blocks' share of the screen state.
#[derive(Debug, Default)]
pub struct State {
    /// A ranged panel's data in each of its ranges, then in the window
    /// before the one on show; evaluated once per refresh.
    ranges: HashMap<usize, (Vec<Option<PanelData>>, Option<PanelData>)>,
    /// The last switch of a panel's choice: its frame and the choice left.
    switched: HashMap<usize, (u64, usize)>,
}

/// Cells a string takes.
fn cells(s: &str) -> u16 {
    Span::raw(s).width() as u16
}

/// The first part, then each next one that still fits `w`, joined by ` · `.
fn fit_parts(parts: Vec<String>, w: usize) -> String {
    let mut out = String::new();
    for p in parts {
        if !out.is_empty() {
            if cells(&out) as usize + 3 + cells(&p) as usize > w {
                break;
            }
            out.push_str(" · ");
        }
        out.push_str(&p);
    }
    out
}

impl Dash {
    // -----------------------------------------------------------------------
    // Data
    // -----------------------------------------------------------------------

    /// After panels were evaluated (all, or one source's): each ranged
    /// panel in its other ranges and in the window before.
    pub(super) fn blocks_recomputed(&mut self, source: Option<usize>) {
        for i in 0..self.dash.panels.len() {
            let p = &self.dash.panels[i];
            if p.blocks.range.is_some() && (source.is_none() || p.source == source) {
                self.evaluate_ranges(i);
            }
        }
    }

    fn result_of(&self, i: usize) -> Option<&Value> {
        let s = self.dash.panels[i].source?;
        self.sources[s].now.as_ref().map(|f| &f.result)
    }

    fn evaluate_ranges(&mut self, i: usize) {
        let p = &self.dash.panels[i];
        let Some(r) = &p.blocks.range else { return };
        let result = self.result_of(i);
        let each = (0..r.spans.len())
            .map(|k| evaluate_at(p, result, At { span: Some(k), back: 0 }).ok())
            .collect();
        let prior = evaluate_at(p, result, At { span: None, back: 1 }).ok().filter(|d| d.len() > 0);
        self.blocks.ranges.insert(i, (each, prior));
    }

    /// The sum a range shows: every point of the series on show.
    fn total_of(&self, i: usize, d: &PanelData) -> Option<f64> {
        let hidden = self.charts.hidden.get(&i);
        b::total(d, &|name| hidden.is_some_and(|h| h.contains(name)))
    }

    /// Range `k`'s total, and the total of the window before when `k` is
    /// the range on show.
    fn range_total(&self, i: usize, k: usize) -> (Option<f64>, Option<f64>) {
        let Some((each, prior)) = self.blocks.ranges.get(&i) else { return (None, None) };
        let active = self.dash.panels[i].blocks.range.as_ref().is_some_and(|r| r.active == k);
        let now = each.get(k).and_then(Option::as_ref).and_then(|d| self.total_of(i, d));
        let before = prior.as_ref().filter(|_| active).and_then(|d| self.total_of(i, d));
        (now, before)
    }

    /// Evaluate one panel again after the owner changed what it shows: the
    /// old data is what its numbers settle from.
    fn reevaluate(&mut self, i: usize) {
        let frame = self.tick().frame;
        let p = &self.dash.panels[i];
        let data = evaluate(p, self.result_of(i)).map(|d| super::table::arrange(&mut self.charts.arrange, i, p, d));
        let ps = &mut self.panels[i];
        let old = std::mem::replace(&mut ps.data, data);
        ps.rev = next_rev();
        ps.changed = Some(frame);
        ps.before = old.ok();
        let len = ps.data.as_ref().map_or(0, PanelData::len);
        ps.selected = ps.selected.min(len.saturating_sub(1));
        ps.offset = ps.offset.min(len.saturating_sub(1));
        self.evaluate_ranges(i);
    }

    /// The window's total as drawn (settling from the total before a switch,
    /// in eighths) and exact.
    fn window_total(&self, i: usize) -> Option<(f64, f64)> {
        let ps = &self.panels[i];
        let now = self.total_of(i, ps.data.as_ref().ok()?)?;
        let before = ps.before.as_ref().and_then(|d| self.total_of(i, d));
        let shown = match (self.since(i, self.tick()), before) {
            (Some(s), Some(b)) if s < m::SETTLE => m::settle(b, now, s),
            _ => now,
        };
        Some((shown, now))
    }

    /// Frames since panel `i`'s choice switched and the choice it left,
    /// while a motion of `frames` runs.
    fn since_switch(&self, i: usize, frames: u64) -> Option<(u64, usize)> {
        let tick = self.tick();
        let &(at, from) = self.blocks.switched.get(&i)?;
        let s = tick.frame.saturating_sub(at);
        (!tick.still && s < frames).then(|| {
            self.moving();
            (s, from)
        })
    }

    // -----------------------------------------------------------------------
    // Input
    // -----------------------------------------------------------------------

    /// Switch panel `i` to choice `k`: a range.
    pub(super) fn choose(&mut self, i: usize, k: usize) {
        self.set_focus(i);
        let Some(r) = self.dash.panels[i].blocks.range.as_mut() else { return };
        if k >= r.spans.len() || k == r.active {
            return;
        }
        let from = std::mem::replace(&mut r.active, k);
        self.reevaluate(i);
        let frame = self.tick().frame;
        self.blocks.switched.insert(i, (frame, from));
    }

    /// Keys the blocks answer on the focused panel; a spec action on the
    /// same key wins.
    pub(super) fn blocks_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let KeyCode::Char(c) = k.code else { return None };
        if self.dash.actions.iter().any(|a| a.key == c) {
            return None;
        }
        let i = self.focus;
        let r = self.dash.panels.get(i)?.blocks.range.as_ref()?;
        let n = r.spans.len();
        let to = match c {
            '<' => (r.active + n - 1) % n,
            '>' => (r.active + 1) % n,
            _ => return None,
        };
        self.choose(i, to);
        Some(None)
    }

    pub(super) fn block_keys(&self, i: usize) -> Vec<(&'static str, &'static str)> {
        let p = &self.dash.panels[i];
        let mut keys = vec![];
        if p.blocks.range.is_some() {
            keys.push(("< >", "the range before or after (or click one in the top border)"));
        }
        keys
    }

    // -----------------------------------------------------------------------
    // Words
    // -----------------------------------------------------------------------

    /// The bottom border of a ranged panel: `last 30 days · total 4,604 ·
    /// ▲ +8.1% vs prior 30d · 7d 1,061 · 90d 13,910`, whole parts only.
    pub(super) fn block_caption(&self, i: usize, width: u16) -> Option<String> {
        let p = &self.dash.panels[i];
        let r = p.blocks.range.as_ref()?;
        let (shown, now) = self.window_total(i)?;
        let mut parts = vec![r.span().words(), format!("total {}", fmt_num(shown, &p.fmt))];
        if let Some((d, _)) = b::delta(now, self.range_total(i, r.active).1) {
            parts.push(format!("{d} vs prior {}", r.span().name));
        }
        let others: Vec<String> = (0..r.spans.len())
            .filter(|&k| k != r.active)
            .filter_map(|k| Some(format!("{} {}", r.spans[k].name, fmt_num(self.range_total(i, k).0?, &p.fmt))))
            .collect();
        if !others.is_empty() {
            parts.push(others.join(" · "));
        }
        Some(fit_parts(parts, width.saturating_sub(6) as usize))
    }

    /// The caption while the pointer is on choice `k` of panel `i`.
    pub(super) fn choice_caption(&self, i: usize, k: usize, width: u16) -> Option<(String, Color)> {
        let p = &self.dash.panels[i];
        let r = p.blocks.range.as_ref()?;
        let span = r.spans.get(k)?;
        let (now, before) = self.range_total(i, k);
        let mut parts = vec![format!("{} · {}", span.name, span.words())];
        parts.push(now.map_or("no rows in this window".into(), |t| format!("total {}", fmt_num(t, &p.fmt))));
        if let Some((d, _)) = now.and_then(|t| b::delta(t, before)) {
            parts.push(format!("{d} vs prior {}", span.name));
        }
        parts.push(if k == r.active { "on show".into() } else { "click to show".into() });
        Some((fit_parts(parts, width.saturating_sub(6) as usize), self.palette.text))
    }

    /// The one-line form: `30d · 4,604 · ▲ +8.1% · ▁▃▅█`, whole parts only.
    pub(super) fn block_line(&self, i: usize, d: &PanelData, w: usize) -> Option<Vec<Span<'static>>> {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let r = p.blocks.range.as_ref()?;
        let (shown, now) = self.window_total(i)?;
        let color = self.panel_color(i);
        let mut parts: Vec<Span<'static>> = vec![
            Span::styled(r.span().name.clone(), self.st(pal.accent)),
            Span::styled(fmt_num(shown, &p.fmt), self.st(color).add_modifier(Modifier::BOLD)),
        ];
        if let Some((t, o)) = b::delta(now, self.range_total(i, r.active).1) {
            parts.push(Span::styled(t, self.st(self.tone_of(o))));
        }
        let trend: Vec<f64> = match d {
            PanelData::Series(pts) => pts.iter().map(|x| x.value).collect(),
            PanelData::Matrix(mx) => (0..mx.labels.len()).map(|l| mx.total(l)).collect(),
            _ => vec![],
        };
        let used: usize = parts.iter().map(Span::width).sum::<usize>() + 3 * parts.len();
        if trend.len() > 1 && w > used + 4 {
            parts.push(Span::styled(super::compact::spark(&trend, (w - used).min(24)), self.st(color)));
        }
        let mut out: Vec<Span<'static>> = vec![];
        let mut x = 0;
        for (k, part) in parts.into_iter().enumerate() {
            let sep = if k == 0 { 0 } else { 3 };
            if k > 1 && x + sep + part.width() > w {
                break;
            }
            if k > 0 {
                out.push(Span::styled(" · ", self.st(pal.line)));
            }
            x += sep + part.width();
            out.push(part);
        }
        Some(out)
    }

    fn tone_of(&self, o: std::cmp::Ordering) -> Color {
        match o {
            std::cmp::Ordering::Greater => self.palette.good,
            std::cmp::Ordering::Less => self.palette.bad,
            std::cmp::Ordering::Equal => self.palette.muted,
        }
    }

    /// `--json`: what a block adds to its panel.
    pub fn blocks_json(&self, i: usize, o: &mut Value) {
        let p = &self.dash.panels[i];
        if let Some(r) = &p.blocks.range {
            let (now, prior) = self.range_total(i, r.active);
            o["range"] = json!({
                "active": r.span().name,
                "window": r.span().words(),
                "total": now,
                "prior": prior,
                "delta": now.and_then(|n| b::delta(n, prior)).map(|d| d.0),
            });
            o["ranges"] = r
                .spans
                .iter()
                .enumerate()
                .map(|(k, s)| json!({"name": s.name, "window": s.words(), "total": self.range_total(i, k).0}))
                .collect();
        }
    }

    // -----------------------------------------------------------------------
    // Drawing
    // -----------------------------------------------------------------------

    /// What a block draws over a panel already drawn in `r`: the range
    /// toggle in its top border, and the retrace after a switch.
    pub(super) fn after_panel(&self, f: &mut Frame, i: usize, r: Rect) {
        if r.height <= 2 || r.width < 12 {
            return;
        }
        self.range_tabs(f, i, r);
        if let Some((s, _)) = self.since_switch(i, wipe::RETRACE) {
            let inner = Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
            let shown = wipe::trace(inner.width as usize, wipe::RETRACE, 0, Some(s));
            wipe::retrace(f.buffer_mut(), inner, shown as u16);
        }
    }

    /// The longest run of plain border in the top row of `r`: the room
    /// between the title and the corner marks.
    fn border_room(f: &mut Frame, r: Rect) -> (u16, u16) {
        let buf = f.buffer_mut();
        let plain = |x: u16| matches!(buf[(x, r.y)].symbol(), "─" | "━" | "═" | "┄" | "╌");
        let (mut best, mut run) = ((0, 0), None);
        for x in r.x + 1..r.right() {
            let end = x + 1 == r.right();
            match (plain(x) && !end, run) {
                (true, None) => run = Some(x),
                (false, Some(a)) => {
                    if x - a > best.1 - best.0 {
                        best = (a, x);
                    }
                    run = None;
                }
                _ => {}
            }
        }
        best
    }

    /// ` 7d · 30d ·[90d]` right-aligned in the free top border; `‹[30d]›`
    /// when that does not fit, nothing when that does not either. Each
    /// choice has a slot either side, so the bracket moves between slots
    /// and no label shifts.
    fn range_tabs(&self, f: &mut Frame, i: usize, r: Rect) {
        let pal = &self.palette;
        let Some(range) = &self.dash.panels[i].blocks.range else { return };
        let (a, z) = Self::border_room(f, r);
        let room = (z - a).saturating_sub(1);
        let n = range.spans.len();
        let names: Vec<&str> = range.spans.iter().map(|s| s.name.as_str()).collect();
        let full: u16 = names.iter().map(|s| cells(s) + 2).sum::<u16>() + n as u16 - 1;
        let muted = |k: usize| {
            if self.hover == Some(Hit::Choice(i, k)) {
                self.st(pal.accent).add_modifier(Modifier::UNDERLINED)
            } else {
                self.st(pal.muted)
            }
        };
        let strong = self.st(pal.accent).add_modifier(Modifier::BOLD);
        if full <= room {
            let (at, trail) = match self.since_switch(i, wipe::SLIDE) {
                Some((s, from)) => wipe::slide(from, range.active, Some(s)),
                None => (range.active, None),
            };
            let mut x = z - 1 - full;
            for (k, name) in names.iter().enumerate() {
                if k > 0 {
                    f.buffer_mut().set_string(x, r.y, "·", self.st(pal.line));
                    x += 1;
                }
                let w = cells(name);
                let (open, close, edge) = if k == at {
                    ("[", "]", strong)
                } else if Some(k) == trail {
                    ("[", "]", self.st(pal.line).add_modifier(Modifier::DIM))
                } else {
                    (" ", " ", self.st(pal.line))
                };
                let label = if k == at { strong } else { muted(k) };
                let buf = f.buffer_mut();
                buf.set_string(x, r.y, open, edge);
                buf.set_string(x + 1, r.y, name, label);
                buf.set_string(x + 1 + w, r.y, close, edge);
                self.hit(Rect::new(x, r.y, w + 2, 1), Hit::Choice(i, k));
                x += w + 2;
            }
            return;
        }
        let name = names[range.active];
        let short = cells(name) + 4;
        if short > room {
            return;
        }
        let x = z - 1 - short;
        let (before, after) = ((range.active + n - 1) % n, (range.active + 1) % n);
        let line = Line::from(vec![
            Span::styled("‹", muted(before)),
            Span::styled(format!("[{name}]"), strong),
            Span::styled("›", muted(after)),
        ]);
        f.buffer_mut().set_line(x, r.y, &line, short);
        self.hit(Rect::new(x, r.y, 1, 1), Hit::Choice(i, before));
        self.hit(Rect::new(x + short - 1, r.y, 1, 1), Hit::Choice(i, after));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::ui::Fetched;
    use crate::dash::ui::body::tests::screen;
    use crate::dash::ui::motion::Clock;
    use crate::theme::{Palette, Preset};
    use crossterm::event::KeyModifiers;

    const RANGED: &str = r#"
[[panel]]
title = "Visitors"
source = "s"
kind = "area"
label = "days[].date | day"
series = ["days[].desktop", "days[].mobile"]
ranges = ["7d", "30d", "90d"]
range_by = "days[].date"
range = "30d"
"#;

    /// A board of `panels` over one file source holding `data`, its clock
    /// pinned to `frame`.
    fn fed(panels: &str, data: Value, frame: u64) -> Dash {
        let spec = format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{panels}");
        let spec = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        d.clock.set(Clock { pinned: Some(frame), ..Clock::default() });
        let result = json!({"content": [{"type": "text", "text": data.to_string()}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
        d
    }

    fn visitors() -> Value {
        serde_json::from_str(include_str!("../../../gallery/data/visitors.json")).unwrap()
    }

    fn at(d: &Dash, frame: u64) {
        let mut c = d.clock.get();
        c.pinned = Some(frame);
        d.clock.set(c);
    }

    fn key(d: &mut Dash, c: char) {
        d.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }

    #[test]
    fn a_range_windows_the_rows_and_its_caption_gives_the_total_and_the_change() {
        let d = fed(RANGED, visitors(), 100);
        let Ok(PanelData::Matrix(m)) = &d.panels[0].data else { panic!("{:?}", d.panels[0].data) };
        assert_eq!(m.labels.len(), 30, "30 days of 91");
        let days = visitors()["days"].as_array().unwrap().clone();
        let sum = |from: usize, to: usize| -> f64 {
            days[from..to].iter().map(|r| r["desktop"].as_f64().unwrap() + r["mobile"].as_f64().unwrap()).sum()
        };
        assert_eq!(d.range_total(0, 1), (Some(sum(61, 91)), Some(sum(31, 61))));
        assert_eq!(d.range_total(0, 0).0, Some(sum(84, 91)));
        assert_eq!(d.range_total(0, 2).0, Some(sum(1, 91)), "90 days back from the newest");
        let cap = d.block_caption(0, 200).unwrap();
        assert!(cap.starts_with("last 30 days · total 13,910 · ▲ +"), "{cap}");
        assert!(cap.ends_with("· 7d 3,255 · 90d 38,531"), "{cap}");
        // A hidden series leaves the total too.
        let mut d = d;
        d.charts.hidden.entry(0).or_default().insert("mobile".into());
        assert_eq!(d.range_total(0, 1).0, Some(days[61..].iter().map(|r| r["desktop"].as_f64().unwrap()).sum()));
    }

    #[test]
    fn the_toggle_sits_in_the_top_border_at_every_size() {
        let mut d = fed(RANGED, visitors(), 100);
        d.hold_still();
        let big = screen(&d, 160, 40);
        assert!(big.lines().nth(1).unwrap().contains("─ 7d ·[30d]· 90d ─"), "{big}");
        assert!(big.contains("last 30 days · total 13,910 · ▲ +9.6% vs prior 30d · 7d 3,255 · 90d 38,531"), "{big}");
        let mid = screen(&d, 60, 20);
        assert!(mid.contains("7d ·[30d]· 90d"), "{mid}");
        assert!(mid.contains("╰ last 30 days · total 13,910 · ▲ +9.6% vs prior 30d ─"), "{mid}");
        let narrow = screen(&d, 30, 12);
        assert!(narrow.lines().nth(1).unwrap().contains("‹[30d]›"), "{narrow}");
        let line: String = d.compact_line(0, 40).spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(line.starts_with("30d · 13,910 · ▲ +9.6% · "), "the one-line form: {line}");
        let line: String = d.compact_line(0, 20).spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(line, "30d · 13,910", "whole parts only");
        // A switch by key: the bracket, the window and the words follow.
        d.focus = 0;
        key(&mut d, '<');
        let big = screen(&d, 160, 40);
        assert!(big.contains("[7d]· 30d · 90d"), "{big}");
        assert!(big.contains("last 7 days · total 3,255"), "{big}");
        key(&mut d, '<');
        assert!(screen(&d, 160, 40).contains(" 7d · 30d ·[90d]"), "wraps to the last");
    }

    #[test]
    fn a_click_or_a_hover_on_a_range_switches_or_names_it() {
        let mut d = fed(RANGED, visitors(), 100);
        d.hold_still();
        let shown = screen(&d, 100, 20);
        let row = shown.lines().nth(1).unwrap();
        let x = row.chars().position(|c| c == '9').unwrap() as u16;
        let y = 1;
        assert_eq!(d.hit_at(x, y), Some(Hit::Choice(0, 2)));
        d.hover = Some(Hit::Choice(0, 2));
        let hovered = screen(&d, 100, 20);
        assert!(hovered.contains("90d · last 90 days · total 38,531 · click to show"), "{hovered}");
        d.click(Some(Hit::Choice(0, 2)));
        assert_eq!(d.dash.panels[0].blocks.range.as_ref().unwrap().active, 2);
        let Ok(PanelData::Matrix(m)) = &d.panels[0].data else { panic!() };
        assert_eq!(m.labels.len(), 90);
    }

    #[test]
    fn a_switch_slides_the_bracket_and_retraces_then_rests() {
        let mut d = fed(RANGED, visitors(), 100);
        d.focus = 0;
        let rest = screen(&d, 100, 20);
        key(&mut d, '>');
        let top = |d: &Dash, f: u64| {
            at(d, f);
            screen(d, 100, 20)
        };
        // Frame 0 after the switch: the bracket is on 90d already with its
        // dim trail on 30d, a third of the chart is traced, the rest blank.
        let first = top(&d, 100);
        assert!(first.lines().nth(1).unwrap().contains(" 7d ·[30d]·[90d]"), "{first}");
        assert!(top(&d, 101).lines().nth(1).unwrap().contains(" 7d · 30d ·[90d]"), "the trail lasts a frame");
        // The baseline row of the area: blank past the trace, whole after it.
        let base = |s: &str| -> String { s.lines().find(|l| l.contains("  0┤")).unwrap().chars().skip(40).take(57).collect() };
        assert!(base(&first).trim().is_empty(), "the trace has not reached the right: {first}");
        let third = top(&d, 103);
        assert!(!base(&third).contains(' '), "whole again: {third}");
        assert!(third.contains("total 38,531"), "{third}");
        // The settle passes through values between the two totals.
        let mid = top(&d, 101);
        let total = mid.split("total ").nth(1).unwrap().split(' ').next().unwrap().replace(',', "");
        let total: f64 = total.parse().unwrap();
        assert!(total > 13_910.0 && total < 38_531.0, "settling: {total}");
        assert_ne!(rest, first);
        // Reduced motion: the rest frame at once.
        let mut still = fed(RANGED, visitors(), 100);
        still.hold_still();
        still.focus = 0;
        key(&mut still, '>');
        let now = screen(&still, 100, 20);
        assert!(now.contains("total 38,531") && !base(&now).contains(' '), "{now}");
    }

    #[test]
    fn odd_rows_and_odd_specs_give_words_never_a_panic() {
        // Rows without a time are left out; none at all is an empty window.
        let d = fed(RANGED, json!({"days": [{"date": "soon", "desktop": 1, "mobile": 2}]}), 100);
        assert_eq!(d.panels[0].data.as_ref().map(PanelData::len), Ok(0));
        let shown = screen(&d, 60, 20);
        assert!(!shown.contains("NaN"), "{shown}");
        // One row: a total and no change to compare.
        let d = fed(RANGED, json!({"days": [{"date": "2026-12-05", "desktop": 1, "mobile": 2}]}), 100);
        assert_eq!(d.block_caption(0, 200).unwrap(), "last 30 days · total 3 · 7d 3 · 90d 3");
        // `all` has no window before it.
        let all = RANGED.replace(r#"["7d", "30d", "90d"]"#, r#"["30d", "all"]"#).replace("range = \"30d\"", "range = \"all\"");
        let d = fed(&all, visitors(), 100);
        assert_eq!(d.block_caption(0, 200).unwrap(), "all time · total 38,933 · 30d 13,910");
        for (bad, why) in [
            (RANGED.replace("range_by = \"days[].date\"\n", ""), "need range_by"),
            (RANGED.replace(r#"ranges = ["7d", "30d", "90d"]"#, ""), "needs ranges"),
            (RANGED.replace("\"7d\"", "\"7x\""), "unit"),
            (RANGED.replace("\"7d\"", "\"30d\""), "twice"),
            (RANGED.replace("range = \"30d\"", "range = \"1y\""), "not one of"),
        ] {
            let spec = format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{bad}");
            let e = crate::dash::spec::Dashboard::parse(&spec).err().map(|e| format!("{e:#}")).unwrap_or_default();
            assert!(e.contains(why), "{why}: {e}");
        }
    }
}
