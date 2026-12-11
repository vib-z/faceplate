//! Entrance: a chart draws in once, when its first data arrives and when the
//! board opens on data it already had. Lines and rows of cells trace left to
//! right, bars and columns grow from their baseline, rings and dials sweep
//! clockwise from twelve o'clock, tiles and boxes arrive one a frame. Five
//! frames (500 ms), one direction, stepped. Reduced motion and `--print`
//! draw the rest frame at once; a later change is an update, not an
//! entrance.

use ratatui::{Frame, layout::Rect};

use crate::dash::ui::Dash;

/// Frames an entrance takes, the rest frame included: 500 ms.
pub const ENTER: u64 = 5;

/// How far an entrance has come `s` frames after the first data: a fifth
/// a frame (0.2, 0.4, 0.6, 0.8), then None: at rest.
pub fn entering(s: u64) -> Option<f64> {
    (s + 1 < ENTER).then(|| (s + 1) as f64 / ENTER as f64)
}

/// A length grown so far, eased out: a long first step, then it lands
/// gently (0.36, 0.64, 0.84, 0.96, then whole).
pub fn grown(u: Option<f64>) -> f64 {
    u.map_or(1.0, |u| 1.0 - (1.0 - u) * (1.0 - u))
}

/// A sweep's share of a full turn, on one of 24 angles.
pub fn swept(u: Option<f64>) -> f64 {
    u.map_or(1.0, |u| (u * 24.0).ceil() / 24.0)
}

/// How many of `n` things (tiles, boxes, rows) have arrived: one more a
/// step, in order, all of them at rest.
pub fn arrived(n: usize, u: Option<f64>) -> usize {
    u.map_or(n, |u| ((u * n as f64).ceil() as usize).clamp(1, n.max(1)).min(n))
}

/// A line traced as far as `front` on its x axis: the points before it, and
/// one where the segment that crosses it meets it.
pub fn traced(pts: &[(f64, f64)], front: f64) -> Vec<(f64, f64)> {
    let mut out = vec![];
    for (k, &(x, y)) in pts.iter().enumerate() {
        if x <= front {
            out.push((x, y));
            continue;
        }
        if let Some(&(px, py)) = k.checked_sub(1).and_then(|p| pts.get(p))
            && px < front
        {
            out.push((front, py + (y - py) * (front - px) / (x - px)));
        }
        break;
    }
    out
}

impl Dash {
    /// How far panel `i` has drawn in: Some(u) for four frames after its
    /// first data (0.2 to 0.8), None at rest, after an update, and when
    /// still.
    pub(crate) fn entrance(&self, i: usize) -> Option<f64> {
        entering(self.entry(i)?)
    }

    /// Frames since panel `i`'s first data while it draws in, for `reveal`
    /// and the other primitives that step on frames; None as `entrance`.
    pub(crate) fn entry(&self, i: usize) -> Option<u64> {
        if self.panels[i].before.is_some() {
            return None;
        }
        // On a bento grid the panels come in by turns, in reading order.
        let lag = self.bento_lag(i);
        self.since(i, self.tick()).and_then(|s| s.checked_sub(lag)).filter(|s| s + 1 < ENTER)
    }

    /// Frames since panel `i`'s data changed from data it already showed,
    /// while a changed number settles (300 ms); None otherwise.
    pub(in crate::dash::ui) fn updating(&self, i: usize, tick: super::Tick) -> Option<u64> {
        self.panels[i].before.as_ref()?;
        self.since(i, tick).filter(|s| *s < crate::motion::SETTLE)
    }

    /// The board opens: every panel that shows data it already had draws
    /// in once, as on its first data.
    pub fn enter(&mut self) {
        let frame = self.tick().frame;
        for ps in &mut self.panels {
            if ps.data.is_ok() && ps.before.is_none() {
                ps.changed = Some(frame);
            }
        }
    }

