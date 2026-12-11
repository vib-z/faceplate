//! Badges: pills of a glyph, a word and a count, flowing left to right
//! onto as many lines as they need.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use super::super::motion::{State, classify, enter};
use super::super::{Dash, Hit};
use super::cells as width;
use crate::dash::cards::Card;
use crate::dash::cards::badges::Badge;
use crate::dash::mapping::fmt_num;
use crate::dash::model::PanelData;
use crate::motion as m;

/// Cells between pills.
const GAP: usize = 3;
/// A word longer than this is cut in its pill; hover shows it whole.
const WORD: usize = 16;
/// The width a natural height assumes: a 60-column board's panel.
const FLOW: usize = 58;

/// A pill's cells.
fn pill_width(b: &Badge) -> usize {
    2 + b.label.as_ref().map_or(0, |l| width(l).min(WORD) + 1) + width(&b.text)
}

/// Each pill's place in `w` cells: (line, x, width), left to right with
/// `GAP` between; a pill wider than the line is cut to it.
fn flow(b: &[Badge], w: usize) -> Vec<(usize, usize, usize)> {
    let mut out = vec![];
    let (mut line, mut x) = (0, 0);
    for p in b {
        let pw = pill_width(p).min(w);
        if x > 0 && x + GAP + pw > w {
            line += 1;
            x = 0;
        } else if x > 0 {
            x += GAP;
        }
        out.push((line, x, pw));
        x += pw;
    }
    out
}

impl Dash {
    fn badges_before(&self, i: usize) -> Option<&Vec<Badge>> {
        match &self.panels[i].before {
            Some(PanelData::Card(Card::Badges(b))) => Some(b),
            _ => None,
        }
    }

    /// Something waiting on the owner: a flag, or a blocked state.
    fn badge_waits(b: &Badge) -> bool {
        !b.zero() && (b.waiting || classify(b.state.as_deref().or(b.label.as_deref()).unwrap_or("")) == State::Blocked)
    }

    /// A pill's glyph and its tone: a count with a sign by whether the move
    /// is good, else the state its word names; at zero, dim.
    fn badge_tone(&self, i: usize, b: &Badge, color: Color) -> (&'static str, Color) {
        let pal = &self.palette;
        if b.zero() {
            return ("○", pal.muted);
        }
        if let Some(up) = b.sign() {
            let good_down = self.dash.panels[i].cards.as_ref().is_some_and(|c| c.good_down);
            return (if up { "▲" } else { "▼" }, if up != good_down { pal.good } else { pal.bad });
        }
        if b.waiting {
            return ("▲", pal.warn);
        }
        // An idle word (open, queued) is a plain count: its ○ would read as
        // the dim of a zero.
        match classify(b.state.as_deref().or(b.label.as_deref()).unwrap_or("")) {
            State::Unknown | State::Idle => ("●", color),
            s @ State::Done => (s.glyph(), pal.good),
            s @ State::Error => (s.glyph(), pal.bad),
            s @ State::Blocked => (s.glyph(), pal.warn),
            s @ State::Working => (s.glyph(), color),
        }
    }

