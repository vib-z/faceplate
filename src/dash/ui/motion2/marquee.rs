//! Marquee: one row of items (headlines, customers, events) joined by
//! ` · `, as a variant of `tape`. When they fit it holds still. When they
//! overflow it shows the items that fit and `+3`, and moves on by one item
//! on each refresh, never on a timer. Hovering holds it and shows the item
//! whole on the bottom edge; the wheel moves it an item a notch. `--print`
//! lists every item, one a row.
//!
//! Motion: on the way in the items arrive left to right on the entrance
//! clock. On a refresh that overflows, the row slides by one item in four
//! steps. Items new with this refresh are bold until the next.

use std::collections::HashSet;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Span,
    widgets::Paragraph,
};

use super::super::charts::{cells as width_of, put};
use super::super::motion::{enter, moves};
use super::super::{Dash, Hit};
use crate::dash::mapping::fmt_num;
use crate::dash::model::motion::Item;

/// Steps a slide takes.
const SLIDE: u64 = 4;
const SEP: &str = " · ";

/// One terminal cell of the row: its symbol, its style and the item it
/// belongs to. A wide letter's right half is a cell with no symbol, so a
/// row's length is its width.
type Cell = (String, Style, Option<usize>);

/// `s` as cells.
fn glyphs(s: &str, st: Style, k: Option<usize>) -> Vec<Cell> {
    let mut out = vec![];
    for g in Span::raw(s).styled_graphemes(Style::default()) {
        let w = width_of(g.symbol);
        if w > 0 {
            out.push((g.symbol.to_string(), st, k));
            out.extend((1..w).map(|_| (String::new(), st, k)));
        }
    }
    out
}

/// What a marquee remembers between frames.
#[derive(Debug, Default, Clone)]
pub(in crate::dash::ui) struct Reel {
    /// The first item shown, and the item and frame the last slide began at.
    head: usize,
    slid: Option<(usize, u64)>,
    /// Whether the row overflowed when last drawn.
    over: bool,
    /// The items at the revision before this one, and at this one.
    before: Option<HashSet<String>>,
    now: HashSet<String>,
}

impl Dash {
    /// What an item says: its label (when the panel has one) and its value,
    /// with a tape's change.
    fn marquee_item(&self, i: usize, it: &Item, color: Color, k: usize, hov: Option<usize>) -> Vec<Cell> {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let mut out: Vec<Cell> = vec![];
        let mut push = |s: &str, st: Style| out.extend(glyphs(s, st, Some(k)));
        let mut text = self.st(pal.text);
        if hov == Some(k) {
            text = text.add_modifier(Modifier::UNDERLINED);
        }
        if p.label.is_some() {
            push(&it.label, Style::default().fg(color).add_modifier(Modifier::BOLD));
            push(" ", text);
        }
        push(&it.value.map_or_else(|| it.state.clone(), |v| fmt_num(v, &p.fmt)), text);
        match it.other {
            Some(d) if d > 0.0 => push(&format!(" ▲{}", fmt_num(d, &p.fmt)), self.st(pal.good)),
            Some(d) if d < 0.0 => push(&format!(" ▼{}", fmt_num(-d, &p.fmt)), self.st(pal.bad)),
            _ => {}
        }
        out
    }

    /// An item's name across refreshes: its label, or its text when the
    /// panel has no label.
    fn marquee_key(&self, i: usize, it: &Item) -> String {
        if self.dash.panels[i].label.is_some() { it.label.clone() } else { it.state.clone() }
    }

    /// Items new with this refresh: not among the items of the one before.
    fn marquee_fresh(&self, i: usize, items: &[Item]) -> Vec<bool> {
        self.memory(i, |mem| match &mem.reel.before {
            Some(known) => items.iter().map(|it| !known.contains(&self.marquee_key(i, it))).collect(),
            None => vec![false; items.len()],
        })
    }

