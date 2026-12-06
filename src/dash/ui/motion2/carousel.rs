//! Carousel: one item at a time, a big value with its label and change or
//! a quote with its author, and dots under it for the rest (`● ○ ○ ○`).
//! ← → and the wheel move between items; the item shown is the panel's
//! selection. It never moves on a timer. When a refresh changes an item the
//! carousel moves to it once, and its number rolls to the new value.
//! `--print` lists every item one under another as `1/4 …`.
//!
//! Motion: on the way in the first item's digits roll up from zero and the
//! dots arrive left to right, on the entrance clock. A move slides in two
//! steps: half way, then there.

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Widget},
};

use super::super::charts::{put, trunc};
use super::super::motion::{enter, moves};
use super::super::states::wrap;
use super::super::{Dash, Hit, big_text};
use super::ladder;
use crate::dash::mapping::NumFmt;
use crate::dash::model::PanelData;
use crate::dash::motion2::{Card, Data};

/// Steps a move takes.
const SLIDE: u64 = 2;
/// Cells between the item leaving and the one arriving.
const GAP: u16 = 2;

/// What a carousel remembers between frames: the item it showed last, and
/// where and when the move under way began.
#[derive(Debug, Default, Clone)]
pub(in crate::dash::ui) struct Shown {
    at: Option<usize>,
    from: Option<(usize, u64)>,
}

/// A card's name across refreshes: its label, or a quote's author.
fn key(c: &Card) -> &str {
    if c.is_quote() && !c.author.is_empty() { &c.author } else { &c.label }
}

/// Whether two cards show the same thing.
fn same(a: &Card, b: &Card) -> bool {
    (&a.value, &a.shown, &a.delta, &a.delta_shown, &a.quote, &a.author, &a.detail)
        == (&b.value, &b.shown, &b.delta, &b.delta_shown, &b.quote, &b.author, &b.detail)
}

/// Big digits suit a value with a digit in it and few other characters.
fn big_enough(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_digit()) && s.chars().filter(|c| !"0123456789.,-+ ".contains(*c)).count() <= 2
}

impl Dash {
    /// The item shown and the move under way: (where it began, frames since).
    fn carousel_move(&self, i: usize, n: usize) -> (usize, Option<(usize, u64)>) {
        let sel = self.panels[i].selected.min(n - 1);
        let tick = self.tick();
        self.memory(i, |mem| {
            let s = &mut mem.shown;
            if let Some(at) = s.at
                && at != sel
            {
                s.from = Some((at, tick.frame));
            }
            s.at = Some(sel);
            let moving = s
                .from
                .map(|(from, at)| (from, tick.frame.saturating_sub(at)))
                .filter(|&(from, f)| from != sel && from < n && !tick.still && f + 1 < SLIDE);
            (sel, moving)
        })
    }

    /// The card as it was before this refresh, when this refresh changed it.
    fn card_was(&self, i: usize, c: &Card) -> Option<Card> {
        match self.before2(i) {
            Some(Data::Deck(old)) => old.iter().find(|o| key(o) == key(c)).filter(|o| !same(o, c)).cloned(),
            _ => None,
        }
    }

    /// The value's three rows of big digits: rolling up from zero on the
    /// way in for the first item, from the value before after a change.
    fn card_digits(&self, i: usize, k: usize, c: &Card, new: &str) -> [String; 3] {
        if k == 0
            && let Some(e) = self.entry(i)
        {
            let zeros: String = new.chars().map(|ch| if ch.is_ascii_digit() { '0' } else { ch }).collect();
            return moves::rolled_big(&zeros, new, true, Some(e));
        }
        let fmt = &self.dash.panels[i].fmt;
        match (self.card_was(i, c), self.since(i, self.tick())) {
            (Some(old), Some(s)) => {
                let up = match (old.value, c.value) {
                    (Some(a), Some(b)) => b >= a,
                    _ => true,
                };
                moves::rolled_big(&old.value_text(fmt), new, up, Some(s))
            }
            _ => big_text(new),
        }
    }

