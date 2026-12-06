//! The threshold alarm: a reading that just crossed into warn or bad shows
//! reversed twice at 1 Hz, then holds bold beside its word for as long as it
//! stays there, and posts a toast. Attention is rationed: only a crossing
//! pulses, never a reading that was already past the line.

use ratatui::style::Modifier;

use super::{State, Tick};
use crate::dash::model::PanelData;
use crate::dash::spec::Kind;
use crate::dash::ui::Dash;

/// Frames of one pulse: five on, five off, five on.
const PULSE: u64 = 5;

impl Dash {
    /// How far past its lines a reading is: 0 fine, 1 warn, 2 bad.
    fn rank(&self, i: usize, v: Option<f64>) -> u8 {
        match v.and_then(|v| self.tone(i, v)) {
            Some((_, "bad")) => 2,
            Some(_) => 1,
            None => 0,
        }
    }

    /// The style a reading's number and word take: reversed during the two
    /// pulses after it crossed (`was` is its value before the change), then
    /// bold while it stays past the line. Reduced motion goes straight to
    /// bold.
    pub(super) fn alarm(&self, i: usize, now: Option<f64>, was: Option<f64>, tick: Tick) -> Modifier {
        let r = self.rank(i, now);
        if r == 0 {
            return Modifier::empty();
        }
        match self.since(i, tick) {
            Some(s) if self.rank(i, was) < r && s < 3 * PULSE && (s / PULSE) % 2 == 0 => Modifier::REVERSED,
            _ => Modifier::BOLD,
        }
    }

    /// A level's newest sample and the newest before the change.
    pub(super) fn newest(&self, i: usize, items: &[crate::dash::model::motion::Item]) -> (Option<f64>, Option<f64>) {
        let was = match &self.panels[i].before {
            Some(PanelData::Motion(b)) => b.last().and_then(|x| x.value),
            _ => None,
        };
        (items.last().and_then(|x| x.value), was)
    }

    /// Toasts for meter readings and a level's newest sample that crossed
    /// into warn or bad with the last change.
    pub(super) fn toast_crossings(&mut self, i: usize) {
        let Ok(PanelData::Motion(items)) = &self.panels[i].data else {
            return;
        };
        let p = &self.dash.panels[i];
        let pairs: Vec<(String, Option<f64>, Option<f64>)> = if p.kind == Kind::Level {
            let (now, was) = self.newest(i, items);
            vec![(String::new(), now, was)]
        } else {
            items
                .iter()
                .map(|it| (format!("{} ", it.label), it.value, self.before(i, &it.label).and_then(|b| b.value)))
                .collect()
        };
        let mut news = vec![];
        for (label, now, was) in pairs {
            let r = self.rank(i, now);
            if r > self.rank(i, was) && was.is_some() {
                let v = crate::dash::mapping::fmt_num(now.unwrap_or(0.0), &p.fmt);
                let (st, word) = if r == 2 { (State::Error, "bad") } else { (State::Blocked, "warn") };
                news.push((st, format!("{}: {label}{v} {word}", p.title)));
            }
        }
        // Many at once is one toast, like other changes.
        match news.len() {
            0 => {}
            1..=3 => news.into_iter().for_each(|(st, t)| self.toast(st, t)),
            n => {
                let worst = if news.iter().any(|x| x.0 == State::Error) { State::Error } else { State::Blocked };
                let title = self.dash.panels[i].title.clone();
                self.toast(worst, format!("{title}: {n} crossed their lines"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Clock;
    use super::super::tests::{load, screen};
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;

    /// The modifier on the first cell of `needle` in a 100x20 frame.
    fn style_of(d: &Dash, needle: &str) -> Option<Modifier> {
        let mut t = Terminal::new(TestBackend::new(100, 20)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let buf = t.backend().buffer();
        for y in 0..buf.area.height {
            let row: String = (0..buf.area.width).map(|x| buf[(x, y)].symbol().to_string()).collect();
            if let Some(b) = row.find(needle) {
                let x = row[..b].chars().count() as u16;
                return Some(buf[(x, y)].modifier);
            }
        }
        None
    }

    #[test]
    fn a_crossing_pulses_twice_then_holds_bold_and_toasts() {
        let mut d = load("gallery/gallery.toml", 100, &["meter · check latency"]);
        let i = 0;
        let s = d.dash.panels[i].source.unwrap();
        let mut next = d.sources[s].now.clone().unwrap();
        let checks = next.result["structuredContent"]["checks"].as_array_mut().unwrap();
        let k = checks.iter().position(|c| c["name"] == "db").unwrap();
        checks[k]["latency_ms"] = json!(990);
        d.set_fetched(s, next);
        assert!(
            d.toasts.iter().any(|t| t.text.starts_with("meter · check latency: db 990") && t.state == State::Error),
            "{:?}",
            d.toasts.iter().map(|t| &t.text).collect::<Vec<_>>()
        );
        // The toast sits over the top right; look at the row itself.
        d.toasts.clear();
        assert!(screen(&d, 100, 20).contains("bad"), "{}", screen(&d, 100, 20));
        let at = |d: &Dash, frame: u64| {
            d.clock.set(Clock { pinned: Some(frame), ..d.clock.get() });
            style_of(d, "bad").unwrap()
        };
        let seen: Vec<bool> = [100, 104, 105, 109, 110, 114, 115, 140]
            .iter()
            .map(|f| at(&d, *f).contains(Modifier::REVERSED))
            .collect();
        assert_eq!(seen, [true, true, false, false, true, true, false, false], "two pulses at 1 Hz");
        assert!(at(&d, 140).contains(Modifier::BOLD), "then bold");
        // Still past the line at the next change: no new pulse.
        let mut again = d.sources[s].now.clone().unwrap();
        again.result["structuredContent"]["checks"][k]["latency_ms"] = json!(995);
        d.set_fetched(s, again);
        assert!(!at(&d, 141).contains(Modifier::REVERSED));
        // Reduced motion: bold at once.
        d.hold_still();
        assert!(at(&d, 141).contains(Modifier::BOLD));
    }
}
