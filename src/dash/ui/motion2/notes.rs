//! Notifications: two-line cards, newest on top. The first line is a type
//! glyph, the title (bold while unread), the age and `●` while unread; the
//! second is the detail, muted. Cards that do not fit say `+12 older`.
//!
//! Motion: on the first data the cards cascade top down. A new card enters
//! at the top and the others step down a row a frame; the title pings and
//! counts `● 3 unread`. A card that waits for the owner breathes its glyph
//! until it is read.

use std::collections::HashSet;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::super::charts::{cells, trunc};
use super::super::compact::cut_words;
use super::super::motion::{ago, short};
use super::super::{Dash, Hit};
use super::ladder;
use crate::dash::collab::{State, count, state};
use crate::dash::motion2::{Data, Note};

/// `s` in `w` terminal cells, cut at a word end where it can be; a wide
/// letter takes two.
fn fit_cells(s: &str, w: usize) -> String {
    let t = cut_words(s, w);
    if cells(&t) > w { trunc(&t, w) } else { t }
}

impl Dash {
    /// The card's glyph and its colour, from its type word.
    fn note_glyph(&self, x: &Note) -> (&'static str, Color) {
        let pal = &self.palette;
        let w = x.kind.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|k| w.contains(k));
        if has(&["pay", "invoice", "sale", "order", "charge", "refund", "billing"]) {
            return ("$", pal.accent);
        }
        if has(&["mention", "comment", "message", "reply", "chat", "dm"]) {
            return ("@", pal.accent);
        }
        match state(&w) {
            State::Done => ("✓", pal.good),
            State::Error => ("✕", pal.bad),
            State::Blocked => ("▲", pal.warn),
            State::Working => ("◐", pal.accent),
            _ => ("◆", pal.muted),
        }
    }

    /// "2m ago", or the time as the data wrote it.
    fn note_age(&self, x: &Note) -> String {
        match x.at {
            Some(at) => ago((self.wall() as f64 - at).max(0.0)),
            None => x.when.clone(),
        }
    }

    /// Rows still to come in at the top: the new cards' two rows each,
    /// shown one a frame (a few a frame when many came).
    fn pushed(&self, i: usize, notes: &[Note]) -> usize {
        let (Some(s), Some(Data::Notes(old))) = (self.since(i, self.tick()), self.before2(i)) else {
            return 0;
        };
        let known: HashSet<String> = old.iter().map(Note::key).collect();
        let fresh = notes.iter().take_while(|x| !known.contains(&x.key())).count();
        let total = 2 * fresh;
        let shown = (s as usize + 1) * total.div_ceil(8).max(1);
        total.saturating_sub(shown)
    }

    pub(super) fn draw_notes(&self, f: &mut Frame, i: usize, r: Rect, notes: &[Note], hovered: Option<usize>) {
        let pal = &self.palette;
        if notes.is_empty() {
            f.render_widget(Paragraph::new("no notifications").style(self.st(pal.muted)), r);
            return;
        }
        if r.height < 2 {
            f.render_widget(Paragraph::new(Line::from(self.notes_line(i, notes, r.width as usize))), r);
            return;
        }
        let (sel, hov) = self.picks(i, hovered);
        let (h, w, n) = (r.height as usize, r.width as usize, notes.len());
        // Cards that fit; when they don't all, the last row says how many more.
        let fit = if 2 * n <= h { n } else { (h - 1) / 2 }.max(1);
        let first = match sel {
            Some(k) if k < n && k >= fit => k + 1 - fit,
            _ => 0,
        };
        let more = |k: usize| k.min(n);
        let (newer, older) = (first, n - more(first + fit));
        let skip = self.pushed(i, notes);
        // The entrance: the cards in view cascade top down, as a log's rows.
        let arriving = self.arriving_in_view(i, &(first..more(first + fit)).collect::<Vec<_>>());

        let mut rows: Vec<(Line<'static>, usize)> = vec![];
        for k in first..more(first + fit + skip.div_ceil(2)) {
            let x = &notes[k];
            if arriving.get(k) == Some(&true) {
                rows.push((Line::from(""), k));
                rows.push((Line::from(""), k));
                continue;
            }
            let (mut g, gc) = self.note_glyph(x);
            if x.needs && x.unread {
                g = self.breathe();
            }
            let gc = if x.needs && x.unread { pal.warn } else { gc };
            let age = self.note_age(x);
            let dot = if x.unread { " ●" } else { "  " };
            let right = if w >= 24 && !age.is_empty() { format!(" {age}{dot}") } else { dot.to_string() };
            let room = w.saturating_sub(2 + cells(&right));
            let mut ts = self.st(pal.text);
            if x.unread {
                ts = ts.add_modifier(Modifier::BOLD);
            }
            if sel == Some(k) {
                ts = ts.add_modifier(Modifier::REVERSED);
            }
            if hov == Some(k) {
                ts = ts.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
            }
            let title = fit_cells(if x.title.is_empty() { "—" } else { &x.title }, room);
            let pad = room.saturating_sub(cells(&title));
            let mut top = vec![Span::styled(format!("{g} "), self.st(gc)), Span::styled(title, ts)];
            top.push(Span::raw(" ".repeat(pad)));
            top.push(Span::styled(right.trim_end_matches(['●', ' ']).to_string(), self.st(pal.muted)));
            if x.unread {
                top.push(Span::styled(" ●", self.st(pal.accent)));
            }
            rows.push((Line::from(top), k));
            let detail = fit_cells(&x.detail, w.saturating_sub(2));
            rows.push((Line::from(vec![Span::raw("  "), Span::styled(detail, self.st(pal.muted))]), k));
        }
        let room = if newer + older > 0 { h - 1 } else { h };
        let mut drawn = 0;
        for (y, (line, k)) in rows.into_iter().skip(skip).take(room).enumerate() {
            let at = Rect::new(r.x, r.y + y as u16, r.width, 1);
            f.render_widget(Paragraph::new(line), at);
            self.hit(at, Hit::Item(i, k));
            drawn = y as u16 + 1;
        }
        if newer + older > 0 {
            let mut words = vec![];
            if newer > 0 {
                words.push(format!("↑ {newer} newer"));
            }
            if older > 0 {
                words.push(format!("+{older} older"));
            }
            // Right under the last card.
            let at = Rect::new(r.x, r.y + drawn.min(r.height - 1), r.width, 1);
            f.render_widget(Paragraph::new(words.join(" · ")).style(self.st(pal.muted)), at);
        }
    }

    /// "● 3 unread · Payment received $49 · 2m", dropping words to fit.
    pub(super) fn notes_line(&self, _i: usize, notes: &[Note], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let unread = notes.iter().filter(|x| x.unread).count();
        let head = match unread {
            0 => Span::styled(count(notes.len(), "notification", "notifications"), self.st(pal.muted)),
            u => Span::styled(format!("● {u} unread"), self.st(pal.accent).add_modifier(Modifier::BOLD)),
        };
        let Some(x) = notes.first() else {
            return vec![Span::styled("no notifications", self.st(pal.muted))];
        };
        let age = match x.at {
            Some(at) => short((self.wall() as f64 - at).max(0.0)),
            None => x.when.clone(),
        };
        let muted = |s: String| Span::styled(s, self.st(pal.muted));
        let title = |t: String| Span::styled(t, Style::default().fg(pal.text));
        let room = w.saturating_sub(head.width() + 3);
        ladder(
            vec![
                vec![head.clone(), muted(" · ".into()), title(x.title.clone()), muted(format!(" · {age}"))],
                vec![head.clone(), muted(" · ".into()), title(x.title.clone())],
                vec![head.clone(), muted(" · ".into()), title(cut_words(&x.title, room))],
                vec![head.clone()],
                vec![muted(format!("{unread} new"))],
            ]
            .into_iter()
            .filter(|f| !(f.len() == 3 && f[2].content.chars().count() < 6.min(x.title.chars().count())))
            .collect(),
            w,
        )
    }

    /// The title's count: "● 3 unread".
    pub(super) fn notes_mark(&self, notes: &[Note]) -> Option<(String, Color)> {
        let u = notes.iter().filter(|x| x.unread).count();
        (u > 0).then(|| (format!("● {u} unread"), self.palette.accent))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::kit::*;

    const NOTES: &str = "kind = \"notifications\"\nitems = \"notifications\"";

    fn note(k: i64, title: &str, unread: bool) -> Value {
        json!({"title": title, "detail": format!("detail of {title}"), "at": NOW - 60 * k, "unread": unread, "type": "payment"})
    }

    fn list(notes: Vec<Value>) -> Value {
        json!({"notifications": notes})
    }

    #[test]
    fn a_wide_title_leaves_room_for_the_age_and_the_unread_dot() {
        let mut d = board(NOTES);
        d.hold_still();
        feed(&mut d, 0, list(vec![note(2, "東京市場の取引が急騰し投資家が注目する展開となった", true)]));
        let b = draw(&d, 0, 40, 12);
        let y = (0..12).find(|&y| (0..40).any(|x| b[(x, y)].symbol() == "東")).unwrap();
        let row: String = (0..40).map(|x| b[(x, y)].symbol()).collect();
        assert!(row.ends_with("2m ago ●│") && row.contains('…'), "{}", text(&b));
    }

    #[test]
    fn cards_draw_newest_on_top_with_unread_marks_at_three_sizes() {
        let mut d = board(NOTES);
        d.hold_still();
        let ns: Vec<Value> = (0..12).map(|k| note(k, &format!("Card {k}"), k < 3)).collect();
        feed(&mut d, 0, list(ns));
        let big = shot(&d, 0, 60, 20);
        let y0 = row_of(&big, "Card 0");
        assert!(y0 < row_of(&big, "Card 1"), "{big}");
        let first = big.lines().nth(y0 as usize).unwrap();
        assert!(first.contains("$ Card 0") && first.contains("just now") && first.contains('●'), "{big}");
        let read = big.lines().nth(row_of(&big, "Card 4") as usize).unwrap();
        assert!(read.contains("4m ago") && !read.contains('●'), "{big}");
        assert!(big.contains("detail of Card 0"), "{big}");
        assert!(big.contains("older"), "the rest are counted:\n{big}");
        assert!(big.contains("● 3 unread"), "the title counts:\n{big}");
        assert!(bold(&draw(&d, 0, 60, 20), y0).contains("Card 0"), "unread titles are bold");
        let small = shot(&d, 0, 30, 6);
        assert!(small.contains("● 3 unread"), "{small}");
        let huge = shot(&d, 0, 160, 40);
        assert!(huge.contains("Card 7") && huge.contains("+4 older"), "{huge}");
    }

    #[test]
    fn a_new_card_enters_at_the_top_and_the_others_step_down() {
        let mut d = board(NOTES);
        feed(&mut d, 0, list(vec![note(1, "Old one", false), note(2, "Older", false)]));
        let rest = shot(&d, 50, 60, 14);
        let was = row_of(&rest, "Old one");
        feed(&mut d, 100, list(vec![note(0, "Brand new", true), note(1, "Old one", false), note(2, "Older", false)]));
        let ys: Vec<u16> = (100..104).map(|f| row_of(&shot(&d, f, 60, 14), "Old one")).collect();
        assert_eq!(ys, [was + 1, was + 2, was + 2, was + 2], "one row a frame, then rests two lower");
        let inside = |s: String| s.lines().filter(|l| l.starts_with('│')).collect::<Vec<_>>().join("\n");
        let mid = inside(shot(&d, 100, 60, 14));
        assert!(!mid.contains("$ Brand new") && mid.contains("detail of Brand new"), "the card comes in from the top:\n{mid}");
        assert!(inside(shot(&d, 101, 60, 14)).contains("$ Brand new"));
    }

    #[test]
    fn a_stale_badge_and_the_unread_count_share_the_top_edge_with_the_title() {
        let mut d = board(NOTES);
        d.dash.panels[0].title = "notifications (sim)".into();
        at(&d, 0);
        let v = list((0..3).map(|k| note(k, &format!("Card {k}"), true)).collect());
        d.set_fetched(0, crate::dash::ui::Fetched { at: NOW - 50_000, result: json!({"content": [], "structuredContent": v}) });
        let s = shot(&d, 40, 40, 12);
        let top = s.lines().nth(1).unwrap();
        assert!(top.contains("stale") && top.contains("● 3 unread"), "{top}");
        // Between the title and the marks nothing but the gaps: no stray letter.
        let (title, marks) = top.split_once('…').expect("the title is cut, and says so");
        assert!(title.starts_with("╭ notific"), "{top}");
        let between = marks.split("stale").next().unwrap();
        assert!(between.chars().all(|c| !c.is_alphanumeric()), "{top}");
        assert!(marks.contains(" ─ ● 3 unread ╮"), "the marks a border cell apart: {top}");
    }

    #[test]
    fn notes_a_second_apart_or_less_keep_their_order() {
        let mut d = board(NOTES);
        d.hold_still();
        let n = |title: &str, at: &str| json!({"title": title, "at": at, "type": "payment"});
        feed(&mut d, 0, list(vec![n("OLD095", "2026-12-05T12:00:00.095Z"), n("NEW900", "2026-12-05T12:00:00.900Z")]));
        let s = shot(&d, 0, 60, 12);
        assert!(s.find("NEW900") < s.find("OLD095"), "newest on top:\n{s}");
        let Ok(crate::dash::model::PanelData::Motion2(x)) = &d.panels[0].data else { panic!() };
        let j = x.json(&Default::default());
        assert_eq!((j["notes"][0]["at"].clone(), j["notes"][1]["at"].clone()), (json!(1796472000.9), json!(1796472000.095)), "{j}");
    }

    #[test]
    fn notes_microseconds_apart_keep_their_order() {
        let mut d = board(NOTES);
        d.hold_still();
        let n = |title: &str, at: &str| json!({"title": title, "at": at, "type": "payment"});
        feed(&mut d, 0, list(vec![n("OLD001", "2026-12-05T12:00:00.000001Z"), n("NEW009", "2026-12-05T12:00:00.000009Z")]));
        let s = shot(&d, 0, 60, 12);
        assert!(s.find("NEW009") < s.find("OLD001"), "newest on top:\n{s}");
        let Ok(crate::dash::model::PanelData::Motion2(x)) = &d.panels[0].data else { panic!() };
        let j = x.json(&Default::default());
        assert_ne!(j["notes"][0]["at"], j["notes"][1]["at"], "{j}");
    }

    #[test]
    fn the_selection_stays_on_its_card_when_a_newer_one_arrives() {
        let card = |id: &str, title: &str, k: i64| json!({"id": id, "title": title, "detail": "d", "at": NOW - 60 * k, "type": "payment"});
        let mut d = board(NOTES);
        d.hold_still();
        feed(&mut d, 0, list(vec![card("one", "A newest", 1), card("two", "B selected", 2), card("three", "C oldest", 3)]));
        d.panels[0].selected = 1;
        assert!(shot(&d, 10, 80, 16).contains("B selected · "), "the bottom edge names B");
        feed(&mut d, 100, list(vec![card("zero", "N newer", 0), card("one", "A newest", 1), card("two", "B selected", 2), card("three", "C oldest", 3)]));
        assert_eq!(d.panels[0].selected, 2, "still B, now third");
        let edge = shot(&d, 110, 80, 16);
        assert!(edge.lines().any(|l| l.starts_with('╰') && l.contains("B selected")), "{edge}");
        // B leaves: the selection falls to the card that followed it.
        feed(&mut d, 200, list(vec![card("zero", "N newer", 0), card("one", "A newest", 1), card("three", "C oldest", 3)]));
        assert_eq!(d.panels[0].selected, 2, "C, which followed B");
    }

    #[test]
    fn the_entrance_cascades_top_down_and_reduced_motion_draws_all() {
        let mut d = board(NOTES);
        let ns: Vec<Value> = (0..4).map(|k| note(k, &format!("Card {k}"), false)).collect();
        feed(&mut d, 0, list(ns.clone()));
        let f0 = shot(&d, 0, 60, 14);
        assert!(f0.contains("Card 0") && !f0.contains("Card 3"), "{f0}");
        assert!(shot(&d, 3, 60, 14).contains("Card 3"));
        // Many more than fit: the cards in view still cascade in.
        let mut d = board(NOTES);
        feed(&mut d, 0, list((0..20).map(|k| note(k, &format!("Card {k}"), false)).collect()));
        let cards = |s: &str| (0..20).filter(|k| s.contains(&format!("Card {k} "))).count();
        let (f0, rest) = (shot(&d, 0, 40, 12), shot(&d, 40, 40, 12));
        assert!(cards(&f0) >= 1 && cards(&f0) < cards(&rest), "a cascade at 40x12:\n{f0}");
        let mut still = board(NOTES);
        still.hold_still();
        feed(&mut still, 0, list(ns));
        assert!(shot(&still, 0, 60, 14).contains("Card 3"));
    }

    #[test]
    fn a_card_that_needs_the_owner_breathes_until_read() {
        let mut d = board(NOTES);
        let ask = |unread: bool| list(vec![json!({"title": "Approve refund", "needs": true, "unread": unread, "at": NOW})]);
        feed(&mut d, 0, ask(true));
        fn glyph(d: &crate::dash::ui::Dash, f: u64) -> char {
            shot(d, f, 60, 8).lines().find(|l| l.contains("Approve")).unwrap().chars().nth(1).unwrap()
        }
        let seen: std::collections::HashSet<char> = (10..40).map(|f| glyph(&d, f)).collect();
        assert!(seen.len() > 1 && seen.iter().all(|c| "░▒▓█".contains(*c)), "{seen:?}");
        feed(&mut d, 100, ask(false));
        assert_eq!(glyph(&d, 140), '◆', "read: the type glyph again");
    }

    #[test]
    fn odd_data_draws_or_says_so() {
        let mut d = board(NOTES);
        d.hold_still();
        for (k, v) in [json!(null), json!({"notifications": "text"}), json!({"notifications": [null, 3, {"at": "soon"}]})]
            .into_iter()
            .enumerate()
        {
            feed(&mut d, k as u64, v);
            for (w, h) in [(30, 6), (60, 20), (12, 3)] {
                assert_eq!(shot(&d, k as u64, w, h).lines().count(), h as usize);
            }
        }
        assert!(shot(&d, 2, 60, 20).contains("soon"), "a time it cannot read shows as written");
    }
}
