//! Things that move, drawn: an order book, and the kinds that follow it in
//! `motion2.rs`. Each kind is a file of its own under `motion2/`; this file
//! routes a panel to it for its height, its full form and its one line.
//!
//! Motion follows the dashboard's rules (`ui/motion.rs`): it plays only for
//! a reason (data arrived, a value changed, someone must act, a line was
//! crossed), steps under 3 Hz, and rests on a still frame that reads on its
//! own. `since` gives the frames since the panel's data changed; the
//! entrance runs on the board's one entrance clock, `Dash::entry` (500 ms,
//! from the first data or the board's open), so every kind here fits its
//! way in into frames 0 to 3 and rests on frame 4.

use ratatui::{
    Frame,
    layout::Rect,
    style::Color,
    text::{Line, Span},
    widgets::Paragraph,
};

use super::Dash;
use crate::dash::motion2::Data;
use crate::dash::spec::Kind;

mod beam;
mod book;
mod carousel;
mod globe;
mod marquee;
mod notes;
mod odometer;
mod orbit;
mod routes;
mod stepper;
mod thought;
mod trades;

/// A printed panel's height comes before its width: rows that wrap are
/// counted as if it were this many cells across. A narrower panel ends in
/// `+3 more`.
const PRINT_COLS: usize = 56;

/// What a motion2 panel remembers between frames.
#[derive(Debug, Default, Clone)]
pub(super) struct Memory {
    /// The data revision and selection seen last, to tell what changed.
    pub rev: Option<u64>,
    pub sel: Option<usize>,
    /// A globe's aim (a place's name) and its turn toward it.
    pub aim: Option<String>,
    pub turn: Option<Turn>,
    /// A globe's land in dots and what it was drawn for: the size, the
    /// facing and the entrance's sweep.
    pub land: Option<((u16, u16, (f64, f64), f64), globe::Dots)>,
    /// A marquee's place in its row.
    pub reel: marquee::Reel,
    /// The item a carousel showed last and its move.
    pub shown: carousel::Shown,
}

/// A turn from one facing (longitude, latitude) to another, from a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Turn {
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub at: u64,
}

impl Dash {
    /// The panel's memory, to read or change.
    pub(super) fn memory<T>(&self, i: usize, f: impl FnOnce(&mut Memory) -> T) -> T {
        f(self.m2.borrow_mut().entry(i).or_default())
    }

    pub(super) fn motion2_height(&self, i: usize) -> u16 {
        match self.panels[i].data.as_ref() {
            Ok(crate::dash::model::PanelData::Motion2(d)) => match d {
                // Ten levels a side, the header and the spread.
                Data::Book(b) => (b.asks.len().min(10) + b.bids.len().min(10)) as u16 + 4,
                // Eight cards, the count of older ones and the border.
                Data::Notes(n) => (2 * n.len().min(8) + usize::from(n.len() > 8) + 2) as u16,
                Data::Thought(t) => return self.thought_height(i, t).max(3),
                Data::Globe(_) => 22,
                Data::Routes(g) => 20 + g.routes.len().min(4) as u16,
                // Fourteen prints and the border.
                Data::Tape(t) => t.prints.len().min(14) as u16 + 2,
                // A node every other row on the busier side, and the border.
                Data::Beam(b) => (2 * b.ins().max(b.edges.len() - b.ins())).max(6) as u16 + 1,
                // `--print` lists every item; else the label, big digits,
                // the change, the detail, the dots and the border.
                Data::Deck(d) if self.print => return (d.len() as u16 + 2).max(7),
                Data::Deck(_) => 9,
                // The counts and each ring's names, wrapped as a panel
                // `PRINT_COLS` wide would; else rings that need the room.
                Data::Orbit(o) if self.print => return ((orbit::roster(o, PRINT_COLS).len() + 3) as u16).max(7),
                Data::Orbit(_) => 16,
            },
            _ => 8,
        }
        .clamp(7, 24)
    }

    pub(super) fn draw_motion2(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        d: &Data,
        color: Color,
        hovered: Option<usize>,
    ) {
        match d {
            Data::Book(b) => self.draw_book(f, i, r, b, hovered),
            Data::Notes(n) => self.draw_notes(f, i, r, n, hovered),
            Data::Thought(t) => self.draw_thought(f, i, r, t, hovered),
            Data::Globe(g) => self.draw_globe(f, i, r, g, color, hovered),
            Data::Routes(g) => self.draw_routes(f, i, r, g, color, hovered),
            Data::Tape(t) => self.draw_trades(f, i, r, t, hovered),
            Data::Beam(b) => self.draw_beam(f, i, r, b, color, hovered),
            Data::Deck(d) => self.draw_carousel(f, i, r, d, color),
            Data::Orbit(o) => self.draw_orbit(f, i, r, o, color, hovered),
        }
        let _ = color;
    }

