//! Stepper: steps on one line, `✓ Cart ━━ ✓ Ship ━━ ◑ Pay ╾─── ○ Done`.
//! A finished step is `✓` and the connector after it is heavy; the
//! current step shows how far it is as a moon and the connector after it
//! fills by half cells; a blocked one breathes, a failed one is `✕`, the
//! rest are `○`. The row under it names the current step. When the names
//! do not fit beside the dots they go under them, and when the slots get
//! too narrow for that the steps stand one a row, as `steps` draws them.
//!
//! Motion: on the way in the steps trace left to right, one whole step
//! (dot, name and connector) a frame on the entrance clock, so four steps
//! take four frames at any width; the caption is whole from the first.
//! When a fraction rises the connector fills toward it
//! and the moon steps with it, settling in eighths; a step that finishes
//! draws its check. A blocked step breathes and the title counts it.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::super::charts::{put, trunc, width};
use super::super::motion::{State, classify, took};
use super::super::{Dash, Hit};
use super::ladder;
use crate::dash::model::PanelData;
use crate::dash::model::motion::Item;
use crate::motion as m;

/// A step's state: a word, or a 0-1 fraction when the state is a number.
fn step_state(it: &Item) -> State {
    match fraction(it) {
        Some(v) if v >= 1.0 => State::Done,
        Some(v) if v > 0.0 => State::Working,
        Some(_) => State::Idle,
        None => classify(&it.state),
    }
}

/// How far a step is, when its state is a number (from 0 to 1: the model
/// refuses any other).
fn fraction(it: &Item) -> Option<f64> {
    it.value.filter(|_| !it.state.chars().any(char::is_alphabetic))
}

/// A connector of `cells`, filled to `frac` by half cells: `━━╾──`.
fn connector(frac: f64, cells: usize) -> (String, String) {
    let halves = (frac.clamp(0.0, 1.0) * cells as f64 * 2.0).round() as usize;
    let (whole, half) = (halves / 2, halves % 2);
    let fill = "━".repeat(whole) + if half == 1 { "╾" } else { "" };
    (fill, "─".repeat(cells.saturating_sub(whole + half)))
}

/// The form the steps take in a box.
#[derive(Debug, PartialEq)]
enum Form {
    /// Names beside the dots, connectors of this many cells.
    Beside(usize),
    /// Dots in slots of this many cells, names under them.
    Under(usize),
    /// One step a row.
    Rows,
}

impl Dash {
    /// The step that is under way: the first that is not done.
    fn current_step(items: &[Item]) -> Option<usize> {
        items.iter().position(|x| step_state(x) != State::Done)
    }

    /// The same step before the last change.
    fn step_was(&self, i: usize, it: &Item) -> Option<&Item> {
        match &self.panels[i].before {
            Some(PanelData::Motion(old)) => old.iter().find(|x| x.label == it.label),
            _ => None,
        }
    }

    /// A step's fraction this frame, settling from the one before.
    fn shown_fraction(&self, i: usize, it: &Item) -> Option<f64> {
        let now = fraction(it)?;
        let was = self.step_was(i, it).and_then(fraction);
        Some(match (was, self.since(i, self.tick())) {
            (Some(w), Some(s)) if s < m::SETTLE => m::settle(w, now, s),
            _ => now,
        })
    }

    /// A step's glyph and colour this frame.
    fn step_glyph(&self, i: usize, it: &Item, color: Color) -> (&'static str, Color) {
        let pal = &self.palette;
        match step_state(it) {
            State::Done => {
                // A step that has just finished draws its check.
                let fresh = self.step_was(i, it).is_some_and(|w| step_state(w) != State::Done);
                match self.since(i, self.tick()) {
                    Some(s) if fresh => (m::check(s), pal.good),
                    _ => (m::CHECK, pal.good),
                }
            }
            State::Working => (self.shown_fraction(i, it).map_or("◉", m::moon_text), color),
            State::Blocked => (self.breathe(), pal.warn),
            State::Error => ("✕", pal.bad),
            State::Idle | State::Unknown => ("○", pal.muted),
        }
    }