    /// Item `k`'s lines, centred in `w` × `h`.
    fn card_lines(&self, i: usize, k: usize, c: &Card, w: u16, h: u16, color: Color) -> Vec<Line<'static>> {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let w = w as usize;
        let mut out: Vec<Line<'static>> = vec![];
        if c.is_quote() {
            let by = if c.author.is_empty() { c.label.clone() } else { c.author.clone() };
            let room = (h as usize).saturating_sub(usize::from(!by.is_empty())).max(1);
            let mut rows = wrap(&format!("“{}”", c.quote), w.saturating_sub(4).max(8));
            if rows.len() > room {
                rows.truncate(room);
                let last = rows.pop().unwrap_or_default();
                rows.push(format!("{}…", trunc(&last, w.saturating_sub(5))));
            }
            let st = self.st(pal.text).add_modifier(Modifier::ITALIC);
            out.extend(rows.into_iter().map(|r| Line::from(Span::styled(r, st))));
            if !by.is_empty() {
                out.push(Line::from(Span::styled(trunc(&format!("— {by}"), w), self.st(pal.muted))));
            }
        } else {
            let value = c.value_text(fmt);
            // Under three rows: the label, the value and the change on one.
            if h < 3 {
                let old = self.card_was(i, c).map(|o| o.value_text(fmt));
                let mut row = vec![Span::styled(format!("{} ", c.label), Style::default().fg(color).add_modifier(Modifier::BOLD))];
                row.extend(self.flash(i, old.as_deref(), &value, self.st(pal.text).add_modifier(Modifier::BOLD)));
                if let Some((text, up)) = c.change(fmt) {
                    let st = if up == Some(false) { self.st(pal.bad) } else if up == Some(true) { self.st(pal.good) } else { self.st(pal.muted) };
                    row.push(Span::styled(format!(" {text}"), st));
                }
                return vec![Line::from(row)];
            }
            let big = h >= 5 && big_enough(&value) && value.chars().count() * 4 - 1 <= w;
            out.push(Line::from(Span::styled(
                trunc(&c.label, w),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            )));
            if big {
                let st = self.st(pal.text).add_modifier(Modifier::BOLD);
                out.extend(self.card_digits(i, k, c, &value).into_iter().map(|r| Line::from(Span::styled(r, st))));
            } else {
                let old = self.card_was(i, c).map(|o| o.value_text(fmt));
                let base = self.st(pal.text).add_modifier(Modifier::BOLD);
                out.push(Line::from(self.flash(i, old.as_deref(), &trunc(&value, w), base)));
            }
            if let Some((text, up)) = c.change(fmt) {
                let st = match up {
                    Some(true) => self.st(pal.good),
                    Some(false) => self.st(pal.bad),
                    None => self.st(pal.muted),
                };
                out.push(Line::from(Span::styled(trunc(&text, w), st)));
            }
            if !c.detail.is_empty() && out.len() < h as usize {
                out.push(Line::from(Span::styled(trunc(&c.detail, w), self.st(pal.muted))));
            }
            out.truncate(h as usize);
        }
        let pad = (h as usize).saturating_sub(out.len()) / 2;
        let mut lines = vec![Line::default(); pad];
        lines.extend(out);
        lines
    }

    pub(in crate::dash::ui) fn draw_carousel(&self, f: &mut Frame, i: usize, r: Rect, d: &[Card], color: Color) {
        let pal = &self.palette;
        if d.is_empty() || r.width == 0 || r.height == 0 {
            f.render_widget(Paragraph::new("nothing to show").style(self.st(pal.muted)), r);
            return;
        }
        let fmt = self.dash.panels[i].fmt.clone();
        let n = d.len();
        let buf = f.buffer_mut();
        // `--print`: every item, one under another.
        if self.print {
            let rows = r.height as usize;
            let shown = if n > rows { rows - 1 } else { n };
            for (k, c) in d.iter().enumerate().take(shown) {
                put(buf, r.x, r.y + k as u16, &format!("{}/{n} {}", k + 1, c.text(&fmt)), r.width, self.st(pal.text));
            }
            if shown < n {
                put(buf, r.x, r.y + shown as u16, &format!("+{} more", n - shown), r.width, self.st(pal.muted));
            }
            return;
        }
        let (sel, moving) = self.carousel_move(i, n);
        // The item over the dots; the dots only when there are two rows.
        let dots = r.height >= 2;
        let area = Rect::new(r.x, r.y, r.width, r.height - u16::from(dots));
        let paint = |k: usize| {
            let mut b = Buffer::empty(Rect::new(0, 0, area.width, area.height));
            Paragraph::new(self.card_lines(i, k, &d[k], area.width, area.height, color))
                .alignment(Alignment::Center)
                .render(b.area, &mut b);
            b
        };
        let now = paint(sel);
        let was = moving.map(|(from, _)| paint(from));
        // A move: the strip of both items, half way along on its first step.
        let (strip, shift): (Vec<&Buffer>, u16) = match (moving, &was) {
            (Some((from, s)), Some(was)) => {
                let u = moves::along(Some(s), SLIDE);
                let go = ((f64::from(area.width + GAP)) * u).round() as u16;
                if sel > from { (vec![was, &now], go) } else { (vec![&now, was], area.width + GAP - go) }
            }
            _ => (vec![&now], 0),
        };
        for y in 0..area.height {
            for x in 0..area.width {
                let p = x + shift;
                let (b, px) = match p.checked_sub(area.width) {
                    None => (strip[0], p),
                    Some(q) if q < GAP => continue,
                    Some(q) => (strip[strip.len() - 1], q - GAP),
                };
                if let (Some(src), Some(dst)) = (b.cell((px, y)), buf.cell_mut((area.x + x, area.y + y))) {
                    *dst = src.clone();
                }
            }
        }
        self.hit(area, Hit::Item(i, sel));
        if !dots {
            return;
        }
        // The dots, arriving left to right on the way in; a count when
        // they do not fit; ‹ and › at the ends while there is more that way.
        let y = r.bottom() - 1;
        let shown = enter::arrived(n, self.entrance(i));
        let width = (2 * n - 1) as u16;
        if width + 4 <= r.width {
            let x0 = r.x + (r.width - width) / 2;
            for k in 0..shown {
                let (g, st) = if k == sel { ("●", Style::default().fg(color)) } else { ("○", self.st(pal.muted)) };
                put(buf, x0 + 2 * k as u16, y, g, 1, st);
                self.hit(Rect::new(x0 + 2 * k as u16, y, 1, 1), Hit::Item(i, k));
            }
        } else {
            let t = format!("{}/{n}", sel + 1);
            put(buf, r.x + (r.width.saturating_sub(t.len() as u16)) / 2, y, &t, r.width, self.st(pal.muted));
        }
        if shown == n && r.width >= 3 {
            if sel > 0 {
                put(buf, r.x, y, "‹", 1, self.st(pal.muted));
                self.hit(Rect::new(r.x, y, 1, 1), Hit::Item(i, sel - 1));
            }
            if sel + 1 < n {
                put(buf, r.right() - 1, y, "›", 1, self.st(pal.muted));
                self.hit(Rect::new(r.right() - 1, y, 1, 1), Hit::Item(i, sel + 1));
            }
        }
    }

    /// A refresh that changed an item moves to it, once; not while the
    /// pointer is on the panel.
    pub(in crate::dash::ui) fn carousel_news(&mut self, i: usize) {
        let held = matches!(self.hover, Some(Hit::Item(h, _) | Hit::Panel(h)) if h == i);
        let Ok(PanelData::Motion2(Data::Deck(d))) = &self.panels[i].data else { return };
        let Some(Data::Deck(old)) = self.before2(i) else { return };
        let changed = d.iter().position(|c| old.iter().find(|o| key(o) == key(c)).is_none_or(|o| !same(o, c)));
        if let Some(k) = changed
            && !held
        {
            self.select(i, k);
        }
    }

    /// The wheel: the item before or after.
    pub(in crate::dash::ui) fn carousel_wheel(&mut self, i: usize, d: i64) {
        let at = self.panels[i].selected as i64;
        self.select(i, (at + d).max(0) as usize);
    }

    /// `1/4 Revenue $48.2k ▲ 12%`, dropping words: the label, the change,
    /// the value.
    pub(in crate::dash::ui) fn carousel_line(&self, i: usize, d: &[Card], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        if d.is_empty() {
            return vec![Span::styled("nothing to show", self.st(pal.muted))];
        }
        let fmt: &NumFmt = &self.dash.panels[i].fmt;
        let sel = self.panels[i].selected.min(d.len() - 1);
        let c = &d[sel];
        let pos = Span::styled(format!("{}/{} ", sel + 1, d.len()), self.st(pal.muted));
        let bare = vec![Span::styled(format!("{}/{}", sel + 1, d.len()), self.st(pal.muted))];
        if c.is_quote() {
            let by = if c.author.is_empty() { &c.label } else { &c.author };
            let quote = Span::styled(format!("“{}”", c.quote), self.st(pal.text).add_modifier(Modifier::ITALIC));
            let who = Span::styled(format!(" — {by}"), self.st(pal.muted));
            let room = w.saturating_sub(pos.width() + who.width());
            let cut = Span::styled(trunc(&quote.content, room), quote.style);
            return ladder(
                vec![
                    vec![pos.clone(), quote, who.clone()],
                    vec![pos.clone(), cut, who.clone()].into_iter().filter(|_| room >= 8).collect(),
                    vec![pos, Span::styled(format!("— {by}"), self.st(pal.muted))],
                    bare,
                ]
                .into_iter()
                .filter(|f| !f.is_empty())
                .collect(),
                w,
            );
        }
        let label = Span::styled(format!("{} ", c.label), self.st(self.palette.accent).add_modifier(Modifier::BOLD));
        let value = Span::styled(c.value_text(fmt), self.st(pal.text).add_modifier(Modifier::BOLD));
        let change = c.change(fmt).map(|(t, up)| {
            let st = match up {
                Some(true) => self.st(pal.good),
                Some(false) => self.st(pal.bad),
                None => self.st(pal.muted),
            };
            Span::styled(format!(" {t}"), st)
        });
        let with = |mut v: Vec<Span<'static>>, ch: bool| {
            if ch && let Some(c) = &change {
                v.push(c.clone());
            }
            v
        };
        ladder(
            vec![
                with(vec![pos.clone(), label, value.clone()], true),
                with(vec![pos.clone(), value.clone()], true),
                vec![pos, value],
                bare,
            ],
            w,
        )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::kit::*;
    use super::*;

    const DECK: &str = "kind = \"carousel\"\nitems = \"cards\"";

    fn cards(revenue: &str, change: &str) -> Value {
        json!({"cards": [
            {"label": "Revenue", "value": revenue, "delta": change, "detail": "since last month"},
            {"label": "Active users", "value": 1204, "delta": 31},
            {"label": "Churn", "value": "2.1%", "delta": "-0.4%"},
            {"quote": "Setup took minutes and the team never looked back.", "author": "A customer"},
        ]})
    }

    fn line(d: &crate::dash::ui::Dash, w: usize) -> String {
        let Ok(PanelData::Motion2(Data::Deck(c))) = &d.panels[0].data else { panic!() };
        d.carousel_line(0, c, w).iter().map(|s| s.content.to_string()).collect()
    }

    #[test]
    fn one_item_at_a_time_with_dots_at_three_sizes_and_in_print() {
        let mut d = board(DECK);
        d.hold_still();
        feed(&mut d, 0, cards("48,210", "+12%"));
        let big = shot(&d, 0, 60, 12);
        assert!(big.contains("Revenue") && big.contains("▲ 12%") && big.contains("since last month"), "{big}");
        assert!(big.contains("█▀█") && big.contains("● ○ ○ ○") && big.contains("›"), "big digits and the dots:\n{big}");
        assert!(!big.contains("Active users"), "one item at a time:\n{big}");
        let small = shot(&d, 0, 30, 6);
        let y = row_of(&small, "● ○ ○ ○") as usize - 1;
        assert!(small.lines().nth(y).unwrap().contains("Revenue 48,210 ▲ 12%"), "one row says it all:\n{small}");
        let huge = shot(&d, 0, 160, 40);
        assert!(huge.contains("● ○ ○ ○"), "{huge}");
        let mut p = board(DECK);
        p.print = true;
        feed(&mut p, 0, cards("48,210", "+12%"));
        let printed = shot(&p, 0, 80, 20);
        for want in ["1/4 Revenue 48,210 ▲ 12%", "2/4 Active users 1,204 ▲ 31", "3/4 Churn 2.1% ▼ 0.4%", "4/4 “Setup took minutes"] {
            assert!(printed.contains(want), "{want}:\n{printed}");
        }
    }

    #[test]
    fn print_shows_every_card_and_a_unicode_minus_is_a_fall() {
        let mut p = board(DECK);
        p.print = true;
        let many: Vec<Value> = (1..=23).map(|k| json!({"label": format!("Card-{k}"), "value": k})).collect();
        feed(&mut p, 0, json!({"cards": many}));
        let printed = crate::dash::print(&p, 60);
        for k in 1..=23 {
            assert!(printed.contains(&format!("{k}/23 Card-{k} {k}")), "{k}:\n{printed}");
        }
        // A box still too short says how many it left out.
        let short = shot(&p, 0, 60, 8);
        assert!(short.contains("3/23 Card-3 3") && short.contains("+20 more"), "{short}");
        let mut d = board(DECK);
        d.hold_still();
        feed(&mut d, 0, json!({"cards": [{"label": "Churn", "value": 3, "delta": "−12%"}]}));
        assert!(shot(&d, 0, 60, 12).contains("▼ 12%"), "{}", shot(&d, 0, 60, 12));
        let Ok(crate::dash::model::PanelData::Motion2(x)) = &d.panels[0].data else { panic!() };
        assert_eq!(x.json(&Default::default())["items"][0]["delta"], json!(-12.0));
    }

    #[test]
    fn a_move_slides_in_two_steps_and_a_quote_reads_whole() {
        let mut d = board(DECK);
        feed(&mut d, 0, cards("48,210", "+12%"));
        shot(&d, 20, 60, 12);
        d.panels[0].selected = 3;
        let half = shot(&d, 30, 60, 12);
        assert!(half.contains("Revenue") || half.contains("█"), "half way, the item leaving still shows:\n{half}");
        assert!(half.contains("“Setup"), "and the one arriving:\n{half}");
        let there = shot(&d, 31, 60, 12);
        assert!(there.contains("“Setup took minutes and the team") && there.contains("— A customer"), "{there}");
        assert!(there.contains("○ ○ ○ ●") && there.contains("‹") && !there.contains("Revenue"), "{there}");
        let mut still = board(DECK);
        still.hold_still();
        feed(&mut still, 0, cards("48,210", "+12%"));
        shot(&still, 0, 60, 12);
        still.panels[0].selected = 1;
        assert!(shot(&still, 1, 60, 12).contains("Active users"), "reduced motion moves at once");
    }

    #[test]
    fn a_changed_item_is_shown_once_and_its_digits_roll() {
        let mut d = board(DECK);
        feed(&mut d, 0, cards("48,210", "+12%"));
        d.panels[0].selected = 2;
        shot(&d, 10, 60, 12);
        feed(&mut d, 100, cards("48,290", "+13%"));
        assert_eq!(d.panels[0].selected, 0, "the refresh moved to the item it changed");
        let rows = |f: u64| {
            let s = shot(&d, f, 60, 12);
            let y = row_of(&s, "Revenue") as usize;
            s.lines().skip(y + 1).take(3).collect::<Vec<_>>().join("\n")
        };
        let rest = big_text("48,290").join("\n");
        assert_ne!(rows(100).replace(' ', ""), rest.replace(' ', ""), "the changed digits roll");
        assert_eq!(rows(110).replace(['│', ' '], ""), rest.replace(' ', ""), "then rest on the new value");
        d.panels[0].selected = 1;
        feed(&mut d, 200, cards("48,290", "+13%"));
        assert_eq!(d.panels[0].selected, 1, "the same data again moves nothing");
    }

    #[test]
    fn the_way_in_rolls_up_and_brings_the_dots() {
        let mut d = board(DECK);
        feed(&mut d, 0, cards("48,210", "+12%"));
        let f0 = shot(&d, 0, 60, 12);
        assert!(!f0.contains("● ○ ○ ○"), "the dots arrive one by one:\n{f0}");
        let rest = shot(&d, 10, 60, 12);
        assert!(rest.contains("● ○ ○ ○") && rest.contains(&big_text("48,210")[0]), "{rest}");
    }

    #[test]
    fn odd_data_and_the_one_line_form() {
        let mut d = board(DECK);
        d.hold_still();
        for (k, v) in [json!(null), json!({"cards": []}), json!({"cards": [{"value": null}, {"label": 3, "value": "n/a", "delta": "x"}]})]
            .into_iter()
            .enumerate()
        {
            feed(&mut d, k as u64, v);
            for (w, h) in [(30, 6), (60, 20), (160, 40), (12, 3)] {
                assert_eq!(shot(&d, k as u64, w, h).lines().count(), h as usize);
            }
        }
        assert!(shot(&d, 2, 60, 12).contains("item 1"), "{}", shot(&d, 2, 60, 12));
        feed(&mut d, 3, cards("$48.2k", "+12%"));
        assert_eq!(line(&d, 80), "1/4 Revenue $48.2k ▲ 12%");
        assert_eq!(line(&d, 20), "1/4 $48.2k ▲ 12%");
        assert_eq!(line(&d, 11), "1/4 $48.2k");
        assert_eq!(line(&d, 4), "1/4");
        d.panels[0].selected = 3;
        assert!(line(&d, 30).starts_with("4/4 “Setup") && line(&d, 30).ends_with("— A customer"), "{}", line(&d, 30));
        d.carousel_wheel(0, -1);
        assert_eq!(d.panels[0].selected, 2);
    }
}
