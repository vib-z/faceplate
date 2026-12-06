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
