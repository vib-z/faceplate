//! Pace for progress: how long until a running item is done, or how long it
//! has stood still. Read from the change between the last two different
//! fetches, so any progress panel has it without a new field. The estimate
//! counts down with the clock between fetches and is coarse on purpose:
//! "~45s", "~3m".

use super::{Item, short};
use crate::dash::model::{PanelData, evaluate};
use crate::dash::ui::Dash;

/// No change for this long reads as stalled.
const STALL_SECS: f64 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Pace {
    /// Seconds left at this pace.
    Left(f64),
    /// Seconds without a change.
    Stalled(f64),
}

impl Pace {
    /// Eight cells at most: "~45s", "~3m", "stalled".
    pub(super) fn short(self) -> String {
        match self {
            Pace::Left(s) if s < 60.0 => format!("~{}s", ((s / 5.0).ceil() * 5.0).max(5.0)),
            Pace::Left(s) => format!("~{}", short(s).split(' ').next().unwrap_or("")),
            Pace::Stalled(_) => "stalled".into(),
        }
    }

    /// The words for a single item: "about 3m left", "stalled 2m".
    pub(super) fn long(self) -> String {
        match self {
            Pace::Left(_) => format!("about {} left", self.short().trim_start_matches('~')),
            Pace::Stalled(s) => format!("stalled {}", short(s)),
        }
    }
}

impl Dash {
    /// A running progress item's pace: its change between the previous
    /// result and this one, over the time between them. None before a
    /// second result, or once done.
    // ponytail: evaluates the panel on the previous result per item; a few
    // dozen rows is nothing, keep the previous data on the panel if a panel
    // ever holds thousands.
    pub(super) fn pace(&self, i: usize, it: &Item) -> Option<Pace> {
        let (v, mx) = (it.value?, it.max?);
        if v >= mx {
            return None;
        }
        let st = &self.sources[self.dash.panels[i].source?];
        let (now, prev) = (st.now.as_ref()?, st.prev.as_ref()?);
        let Ok(PanelData::Motion(before)) = evaluate(&self.dash.panels[i], Some(&prev.result)) else {
            return None;
        };
        let was = before.iter().find(|x| x.label == it.label)?.value?;
        let wall = self.wall() as f64;
        let dt = (now.at - prev.at) as f64;
        if v <= was || dt <= 0.0 {
            // Unchanged since at least the previous result was last seen.
            let still = wall - prev.at as f64;
            return (still >= STALL_SECS).then_some(Pace::Stalled(still));
        }
        let left = (mx - v) / ((v - was) / dt) - (wall - now.at as f64);
        Some(Pace::Left(left.max(1.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::Clock;
    use super::super::tests::{NOW, load, screen};
    use super::*;
    use serde_json::json;

    #[test]
    fn pace_reads_like_an_estimate() {
        assert_eq!(Pace::Left(12.0).short(), "~15s");
        assert_eq!(Pace::Left(0.5).short(), "~5s");
        assert_eq!(Pace::Left(200.0).short(), "~3m");
        assert_eq!(Pace::Left(7300.0).short(), "~2h");
        assert_eq!(Pace::Left(200.0).long(), "about 3m left");
        assert_eq!(Pace::Stalled(150.0).long(), "stalled 2m");
    }

    #[test]
    fn progress_says_when_it_will_finish_or_that_it_stalled() {
        let mut d = load("gallery/motion.toml", 100, &["Build steps"]);
        let s = d.dash.panels[0].source.unwrap();
        let steps = |d: &Dash| d.sources[s].now.clone().unwrap();
        // parse: 5 of 15 seconds after 10 s, so 20 s to go at this pace.
        let mut next = steps(&d);
        next.result["structuredContent"]["steps"][1]["seconds"] = json!(5);
        next.at = NOW + 10;
        d.set_fetched(s, next);
        d.clock.set(Clock { pinned: Some(140), now: Some(NOW + 10), ..d.clock.get() });
        let a = screen(&d, 100, 20);
        assert!(a.contains("~20s"), "{a}");
        // Ten seconds on, the estimate counts down.
        d.clock.set(Clock { now: Some(NOW + 20), ..d.clock.get() });
        assert!(screen(&d, 100, 20).contains("~10s"), "{}", screen(&d, 100, 20));
        // Another change elsewhere; parse does not move for a minute.
        let mut other = steps(&d);
        other.result["structuredContent"]["steps"][0]["seconds"] = json!(21);
        other.at = NOW + 70;
        d.set_fetched(s, other);
        d.clock.set(Clock { pinned: Some(800), now: Some(NOW + 70), ..d.clock.get() });
        let stalled = screen(&d, 100, 20);
        assert!(stalled.contains("stalled"), "{stalled}");
    }
}
