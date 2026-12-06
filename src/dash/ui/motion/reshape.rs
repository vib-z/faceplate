//! Update: when a chart's data changes, its shapes settle from the value
//! before to the value now in eighths of the distance within 300 ms (the
//! KPI's `settle`), matched by label. The printed numbers are the new ones
//! from the first frame, so numbers never lie; only bars, slices and arcs
//! move. A new label has nothing to settle from and draws at its value.

use crate::dash::model::PanelData;
use crate::dash::ui::Dash;
use crate::motion as m;

impl Dash {
    /// The data before panel `i`'s last change and the frames since it,
    /// while that change settles.
    fn settling_from(&self, i: usize) -> Option<(&PanelData, u64)> {
        let b = self.panels[i].before.as_ref()?;
        let s = self.since(i, self.tick())?;
        (s < m::SETTLE).then_some((b, s))
    }

    fn settle_from(&self, s: u64, was: Option<f64>, now: f64) -> f64 {
        match was {
            Some(w) if w.is_finite() && now.is_finite() => m::settle(w, now, s),
            _ => now,
        }
    }

    /// A point's (a slice's, a stage's, a bin's) value as drawn: settling
    /// from its value before the change, found by its label.
    pub(crate) fn settle_point(&self, i: usize, label: &str, now: f64) -> f64 {
        let Some((b, s)) = self.settling_from(i) else {
            return now;
        };
        let was = match b {
            PanelData::Series(pts) | PanelData::Histogram { bins: pts, .. } => {
                pts.iter().find(|p| p.label == label).map(|p| p.value)
            }
            _ => None,
        };
        self.settle_from(s, was, now)
    }

    /// A series' value at a label as drawn, settling from before.
    pub(crate) fn settle_cell(&self, i: usize, label: &str, series: &str, now: f64) -> f64 {
        let Some((PanelData::Matrix(b), s)) = self.settling_from(i) else {
            return now;
        };
        let was = (|| {
            let l = b.labels.iter().position(|x| x == label)?;
            let k = b.series.iter().position(|x| x == series)?;
            b.values.get(l)?.get(k).copied().flatten()
        })();
        self.settle_from(s, was, now)
    }