    /// Entrance, trace: blanks `plot`'s cells right of the front, so what
    /// is drawn there arrives left to right. `plot` holds only the marks:
    /// axes, labels and legends stay put.
    pub(crate) fn unveil(&self, f: &mut Frame, i: usize, plot: Rect) {
        let Some(u) = self.entrance(i) else {
            return;
        };
        let front = plot.x + (f64::from(plot.width) * u).ceil() as u16;
        let plot = plot.intersection(f.area());
        let buf = f.buffer_mut();
        for y in plot.top()..plot.bottom() {
            for x in front.max(plot.x)..plot.right() {
                buf[(x, y)].reset();
            }
        }
    }

    /// While panel `i` draws in, the darkest of the four shades a cell may
    /// show: one more a frame, so a heatmap or calendar develops, its light
    /// cells done first and its darkest last. At rest, all four.
    pub(crate) fn shade_cap(&self, i: usize) -> usize {
        self.entrance(i).map_or(4, |u| ((u * 5.0).floor() as usize).clamp(1, 4))
    }

    /// The first rows of `rows` that `unveil_rows` leaves showing: all of
    /// them at rest.
    pub(crate) fn unveiled(&self, i: usize, rows: Rect) -> Rect {
        let Some(u) = self.entrance(i) else {
            return rows;
        };
        let shown = (f64::from(rows.height) * u).ceil() as u16;
        Rect { height: shown.min(rows.height), ..rows }
    }

