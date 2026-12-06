//! Reasoning: a model's thinking, as AI Elements' Reasoning shows it. While
//! it streams, a header `◐ Thinking… 12s` whose word brightens one letter at
//! a time, and the text typing in under it. When done it folds to one line,
//! `✓ Thought for 14s · 38 lines`; Enter opens the whole text. The steps of
//! a chain of thought show as `✓ ◐ ○` lines with `[source]` chips.
//!
//! Motion: the shimmer runs at 3 Hz only while streaming, as the panel's one
//! loop; new text types on; done draws the check and folds in two steps.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::super::agents::wrap;
use super::super::compact::cut_words;
use super::super::motion::moves;
use super::super::{Dash, Hit};
use super::ladder;
use crate::dash::collab::{State, count};
use crate::dash::motion2::{Data, Thought};
use crate::motion as m;

const WORD: &str = "Thinking…";

impl Dash {
    fn thought_secs(&self, t: &Thought) -> String {
        t.elapsed(self.wall()).map(crate::dash::motion2::secs_text).unwrap_or_default()
    }

    /// Frames since it finished, while the fold plays; None otherwise.
    fn folding(&self, i: usize, t: &Thought) -> Option<u64> {
        let was = matches!(self.before2(i), Some(Data::Thought(b)) if b.streaming);
        self.since(i, self.tick()).filter(|_| was && !t.streaming)
    }

