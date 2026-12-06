//! Quiet frames: the dashboard draws only when something changed, and writes
//! to the terminal only when the new frame differs from the one on screen.
//! An idle dashboard writes zero bytes. Each written frame is one
//! synchronized update (mode 2026), so it appears at once.

use std::io::{self, Write};
use std::time::Duration;

use crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use ratatui::{Terminal, backend::Backend, buffer::Buffer};

use super::super::Dash;

/// What the terminal shows, and why the next tick would draw.
#[derive(Default)]
pub struct Frames {
    /// The frame on screen.
    shown: Option<Buffer>,
    /// Data arrived or input happened since the last draw.
    dirty: bool,
    /// The last frame animated, so the next tick draws again.
    moving: bool,
    /// The wall second of the last draw: ages and countdowns change text
    /// once a second at most.
    second: i64,
    /// Frames drawn and frames written, for tests and the report.
    pub drawn: u64,
    pub written: u64,
}

impl Frames {
    /// Data, input or a resize: draw on the next tick.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// Whether this tick has anything that could change the frame.
    fn due(&self, d: &Dash) -> bool {
        self.shown.is_none()
            || self.dirty
            || self.moving
            || d.wall() != self.second
            // The header's live dot lights for a second when data lands.
            || d.sources.iter().any(|s| {
                s.done_at
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
            })
    }