    /// On each new revision of the data: the items noted, and the row moved
    /// on by one item if it overflowed before and is not held. Returns the
    /// first item and the slide under way, as (where it began, frames since).
    fn marquee_turn(&self, i: usize, items: &[Item], overflows: bool) -> (usize, Option<(usize, u64)>) {
        let n = items.len().max(1);
        let rev = self.panels[i].rev;
        let tick = self.tick();
        let held = matches!(self.hover, Some(Hit::Item(h, _) | Hit::Panel(h)) if h == i);
        let keys: HashSet<String> = items.iter().map(|it| self.marquee_key(i, it)).collect();
        self.memory(i, |mem| {
            let reel = &mut mem.reel;
            if mem.rev != Some(rev) {
                let first = mem.rev.is_none();
                mem.rev = Some(rev);
                reel.before = Some(if first { keys.clone() } else { std::mem::take(&mut reel.now) });
                reel.now = keys;
                if !first && reel.over && overflows && !held {
                    let from = reel.head % n;
                    reel.head = (from + 1) % n;
                    reel.slid = Some((from, tick.frame));
                }
            }
            reel.over = overflows;
            let slide = reel
                .slid
                .map(|(from, at)| (from % n, tick.frame.saturating_sub(at)))
                .filter(|&(_, s)| !tick.still && s + 1 < SLIDE);
            (reel.head % n, slide)
        })
    }

    /// The wheel: move the row an item forward or back, sliding.
    pub(in crate::dash::ui) fn marquee_wheel(&mut self, i: usize, d: i64) {
        let n = self.len(i);
        if n == 0 {
            return;
        }
        let frame = self.tick().frame;
        self.memory(i, |mem| {
            let reel = &mut mem.reel;
            let from = reel.head % n;
            reel.head = (from as i64 + d).rem_euclid(n as i64) as usize;
            reel.slid = Some((from, frame));
        });
    }

    /// The row at rest: whole items from `head` that fit in `w`, then `+3`.
    fn marquee_rest(&self, cells: &[Vec<Cell>], head: usize, w: usize) -> Vec<Cell> {
        let n = cells.len();
        let mut out: Vec<Cell> = vec![];
        let mut shown = 0;
        for k in 0..n {
            let item = &cells[(head + k) % n];
            let add = item.len() + if k == 0 { 0 } else { SEP.chars().count() };
            let rest = n - k - 1;
            let tail = if rest > 0 { format!(" +{rest}").chars().count() } else { 0 };
            if out.len() + add + tail > w {
                break;
            }
            if k > 0 {
                out.extend(glyphs(SEP, self.st(self.palette.muted), None));
            }
            out.extend(item.iter().cloned());
            shown += 1;
        }
        if shown == 0 {
            // Not even one whole item: as much of the first as fits.
            let tail = if n > 1 { format!(" +{}", n - 1).chars().count() } else { 0 };
            let keep = w.saturating_sub(tail);
            out.extend(cells[head % n].iter().cloned().take(keep));
            // A wide letter cut in half is a blank.
            if cells[head % n].get(keep).is_some_and(|c| c.0.is_empty())
                && let Some(last) = out.last_mut()
            {
                last.0 = " ".into();
            }
            shown = 1;
        }
        if shown < n {
            out.extend(glyphs(&format!(" +{}", n - shown), self.st(self.palette.muted), None));
        }
        out
    }