    /// A pill's spans at rest: glyph, word, count.
    fn pill(&self, i: usize, b: &Badge, color: Color, word: bool) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let (g, tone) = self.badge_tone(i, b, color);
        let dim = b.zero();
        let mut out = vec![Span::styled(g, self.st(tone)), Span::raw(" ")];
        if word && let Some(l) = &b.label {
            let st = if dim { self.st(pal.muted) } else if Self::badge_waits(b) { self.st(pal.text).add_modifier(Modifier::BOLD) } else { self.st(pal.text) };
            out.push(Span::styled(super::super::charts::trunc(l, WORD), st));
            out.push(Span::raw(" "));
        }
        let st = if dim { self.st(pal.muted) } else { self.st(pal.text).add_modifier(Modifier::BOLD) };
        out.push(Span::styled(b.text.clone(), st));
        out
    }

    pub(in crate::dash::ui) fn badges_height(b: &[Badge]) -> u16 {
        (flow(b, FLOW).last().map_or(1, |p| p.0 + 1) as u16 + 2).clamp(3, 8)
    }

    pub(in crate::dash::ui) fn draw_badges(&self, f: &mut Frame, i: usize, r: Rect, b: &[Badge], color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let (w, h) = (r.width as usize, r.height as usize);
        if b.is_empty() || w == 0 || h == 0 {
            return self.quiet(f, r, "no badges");
        }
        let places = flow(b, w);
        // More lines than room: the last line shown ends in "+N" for the rest.
        let more = |n: usize| format!("+{}", b.len() - n);
        let mut shown = places.iter().take_while(|p| p.0 < h).count();
        if shown < b.len() {
            while shown > 0 && places[shown - 1].0 == h - 1 && places[shown - 1].1 + places[shown - 1].2 + GAP + width(&more(shown - 1)) > w {
                shown -= 1;
            }
        }
        // In: the pills arrive left to right. An update: counts settle and
        // flash, a new pill pings in its glyph's place.
        let arrived = enter::arrived(shown, self.entrance(i));
        let tick = self.tick();
        let since = self.since(i, tick);
        let before = self.badges_before(i);
        let fmt = &self.dash.panels[i].fmt;
        let ps = &self.panels[i];
        let buf = f.buffer_mut();
        for (k, x) in b.iter().enumerate() {
            let old = before.and_then(|bb| bb.iter().find(|o| o.key() == x.key()));
            // Every count passes the shared gate, so it can tell a few
            // changes from a new picture.
            let same = self.flash_from(i, old.map(|o| o.text.as_str()), &x.text);
            if k >= arrived {
                continue;
            }
            let mut spans = self.pill(i, x, color, true);
            if before.is_some()
                && old.is_none()
                && let Some(g) = since.and_then(m::ping_glyph)
            {
                self.moving();
                spans[0].content = g.into();
            }
            let count = spans.pop().expect("a count");
            let text = match (x.value, old.and_then(|o| o.value), since) {
                (Some(v), Some(o), Some(s)) if s < m::SETTLE && o != v && x.text == fmt_num(v, fmt) => fmt_num(m::settle(o, v, s), fmt),
                _ => x.text.clone(),
            };
            match same {
                // The count is bold already: its changed digits flash in the
                // panel's colour.
                Some(same) => {
                    spans.push(Span::styled(text.chars().take(same).collect::<String>(), count.style));
                    spans.push(Span::styled(text.chars().skip(same).collect::<String>(), self.st(color).add_modifier(Modifier::BOLD)));
                }
                None => spans.push(Span::styled(text, count.style)),
            }
            let mut line = Line::from(spans);
            if self.picked(i) && k == ps.selected {
                line = line.patch_style(Style::default().add_modifier(Modifier::REVERSED));
            } else if hovered == Some(k) {
                line = line.patch_style(Style::default().add_modifier(Modifier::UNDERLINED));
            }
            let (row, px, pw) = places[k];
            let area = Rect::new(r.x + px as u16, r.y + row as u16, pw as u16, 1);
            buf.set_line(area.x, area.y, &line, area.width);
            self.hit(area, Hit::Item(i, k));
        }
        if shown < b.len() && arrived == shown {
            let (row, x) = match shown {
                0 => (0, 0),
                n => (places[n - 1].0, places[n - 1].1 + places[n - 1].2 + GAP),
            };
            buf.set_stringn(r.x + x.min(w) as u16, r.y + row as u16, more(shown), w - x.min(w), self.st(pal.muted));
        }
    }

    /// One line: every pill, the smallest counts dropped into `+3` as it
    /// narrows; something waiting on the owner goes last.
    pub(in crate::dash::ui) fn badges_line(&self, i: usize, b: &[Badge], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let color = self.panel_color(i);
        if b.is_empty() {
            return vec![Span::styled("no badges", self.st(pal.muted))];
        }
        let mut drop: Vec<usize> = (0..b.len()).collect();
        drop.sort_by(|&p, &q| (Self::badge_waits(&b[p]), b[p].value.unwrap_or(0.0)).partial_cmp(&(Self::badge_waits(&b[q]), b[q].value.unwrap_or(0.0))).unwrap_or(std::cmp::Ordering::Equal));
        let line = |keep: &[bool], word: bool| {
            let mut out: Vec<Span<'static>> = vec![];
            for x in b.iter().zip(keep).filter(|(_, k)| **k).map(|(x, _)| x) {
                if !out.is_empty() {
                    out.push(Span::raw("  "));
                }
                out.extend(self.pill(i, x, color, word));
            }
            let gone = keep.iter().filter(|k| !**k).count();
            if gone > 0 {
                out.push(Span::styled(format!("  +{gone}"), self.st(pal.muted)));
            }
            out
        };
        let mut keep = vec![true; b.len()];
        let fits = |s: &[Span]| s.iter().map(Span::width).sum::<usize>() <= w;
        for &k in &drop {
            if fits(&line(&keep, true)) || keep.iter().filter(|x| **x).count() == 1 {
                break;
            }
            keep[k] = false;
        }
        let full = line(&keep, true);
        if fits(&full) { full } else { line(&keep, false) }
    }

    /// The title's one loop: a pill waiting on the owner breathes there.
    pub(in crate::dash::ui) fn badges_mark(&self, b: &[Badge]) -> Option<String> {
        let waiting: Vec<&Badge> = b.iter().filter(|x| Self::badge_waits(x)).collect();
        match waiting.as_slice() {
            [] => None,
            [x] => Some(format!("{} {}", self.breathe(), x.label.as_ref().map_or(x.text.clone(), |l| format!("{l} {}", x.text)))),
            many => Some(format!("{} {} waiting", self.breathe(), many.len())),
        }
    }

    /// Enter runs the panel's action on the selected badge, behind its y/N;
    /// without one, Enter shows the badge as text.
    pub(in crate::dash::ui) fn badges_enter(&mut self, i: usize) -> bool {
        if !matches!(self.panels[i].data, Ok(PanelData::Card(Card::Badges(_)))) {
            return false;
        }
        match self.dash.actions.iter().position(|a| a.panel == Some(i)) {
            Some(a) => {
                self.request_action(a);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, board, fed, feed, panel, style_at, styled};
    use crate::dash::cards::Card;
    use crate::dash::cards::badges::{Badge, caption, summary};
    use crate::dash::model::PanelData;
    use crate::dash::ui::{Dash, Popup};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::style::Modifier;
    use serde_json::{Value, json};

    const SPEC: &str = "[[panel]]\nid = \"prs\"\ntitle = \"PRs\"\nsource = \"s\"\nkind = \"badges\"\n";

    /// Made-up pull request counts; a failing pill when `failing`.
    fn prs(open: i64, failing: bool) -> Value {
        let mut b = vec![
            json!({"label": "open", "count": open}),
            json!({"label": "blocked", "count": 2, "waiting": true}),
            json!({"label": "merged", "count": 31}),
            json!({"label": "drafts", "count": 0}),
            json!({"label": "vs last week", "count": "+12%"}),
        ];
        if failing {
            b.insert(2, json!({"label": "failing", "count": 1, "state": "failed"}));
        }
        json!({"prs": b})
    }

    fn badges(d: &Dash) -> Vec<Badge> {
        match &d.panels[0].data {
            Ok(PanelData::Card(Card::Badges(b))) => b.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn rows(d: &Dash, w: u16, h: u16) -> Vec<String> {
        panel(d, w, h)
            .lines()
            .filter(|l| l.starts_with('│'))
            .map(|l| l.chars().skip(1).collect::<String>().strip_suffix('│').unwrap_or_default().trim_end().to_string())
            .collect()
    }

    fn key(d: &mut Dash, code: KeyCode) {
        d.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn badges_read_a_word_a_count_and_a_state_from_rows_or_an_object() {
        let d = fed(SPEC, prs(12, true), 100);
        let b = badges(&d);
        assert_eq!(b.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["12", "2", "1", "31", "0", "+12%"]);
        assert_eq!((b[5].sign(), b[5].value, b[4].zero(), b[0].zero()), (Some(true), Some(12.0), true, false));
        assert_eq!(caption(&b, 1).unwrap(), "blocked 2 · waiting on you");
        assert_eq!(caption(&b, 2).unwrap(), "failing 1 · failed");
        assert_eq!(summary(&b), "open 12 · blocked 2 · failing 1 · merged 31 · drafts 0 · vs last week +12%");
        let j = d.panels[0].data.as_ref().unwrap().json(&Default::default());
        assert_eq!(j["badges"][1], json!({"label": "blocked", "value": 2.0, "text": "2", "state": null, "waiting": true}));
        // An object of counts is a badge a key, in its order; the panel's
        // format reads the numbers.
        let d = fed(&format!("{SPEC}format = \"compact\"\n"), json!({"done": 1200, "open": 7, "blocked": 0}), 100);
        let b = badges(&d);
        assert_eq!(b.iter().map(|x| format!("{} {}", x.label.as_deref().unwrap(), x.text)).collect::<Vec<_>>(), ["done 1.2k", "open 7", "blocked 0"]);
    }

    #[test]
    fn pills_wrap_to_the_box_and_the_rest_count_as_more() {
        let mut d = fed(SPEC, prs(12, false), 100);
        d.touch();
        d.hold_still();
        assert_eq!(rows(&d, 60, 6), ["● open 12   ▲ blocked 2   ✓ merged 31   ○ drafts 0", "▲ vs last week +12%", "", ""]);
        assert_eq!(rows(&d, 30, 6), ["● open 12   ▲ blocked 2", "✓ merged 31   ○ drafts 0", "▲ vs last week +12%", ""]);
        assert_eq!(rows(&d, 30, 4), ["● open 12   ▲ blocked 2", "✓ merged 31   +2"]);
        assert_eq!(rows(&d, 160, 40)[0], "● open 12   ▲ blocked 2   ✓ merged 31   ○ drafts 0   ▲ vs last week +12%");
        // The selected pill reversed; a zero dim; the counts bold.
        let t = styled(&d, 60, 6);
        assert!(style_at(&t, "● open").unwrap().add_modifier.contains(Modifier::REVERSED));
        let drafts = style_at(&t, "drafts 0").unwrap();
        assert!(drafts.fg == d.st(d.palette.muted).fg && !drafts.add_modifier.contains(Modifier::BOLD));
        assert!(style_at(&t, "31   ○").unwrap().add_modifier.contains(Modifier::BOLD));
        // The title's one loop: what waits on the owner, at rest "▓".
        assert!(board(&d, 60, 8).lines().any(|l| l.contains("PRs") && l.contains("▓ blocked 2")));
        // One line: the smallest counts go into "+N", what waits goes last,
        // then the words.
        assert_eq!(d.compact_line(0, 80).to_string(), "● open 12  ▲ blocked 2  ✓ merged 31  ○ drafts 0  ▲ vs last week +12%");
        assert_eq!(d.compact_line(0, 40).to_string(), "▲ blocked 2  ✓ merged 31  +3");
        assert_eq!(d.compact_line(0, 12).to_string(), "▲ 2  +4");
        // Printed: every pill, wrapped.
        let mut p = fed(SPEC, prs(12, false), 100);
        p.print = true;
        assert_eq!(rows(&p, 30, 6)[2], "▲ vs last week +12%");
    }

    #[test]
    fn a_click_selects_a_pill_hover_shows_it_whole_and_enter_runs_the_panels_action() {
        let mut d = fed(SPEC, prs(12, false), 100);
        d.hold_still();
        let screen = panel(&d, 60, 6);
        let (y, line) = screen.lines().enumerate().find(|(_, l)| l.contains("merged")).unwrap();
        let x = line[..line.find("merged").unwrap()].chars().count();
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x as u16, row: y as u16, modifiers: KeyModifiers::NONE });
        assert_eq!(d.panels[0].selected, 2);
        key(&mut d, KeyCode::Right);
        assert_eq!(d.panels[0].selected, 3);
        let data = d.panels[0].data.clone().unwrap();
        assert_eq!(d.data_caption(0, &data, 1).unwrap(), "blocked 2 · waiting on you");
        // Without an action, Enter shows the badge as text.
        key(&mut d, KeyCode::Enter);
        assert!(matches!(d.popup, Some(Popup::Detail { .. })));
        // With one, Enter asks y/N to run it on the selected badge.
        let spec = format!("{SPEC}[[action]]\nkey = \"o\"\nlabel = \"List them\"\npanel = \"prs\"\nexec = [\"echo\", \"{{label}}\"]\n");
        let mut d = fed(&spec, prs(12, false), 100);
        d.interactive = true;
        key(&mut d, KeyCode::Right);
        key(&mut d, KeyCode::Enter);
        assert!(matches!(d.popup, Some(Popup::Confirm { action: 0, .. })), "{:?}", d.status);
    }

    #[test]
    fn double_click_opens_badge_details_even_with_an_action() {
        let spec = format!("{SPEC}[[action]]\nkey = \"o\"\nlabel = \"List them\"\npanel = \"prs\"\nexec = [\"echo\", \"{{label}}\"]\n");
        let mut d = fed(&spec, prs(12, false), 100);
        d.interactive = true;
        d.hold_still();
        let screen = panel(&d, 60, 6);
        let (row, line) = screen.lines().enumerate().find(|(_, l)| l.contains("merged")).unwrap();
        let column = line[..line.find("merged").unwrap()].chars().count();
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: column as u16,
            row: row as u16,
            modifiers: KeyModifiers::NONE,
        };
        d.mouse(click);
        d.mouse(click);
        assert!(matches!(d.popup, Some(Popup::Detail { panel: Some(0), .. })), "{:?}", d.popup);
        assert_eq!(d.panels[0].selected, 2);
        assert!(d.picked(0));
    }

    #[test]
    fn odd_badges_draw_without_a_panic() {
        let long = "y".repeat(200);
        for data in [
            json!({"prs": []}),
            json!({"prs": "open"}),
            json!({"prs": [{}, {"label": long, "count": 1e15}, {"label": "nan", "count": "n/a"}, {"count": -3}]}),
            json!({"prs": [{"label": "a", "count": 1}, {"label": "a", "count": 2}]}),
            json!({"open": 1, "closed": 2}),
        ] {
            let mut d = fed(SPEC, data, 100);
            for f in [100, 101, 200] {
                at(&d, f);
                for (w, h) in [(1, 1), (2, 3), (4, 3), (20, 3), (30, 6), (40, 12), (60, 20), (160, 40)] {
                    panel(&d, w, h);
                    d.compact_line(0, w);
                }
            }
            d.print = true;
            panel(&d, 30, 6);
        }
        let d = fed(SPEC, json!({"prs": []}), 100);
        assert_eq!(rows(&d, 30, 4)[0].trim(), "no badges");
        // A long word is cut in its pill, and its count stays whole.
        let d = fed(SPEC, json!({"prs": [{"label": "y".repeat(40), "count": 7}, {"label": "x", "count": -3}]}), 100);
        d.hold_still();
        assert_eq!(rows(&d, 60, 4)[0], format!("● {}… 7   ▼ x -3", "y".repeat(15)));
    }

    #[test]
    fn pills_cascade_in_counts_settle_and_flash_and_a_new_pill_pings() {
        let mut d = fed(SPEC, prs(12, false), 100);
        at(&d, 100);
        let first = rows(&d, 160, 6)[0].clone();
        at(&d, 110);
        let rest = rows(&d, 160, 6)[0].clone();
        assert!(first.len() < rest.len() && rest.starts_with(&first), "left to right:\n{first}\n{rest}");
        // One count moves: it steps from the old value, its changed digits
        // in the panel's colour.
        at(&d, 300);
        feed(&mut d, prs(15, false));
        assert!(rows(&d, 160, 6)[0].starts_with("● open 12 "));
        at(&d, 301);
        let mid = rows(&d, 160, 6)[0].clone();
        assert!(mid.starts_with("● open 13 ") || mid.starts_with("● open 14 "), "{mid}");
        let t = styled(&d, 160, 6);
        let buf = t.backend().buffer();
        assert_eq!(Some(buf[(9, 1)].fg), d.st(d.panel_color(0)).fg, "the changed digit flashes");
        assert_ne!(Some(buf[(8, 1)].fg), d.st(d.panel_color(0)).fg);
        at(&d, 303);
        assert!(rows(&d, 160, 6)[0].starts_with("● open 15 "));
        // A new pill pings where its glyph goes, then shows its state.
        at(&d, 400);
        feed(&mut d, prs(15, true));
        assert!(rows(&d, 160, 6)[0].contains("· failing 1"));
        at(&d, 408);
        assert!(rows(&d, 160, 6)[0].contains("✕ failing 1"));
        // The title breathes in steps while something waits.
        let title = |d: &Dash| board(d, 60, 8).lines().find(|l| l.contains("blocked 2")).unwrap().to_string();
        at(&d, 500);
        let a = title(&d);
        at(&d, 512);
        assert_ne!(a, title(&d));
        // At rest, everything at once.
        let mut d = fed(SPEC, prs(12, false), 100);
        d.hold_still();
        feed(&mut d, prs(15, true));
        assert!(rows(&d, 160, 6)[0].starts_with("● open 15   ▲ blocked 2   ✕ failing 1"));
    }
}