    /// The panel's one line, for a short box or a tight board.
    pub(super) fn motion2_line(&self, i: usize, d: &Data, w: usize) -> Vec<Span<'static>> {
        match d {
            Data::Book(b) => self.book_line(i, b, w),
            Data::Notes(n) => self.notes_line(i, n, w),
            Data::Thought(t) => self.thought_line(i, t, w),
            Data::Globe(g) => self.globe_line(i, g, w),
            Data::Routes(g) => self.routes_line(i, g, w),
            Data::Tape(t) => self.trades_line(i, t, w),
            Data::Beam(b) => self.beam_line(i, b, w),
            Data::Deck(d) => self.carousel_line(i, d, w),
            Data::Orbit(o) => self.orbit_line(i, o, w),
        }
    }

    /// A short box of two or more rows: a compact form that uses them all.
    /// False leaves the panel to the one-line form.
    pub(super) fn motion2_compact(&self, f: &mut Frame, i: usize, r: Rect) -> bool {
        let Ok(crate::dash::model::PanelData::Motion2(d)) = &self.panels[i].data else {
            return false;
        };
        if r.height < 2 {
            return false;
        }
        let lines = match d {
            Data::Book(b) => self.book_rows(i, b, r.width as usize),
            Data::Notes(_) | Data::Thought(_) | Data::Globe(_) | Data::Routes(_) | Data::Tape(_) | Data::Beam(_) | Data::Deck(_) | Data::Orbit(_) => return false,
        };
        let top = r.y + r.height.saturating_sub(lines.len() as u16) / 2;
        for (k, l) in lines.into_iter().enumerate().take(r.height as usize) {
            f.render_widget(
                Paragraph::new(Line::from(l)),
                Rect::new(r.x, top + k as u16, r.width, 1),
            );
        }
        true
    }

    /// Keys the focused panel answers, for help.
    pub(super) fn motion2_keys(&self, i: usize) -> Vec<(&'static str, &'static str)> {
        match self.dash.panels.get(i).map(|p| p.kind) {
            Some(Kind::Orderbook) => vec![
                ("↑ ↓", "walk the levels; the window follows"),
                ("Enter", "the level's row"),
            ],
            Some(Kind::Reasoning) => vec![("Enter", "the whole text, every field")],
            Some(Kind::Routes) => vec![("↑ ↓", "select a route"), ("Enter", "the route's row")],
            Some(Kind::Trades) => vec![("↑ ↓", "select a print"), ("Enter", "the print's row")],
            Some(Kind::Beam) => vec![("↑ ↓", "select an edge"), ("Enter", "the edge's row")],
            Some(Kind::Stepper) => vec![("↑ ↓", "select a step"), ("Enter", "the step's row")],
            Some(Kind::Orbit) => vec![("↑ ↓", "select a satellite"), ("Enter", "the satellite's row")],
            Some(Kind::Carousel) => vec![("← →", "the item before or after"), ("wheel", "the same"), ("Enter", "the item's row")],
            Some(Kind::Marquee) => vec![("wheel", "move the row an item"), ("hover", "hold it still and show the item whole")],
            Some(Kind::Globe) => vec![
                ("↑ ↓", "select a place; the globe turns to it"),
                ("Enter", "the place's row"),
            ],
            Some(Kind::Notifications) => vec![
                ("↑ ↓", "select a card"),
                ("Enter", "the card's row, every field"),
            ],
            _ => vec![],
        }
    }

    /// A count for the panel's title, such as "● 3 unread".
    pub(super) fn motion2_mark(&self, i: usize) -> Option<(String, Color)> {
        match &self.panels[i].data {
            Ok(crate::dash::model::PanelData::Motion2(Data::Notes(n))) => self.notes_mark(n),
            Ok(crate::dash::model::PanelData::Motion2(Data::Tape(t))) => self.trades_mark(i, t),
            Ok(crate::dash::model::PanelData::Motion2(Data::Orbit(o))) => self.orbit_mark(o),
            Ok(crate::dash::model::PanelData::Motion(items)) if self.dash.panels[i].kind == Kind::Stepper => {
                self.stepper_mark(items)
            }
            _ => None,
        }
    }

    /// The wheel on a kind that moves its own way.
    pub(super) fn motion2_wheel(&mut self, i: usize, d: i64) {
        match self.dash.panels[i].kind {
            Kind::Carousel => self.carousel_wheel(i, d),
            _ => self.marquee_wheel(i, d),
        }
    }

    /// Toasts for what just went wrong in panel `i` (a place down, a route
    /// failed) or wants a look (a print over `alert`).
    pub(super) fn motion2_toasts(&mut self, i: usize) {
        use super::motion::State;
        if self.dash.panels[i].kind == Kind::Carousel {
            return self.carousel_news(i);
        }
        let (state, news, many) = match &self.panels[i].data {
            Ok(crate::dash::model::PanelData::Motion2(Data::Globe(g))) => (State::Error, self.globe_news(i, g), "went wrong"),
            Ok(crate::dash::model::PanelData::Motion2(Data::Routes(g))) => (State::Error, self.routes_news(i, g), "went wrong"),
            Ok(crate::dash::model::PanelData::Motion2(Data::Tape(t))) => (State::Blocked, self.trades_news(i, t), "large prints"),
            Ok(crate::dash::model::PanelData::Motion2(Data::Beam(b))) => (State::Error, self.beam_news(i, b), "went wrong"),
            Ok(crate::dash::model::PanelData::Motion2(Data::Orbit(o))) => (State::Blocked, self.orbit_news(i, o), "blocked or failed"),
            _ => return,
        };
        let title = self.dash.panels[i].title.clone();
        match news.len() {
            0 => {}
            1..=3 => {
                for text in news {
                    self.toast(state, format!("{title}: {text}"));
                }
            }
            n => self.toast(state, format!("{title}: {n} {many}")),
        }
    }

    /// The data's state before its last change, when it was the same kind.
    pub(super) fn before2(&self, i: usize) -> Option<&Data> {
        match &self.panels[i].before {
            Some(crate::dash::model::PanelData::Motion2(d)) => Some(d),
            _ => None,
        }
    }
}