    pub(in crate::dash::ui) fn draw_marquee(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        items: &[Item],
        color: Color,
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        if items.is_empty() {
            f.render_widget(Paragraph::new("nothing to show").style(self.st(pal.muted)), r);
            return;
        }
        let mut cells: Vec<Vec<Cell>> =
            items.iter().enumerate().map(|(k, it)| self.marquee_item(i, it, color, k, hovered)).collect();
        let buf = f.buffer_mut();
        // `--print` lists every item, one a row.
        if self.print {
            for (y, c) in cells.iter().enumerate().take(r.height as usize) {
                let line: String = c.iter().map(|x| x.0.as_str()).collect();
                put(buf, r.x, r.y + y as u16, &line, r.width, self.st(pal.text));
            }
            return;
        }
        let w = r.width as usize;
        let sep = SEP.chars().count();
        let total: usize = cells.iter().map(Vec::len).sum::<usize>() + sep * (cells.len() - 1);
        let overflows = total > w;
        let (head, slide) = self.marquee_turn(i, items, overflows);
        // New with this refresh: bold until the next.
        for (c, new) in cells.iter_mut().zip(self.marquee_fresh(i, items)) {
            if new {
                c.iter_mut().for_each(|x| x.1 = x.1.add_modifier(Modifier::BOLD));
            }
        }
        let row: Vec<Cell> = match slide {
            Some((from, s)) if overflows => {
                // A continuous strip from where the slide began, moved by
                // a step of the item that leaves (or arrives, going back).
                let n = cells.len();
                let forward = head == (from + 1) % n;
                let start = if forward { from } else { head };
                let lead = cells[start].len() + sep;
                let u = moves::along(Some(s), SLIDE);
                let shift = (lead as f64 * if forward { u } else { 1.0 - u }).round() as usize;
                let mut strip: Vec<Cell> = vec![];
                let mut k = 0;
                while strip.len() < shift + w && k < 2 * n + 2 {
                    if k > 0 {
                        strip.extend(glyphs(SEP, self.st(pal.muted), None));
                    }
                    strip.extend(cells[(start + k) % n].iter().cloned());
                    k += 1;
                }
                strip.into_iter().skip(shift).take(w).collect()
            }
            _ if overflows => self.marquee_rest(&cells, head, w),
            _ => {
                let mut all: Vec<Cell> = vec![];
                for (k, c) in cells.iter().enumerate() {
                    if k > 0 {
                        all.extend(glyphs(SEP, self.st(pal.muted), None));
                    }
                    all.extend(c.iter().cloned());
                }
                all
            }
        };
        // The way in: items arrive left to right.
        let order: Vec<usize> = {
            let mut seen = vec![];
            for c in &row {
                if let Some(k) = c.2
                    && seen.last() != Some(&k)
                {
                    seen.push(k);
                }
            }
            seen
        };
        let arrived = enter::arrived(order.len(), self.entrance(i));
        let shown: HashSet<usize> = order.iter().take(arrived).copied().collect();
        let last_shown = row.iter().rposition(|c| c.2.is_some_and(|k| shown.contains(&k))).unwrap_or(0);
        for (x, (ch, st, k)) in row.iter().enumerate() {
            let visible = match k {
                Some(k) => shown.contains(k),
                None => arrived == order.len() || x < last_shown,
            };
            // A wide letter goes down whole or not at all: never half, and
            // never past the edge when its right half was cut.
            let wide = row.get(x + 1).is_some_and(|c| c.0.is_empty() && c.2 == *k);
            if visible && !ch.is_empty() && width_of(ch) <= 1 + usize::from(wide) {
                put(buf, r.x + x as u16, r.y, ch, 1 + u16::from(wide), *st);
            }
        }
        // Each item's cells answer hover and click.
        let mut x = 0;
        while x < row.len() {
            match row[x].2 {
                Some(k) => {
                    let end = row[x..].iter().position(|c| c.2 != Some(k)).map_or(row.len(), |e| x + e);
                    self.hit(Rect::new(r.x + x as u16, r.y, (end - x) as u16, 1), Hit::Item(i, k));
                    x = end;
                }
                None => x += 1,
            }
        }
    }

    /// With nothing on the panel hovered, the bottom edge gives the row's
    /// first item whole, not the selection the row has moved past.
    pub(in crate::dash::ui) fn marquee_caption(&self, i: usize, items: &[Item]) -> Option<String> {
        if items.is_empty() || matches!(self.hover, Some(Hit::Item(h, _)) if h == i) {
            return None;
        }
        let head = self.memory(i, |mem| mem.reel.head) % items.len();
        Some(items[head].caption.clone()).filter(|c| !c.is_empty())
    }

