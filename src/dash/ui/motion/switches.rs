//! Toggle and listening: a switch per named on/off state, and the bars of a
//! recording in progress.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    style::{Color, Modifier},
    text::{Line, Span},
};

use super::{Item, Tick};
use crate::dash::spec::Kind;
use crate::dash::ui::{Dash, Effect};
use crate::motion as m;

/// "0:42", "12:05", "1:02:03".
pub(super) fn clock_text(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn recording(it: &Item) -> bool {
    it.state == "recording"
}

impl Dash {
    /// A motion panel's own keys: space on a switch asks to flip it with the
    /// panel's action, behind y/N. A spec action on space wins.
    pub(in crate::dash::ui) fn motion_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        if k.code != KeyCode::Char(' ')
            || self.dash.panels.get(i)?.kind != Kind::Toggle
            || self.dash.actions.iter().any(|a| a.key == ' ')
        {
            return None;
        }
        match self.dash.actions.iter().position(|a| a.panel == Some(i)) {
            Some(a) => self.request_action(a),
            None => self.status = Some(("this switch has no action to flip it".into(), false)),
        }
        Some(None)
    }

    /// The focused toggle's own key, for `?`.
    pub(in crate::dash::ui) fn motion_help(&self) -> Vec<String> {
        let i = self.focus;
        let flips = self.dash.panels.get(i).is_some_and(|p| p.kind == Kind::Toggle)
            && !self.dash.actions.iter().any(|a| a.key == ' ')
            && self.dash.actions.iter().any(|a| a.panel == Some(i));
        if !flips {
            return vec![];
        }
        vec![format!("in {}:", self.dash.panels[i].title), format!("{:<20}flip the selected switch (asks first)", "space")]
    }

    /// A toggle's switch. After a flip the knob crosses to its new side one
    /// place a frame (four places); unknown is a bare track.
    pub(super) fn switch(&self, i: usize, it: &Item, tick: Tick, color: Color) -> Span<'static> {
        let pal = &self.palette;
        let Some(v) = it.value else {
            return Span::styled("⠶⠶", self.st(pal.warn));
        };
        let on = v != 0.0;
        let flipped = self
            .before(i, &it.label)
            .and_then(|b| b.value)
            .is_some_and(|b| (b != 0.0) != on);
        let moved = match self.since(i, tick) {
            Some(s) if flipped => (s as usize + 1).min(3),
            _ => 3,
        };
        let place = if on { moved } else { 3 - moved };
        Span::styled(m::toggle(place), self.st(if on { color } else { pal.muted }))
    }

    /// The word beside a switch: on, off, or the data's own word.
    pub(super) fn switch_word(&self, it: &Item, color: Color) -> Span<'static> {
        let pal = &self.palette;
        match it.value {
            Some(v) if v != 0.0 => Span::styled("on", self.st(color).add_modifier(Modifier::BOLD)),
            Some(_) => Span::styled("off", self.st(pal.muted)),
            None => Span::styled(it.state.clone(), self.st(pal.warn)),
        }
    }

    /// How long a recording has run: from its start time, or its length at
    /// the fetch plus the time since. Idle keeps the length it was given.
    pub(super) fn elapsed(&self, i: usize, it: &Item) -> Option<f64> {
        let now = self.wall() as f64;
        match (it.at, it.other) {
            (Some(at), _) if recording(it) => Some(now - at),
            (_, Some(s)) if recording(it) => Some(s + self.fetched_at(i).map_or(0.0, |f| now - f as f64)),
            (_, s) => s,
        }
    }

    /// Listening: cell-motion's mirrored bars, three steps a second, as tall
    /// as the level (full height when no level is given). Idle is a flat
    /// line; reduced motion rests on one frame, still as tall as the level.
    pub(super) fn bars(&self, it: &Item, tick: Tick, n: usize, color: Color) -> Span<'static> {
        if !recording(it) {
            return Span::styled("▁".repeat(n), self.st(self.palette.line));
        }
        let level = match (it.value, it.max) {
            (Some(v), Some(mx)) if mx > 0.0 => m::clamp01(v / mx),
            _ => 1.0,
        };
        let t = if tick.still {
            0.0
        } else {
            self.moving();
            tick.t()
        };
        let shape: Vec<f64> = m::listening(t, n, 3.0).iter().map(|v| v * level).collect();
        Span::styled(m::level_text(&shape), self.st(color))
    }

    /// "● recording 0:42" or "○ idle", as spans.
    pub(super) fn listening_words(&self, i: usize, it: &Item, color: Color) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let rec = recording(it);
        let time = self.elapsed(i, it).map(|s| format!(" {}", clock_text(s))).unwrap_or_default();
        vec![
            Span::styled(if rec { "●" } else { "○" }, self.st(if rec { color } else { pal.muted })),
            Span::raw(" "),
            Span::styled(
                format!("{}{time}", it.state),
                self.st(if rec { pal.text } else { pal.muted }),
            ),
        ]
    }

    /// The one-line forms: "3 on · 2 off", "1 recording · 2 idle".
    pub(super) fn switches_summary(&self, kind: Kind, items: &[Item], color: Color) -> Line<'static> {
        let pal = &self.palette;
        let n = items.len();
        if kind == Kind::Toggle {
            let on = items.iter().filter(|x| x.value == Some(1.0)).count();
            let off = items.iter().filter(|x| x.value == Some(0.0)).count();
            let odd = n - on - off;
            let mut t = format!("{on} on · {off} off");
            if odd > 0 {
                t.push_str(&format!(" · {odd} unknown"));
            }
            return Span::styled(t, self.st(pal.text)).into();
        }
        let rec = items.iter().filter(|x| recording(x)).count();
        Line::from(vec![
            Span::styled(if rec > 0 { "● " } else { "○ " }, self.st(if rec > 0 { color } else { pal.muted })),
            Span::styled(format!("{rec} recording · {} idle", n - rec), self.st(pal.text)),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::super::Clock;
    use super::super::tests::{load, screen};
    use super::*;
    use crate::dash::ui::Popup;
    use serde_json::json;

    #[test]
    fn clock_text_reads_like_a_recorder() {
        assert_eq!(clock_text(42.4), "0:42");
        assert_eq!(clock_text(725.0), "12:05");
        assert_eq!(clock_text(3723.0), "1:02:03");
        assert_eq!(clock_text(-3.0), "0:00");
    }

    #[test]
    fn a_flipped_switch_crosses_in_four_steps_and_space_asks_first() {
        let mut d = load("gallery/motion.toml", 100, &["Flags"]);
        let i = d.dash.panels.iter().position(|p| p.kind == Kind::Toggle).unwrap();
        let s = d.dash.panels[i].source.unwrap();
        let before = screen(&d, 80, 20);
        assert!(before.contains("⡷⠶ beta-search") && before.contains("off"), "{before}");
        let mut next = d.sources[s].now.clone().unwrap();
        let flags = next.result["structuredContent"]["flags"].as_array_mut().unwrap();
        let k = flags.iter().position(|f| f["name"] == "beta-search").unwrap();
        flags[k]["on"] = json!(true);
        d.set_fetched(s, next);
        let at = |d: &Dash, frame: u64| {
            d.clock.set(Clock { pinned: Some(frame), ..d.clock.get() });
            screen(d, 80, 20)
        };
        for (frame, knob) in [(100, "⢾⠶"), (101, "⠶⡷"), (102, "⠶⢾"), (130, "⠶⢾")] {
            let s = at(&d, frame);
            assert!(s.contains(&format!("{knob} beta-search")), "frame {frame}:\n{s}");
        }
        // Space on the focused toggle opens the y/N confirm for its action,
        // with what a flip sets filled in from the row; ? says so.
        d.focus = i;
        d.key(KeyEvent::from(KeyCode::Char('?')));
        assert!(screen(&d, 80, 30).contains("space               flip the selected switch"), "{}", screen(&d, 80, 30));
        d.popup = None;
        d.panels[i].selected = k;
        d.interactive = true;
        d.key(KeyEvent::from(KeyCode::Char(' ')));
        match &d.popup {
            Some(Popup::Confirm { args, .. }) => {
                assert_eq!(args, &json!(["echo", "set flag", "beta-search", "to", "off"]), "a flip turns it back off");
            }
            other => panic!("no confirm: {other:?}, status {:?}", d.status),
        }
    }

    #[test]
    fn a_recording_ticks_its_time_and_moves_its_bars() {
        let d = load("gallery/motion.toml", 30, &["Voice note"]);
        let a = screen(&d, 60, 12);
        assert!(a.contains("● recording 0:42"), "{a}");
        let now = d.clock.get().now.unwrap();
        d.clock.set(Clock { pinned: Some(34), now: Some(now + 18), ..d.clock.get() });
        let b = screen(&d, 60, 12);
        assert!(b.contains("● recording 1:00"), "the time follows the clock:\n{b}");
        let bars = |s: &str| s.lines().find(|l| l.contains('▁') || l.contains('█')).map(String::from);
        assert_ne!(bars(&a), bars(&b), "the bars move:\n{a}\n{b}");
        d.hold_still();
        let still = screen(&d, 60, 12);
        assert!(still.contains("● recording 1:00"), "reduced motion keeps the words:\n{still}");
    }
}