/// The first of `forms` that fits `w` cells, else the last.
pub(super) fn ladder(forms: Vec<Vec<Span<'static>>>, w: usize) -> Vec<Span<'static>> {
    let n = forms.len();
    for (k, f) in forms.into_iter().enumerate() {
        if k + 1 == n || f.iter().map(Span::width).sum::<usize>() <= w {
            return f;
        }
    }
    vec![]
}

/// A board of one panel on an inline feed, a clock to step and a capture:
/// what every motion2 kind's frame tests use.
#[cfg(test)]
pub(crate) mod kit {
    use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};
    use serde_json::{Value, json};

    use crate::dash::spec::Dashboard;
    use crate::dash::ui::motion::Clock;
    use crate::dash::ui::{Dash, Fetched};
    use crate::theme::{Palette, Preset};

    /// The gallery's frozen moment.
    pub const NOW: i64 = 1_796_500_000;

    /// One panel (its TOML body) reading source `s`.
    pub fn board(body: &str) -> Dash {
        let spec = format!(
            "title = \"T\"\n[[source]]\nid = \"s\"\nfile = \"x.json\"\n\n[[panel]]\ntitle = \"P\"\nsource = \"s\"\n{body}"
        );
        crate::views::FROZEN_NOW.with(|c| c.set(Some(NOW)));
        let mut d = Dash::new(
            Dashboard::parse(&spec).expect("spec"),
            Palette::preset(Preset::Terminal),
            vec![],
        );
        // One kind in its box, as on a board of several.
        d.keep_box = true;
        // These read the selection and its caption.
        d.touch();
        at(&d, 0);
        d
    }

    pub fn at(d: &Dash, frame: u64) {
        let still = d.clock.get().still;
        d.clock.set(Clock {
            pinned: Some(frame),
            now: Some(NOW),
            still,
            ..Clock::default()
        });
    }

    /// New data arrives at `frame`.
    pub fn feed(d: &mut Dash, frame: u64, v: Value) {
        at(d, frame);
        d.set_fetched(
            0,
            Fetched {
                at: NOW,
                result: json!({"content": [], "structuredContent": v}),
            },
        );
    }

    pub fn draw(d: &Dash, frame: u64, w: u16, h: u16) -> Buffer {
        at(d, frame);
        let mut t = Terminal::new(TestBackend::new(w, h)).expect("backend");
        t.draw(|f| d.draw(f)).expect("draw");
        t.backend().buffer().clone()
    }

    pub fn text(b: &Buffer) -> String {
        crate::dash::print_buffer(b)
    }

    pub fn shot(d: &Dash, frame: u64, w: u16, h: u16) -> String {
        text(&draw(d, frame, w, h))
    }

    /// The cells of row `y` drawn bold, as a string (others as spaces).
    pub fn bold(b: &Buffer, y: u16) -> String {
        (0..b.area.width)
            .map(|x| {
                let c = &b[(x, y)];
                if c.modifier.contains(ratatui::style::Modifier::BOLD) {
                    c.symbol().to_string()
                } else {
                    " ".into()
                }
            })
            .collect::<String>()
            .trim()
            .to_string()
    }

    /// The row holding `needle`.
    pub fn row_of(s: &str, needle: &str) -> u16 {
        s.lines()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} not in\n{s}")) as u16
    }
}