    /// The items that fit and `+3`, as the row rests.
    pub(in crate::dash::ui) fn marquee_line(&self, i: usize, items: &[Item], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        if items.is_empty() {
            return vec![Span::styled("nothing to show", self.st(pal.muted))];
        }
        let cells: Vec<Vec<Cell>> =
            items.iter().enumerate().map(|(k, it)| self.marquee_item(i, it, pal.accent, k, None)).collect();
        let head = self.memory(i, |mem| mem.reel.head) % items.len();
        self.marquee_rest(&cells, head, w).into_iter().filter(|c| !c.0.is_empty()).map(|(c, st, _)| Span::styled(c, st)).collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::kit::*;
    use super::*;
    use crate::dash::model::PanelData;

    const MARQUEE: &str = "kind = \"marquee\"\nvalue = \"news[].title\"";

    fn news(titles: &[&str]) -> Value {
        json!({"news": titles.iter().map(|t| json!({"title": t})).collect::<Vec<_>>()})
    }

    const LONG: [&str; 6] = [
        "Acme raises its forecast",
        "Rates hold for a third month",
        "Chip makers lead the rally",
        "Oil slips on supply news",
        "A quiet open in Tokyo",
        "Retail sales beat estimates",
    ];

    fn row(d: &crate::dash::ui::Dash, f: u64, w: u16) -> String {
        shot(d, f, w, 6).lines().find(|l| l.starts_with('│')).unwrap().trim_matches('│').to_string()
    }

    #[test]
    fn wide_headlines_keep_their_place_and_their_cells() {
        let mut d = board(MARQUEE);
        d.hold_still();
        feed(&mut d, 0, news(&["東京市場", "UK equities"]));
        let b = draw(&d, 0, 60, 12);
        let y = row_of(&text(&b), "UK equities");
        let at = |x: u16| b[(x, y)].symbol().to_string();
        let uk = (0..60).find(|&x| at(x) == "U" && at(x + 1) == "K").unwrap();
        // 東京市場 takes eight cells, then " · ".
        let head: Vec<String> = (uk - 11..uk).step_by(2).take(4).map(at).collect();
        assert_eq!(head, ["東", "京", "市", "場"], "{}", text(&b));
        assert_eq!((d.hit_at(uk, y), d.hit_at(uk - 4, y)), (Some(Hit::Item(0, 1)), Some(Hit::Item(0, 0))));
        // Cut on a wide letter, the row never spills onto the border.
        feed(&mut d, 100, news(&["東京市場東京市場東京市場東京市場東京市場東京市場東京市場東京市場", "UK equities"]));
        for w in [30, 31] {
            let b = draw(&d, 100, w, 6);
            let y = (0..6).find(|&y| b[(1, y)].symbol() == "東").unwrap();
            assert_eq!(b[(w - 1, y)].symbol(), "│", "{}", text(&b));
        }
    }

    #[test]
    fn items_that_fit_hold_still_and_the_rest_say_how_many_at_three_sizes() {
        let mut d = board(MARQUEE);
        d.hold_still();
        feed(&mut d, 0, news(&["Up 3%", "New hire", "Q3 closed"]));
        assert!(row(&d, 0, 60).starts_with("Up 3% · New hire · Q3 closed"), "{}", row(&d, 0, 60));
        feed(&mut d, 1, news(&LONG));
        let small = shot(&d, 1, 30, 6);
        assert!(small.contains("Acme raises its forecast +5"), "{small}");
        let mid = row(&d, 1, 60);
        assert!(mid.starts_with("Acme raises its forecast · Rates hold for a third month +4"), "{mid}");
        let huge = shot(&d, 1, 160, 40);
        assert!(huge.contains("Oil slips on supply news · A quiet open in Tokyo +1"), "{huge}");
        let print = shot(&{
            let mut p = board(MARQUEE);
            p.print = true;
            feed(&mut p, 0, news(&LONG));
            p
        }, 0, 60, 20);
        assert!(LONG.iter().all(|t| print.contains(t)), "--print lists every item:\n{print}");
    }

    #[test]
    fn a_refresh_slides_the_row_one_item_in_four_steps_then_rests() {
        let mut d = board(MARQUEE);
        feed(&mut d, 0, news(&LONG));
        assert!(row(&d, 50, 60).starts_with("Acme"));
        feed(&mut d, 100, news(&LONG));
        let frames: Vec<String> = (100..105).map(|f| row(&d, f, 60)).collect();
        let lead = |s: &str| s.find("Rates").map(|x| s[..x].chars().count());
        let at: Vec<Option<usize>> = frames.iter().map(|s| lead(s)).collect();
        assert!(at.windows(2).take(3).all(|w| w[0].unwrap_or(0) > w[1].unwrap_or(0)), "{at:?}\n{}", frames.join("\n"));
        assert!(frames[3].starts_with("Rates hold for a third month +5"), "lands on the fourth step:\n{}", frames[3]);
        assert_eq!(frames[4], frames[3]);
        assert_eq!(row(&d, 140, 60), frames[4], "no idle timer: it waits for the next refresh");
    }

    #[test]
    fn hovering_holds_it_and_the_wheel_moves_it() {
        let mut d = board(MARQUEE);
        d.hold_still();
        feed(&mut d, 0, news(&LONG));
        row(&d, 0, 60);
        d.hover = Some(Hit::Item(0, 0));
        feed(&mut d, 1, news(&LONG));
        assert!(row(&d, 1, 60).starts_with("Acme"), "held while hovered");
        d.hover = None;
        d.marquee_wheel(0, 1);
        assert!(row(&d, 2, 60).starts_with("Rates"), "{}", row(&d, 2, 60));
        assert!(shot(&d, 2, 60, 6).contains("╰ Rates hold for a third month"), "the edge names the first item:\n{}", shot(&d, 2, 60, 6));
        d.marquee_wheel(0, -2);
        assert!(row(&d, 3, 60).starts_with("Retail"), "back past the first wraps:\n{}", row(&d, 3, 60));
    }

    #[test]
    fn new_items_are_bold_until_the_next_refresh_and_the_way_in_cascades() {
        let mut d = board(MARQUEE);
        feed(&mut d, 0, news(&["Up 3%", "New hire"]));
        let f0 = row(&d, 0, 60);
        assert!(f0.contains("Up 3%") && !f0.contains("New hire"), "items arrive left to right:\n{f0}");
        assert!(row(&d, 4, 60).contains("New hire"));
        feed(&mut d, 100, news(&["Up 3%", "New hire", "Q3 closed"]));
        let y = 2;
        assert!(bold(&draw(&d, 110, 60, 6), y).contains("Q3 closed") && !bold(&draw(&d, 110, 60, 6), y).contains("Up 3%"), "{}", bold(&draw(&d, 110, 60, 6), y));
        feed(&mut d, 200, news(&["Up 3%", "New hire", "Q3 closed"]));
        assert!(!bold(&draw(&d, 210, 60, 6), y).contains("Q3 closed"), "not new any more");
        let mut still = board(MARQUEE);
        still.hold_still();
        feed(&mut still, 0, news(&["Up 3%", "New hire"]));
        assert!(row(&still, 0, 60).contains("New hire"), "reduced motion draws every item at once");
    }

    #[test]
    fn odd_data_and_the_one_line_form() {
        let mut d = board("kind = \"marquee\"\nlabel = \"q[].sym\"\nvalue = \"q[].px\"\ndelta = \"q[].chg\"");
        d.hold_still();
        for (k, v) in [
            json!(null),
            json!({"q": []}),
            json!({"q": [{"sym": "ACME", "px": 12.5, "chg": 0.4}, {"sym": null, "px": "halted"}, {"px": null}]}),
        ]
        .into_iter()
        .enumerate()
        {
            feed(&mut d, k as u64, v);
            for (w, h) in [(30, 6), (60, 20), (160, 40), (12, 3)] {
                assert_eq!(shot(&d, k as u64, w, h).lines().count(), h as usize);
            }
        }
        assert!(row(&d, 2, 60).contains("ACME 12.5 ▲0.4") && row(&d, 2, 60).contains("halted"), "{}", row(&d, 2, 60));
        let Ok(PanelData::Motion(items)) = &d.panels[0].data else { panic!() };
        let line = |w: usize| d.marquee_line(0, items, w).iter().map(|s| s.content.to_string()).collect::<String>();
        assert!(line(14).starts_with("ACME 12.5") && line(14).ends_with("+2"), "{}", line(14));
    }
}