    /// The connector after step `k`: heavy once it is done, filling with
    /// the current step's fraction, light before.
    fn step_link(&self, i: usize, it: &Item, cells: usize, color: Color) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let (frac, tone) = match step_state(it) {
            State::Done => (1.0, pal.good),
            State::Working => (self.shown_fraction(i, it).unwrap_or(0.0), color),
            _ => (0.0, pal.muted),
        };
        let (fill, rest) = connector(frac, cells);
        vec![Span::styled(fill, self.st(tone)), Span::styled(rest, self.st(pal.muted))]
    }

    fn stepper_form(&self, items: &[Item], w: usize) -> Form {
        let n = items.len();
        let names: usize = items.iter().map(|x| width(&x.label) as usize + 2).sum();
        if n == 1 {
            return Form::Beside(0);
        }
        let gaps = n - 1;
        let link = (w.saturating_sub(names) / gaps).saturating_sub(2).min(10);
        if link >= 2 && names + gaps * (link + 2) <= w {
            return Form::Beside(link);
        }
        let slot = w / n;
        if slot >= 5 { Form::Under(slot) } else { Form::Rows }
    }

    pub(in crate::dash::ui) fn draw_stepper(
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
            f.render_widget(Paragraph::new("no steps").style(self.st(pal.muted)), r);
            return;
        }
        let (sel, hov) = self.picks(i, hovered);
        let name_style = |k: usize, it: &Item| {
            let mut st = match step_state(it) {
                State::Idle | State::Unknown => self.st(pal.muted),
                State::Working => self.st(pal.text).add_modifier(Modifier::BOLD),
                State::Blocked => self.st(pal.warn),
                _ => self.st(pal.text),
            };
            if sel == Some(k) {
                st = st.add_modifier(Modifier::REVERSED);
            }
            if hov == Some(k) {
                st = st.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
            }
            st
        };
        let w = r.width as usize;
        let form = self.stepper_form(items, w);
        if r.height < 2 && !matches!(form, Form::Beside(_)) {
            f.render_widget(Paragraph::new(Line::from(self.stepper_line(i, items, w))), r);
            return;
        }
        // The way in: one step a frame, or more a frame when there are more
        // steps than entrance frames.
        let frames = (super::super::motion::enter::ENTER - 1) as usize;
        let shown = self.entry(i).map_or(items.len(), |e| ((e as usize + 1) * items.len().max(frames)).div_ceil(frames).min(items.len()));
        let buf = f.buffer_mut();
        let mut detail_row = r.y + 1;
        match form {
            Form::Beside(link) => {
                let mut x = r.x;
                for (k, it) in items.iter().enumerate().take(shown) {
                    let (g, gc) = self.step_glyph(i, it, color);
                    let name = &it.label;
                    let nw = width(name);
                    put(buf, x, r.y, g, 1, self.st(gc));
                    put(buf, x + 2, r.y, name, nw, name_style(k, it));
                    self.hit(Rect::new(x, r.y, nw + 2, 1), Hit::Item(i, k));
                    x += nw + 3;
                    if k + 1 < items.len() {
                        for sp in self.step_link(i, it, link, color) {
                            let cw = width(&sp.content);
                            put(buf, x, r.y, &sp.content, cw, sp.style);
                            x += cw;
                        }
                        x += 1;
                    }
                }
            }
            Form::Under(slot) => {
                let mid = |k: usize| r.x + (k * slot + slot / 2) as u16;
                for (k, it) in items.iter().enumerate().take(shown) {
                    let (g, gc) = self.step_glyph(i, it, color);
                    put(buf, mid(k), r.y, g, 1, self.st(gc));
                    if k + 1 < items.len() {
                        let mut x = mid(k) + 2;
                        for sp in self.step_link(i, it, slot - 3, color) {
                            let cw = width(&sp.content);
                            put(buf, x, r.y, &sp.content, cw, sp.style);
                            x += cw;
                        }
                    }
                    let name = trunc(&it.label, slot - 1);
                    let nw = width(&name);
                    let nx = mid(k).saturating_sub(nw / 2).max(r.x + (k * slot) as u16);
                    put(buf, nx, r.y + 1, &name, nw, name_style(k, it));
                    self.hit(Rect::new(r.x + (k * slot) as u16, r.y, slot as u16, 2), Hit::Item(i, k));
                }
                detail_row = r.y + 2;
            }
            Form::Rows => {
                // Around the current step when they do not all fit, or the
                // selected one once the selection has moved off the first.
                let h = r.height as usize;
                let at = sel.filter(|&s| s > 0).or(Self::current_step(items)).unwrap_or(0);
                let first = at.saturating_sub(h.saturating_sub(1) / 2).min(items.len().saturating_sub(h));
                for (y, (k, it)) in items.iter().enumerate().skip(first).take(h).enumerate().filter(|(_, (k, _))| *k < shown) {
                    let (g, gc) = self.step_glyph(i, it, color);
                    let row = r.y + y as u16;
                    put(buf, r.x, row, g, 1, self.st(gc));
                    let word = self.step_word(i, it);
                    let ww = width(&word);
                    let room = r.width.saturating_sub(ww + 3);
                    put(buf, r.x + 2, row, &trunc(&it.label, room as usize), room, name_style(k, it));
                    put(buf, r.right().saturating_sub(ww), row, &word, ww, self.st(pal.muted));
                    self.hit(Rect::new(r.x, row, r.width, 1), Hit::Item(i, k));
                }
                detail_row = r.bottom();
            }
        }
        // The current step's detail under the line, when there is a row.
        if detail_row < r.bottom() {
            let line = self.stepper_line(i, items, w);
            let line: Vec<Span> = line.into_iter().map(|s| Span::styled(s.content, self.st(pal.muted))).collect();
            f.render_widget(Paragraph::new(Line::from(line)), Rect::new(r.x, detail_row, r.width, 1));
        }
    }

    /// A step's word: how long it took, how far it is, or its state.
    fn step_word(&self, i: usize, it: &Item) -> String {
        match (step_state(it), self.shown_fraction(i, it)) {
            (State::Done, _) => it.other.map_or_else(|| "done".into(), took),
            (State::Working, Some(v)) => format!("{:.0}%", v * 100.0),
            (State::Idle, Some(_)) => "pending".into(),
            _ => it.state.clone(),
        }
    }

    /// "step 3 of 4 · Pay 40%", dropping words to fit.
    pub(in crate::dash::ui) fn stepper_line(&self, i: usize, items: &[Item], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let n = items.len();
        let Some(k) = Self::current_step(items) else {
            let all = if n == 0 { "no steps".into() } else { format!("{} all {n} steps done", m::CHECK) };
            return vec![Span::styled(all, self.st(if n == 0 { pal.muted } else { pal.good }))];
        };
        let it = &items[k];
        let word = self.step_word(i, it);
        let st = step_state(it);
        let tone = match st {
            State::Blocked => pal.warn,
            State::Error => pal.bad,
            _ => pal.text,
        };
        let head = |s: String| Span::styled(s, self.st(pal.muted));
        let name = Span::styled(it.label.clone(), self.st(tone).add_modifier(Modifier::BOLD));
        let word = Span::styled(format!(" {word}"), self.st(tone));
        ladder(
            vec![
                vec![head(format!("step {} of {n} · ", k + 1)), name.clone(), word.clone()],
                vec![head(format!("{}/{n} ", k + 1)), name.clone(), word],
                vec![head(format!("{}/{n} ", k + 1)), name],
                vec![head(format!("{}/{n}", k + 1))],
            ],
            w,
        )
    }

    /// The title's count of blocked steps, breathing: "▓ 1 blocked".
    pub(super) fn stepper_mark(&self, items: &[Item]) -> Option<(String, Color)> {
        let n = items.iter().filter(|x| step_state(x) == State::Blocked).count();
        (n > 0).then(|| (format!("{} {n} blocked", self.breathe()), self.palette.warn))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::kit::*;
    use super::*;

    const STEPPER: &str = "kind = \"stepper\"\nlabel = \"steps[].name\"\nvalue = \"steps[].state\"";

    fn steps(pay: Value) -> Value {
        json!({"steps": [
            {"name": "Cart", "state": "done"},
            {"name": "Ship", "state": 1},
            {"name": "Pay", "state": pay},
            {"name": "Done", "state": 0},
        ]})
    }

    #[test]
    fn progress_outside_nought_to_one_says_so() {
        let mut d = board(STEPPER);
        d.hold_still();
        for (state, says) in [
            (json!(-1), "step Cart: -1 is not a fraction from 0 to 1"),
            (json!(1.2), "step Cart: 1.2 is not a fraction from 0 to 1"),
            (json!("40%"), "step Cart: 40% is not a fraction from 0 to 1"),
        ] {
            feed(&mut d, 0, json!({"steps": [{"name": "Cart", "state": state}, {"name": "Pay", "state": 0.5}]}));
            let s = shot(&d, 0, 60, 8);
            assert!(s.contains(says) && !s.contains('✓') && !s.contains("-100%"), "{s}");
        }
        feed(&mut d, 0, json!({"steps": [{"name": "Cart", "state": 1}, {"name": "Pay", "state": 0.5}, {"name": "Go", "state": "todo"}]}));
        assert!(d.panels[0].data.is_ok());
    }

    #[test]
    fn a_connector_fills_by_half_cells() {
        assert_eq!(connector(0.0, 4), (String::new(), "────".into()));
        assert_eq!(connector(0.4, 4), ("━╾".into(), "──".into()));
        assert_eq!(connector(1.0, 4), ("━━━━".into(), String::new()));
        assert_eq!(connector(0.5, 0), (String::new(), String::new()));
    }

    #[test]
    fn steps_draw_on_one_line_under_or_in_rows_at_three_sizes() {
        let mut d = board(STEPPER);
        d.hold_still();
        feed(&mut d, 0, steps(json!(0.4)));
        let wide = shot(&d, 0, 60, 6);
        let line = wide.lines().find(|l| l.contains("Cart")).unwrap();
        assert!(line.contains("✓ Cart ━") && line.contains("✓ Ship") && line.contains("◑ Pay") && line.contains("○ Done"), "{wide}");
        assert!(line.contains("╾") || line.contains("━─"), "the current connector part filled:\n{wide}");
        assert!(wide.contains("step 3 of 4 · Pay 40%"), "{wide}");
        let small = shot(&d, 0, 30, 6);
        assert!(small.contains("Cart") && small.contains("Pay"), "{small}");
        let huge = shot(&d, 0, 160, 40);
        assert!(huge.contains("✓ Cart ━━━━"), "{huge}");
        let narrow = shot(&d, 0, 18, 8);
        assert!(narrow.contains("40%") && narrow.contains("○ Done"), "one a row when narrow:\n{narrow}");
    }

    #[test]
    fn the_entrance_traces_left_to_right_and_reduced_motion_draws_it_all() {
        let mut d = board(STEPPER);
        feed(&mut d, 0, steps(json!(0.4)));
        let f0 = shot(&d, 0, 60, 6);
        assert!(f0.contains("Cart") && !f0.contains("○ Done"), "{f0}");
        assert!(shot(&d, 4, 60, 6).contains("○ Done"), "at rest on the fifth frame");
        // One whole step a frame at any width, the caption whole from the first.
        for w in [40, 80, 200] {
            let rest = shot(&d, 40, w, 6);
            // The steps' row: the line under the title.
            let names = |s: &str| {
                let row = format!(" {} ", s.lines().nth(2).unwrap_or_default().trim_matches('│'));
                ["Cart", "Ship", "Pay", "Done"].iter().filter(|n| row.contains(&format!(" {n} "))).count()
            };
            for f in 0..4u64 {
                let s = shot(&d, f, w, 6);
                assert_eq!(names(&s), f as usize + 1, "frame {f} at {w}, whole names only:\n{s}");
                let caption = |s: &str| s.lines().find(|l| l.contains("step 3")).map(|l| l.trim_end_matches(['│', ' ']).to_string());
                assert_eq!(caption(&s), caption(&rest), "the caption is whole at frame {f}, {w} wide");
            }
        }
        let mut still = board(STEPPER);
        still.hold_still();
        feed(&mut still, 0, steps(json!(0.4)));
        assert!(shot(&still, 0, 60, 6).contains("○ Done"));
    }

    #[test]
    fn a_rising_fraction_fills_and_a_finished_step_draws_its_check() {
        let mut d = board(STEPPER);
        feed(&mut d, 0, steps(json!(0.2)));
        feed(&mut d, 100, steps(json!(0.9)));
        let pct = |f: u64| {
            let s = shot(&d, f, 60, 6);
            let at = s.rfind("Pay ").unwrap() + 4;
            s[at..].split('%').next().unwrap().trim().parse::<u32>().unwrap()
        };
        let steps_seen: Vec<u32> = (100..104).map(pct).collect();
        assert!(steps_seen.windows(2).all(|w| w[0] <= w[1]) && steps_seen[0] < steps_seen[1] && steps_seen[2] < 90 && steps_seen[3] == 90, "{steps_seen:?}");
        feed(&mut d, 200, steps(json!(1)));
        let at = |f: u64| {
            let s = shot(&d, f, 60, 6);
            let l = s.lines().find(|l| l.contains("Pay")).unwrap().to_string();
            let p = l.find(" Pay").unwrap();
            l[..p].chars().last().unwrap()
        };
        assert_eq!(at(200), '⠄', "the check draws");
        assert_eq!(at(210), '✓');
    }

    #[test]
    fn a_blocked_step_breathes_and_the_title_counts_it() {
        let mut d = board(STEPPER);
        feed(&mut d, 0, steps(json!("blocked")));
        let s = shot(&d, 20, 60, 6);
        assert!(s.contains("1 blocked") && s.contains("Pay blocked"), "{s}");
        let seen: std::collections::HashSet<char> = (10..40)
            .map(|f| {
                let s = shot(&d, f, 60, 6);
                let l = s.lines().find(|l| l.contains(" Pay")).unwrap().to_string();
                l[..l.find(" Pay").unwrap()].chars().last().unwrap()
            })
            .collect();
        assert!(seen.len() > 1 && seen.iter().all(|c| "░▒▓█".contains(*c)), "{seen:?}");
    }

    #[test]
    fn odd_data_draws_or_says_so_and_the_line_drops_words() {
        let mut d = board(STEPPER);
        d.hold_still();
        for (k, v) in [
            json!(null),
            json!({"steps": []}),
            json!({"steps": [{"name": "Only", "state": "done"}]}),
            json!({"steps": [{"name": "A very long step name that will not fit", "state": "lots"}, {"name": null, "state": -3}]}),
        ]
        .into_iter()
        .enumerate()
        {
            feed(&mut d, k as u64, v);
            for (w, h) in [(30, 6), (60, 20), (160, 40), (12, 3)] {
                assert_eq!(shot(&d, k as u64, w, h).lines().count(), h as usize);
            }
        }
        feed(&mut d, 9, steps(json!(0.4)));
        let Ok(PanelData::Motion(items)) = &d.panels[0].data else { panic!() };
        let line = |w: usize| d.stepper_line(0, items, w).iter().map(|s| s.content.to_string()).collect::<String>();
        assert_eq!(line(40), "step 3 of 4 · Pay 40%");
        assert_eq!(line(12), "3/4 Pay 40%");
        assert_eq!(line(8), "3/4 Pay");
        assert_eq!(line(4), "3/4");
    }
}