    /// The header: `◐ Thinking… 12s` with its shimmer, or `✓ Thought for 14s · 38 lines`.
    fn thought_header(&self, i: usize, t: &Thought, style: Style) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let secs = self.thought_secs(t);
        if !t.streaming {
            let g = match self.folding(i, t).or(self.entry(i)) {
                Some(s) => m::check(s),
                None => m::CHECK,
            };
            let mut tail = String::from("Thought");
            if !secs.is_empty() {
                tail.push_str(&format!(" for {secs}"));
            }
            tail.push_str(&format!(" · {}", count(t.lines(), "line", "lines")));
            return vec![Span::styled(format!("{g} "), self.st(pal.good)), Span::styled(tail, style)];
        }
        let tick = self.tick();
        let lit = if tick.still {
            None
        } else {
            self.moving();
            moves::shimmer(tick.t(), WORD.chars().count())
        };
        let mut out = vec![Span::styled("◐ ", self.st(pal.accent))];
        for (k, c) in WORD.chars().enumerate() {
            let s = if lit == Some(k) { style.fg(pal.text).add_modifier(Modifier::BOLD) } else { style.fg(pal.muted) };
            out.push(Span::styled(c.to_string(), s));
        }
        if !secs.is_empty() {
            out.push(Span::styled(format!(" {secs}"), self.st(pal.muted)));
        }
        out
    }

    /// How much of the text has typed in: all of it at rest; on new text,
    /// the part that came after the text before.
    fn typed(&self, i: usize, t: &Thought) -> usize {
        let len = t.text.chars().count();
        let Some(s) = self.since(i, self.tick()) else { return len };
        let from = match self.before2(i) {
            Some(Data::Thought(b)) if t.text.starts_with(b.text.as_str()) => b.text.chars().count(),
            Some(_) => 0,
            // The entrance: the header alone, then the text in thirds.
            None => return self.entry(i).map_or(len, |e| len * e as usize / 3),
        };
        m::reveal(from, len, s)
    }

    pub(super) fn draw_thought(&self, f: &mut Frame, i: usize, r: Rect, t: &Thought, hovered: Option<usize>) {
        let pal = &self.palette;
        let (sel, hov) = self.picks(i, hovered);
        let pick = |k: usize, s: Style| {
            let s = if sel == Some(k) { s.add_modifier(Modifier::REVERSED) } else { s };
            if hov == Some(k) { s.add_modifier(Modifier::BOLD | Modifier::UNDERLINED) } else { s }
        };
        let w = r.width as usize;
        let mut rows: Vec<(Line<'static>, Option<usize>)> =
            vec![(Line::from(self.thought_header(i, t, pick(0, self.st(pal.text)))), Some(0))];
        for (k, s) in t.steps.iter().enumerate() {
            let (g, c) = match s.state {
                State::Done => (m::CHECK, pal.good),
                State::Working => ("◐", pal.accent),
                State::Error => ("✕", pal.bad),
                State::Blocked => ("▲", pal.warn),
                _ => ("○", pal.muted),
            };
            let ls = if s.state == State::Todo { self.st(pal.muted) } else { self.st(pal.text) };
            let mut line = vec![Span::styled(format!("{g} "), self.st(c)), Span::styled(s.label.clone(), pick(k + 1, ls))];
            let mut used = 2 + s.label.chars().count();
            for src in &s.sources {
                let chip = format!(" [{src}]");
                if used + chip.chars().count() > w {
                    break;
                }
                used += chip.chars().count();
                line.push(Span::styled(chip, self.st(pal.muted)));
            }
            rows.push((Line::from(line), Some(k + 1)));
        }
        // The text, under a rule, while it streams; its last lines when it
        // does not fit. Done folds it away in two steps.
        let fold = self.folding(i, t);
        if t.streaming || fold == Some(0) {
            let shown: String = t.text.chars().take(self.typed(i, t)).collect();
            let mut lines = wrap(&shown, w.saturating_sub(2));
            if lines.last().is_some_and(|l| l.is_empty()) {
                lines.pop();
            }
            let room = (r.height as usize).saturating_sub(rows.len());
            let room = if fold == Some(0) { room / 2 } else { room };
            let typing = shown.chars().count() < t.text.chars().count();
            let tail = lines.len().saturating_sub(room);
            let n = lines.len();
            for (k, l) in lines.into_iter().enumerate().skip(tail) {
                let mut line = vec![Span::styled("│ ", self.st(pal.line)), Span::styled(l, self.st(pal.muted))];
                if typing && k + 1 == n {
                    line.push(Span::styled("▌", self.st(pal.muted)));
                }
                rows.push((Line::from(line), Some(0)));
            }
        }
        for (y, (line, k)) in rows.into_iter().take(r.height as usize).enumerate() {
            let at = Rect::new(r.x, r.y + y as u16, r.width, 1);
            f.render_widget(Paragraph::new(line), at);
            if let Some(k) = k {
                self.hit(at, Hit::Item(i, k));
            }
        }
    }

    /// `◐ Thinking 12s · "checking the merge…"` or `✓ Thought for 14s · 38 lines`.
    pub(super) fn thought_line(&self, i: usize, t: &Thought, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let secs = self.thought_secs(t);
        let muted = |s: String| Span::styled(s, self.st(pal.muted));
        if !t.streaming {
            let g = Span::styled(format!("{} ", m::CHECK), self.st(pal.good));
            let lines = count(t.lines(), "line", "lines");
            let took = if secs.is_empty() { String::new() } else { format!(" for {secs}") };
            return ladder(
                vec![
                    vec![g.clone(), Span::raw(format!("Thought{took}")), muted(format!(" · {lines}"))],
                    vec![g.clone(), Span::raw(format!("Thought{took}"))],
                    vec![g.clone(), Span::raw(if secs.is_empty() { "Thought".into() } else { secs.clone() })],
                ],
                w,
            );
        }
        let g = Span::styled("◐ ", self.st(pal.accent));
        let head = if secs.is_empty() { "Thinking".to_string() } else { format!("Thinking {secs}") };
        let last = t.text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
        let room = w.saturating_sub(head.chars().count() + 7);
        let mut forms = vec![];
        if !last.is_empty() && room >= 8 {
            forms.push(vec![g.clone(), Span::raw(head.clone()), muted(format!(" · \"{}\"", cut_words(&last, room)))]);
        }
        forms.push(vec![g.clone(), Span::raw(head)]);
        forms.push(vec![g, Span::raw(secs)]);
        let _ = i;
        ladder(forms, w)
    }

    /// Hovering the header: how long, and how much.
    pub(super) fn thought_caption(&self, t: &Thought) -> String {
        let secs = self.thought_secs(t);
        let lines = count(t.lines(), "line", "lines");
        match (t.streaming, secs.is_empty()) {
            (true, false) => format!("thinking for {secs} · {lines} so far"),
            (true, true) => format!("thinking · {lines} so far"),
            (false, false) => format!("thought for {secs} · {lines}"),
            (false, true) => lines,
        }
    }

    pub(super) fn thought_height(&self, i: usize, t: &Thought) -> u16 {
        // The box keeps its text rows while the fold plays.
        let open = t.streaming || self.folding(i, t).is_some_and(|s| s < 2);
        let text = if open { t.text.lines().count().clamp(2, 8) } else { 0 };
        (3 + t.steps.len() + text).min(20) as u16
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::kit::*;

    const R: &str = "kind = \"reasoning\"";

    fn streaming(text: &str) -> Value {
        json!({"text": text, "status": "running", "started": NOW - 12,
            "steps": [{"label": "Search the docs", "status": "complete", "sources": ["docs.rs", "github"]}, {"label": "Read the merge", "status": "active"}, {"label": "Answer", "status": "pending"}]})
    }

    #[test]
    fn streaming_shows_the_header_steps_and_text_at_three_sizes() {
        let mut d = board(R);
        d.hold_still();
        feed(&mut d, 0, streaming("checking the merge base\nthen the conflicts"));
        let big = shot(&d, 0, 60, 20);
        assert!(big.contains("◐ Thinking… 12s"), "{big}");
        assert!(big.contains("✓ Search the docs [docs.rs] [github]") && big.contains("◐ Read the merge") && big.contains("○ Answer"), "{big}");
        assert!(big.contains("│ checking the merge base") && big.contains("│ then the conflicts"), "{big}");
        let small = shot(&d, 0, 30, 6);
        assert!(small.contains("Thinking"), "{small}");
        let huge = shot(&d, 0, 160, 40);
        assert!(huge.contains("then the conflicts"), "{huge}");
    }

    #[test]
    fn the_shimmer_walks_the_word_only_while_streaming() {
        let mut d = board(R);
        feed(&mut d, 0, streaming("a"));
        let lit = |f: u64| {
            let b = draw(&d, f, 60, 12);
            bold(&b, row_of(&text(&b), "Thinking"))
        };
        let seen: std::collections::HashSet<String> = (30..60).map(lit).collect();
        assert!(seen.len() >= 4, "one letter after another: {seen:?}");
        let mut still = board(R);
        still.hold_still();
        feed(&mut still, 0, streaming("a"));
        assert!(!bold(&draw(&still, 30, 60, 12), 2).contains('T'), "reduced motion: no shimmer");
    }

    #[test]
    fn elapsed_time_comes_from_the_whole_times_and_an_end_before_the_start_says_so() {
        let mut d = board(R);
        d.hold_still();
        let t = |end: &str| json!({"text": "x", "started": "2026-12-05T12:00:00.900Z", "ended": end});
        feed(&mut d, 0, t("2026-12-05T12:00:01.100Z"));
        let s = shot(&d, 0, 60, 8);
        assert!(s.contains("Thought for 0.2s"), "{s}");
        let Ok(crate::dash::model::PanelData::Motion2(x)) = &d.panels[0].data else { panic!() };
        assert_eq!(x.json(&Default::default())["secs"], json!(0.2));
        feed(&mut d, 100, t("2026-12-05T11:59:58.100Z"));
        let s = shot(&d, 100, 80, 8);
        assert!(s.contains("ended 2026-12-05T11:59:58.100Z is before started 2026-12-05T12:00:00.900Z") && !s.contains("Thought for"), "{s}");
    }

    #[test]
    fn civil_and_microsecond_times_keep_their_fractions() {
        let mut d = board(R);
        d.hold_still();
        let t = |start: &str, end: &str| json!({"text": "x", "started": start, "ended": end});
        let secs = |d: &crate::dash::ui::Dash| {
            let Ok(crate::dash::model::PanelData::Motion2(x)) = &d.panels[0].data else { panic!("{:?}", d.panels[0].data) };
            x.json(&Default::default())["secs"].clone()
        };
        feed(&mut d, 0, t("2026-12-05 12:00:00.900", "2026-12-05 12:00:01.100"));
        assert_eq!(secs(&d), json!(0.2));
        assert!(shot(&d, 0, 60, 8).contains("Thought for 0.2s"));
        feed(&mut d, 100, t("2026-12-05T12:00:00.000001Z", "2026-12-05T12:00:00.000009Z"));
        assert_eq!(secs(&d), json!(0.000008));
        assert!(shot(&d, 100, 60, 8).contains("Thought for 0.1s"));
    }

    #[test]
    fn elapsed_time_reads_in_minutes_and_hours_past_a_minute() {
        let mut d = board(R);
        let mut long = streaming("first line");
        long["started"] = json!(NOW - 50_679);
        feed(&mut d, 0, long);
        let s = shot(&d, 40, 80, 14);
        assert!(s.contains("Thinking… 14h 04m") || s.contains("Thinking 14h 04m"), "{s}");
        assert!(s.contains("thinking for 14h 04m"), "{s}");
        assert!(!s.contains("50679s"), "{s}");
        let mut done = streaming("first line");
        done["status"] = json!("complete");
        done["secs"] = json!(75);
        feed(&mut d, 100, done);
        assert!(shot(&d, 140, 80, 14).contains("Thought for 1m 15s"));
    }

    #[test]
    fn new_text_types_on_and_done_folds_in_two_steps() {
        let mut d = board(R);
        feed(&mut d, 0, streaming("first line"));
        let more = "first line\nand a second line that is long enough to type";
        feed(&mut d, 100, streaming(more));
        let f100 = shot(&d, 100, 60, 14);
        assert!(f100.contains("first line") && !f100.contains("long enough to type"), "{f100}");
        assert!(shot(&d, 112, 60, 14).contains("long enough to type"));
        let mut done = streaming(more);
        done["status"] = json!("complete");
        done["secs"] = json!(14);
        feed(&mut d, 200, done);
        let folding = shot(&d, 200, 60, 14);
        let folded = shot(&d, 210, 60, 14);
        assert!(folded.contains("✓ Thought for 14s · 2 lines") && !folded.contains("│ first line"), "{folded}");
        assert!(folding.contains("Thought for 14s") && folding.contains("│ and a second line"), "the fold takes a step:\n{folding}");
        assert!(!shot(&d, 201, 60, 14).contains("│ and a second line"));
    }

    #[test]
    fn the_compact_form_and_odd_data() {
        let mut d = board(R);
        d.hold_still();
        feed(&mut d, 0, streaming("checking the merge…"));
        let line = shot(&d, 0, 60, 3);
        assert!(line.contains("◐ Thinking 12s · \"checking the merge…\""), "{line}");
        for (k, v) in [json!(null), json!("plain text"), json!({"steps": "x"}), json!({"text": 5, "done": "yes"})].into_iter().enumerate() {
            feed(&mut d, k as u64, v);
            for (w, h) in [(30, 6), (60, 20), (12, 3)] {
                assert_eq!(shot(&d, k as u64, w, h).lines().count(), h as usize);
            }
        }
        feed(&mut d, 9, json!({"steps": "x"}));
        assert!(shot(&d, 9, 60, 10).contains("steps x is not a list"));
    }
}