    /// The same mask from the top down: while panel `i` draws in, only the
    /// first rows of `rows` show, so its lines arrive in reading order.
    pub(crate) fn unveil_rows(&self, f: &mut Frame, i: usize, rows: Rect) {
        let shown = self.unveiled(i, rows);
        if shown == rows {
            return;
        }
        let rows = rows.intersection(f.area());
        let buf = f.buffer_mut();
        for y in shown.bottom().max(rows.y)..rows.bottom() {
            for x in rows.left()..rows.right() {
                buf[(x, y)].reset();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Clock;
    use super::super::tests::{load, screen};
    use super::*;

    /// Cells that are not blank: an entrance only hides marks, never adds.
    fn inked(s: &str) -> usize {
        s.chars().filter(|c| !c.is_whitespace() && *c != '─').count()
    }

    /// A gallery panel opened at frame 100, drawn frame by frame: each frame
    /// shows more than the last, the fifth is the rest frame, and reduced
    /// motion draws the rest frame at once.
    fn draws_in(title: &str, w: u16, h: u16) -> Vec<String> {
        let rest = screen(&load("gallery/gallery.toml", 100, &[title]), w, h);
        let frames: Vec<String> = (100..106)
            .map(|f| {
                let mut d = load("gallery/gallery.toml", 100, &[title]);
                d.enter();
                d.clock.set(Clock { pinned: Some(f), ..d.clock.get() });
                screen(&d, w, h)
            })
            .collect();
        let ink: Vec<usize> = frames.iter().map(|s| inked(s)).collect();
        // A dial's needle moves across cells, so only its arc must grow.
        let steady = title.contains("dial") || (ink.windows(2).all(|p| p[0] <= p[1]) && ink[0] < ink[1]);
        assert!(steady && ink[0] < ink[4], "{title}: draws in step by step {ink:?}\n{}", frames[0]);
        assert_eq!(frames[4], rest, "{title}: the fifth frame is the rest frame");
        assert_eq!(frames[5], rest, "{title}: and stays");
        let still = load("gallery/gallery.toml", 100, &[title]);
        still.hold_still();
        let mut still = still;
        still.enter();
        assert_eq!(screen(&still, w, h), rest, "{title}: reduced motion draws the rest frame");
        frames
    }

    /// A list and the people and agents kinds cascade their rows in on
    /// first data: top down, one a frame, all there by the eighth frame;
    /// reduced motion draws them at once.
    #[test]
    fn rows_cascade_in_top_down_on_first_data() {
        cascade_in(&["list · health checks", "agents · the board", "tasks · the plan", "checks · services"]);
    }

    /// Kanban cards arrive a row at a time across the lanes; job steps, an
    /// inspect tree and a diff's lines top down.
    #[test]
    fn boards_trees_and_diffs_cascade_in() {
        cascade_in(&["kanban · tasks by status", "jobprogress · a build", "inspect · the fleet file", "diff · the change itself"]);
    }

    /// The motion kinds' rows cascade in and their bars grow; their
    /// percentages are final from the first frame.
    #[test]
    fn motion_rows_cascade_in_and_bars_grow() {
        cascade_in(&[
            "progress · build steps",
            "meter · check latency",
            "heartbeat · agent activity",
            "status · agents",
            "queue · backlogs",
            "transfer · sync",
            "countdown · timers",
            "toggle · feature flags",
        ]);
    }

    /// A log, a feed, a build's steps, an agent's calls and its quotas
    /// cascade their rows in top down on first data.
    #[test]
    fn logs_feeds_steps_calls_and_quotas_cascade_in() {
        cascade_in(&["log · follows the newest line", "feed · team activity", "steps · the build", "calls · what the agent ran", "quota · context and limits"]);
    }

    /// An agenda's events cascade in beside a standing month grid; a note's
    /// lines appear top down.
    #[test]
    fn agendas_and_text_arrive_top_down() {
        cascade_in(&["agenda · this month and what is next", "text · a note"]);
    }

    fn cascade_in(titles: &[&str]) {
        // The feeds' own moment, so the agenda keeps events still to come
        // whatever the real date.
        crate::views::FROZEN_NOW.with(|c| c.set(Some(1_796_500_000)));
        for &title in titles {
            let at = |f: u64, enter: bool| {
                let mut d = load("gallery/gallery.toml", f, &[title]);
                if enter {
                    d.clock.set(Clock { pinned: Some(100), ..d.clock.get() });
                    d.enter();
                    d.clock.set(Clock { pinned: Some(f), ..d.clock.get() });
                }
                screen(&d, 80, 20)
            };
            // Rows with ink inside the box, top to bottom.
            let rows = |s: &str| -> Vec<bool> {
                s.lines().filter(|l| l.starts_with('│')).map(|l| l.trim_matches(|c| c == '│' || c == ' ').chars().any(|c| !c.is_whitespace())).collect()
            };
            let frames: Vec<Vec<bool>> = (100..109).map(|f| rows(&at(f, true))).collect();
            let rest = rows(&at(108, false));
            let n = |r: &Vec<bool>| r.iter().filter(|x| **x).count();
            // Frame one is not the rest frame: rows still to come, or (one row)
            // its bars still growing.
            assert_ne!(at(100, true), at(100, false), "{title}: frame one draws in");
            assert!(n(&frames[0]) <= n(&rest), "{title}\n{}", at(100, true));
            assert!(frames.windows(2).all(|p| n(&p[0]) <= n(&p[1])), "{title}: rows only arrive");
            // Steadily, and the rows arriving are the ones in view: half of
            // them by the fourth frame, even where a panel opens on its newest.
            assert!(n(&frames[3]) * 2 >= n(&rest), "{title}: {} of {} rows by the fourth frame\n{}", n(&frames[3]), n(&rest), at(103, true));
            // Top down: the rows still to come are one block (a footer, like
            // an axis, may stand below it from the first frame).
            for r in &frames {
                let missing: Vec<usize> = (0..rest.len()).filter(|&k| rest[k] && !r.get(k).copied().unwrap_or(false)).collect();
                let block = missing.windows(2).all(|p| (p[0] + 1..p[1]).all(|k| !rest[k]));
                assert!(block, "{title}: {r:?} against {rest:?}");
            }
            if title.starts_with("jobprogress") {
                // Its progress bar grows from the baseline as the steps arrive.
                let bar = |s: &str| s.lines().find(|l| l.trim_end_matches('│').trim_end().ends_with('%')).map_or(0, |l| l.chars().filter(|c| "▏▎▍▌▋▊▉█".contains(*c)).count());
                assert!(bar(&at(100, true)) < bar(&at(108, false)), "{title}\n{}", at(100, true));
            }
            // Every word and number on screen is final from the first frame:
            // a bar grows, its percentage does not.
            for f in [100, 103] {
                let mut rest = words(&at(f, false));
                for w in words(&at(f, true)) {
                    let k = rest.iter().position(|x| *x == w);
                    assert!(k.is_some(), "{title}: {w:?} is not on the rest frame\n{}", at(f, true));
                    rest.remove(k.unwrap());
                }
            }
            assert_eq!(at(107, true), at(107, false), "{title}: every row by the eighth frame");
            let mut still = load("gallery/gallery.toml", 100, &[title]);
            still.hold_still();
            still.enter();
            let rest_still = load("gallery/gallery.toml", 100, &[title]);
            rest_still.hold_still();
            assert_eq!(screen(&still, 80, 20), screen(&rest_still, 80, 20), "{title}: reduced motion");
        }
    }

    /// The words and numbers on screen, wherever they sit: a count may ride
    /// on top of a growing column.
    fn words(s: &str) -> Vec<String> {
        let mut w: Vec<String> = s
            .split(|c: char| !(c.is_alphanumeric() || "%$.,·".contains(c)))
            .filter(|t| !t.is_empty())
            .map(String::from)
            .collect();
        w.sort();
        w
    }

    /// Rings and dials sweep from twelve o'clock, bars grow from their
    /// baseline, waffle cells fill in reading order; every word and number
    /// is final from the first frame.
    #[test]
    fn rings_sweep_and_bars_grow_with_final_numbers() {
        for title in [
            "pie · agents by state",
            "pie · log levels",
            "gauge · spend against budget",
            "gauge · p95 ms as a dial: lower is better, target 250 ms",
            "waffle · signup share by plan",
        ] {
            let frames = draws_in(title, 80, 20);
            assert_eq!(words(&frames[0]), words(&frames[4]), "{title}: the numbers are final\n{}", frames[0]);
        }
        // The donut's first step lights only its top right: clockwise from
        // twelve, a fifth of a turn.
        let first = &draws_in("pie · log levels", 80, 20)[0];
        let left: usize = first
            .lines()
            .skip(2)
            .map(|l| l.chars().skip(1).take(7).filter(|c| ('\u{2801}'..='\u{28ff}').contains(c)).count())
            .sum();
        assert_eq!(left, 0, "nothing left of twelve yet\n{first}");
    }

    /// Bars grow from their baseline one after another (the first leads),
    /// an area traces in on standing axes, bullet bars grow on standing
    /// bands and their targets land last; the numbers are final.
    #[test]
    fn bars_grow_areas_trace_and_bullets_land() {
        let full = |s: &str| s.chars().filter(|c| *c == '█').count();
        for title in ["bar · movers, change %", "bar · log lines by source", "area · requests per hour by service"] {
            let frames = draws_in(title, 80, 20);
            assert_eq!(words(&frames[0]), words(&frames[4]), "{title}: the numbers are final\n{}", frames[0]);
        }
        // The first bar leads: on frame one it is longer than the last.
        let first = &draws_in("bar · movers, change %", 80, 20)[0];
        let bars: Vec<usize> = first.lines().filter(|l| l.contains('%') && l.starts_with('│')).map(full).collect();
        assert!(bars.len() > 2 && bars[0] > *bars.last().unwrap(), "{bars:?}\n{first}");

        // Bullets: bands and numbers stand, bars grow, targets come last.
        let title = "bullet · quarter goals, % of plan";
        let rest = screen(&load("gallery/gallery.toml", 100, &[title]), 80, 20);
        let frames: Vec<String> = (100..106)
            .map(|f| {
                let mut d = load("gallery/gallery.toml", 100, &[title]);
                d.enter();
                d.clock.set(Clock { pinned: Some(f), ..d.clock.get() });
                screen(&d, 80, 20)
            })
            .collect();
        let grown: Vec<usize> = frames.iter().map(|s| full(s)).collect();
        assert!(grown.windows(2).all(|p| p[0] <= p[1]) && grown[0] < full(&rest), "{grown:?}");
        let targets = |s: &str| s.chars().filter(|c| *c == '┃').count();
        assert!(targets(&frames[0]) < targets(&rest), "a target waits for its bar\n{}", frames[0]);
        assert_eq!(words(&frames[0]), words(&rest), "the numbers are final");
        assert_eq!(frames[4], rest);
        let mut still = load("gallery/gallery.toml", 100, &[title]);
        still.hold_still();
        still.enter();
        assert_eq!(screen(&still, 80, 20), rest, "reduced motion");
    }

    /// A KPI's big digits roll up from zero on the entrance clock, as an
    /// odometer's do, and hold their place: the number is as wide on every
    /// frame. The rest frame has the value.
    #[test]
    fn kpi_digits_roll_up_from_zero_in_place() {
        for title in ["kpi · ACME last price", "kpi · requests per second"] {
            let rest = screen(&load("gallery/gallery.toml", 100, &[title]), 80, 20);
            let frames: Vec<String> = (100..106)
                .map(|f| {
                    let mut d = load("gallery/gallery.toml", 100, &[title]);
                    d.enter();
                    d.clock.set(Clock { pinned: Some(f), ..d.clock.get() });
                    screen(&d, 80, 20)
                })
                .collect();
            assert_ne!(frames[0], rest, "{title}: frame one rolls\n{}", frames[0]);
            assert_ne!(frames[0], frames[2], "{title}: and keeps rolling");
            assert_eq!(frames[4], rest, "{title}: the value by the fifth frame");
            // Every digit keeps its cell: the price's `$` stands where it
            // stands at rest on every frame.
            let dollar = |s: &str| s.lines().find_map(|l| l.chars().position(|c| c == '$'));
            if title.contains("price") {
                assert!(dollar(&rest).is_some(), "{rest}");
                for f in &frames {
                    assert_eq!(dollar(f), dollar(&rest), "{title}: the digits hold their place\n{f}");
                }
            }
            let mut still = load("gallery/gallery.toml", 100, &[title]);
            still.hold_still();
            still.enter();
            assert_eq!(screen(&still, 80, 20), rest, "{title}: reduced motion");
        }
    }

    /// Frames 100 to 105 of `title` from `path` entering at 100, and the
    /// rest frame at each of them (a tape that scrolls moves at rest), at 80
    /// by 20.
    fn entrance_frames(path: &str, title: &str) -> (Vec<String>, Vec<String>) {
        let at = |f: u64, enter: bool| {
            let mut d = load(path, 100, &[title]);
            if enter {
                d.enter();
            }
            d.clock.set(Clock { pinned: Some(f), ..d.clock.get() });
            screen(&d, 80, 20)
        };
        ((100..106).map(|f| at(f, true)).collect(), (100..106).map(|f| at(f, false)).collect())
    }

    /// A tape's entries arrive left to right, each in its own place: a frame
    /// is the rest frame with its later entries not yet there.
    #[test]
    fn tape_entries_arrive_left_to_right() {
        for (path, title) in [("gallery/gallery.toml", "tape · watchlist"), ("gallery/motion.toml", "Markets")] {
            let (frames, rests) = entrance_frames(path, title);
            assert_ne!(frames[0], rests[0], "{title}: frame one draws in\n{}", frames[0]);
            assert_eq!(frames[4], rests[4], "{title}");
            // Entries only arrive: fewer cells still to come each frame.
            let n: Vec<usize> = frames.iter().zip(&rests).map(|(f, r)| f.chars().zip(r.chars()).filter(|(a, b)| a != b).count()).collect();
            assert!(n.windows(2).all(|p| p[0] >= p[1]) && n[0] > 0, "{title}: {n:?}");
            for (f, rest) in frames.iter().zip(&rests) {
                for (a, b) in f.lines().zip(rest.lines()) {
                    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
                    // Where the frame differs from rest it is blank, and from
                    // there to the box's edge it stays blank.
                    if let Some(d) = (0..a.len()).find(|&k| a[k] != b[k]) {
                        assert!(a[d..a.len() - 1].iter().all(|c| *c == ' '), "{title}: left to right\n{f}");
                    }
                }
            }
            let mut still = load(path, 100, &[title]);
            still.hold_still();
            let rest = screen(&still, 80, 20);
            still.enter();
            assert_eq!(screen(&still, 80, 20), rest, "{title}: reduced motion");
        }
    }

    /// A map's places land one after another in label order (the selected
    /// place, then the highest), each with its name where it rests; the land
    /// and the summary stand.
    #[test]
    fn map_places_land_highest_first() {
        let title = "map · p95 latency by edge region";
        let (frames, rests) = entrance_frames("gallery/gallery.toml", title);
        let rest = rests[0].clone();
        let marks = |s: &str| s.chars().filter(|c| matches!(c, '●' | '✕')).count();
        let m: Vec<usize> = frames.iter().map(|f| marks(f)).collect();
        assert!(m.windows(2).all(|p| p[0] <= p[1]) && m[0] >= 1 && m[0] < marks(&rest), "{m:?}\n{}", frames[0]);
        assert_eq!(frames[4], rest);
        // Names only arrive, and the summary (with the highest place) stands.
        let last = rest.lines().rev().find(|l| l.contains("places")).unwrap();
        for f in &frames {
            let mut left = words(&rest);
            for w in words(f) {
                let k = left.iter().position(|x| *x == w);
                assert!(k.is_some(), "{w:?} is not at rest\n{f}");
                left.remove(k.unwrap());
            }
            assert!(f.contains(last), "{f}");
        }
        // What has landed is where it rests: off the land, every cell is the
        // rest frame's (a name not landed yet leaves the land showing).
        for f in &frames {
            for (a, b) in f.lines().zip(rest.lines()) {
                for (x, y) in a.chars().zip(b.chars()) {
                    assert!(x == y || x == ' ' || ('\u{2800}'..='\u{28FF}').contains(&x), "{x:?} where rest has {y:?}\n{f}");
                }
            }
        }
        let mut still = load("gallery/gallery.toml", 100, &[title]);
        still.hold_still();
        still.enter();
        assert_eq!(screen(&still, 80, 20), rest, "reduced motion");
    }

    /// A heatmap and a calendar develop: every cell is there from the first
    /// frame, its shade deepening a step a frame to its own; the axes, the
    /// scale and the numbers stand.
    #[test]
    fn heatmaps_and_calendars_develop_a_shade_a_frame() {
        let depth = |s: &str| -> usize { s.chars().map(|c| ["░", "▒", "▓", "█"].iter().position(|g| g.starts_with(c)).map_or(0, |k| k + 1)).sum() };
        for title in ["heatmap · activity by hour and weekday", "calendar · daily activity"] {
            let rest = screen(&load("gallery/gallery.toml", 100, &[title]), 80, 20);
            let frames: Vec<String> = (100..106)
                .map(|f| {
                    let mut d = load("gallery/gallery.toml", 100, &[title]);
                    d.enter();
                    d.clock.set(Clock { pinned: Some(f), ..d.clock.get() });
                    screen(&d, 80, 20)
                })
                .collect();
            let deep: Vec<usize> = frames.iter().map(|s| depth(s)).collect();
            assert!(deep.windows(2).all(|p| p[0] <= p[1]) && deep[0] < deep[1] && deep[0] < depth(&rest), "{title}: {deep:?}\n{}", frames[0]);
            assert_eq!(inked(&frames[0]), inked(&rest), "{title}: every cell from the first frame");
            assert_eq!(words(&frames[0]), words(&rest), "{title}: the numbers are final");
            assert_eq!(frames[4], rest, "{title}");
            let mut still = load("gallery/gallery.toml", 100, &[title]);
            still.hold_still();
            still.enter();
            assert_eq!(screen(&still, 80, 20), rest, "{title}: reduced motion");
        }
    }

    /// Columns and stages grow from their baseline, tiles arrive largest
    /// first, a pipeline draws in left to right; the numbers are final.
    #[test]
    fn columns_grow_and_tiles_cascade() {
        for title in [
            "histogram · p95 latency over the last minute (ms)",
            "stacked · signups by day and plan",
            "grouped · signups by weekday and plan",
            "funnel · signup funnel",
            "treemap · pipeline value by stage",
            "flow · a CI run: e2e failed",
        ] {
            let frames = draws_in(title, 100, 24);
            if !title.starts_with("flow") && !title.starts_with("treemap") {
                assert_eq!(words(&frames[0]), words(&frames[4]), "{title}: the numbers are final\n{}", frames[0]);
            }
        }
    }

    /// Lines, series and rows of cells trace left to right: early frames
    /// keep their marks on the left, and the axes stand from the start.
    #[test]
    fn series_trace_in_left_to_right() {
        // The feeds' own moment: today's swimlanes and 90 days of uptime hold still.
        crate::views::FROZEN_NOW.with(|c| c.set(Some(1_796_500_000)));
        for title in [
            "line · ACME 1-minute closes",
            "line · p50 and p95 latency with a 500 ms threshold",
            "sparkline · ACME volume",
            "scatter · deals by days open and value (dot size: seats)",
            "candles · ACME one-minute bars",
            "scorecard · requests per second against a target of 150",
            "multiples · CPU % by host",
            "timeline · today's deploys and jobs on swimlanes",
            "uptime · 90 days per service",
        ] {
            let frames = draws_in(title, 80, 20);
            if title.starts_with("line") {
                // The axes, their numbers and the x axis ends are there on
                // frame one, as they rest.
                let rest = frames.last().unwrap();
                let first = &frames[0];
                let axis = |s: &str| s.lines().map(|l| l.chars().take(5).collect::<String>()).collect::<Vec<_>>();
                assert_eq!(axis(first), axis(rest), "{title}: axes stand\n{first}");
                let ends = |s: &str| s.lines().skip_while(|l| !l.contains('└')).take(2).collect::<Vec<_>>().join("\n");
                assert_eq!(ends(first), ends(rest), "{title}: x axis ends\n{first}");
            }
            if title == "line · ACME 1-minute closes" {
                let rest = frames.last().unwrap();
                let first = &frames[0];
                // The right half of the plot is empty on frame one.
                let right_half = |s: &str| s.lines().skip(3).take(8).map(|l| l.chars().skip(45).take(30).filter(|c| ('\u{2801}'..='\u{28ff}').contains(c)).count()).sum::<usize>();
                assert_eq!(right_half(first), 0, "{title}: nothing on the right yet\n{first}");
                assert!(right_half(rest) > 0, "{title}\n{rest}");
            }
        }
    }

    #[test]
    fn an_entrance_steps_a_fifth_a_frame_then_rests() {
        let us: Vec<Option<f64>> = (0..6).map(entering).collect();
        assert_eq!(us, [Some(0.2), Some(0.4), Some(0.6), Some(0.8), None, None]);
        // Each step grows and lands on the whole length; still is whole.
        let gs: Vec<f64> = us.iter().map(|u| grown(*u)).collect();
        assert!(gs.windows(2).all(|w| w[0] <= w[1]), "{gs:?}");
        assert_eq!(gs[4], 1.0);
        assert_eq!(swept(Some(0.2)), 5.0 / 24.0);
        assert_eq!(swept(None), 1.0);
        assert_eq!((0..5).map(|s| arrived(7, entering(s))).collect::<Vec<_>>(), [2, 3, 5, 6, 7]);
        assert_eq!(arrived(0, Some(0.2)), 0);
    }

    #[test]
    fn a_line_traces_to_its_front() {
        let pts = [(0.0, 0.0), (1.0, 10.0), (2.0, 0.0)];
        assert_eq!(traced(&pts, 0.5), [(0.0, 0.0), (0.5, 5.0)]);
        assert_eq!(traced(&pts, 1.0), [(0.0, 0.0), (1.0, 10.0)]);
        assert_eq!(traced(&pts, 2.0), pts);
        assert_eq!(traced(&pts, -1.0), []);
    }
}