    /// Draws `d` if anything could have changed, and writes it if it did.
    /// Returns whether bytes went to the terminal.
    pub fn draw<B>(&mut self, term: &mut Terminal<B>, d: &Dash) -> io::Result<bool>
    where
        B: Backend<Error = io::Error> + Write,
    {
        if !self.due(d) {
            return Ok(false);
        }
        term.autoresize()?;
        let mut c = d.clock.get();
        c.moving = false;
        d.clock.set(c);
        let mut frame = term.get_frame();
        d.draw(&mut frame);
        self.drawn += 1;
        self.moving = d.clock.get().moving;
        self.dirty = false;
        self.second = d.wall();
        let next = term.current_buffer_mut();
        if self.shown.as_ref() == Some(next) {
            // Nothing changed: leave the screen alone, not even a cursor
            // or style reset.
            next.reset();
            return Ok(false);
        }
        let next = next.clone();
        crossterm::queue!(term.backend_mut(), BeginSynchronizedUpdate)?;
        term.apply_buffer()?;
        crossterm::execute!(term.backend_mut(), EndSynchronizedUpdate)?;
        self.shown = Some(next);
        self.written += 1;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Clock;
    use super::super::tests::{NOW, sample};
    use super::*;
    use ratatui::{TerminalOptions, Viewport, backend::CrosstermBackend, layout::Rect};

    /// Everything written to the terminal, readable from the test.
    #[derive(Clone, Default)]
    struct Tape(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);

    impl Write for Tape {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    type Term = (Terminal<CrosstermBackend<Tape>>, Tape);

    fn term(w: u16, h: u16) -> Term {
        let tape = Tape::default();
        let t = Terminal::with_options(
            CrosstermBackend::new(tape.clone()),
            TerminalOptions {
                viewport: Viewport::Fixed(Rect::new(0, 0, w, h)),
            },
        )
        .unwrap();
        (t, tape)
    }

    /// Bytes written by one tick at `frame`.
    fn tick(f: &mut Frames, (t, tape): &mut Term, d: &Dash, frame: u64) -> usize {
        d.clock.set(Clock { pinned: Some(frame), ..d.clock.get() });
        let before = tape.0.borrow().len();
        f.draw(t, d).unwrap();
        tape.0.borrow().len() - before
    }

    #[test]
    fn an_idle_dashboard_writes_nothing() {
        let d = sample(10);
        d.hold_still();
        let (mut f, mut t) = (Frames::default(), term(160, 60));
        let first = tick(&mut f, &mut t, &d, 10);
        assert!(first > 1000, "the first frame is drawn: {first} bytes");
        let out = String::from_utf8_lossy(&t.1.0.borrow()).into_owned();
        assert!(out.starts_with("\x1b[?2026h") && out.ends_with("\x1b[?2026l"), "one synchronized update");
        for frame in 11..20 {
            assert_eq!(tick(&mut f, &mut t, &d, frame), 0, "idle tick {frame} wrote bytes");
        }
        // Input that changes nothing draws but writes nothing either.
        f.touch();
        assert_eq!(tick(&mut f, &mut t, &d, 20), 0);
        assert_eq!((f.drawn, f.written), (2, 1), "a draw only when something could change");
        // A new second draws again: the countdowns tick, and only their
        // changed cells are written.
        d.clock.set(Clock { now: Some(NOW + 1), ..d.clock.get() });
        let n = tick(&mut f, &mut t, &d, 21);
        assert!(n > 0 && n < 400, "{n} bytes");
        assert_eq!(f.drawn, 3);
        assert_eq!(tick(&mut f, &mut t, &d, 22), 0, "and then quiet again");
    }

    #[test]
    fn a_running_animation_draws_every_tick_and_stops_when_done() {
        let mut d = sample(10);
        let s = d.dash.panels[0].source.unwrap();
        d.start_refresh(&[s]);
        let (mut f, mut t) = (Frames::default(), term(160, 60));
        tick(&mut f, &mut t, &d, 10);
        let writes: Vec<usize> = (11..19).map(|frame| tick(&mut f, &mut t, &d, frame)).collect();
        assert!(writes.iter().all(|n| *n > 0), "the needle turns every frame: {writes:?}");
        assert!(writes.iter().all(|n| *n < 400), "only the changed cells are written: {writes:?}");
        // The fetch lands: the needle stops, and so do the writes once the
        // one-shot effects are over.
        let next = d.sources[s].now.clone().unwrap();
        d.set_fetched(s, next);
        f.touch();
        d.hold_still();
        tick(&mut f, &mut t, &d, 19);
        assert_eq!(tick(&mut f, &mut t, &d, 20), 0);
    }

    /// The fastest of 30 frames drawn from scratch (draw, compare, write):
    /// the minimum, so a busy machine running other tests does not move it.
    fn fastest_frame(d: &Dash, w: u16, h: u16) -> Duration {
        let (mut f, mut t) = (Frames::default(), term(w, h));
        (0..30)
            .map(|_| {
                f.touch();
                f.shown = None;
                let start = std::time::Instant::now();
                f.draw(&mut t.0, d).unwrap();
                start.elapsed()
            })
            .min()
            .unwrap()
    }

    /// A full frame at 200x60 in a debug build, under 20 ms: the board with
    /// every one of its panels on screen (about 4 ms here), and the gallery
    /// with 60 of its 70 kinds (about 6 ms). `--nocapture` prints both.
    /// Review finding 17: a large linked board, 24 sidebar pages each with
    /// a metric strip driving a ranged chart, two ranged numbers and a
    /// status list over 90 days. A refresh parses its result once and reads
    /// no time it has read before (it parsed the result 624 times and each
    /// date once a window: 377 ms in a debug build, 87 now, about 14 in
    /// release). Its frames, settling and at rest, keep the frame budget.
    /// `--nocapture` prints the times.
    #[test]
    fn a_large_linked_board_refreshes_once_and_draws_in_under_20_ms() {
        use crate::dash::ui::Fetched;
        let mut spec = String::from("title = \"big\"\nnav = \"sidebar\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n");
        let mut pages = String::new();
        for k in 0..24 {
            spec += &format!(
                r#"
[[panel]]
title = "Traffic {k}"
kind = "metric_tabs"
drives = "v{k}"
cards = [{{ series = "desktop", title = "Desktop" }}, {{ series = "mobile", title = "Mobile" }}, {{ series = "desktop", title = "Busiest", agg = "max" }}]
[[panel]]
id = "v{k}"
title = "Visitors {k}"
source = "s"
kind = "area"
label = "days[].date | day"
series = ["days[].desktop", "days[].mobile"]
ranges = ["7d", "30d", "90d"]
range_by = "days[].date"
range = "30d"
[[panel]]
title = "Desktop {k}"
source = "s"
kind = "kpi"
value = "days[].desktop"
agg = "sum"
ranges = ["7d", "30d", "all"]
range_by = "days[].date"
range = "7d"
[[panel]]
title = "Mobile {k}"
source = "s"
kind = "kpi"
value = "days[].mobile"
agg = "sum"
ranges = ["7d", "30d", "all"]
range_by = "days[].date"
range = "30d"
[[panel]]
title = "Jobs {k}"
source = "s"
kind = "status"
label = "jobs[].name"
value = "jobs[].state"
"#
            );
            pages += &format!("[[page]]\ntitle = \"Page {k}\"\npanels = [\"Traffic {k}\", \"Visitors {k}\", \"Desktop {k}\", \"Mobile {k}\", \"Jobs {k}\"]\n");
        }
        let spec = crate::dash::spec::Dashboard::parse(&(spec + &pages)).unwrap();
        let mut d = Dash::new(spec, crate::theme::Palette::preset(crate::theme::Preset::Terminal), vec![]);
        d.clock.set(Clock { pinned: Some(100), ..Clock::default() });
        let mut data = crate::dash::ui::blocks::tests::visitors();
        data["jobs"] = serde_json::json!((0..12).map(|j| serde_json::json!({"name": format!("job {j}"), "state": if j % 5 == 0 { "blocked" } else { "running" }})).collect::<Vec<_>>());
        let feed = |d: &mut Dash, data: &serde_json::Value| {
            let result = serde_json::json!({"content": [{"type": "text", "text": data.to_string()}]});
            let start = std::time::Instant::now();
            d.set_fetched(0, Fetched { at: crate::views::now(), result });
            start.elapsed()
        };
        feed(&mut d, &data);
        let (mut f, mut t) = (Frames::default(), term(200, 60));
        f.draw(&mut t.0, &d).unwrap();
        // A refresh with a new last sample: every panel changes and settles.
        data["days"][90]["desktop"] = serde_json::json!(999);
        let count = || (crate::dash::mapping::PARSED.with(|n| n.get()), crate::dash::collab::READ_TIMES.with(|n| n.get()));
        let was = count();
        let refresh = feed(&mut d, &data);
        let (parsed, read) = (count().0 - was.0, count().1 - was.1);
        let after = (101..104)
            .map(|frame| {
                d.clock.set(Clock { pinned: Some(frame), ..Clock::default() });
                f.touch();
                f.shown = None;
                let start = std::time::Instant::now();
                f.draw(&mut t.0, &d).unwrap();
                start.elapsed()
            })
            .max()
            .unwrap();
        let rest = fastest_frame(&d, 200, 60);
        println!("large linked board ({} panels): refresh {refresh:?}, slowest settling frame {after:?}, frame at rest {rest:?}", d.dash.panels.len());
        assert!(d.panels[0].before.is_some(), "the refresh changed what the strip shows");
        assert_eq!((parsed, read), (1, 0), "results parsed, times read afresh");
        for (what, took) in [("settling frame", after), ("frame at rest", rest)] {
            assert!(took < Duration::from_millis(20), "{what}: {took:?}");
        }
    }

    #[test]
    fn a_full_frame_draws_in_under_20_ms() {
        let board = crate::dash::ui::body::tests::board();
        let gallery = super::super::tests::load("gallery/gallery.toml", 10, &[]);
        for (name, d) in [("board", &board), ("gallery", &gallery)] {
            let each = fastest_frame(d, 200, 60);
            let shown = d.dash.panels.len() - d.hidden().len();
            println!(
                "{name} at 200x60: {each:?} a frame, {shown} of {} panels on screen",
                d.dash.panels.len()
            );
            assert!(each < Duration::from_millis(20), "{name}: {each:?}");
        }
        assert!(
            board.hidden().is_empty() && board.tabs().len() <= 1,
            "the board shows every panel"
        );
    }
}
