//! Minimal chrome (`chrome = "minimal"`, the default): at rest a board shows
//! its content only. The header, footer, panel boxes and controls show for
//! three seconds when the board opens, for five after a key, and while a
//! popup or prompt is open; then as `Reveal` says. Click: while the pane has
//! focus and for five seconds after a click or tap (the first click on a
//! hidden board only reveals it). Hover: two seconds after the mouse last
//! moved. Both: either. Everything is drawn as
//! usual and then hidden or dimmed, so no content cell moves: hidden chrome
//! leaves its cells blank, a panel keeps a dim title where its border was,
//! and trouble (failed, stale, blocked) stays in the corner.

use std::cell::{Cell, RefCell};

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    symbols::border,
    text::{Line, Span},
    widgets::Block,
};

use super::{Dash, Hit};
use crate::dash::spec::{Chrome, Reveal};

/// Frames (100 ms each) chrome stays after the mouse last moved.
pub(super) const HOVER: u64 = 20;
/// Frames it stays after a tap or a key.
pub(super) const TAP: u64 = 50;
/// Frames it shows when a board opens.
pub(super) const INTRO: u64 = 30;
/// Frames of dim at each end of a show: the fade.
const FADE: u64 = 3;

/// A border of spaces: the box's cells stay reserved but show nothing.
const BLANK: border::Set = border::Set {
    top_left: " ",
    top_right: " ",
    bottom_left: " ",
    bottom_right: " ",
    vertical_left: " ",
    vertical_right: " ",
    horizontal_top: " ",
    horizontal_bottom: " ",
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Show {
    Hidden,
    /// Fading in or out.
    Dim,
    Full,
}

#[derive(Default)]
pub struct State {
    /// The terminal reported FocusGained, and no FocusLost since.
    pub focused: bool,
    /// The frame chrome the mouse or a tap showed goes at.
    until: Option<u64>,
    /// The frame chrome last appeared, for the fade in.
    since: Cell<u64>,
    /// How much chrome the frame on screen shows (none drawn yet: `None`).
    drawn: Cell<Option<Show>>,
    /// Chrome rows of the last frame: header, footer, control rows.
    rows: RefCell<Vec<Rect>>,
    /// Each boxed panel's rect and its bare frame (dim title, trouble).
    boxes: RefCell<Vec<(usize, Rect, Block<'static>)>>,
    /// The only panel's rect: its box lines are erased once it is drawn.
    lone: Cell<Option<Rect>>,
}

impl Dash {
    /// How much chrome this frame shows.
    pub(super) fn chrome_show(&self) -> Show {
        match self.dash.chrome {
            Chrome::Always => return Show::Full,
            Chrome::None => return Show::Hidden,
            Chrome::Minimal if self.print => return Show::Hidden,
            Chrome::Minimal => {}
        }
        let tick = self.tick();
        let held = (self.chrome.focused && self.reveal != Reveal::Hover)
            || self.popup.is_some()
            || self.charts.typing.is_some()
            || self.blocks.menu.is_some();
        let timed = self.chrome.until.filter(|&u| tick.frame < u);
        if !held && timed.is_none() {
            return Show::Hidden;
        }
        if timed.is_some() {
            // Draw again when it is due to go.
            self.moving();
        }
        if tick.still {
            return Show::Full;
        }
        let fading_in = tick.frame.saturating_sub(self.chrome.since.get()) < FADE;
        let fading_out = !held && timed.is_some_and(|u| u - tick.frame <= FADE);
        if fading_in || fading_out {
            self.moving();
            Show::Dim
        } else {
            Show::Full
        }
    }

    /// Show chrome for `frames` from now (or longer, if it already shows).
    fn reveal(&mut self, frames: u64) {
        if self.dash.chrome != Chrome::Minimal {
            return;
        }
        let now = self.tick().frame;
        if self.chrome_show() == Show::Hidden {
            self.chrome.since.set(now);
        }
        self.chrome.until = Some(self.chrome.until.map_or(0, |u| u).max(now + frames));
    }

    /// FocusGained and FocusLost: focus holds chrome; losing it hides the
    /// chrome at once, the mouse's and a tap's included.
    pub fn pane_focus(&mut self, on: bool) {
        if self.reveal == Reveal::Hover {
            // Focus neither shows nor holds it: only the mouse moving does.
            self.chrome.focused = on;
            return;
        }
        if on && self.chrome_show() == Show::Hidden {
            self.chrome.since.set(self.tick().frame);
        }
        self.chrome.focused = on;
        if !on {
            self.chrome.until = None;
        }
    }

    /// A key shows chrome; the key still acts.
    pub(super) fn chrome_key(&mut self) {
        self.reveal(TAP);
    }

    /// A minimal board opens with its chrome showing, then fades it.
    pub(crate) fn chrome_intro(&mut self) {
        self.reveal(INTRO);
    }

    /// The mouse: movement shows chrome for a moment. A press while it is
    /// hidden only reveals it (true: swallow the press), the video player's
    /// tap; a press on empty space while it shows hides it.
    pub(super) fn chrome_mouse(&mut self, kind: crossterm::event::MouseEventKind, hit: Option<Hit>) -> bool {
        use crossterm::event::MouseEventKind as K;
        if self.dash.chrome != Chrome::Minimal {
            return false;
        }
        let (moves, clicks) = match self.reveal {
            Reveal::Click => (false, true),
            Reveal::Hover => (true, false),
            Reveal::Both => (true, true),
        };
        match kind {
            K::Moved | K::Drag(_) if moves => self.reveal(HOVER),
            // A click acts as it would with chrome always on.
            K::Down(_) if !clicks => {}
            // Reveal-only follows the frame on screen, not one not yet drawn.
            K::Down(_) if self.chrome.drawn.get().unwrap_or_else(|| self.chrome_show()) == Show::Hidden => {
                self.reveal(TAP);
                return true;
            }
            K::Down(_) if hit.is_none() && self.popup.is_none() => self.chrome.until = None,
            K::Down(_) => self.reveal(TAP),
            _ => {}
        }
        false
    }

    /// Start a frame's chrome bookkeeping.
    /// The board's only panel sits at `r`.
    pub(super) fn chrome_lone(&self, r: Rect) {
        self.chrome.lone.set(Some(r));
    }

    /// Erase the only panel's box: the line glyphs on its edge go, and
    /// whatever was drawn over them (its title, marks, a range toggle, the
    /// caption) stays.
    fn erase_lone_box(&self, f: &mut Frame) {
        let Some(r) = self.chrome.lone.take() else { return };
        let r = r.intersection(f.area());
        if r.is_empty() {
            return;
        }
        let buf = f.buffer_mut();
        let ring = (r.x..r.right())
            .flat_map(|x| [(x, r.y), (x, r.bottom() - 1)])
            .chain((r.y..r.bottom()).flat_map(|y| [(r.x, y), (r.right() - 1, y)]));
        for (x, y) in ring {
            let cell = &mut buf[(x, y)];
            if matches!(cell.symbol(), "╭" | "╮" | "╰" | "╯" | "─" | "│") {
                cell.set_symbol(" ");
            }
        }
    }

    pub(super) fn chrome_start(&self) {
        self.chrome.lone.set(None);
        self.chrome.rows.borrow_mut().clear();
        self.chrome.boxes.borrow_mut().clear();
    }

    /// `r` is chrome: a row of controls, the header, the footer.
    pub(super) fn chrome_row(&self, r: Rect) {
        self.chrome.rows.borrow_mut().push(r);
    }

    /// Panel `i`'s box at `r`, titled `title`, with these corner marks: at
    /// rest only a dim title and the trouble marks stay.
    pub(super) fn chrome_box(
        &self,
        i: usize,
        r: Rect,
        title: &str,
        marks: &[(String, ratatui::style::Color)],
    ) {
        if self.dash.chrome == Chrome::Always {
            return;
        }
        let pal = &self.palette;
        // A faint dot where each panel's box began, so a big board's panels
        // stay apart at rest.
        let corner = if self.lone() { BLANK } else { border::Set { top_left: "·", ..BLANK } };
        let mut bare = Block::bordered()
            .border_set(corner)
            .border_style(Style::default().fg(pal.muted).add_modifier(Modifier::DIM));
        if !title.is_empty() {
            bare = bare.title(Line::from(Span::styled(
                format!(" {title} "),
                Style::default().fg(pal.text).add_modifier(Modifier::DIM),
            )));
        }
        for (text, color) in marks.iter().filter(|(_, c)| *c == pal.bad || *c == pal.warn) {
            bare = bare.title(Line::from(Span::styled(format!(" {text} "), self.st(*color))).right_aligned());
        }
        self.chrome.boxes.borrow_mut().push((i, r, bare));
    }

    /// A board of one panel: its box would only frame the whole board, so
    /// its border is never drawn, in any chrome mode.
    pub(super) fn lone(&self) -> bool {
        #[cfg(test)]
        if self.keep_box {
            return false;
        }
        self.dash.panels.len() == 1
    }

    /// The panel the mouse is over, else the focused one: its box shows in
    /// full, the others dim.
    fn lead_panel(&self, i: usize) -> bool {
        let at = match self.hover {
            Some(
                Hit::Panel(h)
                | Hit::Item(h, _)
                | Hit::Series(h, _)
                | Hit::Column(h, _)
                | Hit::Chip(h, _)
                | Hit::Title(h)
                | Hit::Choice(h, _),
            ) => h,
            _ => self.focus,
        };
        at == i || self.shown_child(at) == Some(i)
    }

    /// After the header, body and footer: hide or dim the chrome.
    pub(super) fn draw_chrome(&self, f: &mut Frame) {
        let rows = self.chrome.rows.take();
        let boxes = self.chrome.boxes.take();
        self.chrome.drawn.set(Some(self.chrome_show()));
        self.chrome_apply(f, rows, boxes, 0);
    }

    /// How much chrome is recorded so far, for `chrome_since`.
    pub(super) fn chrome_mark(&self) -> (usize, usize, usize) {
        (self.chrome.rows.borrow().len(), self.chrome.boxes.borrow().len(), self.hits.borrow().len())
    }

    /// Hide or dim the chrome recorded since `mark` on `f` now: a page
    /// drawn off screen (cut by the wheel) gets its chrome there, in its
    /// own rows, before its part in view is copied in.
    pub(super) fn chrome_since(&self, f: &mut Frame, mark: (usize, usize, usize)) {
        let rows = self.chrome.rows.borrow_mut().split_off(mark.0);
        let boxes = self.chrome.boxes.borrow_mut().split_off(mark.1);
        self.chrome_apply(f, rows, boxes, mark.2);
    }

    /// Hits from `hits` on are in `f`'s cells: a control in a hidden row
    /// is erased, and so is its hit.
    fn chrome_apply(&self, f: &mut Frame, rows: Vec<Rect>, boxes: Vec<(usize, Rect, Block<'static>)>, hits: usize) {
        // In the frame that drew the lone panel, whichever page that was.
        self.erase_lone_box(f);
        if self.dash.chrome == Chrome::Always {
            return;
        }
        let show = self.chrome_show();
        let dim = Style::default().add_modifier(Modifier::DIM);
        let area = f.area();
        for (i, r, bare) in boxes {
            let r = r.intersection(area);
            let edges = [
                Rect::new(r.x, r.y, r.width, 1),
                Rect::new(r.x, r.bottom().saturating_sub(1), r.width, 1),
                Rect::new(r.x, r.y, 1, r.height),
                Rect::new(r.right().saturating_sub(1), r.y, 1, r.height),
            ];
            match show {
                Show::Hidden => {
                    for e in edges {
                        self.clear(f, e);
                    }
                    f.render_widget(bare, r);
                    // A control drawn into the border (a range, a tab) goes
                    // with it; the dim title and the body keep their hits.
                    let mut all = self.hits.borrow_mut();
                    let kept: Vec<_> = all
                        .drain(hits..)
                        .filter(|(h, hit)| matches!(hit, Hit::Title(_)) || !edges.iter().any(|e| h.intersection(*e) == *h))
                        .collect();
                    all.extend(kept);
                }
                Show::Full if self.lead_panel(i) => {}
                _ => edges.into_iter().for_each(|e| f.buffer_mut().set_style(e, dim)),
            }
        }
        for r in rows {
            let r = r.intersection(area);
            match show {
                Show::Hidden => {
                    self.clear(f, r);
                    let mut all = self.hits.borrow_mut();
                    let kept: Vec<_> = all.drain(hits..).filter(|(h, _)| h.intersection(r) != *h).collect();
                    all.extend(kept);
                }
                Show::Dim => f.buffer_mut().set_style(r, dim),
                Show::Full => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::motion::Clock;
    use super::super::motion::tests::NOW;
    use super::super::tests::sample;
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::{Terminal, backend::TestBackend};

    const W: u16 = 100;
    const H: u16 = 50;

    fn hover_board(frame: u64) -> Dash {
        let mut d = sample();
        d.dash.chrome = Chrome::Minimal;
        // The tests below are the both rule; click and hover have their own.
        d.reveal = Reveal::Both;
        at(&d, frame);
        d
    }

    fn revealed_by(reveal: Reveal) -> Dash {
        let mut d = hover_board(100);
        d.reveal = reveal;
        d
    }

    #[test]
    fn click_reveal_shows_on_focus_and_a_click_never_on_movement() {
        let mut d = revealed_by(Reveal::Click);
        d.mouse(ev(MouseEventKind::Moved, 10, 10));
        assert!(!shows(&d), "movement shows nothing");
        d.pane_focus(true);
        at(&d, 10_000);
        assert!(shows(&d), "focus holds it");
        d.pane_focus(false);
        assert!(!shows(&d));
        // No focus reports: a click shows it for five seconds, and only reveals.
        screen(&d);
        let before = d.focus;
        assert_eq!(d.mouse(ev(MouseEventKind::Down(MouseButton::Left), 5, 30)), None);
        assert_eq!(d.focus, before, "the first click only reveals");
        at(&d, 10_000 + TAP - 1);
        assert!(shows(&d));
        at(&d, 10_000 + TAP);
        assert!(!shows(&d));
    }

    #[test]
    fn hover_reveal_follows_the_mouse_and_ignores_focus_and_clicks() {
        let mut d = revealed_by(Reveal::Hover);
        d.pane_focus(true);
        at(&d, 10_000);
        assert!(!shows(&d), "focus shows nothing");
        screen(&d);
        let (x, y) = (5, 25);
        let Some(Hit::Panel(p) | Hit::Item(p, _) | Hit::Title(p)) = d.hit_at(x, y) else { panic!() };
        d.mouse(ev(MouseEventKind::Down(MouseButton::Left), x, y));
        assert_eq!(d.focus, p, "a click acts at once");
        assert!(!shows(&d), "and shows nothing");
        d.mouse(ev(MouseEventKind::Moved, 10, 10));
        at(&d, 10_000 + HOVER - 1);
        assert!(shows(&d) || d.chrome_show() == Show::Dim);
        at(&d, 10_000 + HOVER);
        assert!(!shows(&d), "two seconds after the last movement");
        // Keys show it in every mode.
        d.key(KeyEvent::from(KeyCode::Char('j')));
        at(&d, 10_000 + HOVER + FADE);
        assert!(shows(&d));
    }

    #[test]
    fn a_minimal_board_opens_with_its_chrome_then_fades_it() {
        for reveal in [Reveal::Click, Reveal::Hover, Reveal::Both] {
            let mut d = revealed_by(reveal);
            d.chrome_intro();
            at(&d, 100 + FADE);
            assert!(shows(&d), "{reveal:?}");
            at(&d, 100 + INTRO);
            assert!(!shows(&d), "{reveal:?}");
        }
        // A board with chrome always has nothing to introduce.
        let mut d = sample();
        d.chrome_intro();
        assert_eq!(d.chrome.until, None);
    }

    fn at(d: &Dash, frame: u64) {
        d.clock.set(Clock { pinned: Some(frame), now: Some(NOW), ..Default::default() });
    }

    fn screen(d: &Dash) -> Vec<String> {
        let mut t = Terminal::new(TestBackend::new(W, H)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let b = t.backend().buffer();
        (0..H)
            .map(|y| (0..W).map(|x| b[(x, y)].symbol().to_string()).collect::<String>())
            .collect()
    }

    fn ev(kind: MouseEventKind, x: u16, y: u16) -> MouseEvent {
        MouseEvent { kind, column: x, row: y, modifiers: KeyModifiers::NONE }
    }

    /// Chrome is on screen: the footer's help hint shows.
    fn shows(d: &Dash) -> bool {
        screen(d).iter().any(|l| l.contains("? help"))
    }

    /// The cells where the box draws are blank or the same, and every
    /// other cell is the same, chrome or not.
    #[test]
    fn hidden_at_rest_and_content_never_moves() {
        let d = hover_board(100);
        let rest = screen(&d);
        assert!(!shows(&d), "{}", rest.join("\n"));
        assert!(!rest.iter().any(|l| l.contains('╭') || l.contains('╰')), "no boxes at rest\n{}", rest.join("\n"));
        assert!(rest[0].trim().is_empty(), "no header at rest: {}", rest[0]);
        let mut full = sample();
        at(&full, 100);
        full.dash.chrome = Chrome::Always;
        let shown = screen(&full);
        for (y, (a, b)) in rest.iter().zip(&shown).enumerate() {
            for (x, (ca, cb)) in a.chars().zip(b.chars()).enumerate() {
                // A rest cell is blank, or the same as with chrome (a
                // panel title, the content), never a moved value.
                assert!(ca == ' ' || ca == cb || (ca == '·' && cb == '╭'), "({x},{y}) {ca:?} at rest, {cb:?} shown\n{}\n---\n{}", rest.join("\n"), shown.join("\n"));
            }
        }
    }

    #[test]
    fn a_panel_keeps_its_title_at_rest() {
        let d = hover_board(100);
        let title = d.dash.panels[0].title.clone();
        assert!(screen(&d).iter().any(|l| l.contains(&title)));
    }

    #[test]
    fn mouse_movement_shows_it_and_two_seconds_hide_it() {
        let mut d = hover_board(100);
        d.mouse(ev(MouseEventKind::Moved, 10, 10));
        assert_eq!(d.chrome_show(), Show::Dim, "fades in");
        at(&d, 100 + FADE);
        assert!(shows(&d));
        assert!(screen(&d).iter().any(|l| l.contains('╭')), "boxes show");
        at(&d, 100 + HOVER - 1);
        assert_eq!(d.chrome_show(), Show::Dim, "fades out");
        at(&d, 100 + HOVER);
        assert!(!shows(&d));
    }

    #[test]
    fn focus_holds_it_and_losing_focus_hides_it_at_once() {
        let mut d = hover_board(100);
        d.pane_focus(true);
        at(&d, 10_000);
        assert!(shows(&d));
        d.mouse(ev(MouseEventKind::Moved, 10, 10));
        d.pane_focus(false);
        assert!(!shows(&d));
    }

    #[test]
    fn a_popup_holds_it() {
        let mut d = hover_board(100);
        d.key(KeyEvent::from(KeyCode::Char('?')));
        assert!(matches!(d.popup, Some(super::super::Popup::Help { .. })));
        at(&d, 10_000);
        assert_eq!(d.chrome_show(), Show::Full);
    }

    #[test]
    fn a_tap_reveals_without_acting_and_the_next_tap_acts() {
        let mut d = hover_board(100);
        screen(&d);
        let (x, y) = (5, 25);
        let hit = d.hit_at(x, y);
        let Some(Hit::Panel(p) | Hit::Item(p, _) | Hit::Title(p)) = hit else { panic!("{hit:?}") };
        assert_ne!(d.focus, p, "pick a cell outside the focused panel");
        let before = d.focus;
        assert_eq!(d.mouse(ev(MouseEventKind::Down(MouseButton::Left), x, y)), None);
        d.mouse(ev(MouseEventKind::Up(MouseButton::Left), x, y));
        assert_eq!(d.focus, before, "the first tap only reveals");
        at(&d, 100 + FADE);
        assert!(shows(&d));
        d.mouse(ev(MouseEventKind::Down(MouseButton::Left), x, y));
        assert_eq!(d.focus, p, "the second tap acts");
        // Tap chrome lasts five seconds from the last tap.
        at(&d, 100 + TAP - 1);
        assert!(shows(&d));
        at(&d, 100 + FADE + TAP);
        assert!(!shows(&d));
    }

    #[test]
    fn a_tap_on_empty_space_hides_it() {
        let mut d = hover_board(100);
        d.mouse(ev(MouseEventKind::Moved, 10, 10));
        at(&d, 105);
        screen(&d);
        let empty = (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).find(|&(x, y)| d.hit_at(x, y).is_none());
        let (x, y) = empty.expect("an empty cell");
        d.mouse(ev(MouseEventKind::Down(MouseButton::Left), x, y));
        assert_eq!(d.chrome_show(), Show::Hidden);
    }

    #[test]
    fn a_key_shows_it_and_still_acts() {
        let mut d = hover_board(100);
        let before = d.focus;
        d.key(KeyEvent::from(KeyCode::Tab));
        assert_ne!(d.focus, before);
        at(&d, 110);
        assert!(shows(&d));
    }

    #[test]
    fn none_never_shows_it_and_help_still_opens() {
        let mut d = hover_board(100);
        d.dash.chrome = Chrome::None;
        d.mouse(ev(MouseEventKind::Moved, 10, 10));
        d.pane_focus(true);
        at(&d, 110);
        assert_eq!(d.chrome_show(), Show::Hidden);
        d.key(KeyEvent::from(KeyCode::Char('?')));
        assert!(matches!(d.popup, Some(super::super::Popup::Help { .. })));
    }

    #[test]
    fn reduced_motion_shows_and_hides_without_a_fade() {
        let mut d = hover_board(100);
        d.hold_still();
        d.mouse(ev(MouseEventKind::Moved, 10, 10));
        assert_eq!(d.chrome_show(), Show::Full);
        let mut c = d.clock.get();
        c.pinned = Some(100 + HOVER - 1);
        d.clock.set(c);
        assert_eq!(d.chrome_show(), Show::Full);
    }

    #[test]
    fn print_draws_the_board_at_rest() {
        let mut d = hover_board(100);
        d.print = true;
        d.pane_focus(true);
        assert_eq!(d.chrome_show(), Show::Hidden);
    }

    #[test]
    fn trouble_stays_at_rest() {
        let mut d = hover_board(100);
        let s = d.dash.panels.iter().find_map(|p| p.source).expect("a source");
        d.set_failed(s, "boom".into());
        at(&d, 100);
        let rest = screen(&d).join("\n");
        assert!(rest.contains("✕ failed"), "{rest}");
    }
}