    /// A gauge's reading as drawn, as a share of its max: settling from the
    /// reading before.
    pub(crate) fn settle_ratio(&self, i: usize, now: f64) -> f64 {
        let Some((b, s)) = self.settling_from(i) else {
            return now;
        };
        let was = match b {
            PanelData::Gauge { value, max } if *max > 0.0 => Some((value / max).clamp(0.0, 1.0)),
            PanelData::Bullets(bs) if bs.len() == 1 && bs[0].max > 0.0 => Some(bs[0].value / bs[0].max),
            _ => None,
        };
        self.settle_from(s, was, now)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Clock;
    use super::super::tests::{NOW, screen};
    use crate::dash::spec::Dashboard;
    use crate::dash::ui::{Dash, Fetched};
    use crate::theme::{Palette, Preset};
    use serde_json::{Value, json};

    const SPEC: &str = r#"
title = "t"
[[source]]
id = "s"
file = "s.json"

[[panel]]
title = "Budget"
source = "s"
kind = "gauge"
value = "used"
max = 100

[[panel]]
title = "Plans"
source = "s"
kind = "pie"
label = "parts[].name"
value = "parts[].n"

[[panel]]
title = "Steps"
source = "s"
kind = "funnel"
label = "parts[].name"
value = "parts[].n"

[[panel]]
title = "Mix"
source = "s"
kind = "waffle"
label = "parts[].name"
value = "parts[].n"

[[panel]]
title = "Days"
source = "s"
kind = "stacked"
label = "days[].d"
series = ["days[].a", "days[].b"]

[[panel]]
title = "Movers"
source = "s"
kind = "bar"
label = "parts[].name"
value = "parts[].n"

[[panel]]
title = "Load"
source = "s"
kind = "area"
label = "days[].d"
series = ["days[].a", "days[].b"]

[[panel]]
title = "Goals"
source = "s"
kind = "bullet"
label = "goals[].name"
value = "goals[].pct"
target = "goals[].target"
max = 120
"#;

    fn before() -> Value {
        json!({"used": 20, "parts": [{"name": "free", "n": 60}, {"name": "pro", "n": 30}, {"name": "team", "n": 10}],
               "days": [{"d": "Mon", "a": 10, "b": 5}, {"d": "Tue", "a": 20, "b": 10}, {"d": "Wed", "a": 15, "b": 5}],
               "goals": [{"name": "sales", "pct": 40, "target": 100}, {"name": "hires", "pct": 90, "target": 80}]})
    }

    fn after() -> Value {
        json!({"used": 80, "parts": [{"name": "free", "n": 40}, {"name": "pro", "n": 35}, {"name": "team", "n": 25}],
               "days": [{"d": "Mon", "a": 30, "b": 25}, {"d": "Tue", "a": 10, "b": 5}, {"d": "Wed", "a": 25, "b": 20}],
               "goals": [{"name": "sales", "pct": 95, "target": 100}, {"name": "hires", "pct": 50, "target": 80}]})
    }

    fn fetched(v: Value) -> Fetched {
        Fetched { at: NOW, result: json!({"content": [], "structuredContent": v}) }
    }

    /// The board, with only the panel titled `only`, showing `first`, then
    /// `next` arriving at frame 100.
    fn board(only: &str, first: Value, next: Option<Value>, still: bool) -> Dash {
        let mut spec = Dashboard::parse(SPEC).unwrap();
        spec.panels.retain(|p| p.title == only);
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        d.keep_box = true;
        d.touch();
        d.clock.set(Clock { pinned: Some(100), now: Some(NOW), still, ..Clock::default() });
        d.set_fetched(0, fetched(first));
        // The first data is in place, its entrance long done.
        d.panels.iter_mut().for_each(|p| p.changed = None);
        if let Some(next) = next {
            d.set_fetched(0, fetched(next));
        }
        d
    }

    /// The board at `frame`, without the title rows: their ping is its own
    /// one-shot.
    fn at(d: &Dash, frame: u64) -> String {
        d.clock.set(Clock { pinned: Some(frame), ..d.clock.get() });
        screen(d, 80, 16).lines().filter(|l| !l.contains('╭')).collect::<Vec<_>>().join("\n")
    }

    fn words(s: &str) -> Vec<String> {
        let mut w: Vec<String> = s.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).map(String::from).collect();
        w.sort();
        w
    }

    /// Each kind on its own: the shapes step from before to now and rest
    /// within 300 ms, and the numbers are the new ones from the first frame.
    #[test]
    fn chart_shapes_settle_in_steps_and_numbers_are_new_at_once() {
        for t in ["Budget", "Plans", "Steps", "Mix", "Days", "Movers", "Load", "Goals"] {
            let rest = at(&board(t, after(), None, false), 100);
            let old = at(&board(t, before(), None, false), 100);
            let d = board(t, before(), Some(after()), false);
            let frames: Vec<String> = (100..105).map(|f| at(&d, f)).collect();
            assert_ne!(frames[1], rest, "{t}: not there yet\n{}", frames[1]);
            assert_ne!(frames[1], old, "{t}: already moving\n{}", frames[1]);
            assert_eq!(frames[3], rest, "{t}: settled within 300 ms\n{}", frames[3]);
            assert_eq!(frames[4], rest);
            for f in &frames {
                assert_eq!(words(f), words(&rest), "{t}: the numbers are new from the first frame\n{f}");
            }
            // Reduced motion: the new shapes at once.
            assert_eq!(at(&board(t, before(), Some(after()), true), 100), at(&board(t, after(), None, true), 100), "{t}");
        }
    }
}
