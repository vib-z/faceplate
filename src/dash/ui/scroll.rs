//! The wheel and the trackpad: one gesture, one target, one step rule.
//!
//! The loop drains every queued event before it draws (`drain`), so a
//! swipe's dozens of ticks make one frame. Ticks are summed per gesture and
//! turned into rows by `step`, the one rule every scroller uses: a notch is
//! 1 row in a short view and 3 in a long one, a fast run accelerates gently,
//! and one frame never moves more than a third of the view.
//!
//! A gesture latches to its first target, the innermost thing under the
//! pointer that can still move that way (else the board), and to its first
//! axis, until the wheel rests for `LATCH`, a key is pressed or the pane
//! loses focus. Content moving under a still pointer never changes what
//! scrolls, and the end of a panel never spills into the board: the next
//! gesture goes there. Whatever scrolled shows a one-cell bar (ratatui's
//! `Scrollbar`) that dims and goes about a second later.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyEventKind, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Scrollbar, ScrollbarOrientation, ScrollbarState},
};

use super::{Dash, Effect, Hit, Popup};
use crate::dash::spec::Kind;

/// A gesture ends when the wheel has been still this long.
pub const LATCH: Duration = Duration::from_millis(150);
/// A view this many rows or taller moves 3 rows a notch; a shorter one, 1.
const LONG: usize = 10;
/// The most events one batch takes, so a flood still draws now and then.
const MOST: usize = 512;
/// Frames (100 ms each) the bar shows after the last scroll, and of those
/// the last ones it is dim.
const SHOWN: u64 = 10;
const DIM: u64 = 4;

/// Rows to move for `notches` wheel ticks (signed) in a view of `view` rows.
pub fn step(notches: i64, view: usize) -> i64 {
    let base: u64 = if view >= LONG { 3 } else { 1 };
    let k = notches.unsigned_abs();
    // Linear for a notch or two, a little more for a fast run.
    let rows = base * k + base * k * k / 16;
    let cap = (view as u64 / 3).max(base);
    notches.signum() * rows.min(cap) as i64
}

/// `first` and every event already queued behind it.
pub fn drain(first: Event) -> io::Result<Vec<Event>> {
    let mut all = vec![first];
    while all.len() < MOST && event::poll(Duration::ZERO)? {
        all.push(event::read()?);
    }
    Ok(all)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Rows,
    Cols,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Popup,
    Panel(usize),
    Board,
}

/// Where a run of ticks goes: the latched target, or what is under the
/// pointer at the gesture's first tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Held(Target),
    At(u16, u16),
}

struct Ticks {
    pick: Pick,
    axis: Axis,
    notches: i64,
    at: Instant,
}

#[derive(Default)]
pub struct Wheel {
    latch: Option<(Target, Axis, Instant)>,
    pending: Vec<Ticks>,
    /// What scrolled last and on which frame: its bar shows for a second.
    last: Cell<Option<(Target, Axis, u64)>>,
    /// The board as last drawn: where its rows are, and how many in all.
    pub(super) board: Cell<(Rect, usize)>,
    /// The open popup as last drawn: its rows, top row and view.
    pub(super) popup: Cell<(usize, usize, usize)>,
    /// A text panel's wrapped lines, as last drawn.
    pub(super) lines: RefCell<HashMap<usize, usize>>,
    /// A table's columns skipped from the left (the wheel sideways).
    pan: HashMap<usize, usize>,
    /// A table's columns as last drawn: how many could show, how many did.
    pub(super) cols: RefCell<HashMap<usize, (usize, usize)>>,
}

impl Wheel {
    pub(super) fn pan(&self, i: usize) -> usize {
        self.pan.get(&i).copied().unwrap_or(0)
    }
}

/// A wheel event's axis and direction; Shift turns the wheel sideways.
fn ticks(m: &MouseEvent) -> Option<(Axis, i64)> {
    let (axis, n) = match m.kind {
        MouseEventKind::ScrollDown => (Axis::Rows, 1),
        MouseEventKind::ScrollUp => (Axis::Rows, -1),
        MouseEventKind::ScrollRight => (Axis::Cols, 1),
        MouseEventKind::ScrollLeft => (Axis::Cols, -1),
        _ => return None,
    };
    Some((if m.modifiers.contains(KeyModifiers::SHIFT) { Axis::Cols } else { axis }, n))
}

impl Dash {
    /// One drained batch of input, collecting its effects: see `batch_with`.
    /// Returns the effects, and whether any of it was input for the stale
    /// check (wheel ticks and pointer moves are not).
    #[cfg(test)]
    pub fn batch(&mut self, events: &[Event]) -> (Vec<Effect>, bool) {
        self.batch_at(events, Instant::now())
    }

    #[cfg(test)]
    pub(super) fn batch_at(&mut self, events: &[Event], now: Instant) -> (Vec<Effect>, bool) {
        let mut effects = vec![];
        let input = self.batch_with(events, now, &mut |_, e| {
            effects.push(e);
            true
        });
        (effects, input)
    }

    /// One drained batch of input, strictly in order. Every event in it was
    /// read while one frame was on screen, and its presses and wheel ticks
    /// are resolved against that frame's hits. Once an event may have
    /// changed what is drawn under the pointer (a key, a press, a wheel
    /// run that moved something), later presses and wheel ticks in the
    /// batch are dropped, never remapped to a frame nobody saw; keys still
    /// run. Each effect goes to `apply` before the next event is handled
    /// (false: stop). A run of consecutive wheel ticks is summed; pointer
    /// moves are only hover, so the last one is applied, after the rest,
    /// unless focus went after it. The batch never draws: the loop draws
    /// once, after it. Returns whether any of it was input.
    pub fn batch_with(&mut self, events: &[Event], now: Instant, apply: &mut dyn FnMut(&mut Dash, Effect) -> bool) -> bool {
        let mut input = false;
        let mut moved: Option<MouseEvent> = None;
        // An earlier event may have changed the frame the presses aim at.
        let mut stale = false;
        for ev in events {
            let mouse = match ev {
                Event::Mouse(m) => Some(*m),
                _ => None,
            };
            let tick = mouse.is_some_and(|m| ticks(&m).is_some());
            if !tick && !self.wheel.pending.is_empty() {
                stale |= self.wheel_flush();
            }
            let open = self.popup.is_some();
            let effect = match ev {
                _ if tick => {
                    if !stale {
                        self.wheel_tick(mouse.expect("a tick is a mouse event"), now);
                    }
                    None
                }
                Event::Mouse(m) if m.kind == MouseEventKind::Moved => {
                    moved = Some(*m);
                    None
                }
                Event::Key(k) => {
                    input = true;
                    if k.kind == KeyEventKind::Press {
                        self.wheel.latch = None;
                        // Only a key that changed what the hits mean makes
                        // them stale: an unbound one keeps the click after it.
                        // A popup's own hits stand while it is the same popup,
                        // unchanged; opening, closing or changing one ends them.
                        let before = self.view_sig();
                        let popup = self.popup.clone();
                        let effect = self.key(*k);
                        stale |= self.popup != popup || self.view_sig() != before;
                        effect
                    } else {
                        None
                    }
                }
                Event::Mouse(m) => {
                    input = true;
                    if stale {
                        None
                    } else {
                        stale = matches!(m.kind, MouseEventKind::Down(_));
                        self.mouse(*m)
                    }
                }
                Event::FocusGained => {
                    input = true;
                    self.pane_focus(true);
                    None
                }
                Event::FocusLost => {
                    self.wheel.latch = None;
                    moved = None;
                    self.pointer = None;
                    self.pane_focus(false);
                    None
                }
                _ => None,
            };
            let go = effect.is_none_or(|e| apply(self, e));
            // A popup opening or closing ends the gesture behind or in it.
            if self.popup.is_some() != open {
                self.wheel.latch = None;
            }
            if !go {
                return input;
            }
        }
        if !self.wheel.pending.is_empty() {
            self.wheel_flush();
        }
        if let Some(m) = moved {
            self.mouse(m);
        }
        input
    }

    /// What the frame's hits mean, in a number: the popup's kind, zoom,
    /// focus, page, scroll offsets, selection, sort, filter, row order,
    /// table controls, open menus and whether chrome shows. Equal before and after a key: its hits stand.
    fn view_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.popup.as_ref().map(std::mem::discriminant).hash(&mut h);
        (self.zoom, self.focus, self.page.get(), self.tab.get(), self.chrome_show()).hash(&mut h);
        for ps in &self.panels {
            (ps.offset, ps.selected, ps.unpicked, ps.rev).hash(&mut h);
        }
        let mut pan: Vec<_> = self.wheel.pan.iter().collect();
        pan.sort();
        pan.hash(&mut h);
        let mut arrange: Vec<_> = self.charts.arrange.iter().map(|(i, a)| (*i, a.sort, &a.filter)).collect();
        arrange.sort();
        arrange.hash(&mut h);
        self.charts.typing.hash(&mut h);
        // Table controls with hits: the facet, hidden columns, the column
        // checklist and folded groups.
        let mut tables: Vec<_> = self
            .charts
            .arrange
            .iter()
            .map(|(i, a)| (*i, a.facet.as_ref().map(|(c, v)| (*c, v.to_string())), &a.hidden, a.checklist, &a.folded))
            .collect();
        tables.sort();
        tables.hash(&mut h);
        // Menus drawn over the board: the filter options and the drawer.
        self.blocks.menus_sig().hash(&mut h);
        h.finish()
    }

    /// One wheel tick, queued for `wheel_flush`.
    pub(super) fn wheel_tick(&mut self, m: MouseEvent, now: Instant) {
        let Some((axis, n)) = ticks(&m) else { return };
        // A held target never bypasses the popup: a gesture on the board
        // ends when one opens, and one in a popup when it closes.
        let popup = self.popup.is_some();
        let w = &mut self.wheel;
        let live = w.latch.filter(|l| now.saturating_duration_since(l.2) < LATCH && (l.0 == Target::Popup) == popup);
        let pick = match live {
            // A gesture keeps the axis it began on: a trackpad's drift
            // sideways never pans a table under a vertical swipe.
            Some((_, a, _)) if a != axis => {
                w.latch = live.map(|(t, a, _)| (t, a, now));
                return;
            }
            Some((t, _, _)) => Pick::Held(t),
            None => match w.pending.iter().find(|p| matches!(p.pick, Pick::At(..))) {
                Some(p) if p.axis != axis => return,
                Some(p) => p.pick,
                None => Pick::At(m.column, m.row),
            },
        };
        if live.is_some() {
            w.latch = live.map(|(t, a, _)| (t, a, now));
        }
        match w.pending.iter_mut().find(|p| p.pick == pick && p.axis == axis) {
            Some(p) => {
                p.notches += n;
                p.at = now;
            }
            None => w.pending.push(Ticks { pick, axis, notches: n, at: now }),
        }
    }

    /// Apply the queued ticks, each run once, and latch the gesture.
    /// Returns whether anything moved.
    pub(super) fn wheel_flush(&mut self) -> bool {
        let before = self.wheel.last.get();
        self.wheel.last.set(None);
        for t in std::mem::take(&mut self.wheel.pending) {
            let target = match t.pick {
                Pick::Held(target) => {
                    self.wheel_move(target, t.axis, t.notches);
                    target
                }
                Pick::At(x, y) => self.wheel_pick(x, y, t.axis, t.notches),
            };
            self.wheel.latch = Some((target, t.axis, t.at));
        }
        let moved = self.wheel.last.get().is_some();
        if !moved {
            self.wheel.last.set(before);
        }
        moved
    }

    /// A new gesture: the innermost thing under the pointer that can move
    /// this way, else the board.
    fn wheel_pick(&mut self, x: u16, y: u16, axis: Axis, n: i64) -> Target {
        if self.popup.is_some() {
            self.wheel_move(Target::Popup, axis, n);
            return Target::Popup;
        }
        let panel = self.wheel_panel(self.hit_at(x, y), axis);
        if let Some(i) = panel
            && self.wheel_move(Target::Panel(i), axis, n)
        {
            return Target::Panel(i);
        }
        if self.wheel_move(Target::Board, axis, n) {
            return Target::Board;
        }
        panel.map_or(Target::Board, Target::Panel)
    }

    /// The panel a hit scrolls on `axis`, if any.
    fn wheel_panel(&self, hit: Option<Hit>, axis: Axis) -> Option<usize> {
        let kind = |i: usize| self.dash.panels[i].kind;
        match (hit?, axis) {
            (Hit::Panel(i) | Hit::Item(i, _) | Hit::Column(i, _) | Hit::Title(i), Axis::Cols) => {
                self.wheel.cols.borrow().contains_key(&i).then_some(i)
            }
            (Hit::Panel(i) | Hit::Item(i, _) | Hit::Title(i), _) if crate::dash::motion2::wheels(kind(i)) => Some(i),
            (Hit::Panel(i) | Hit::Item(i, _) | Hit::Column(i, _) | Hit::Title(i), _)
                if matches!(kind(i), Kind::Bar | Kind::Pie | Kind::Table | Kind::List | Kind::Text | Kind::Typewriter | Kind::A2ui)
                    || super::motion::scrolls(kind(i))
                    || super::cards::scrolls(kind(i))
                    || kind(i).is_collab() =>
            {
                Some(i)
            }
            (Hit::Panel(i) | Hit::Item(i, _) | Hit::Series(i, _), _) if super::charts::scrolls(kind(i)) => Some(i),
            _ => None,
        }
    }

    /// Move `target` by `n` notches; false when it was already at its end.
    fn wheel_move(&mut self, target: Target, axis: Axis, n: i64) -> bool {
        let moved = match (target, axis) {
            (Target::Popup, Axis::Rows) => self.popup_wheel(n),
            (Target::Panel(i), Axis::Rows) if crate::dash::motion2::wheels(self.dash.panels[i].kind) => {
                self.motion2_wheel(i, step(n, 1));
                true
            }
            (Target::Panel(i), Axis::Rows) => {
                let view = self.extent_of(i).map_or(self.view(i), |e| e.2);
                self.scroll(i, step(n, view))
            }
            (Target::Panel(i), Axis::Cols) => {
                let Some((all, shown)) = self.wheel.cols.borrow().get(&i).copied() else { return false };
                let at = self.wheel.pan(i);
                let to = (at as i64 + step(n, 1)).clamp(0, all.saturating_sub(shown) as i64) as usize;
                self.wheel.pan.insert(i, to);
                to != at
            }
            (Target::Board, Axis::Rows) => {
                let (r, total) = self.wheel.board.get();
                let max = total.saturating_sub(r.height as usize) as i64;
                let at = self.page.get();
                let to = (at as i64 + step(n, r.height as usize)).clamp(0, max) as usize;
                self.page.set(to);
                to != at
            }
            _ => false,
        };
        if moved {
            self.wheel.last.set(Some((target, axis, self.tick().frame)));
        }
        moved
    }

    fn popup_wheel(&mut self, n: i64) -> bool {
        let (rows, _, view) = self.wheel.popup.get();
        let (scroll, max, view) = match &mut self.popup {
            Some(Popup::Detail { scroll, lines, .. } | Popup::Result { scroll, lines, .. }) => {
                // As drawn, else every line but the last off the top.
                let max = if rows > 0 { rows.saturating_sub(view) } else { lines.len().saturating_sub(1) };
                (scroll, max, view)
            }
            Some(Popup::Reader { scroll, .. } | Popup::Help { scroll }) => (scroll.get_mut(), rows.saturating_sub(view), view),
            Some(Popup::Confirm { scroll, review, .. } | Popup::ReadOnly { scroll, review, .. }) => {
                let r = review.get();
                (scroll, r.rows.saturating_sub(r.page), r.page)
            }
            _ => return false,
        };
        let at = (*scroll).min(max);
        *scroll = (at as i64 + step(n, view)).clamp(0, max as i64) as usize;
        *scroll != at
    }

    /// A panel's rows: (all, top, view), when it scrolls by rows.
    fn extent_of(&self, i: usize) -> Option<(usize, usize, usize)> {
        let kind = self.dash.panels[i].kind;
        if kind.is_collab() {
            return Some(self.collab_extent(i));
        }
        if crate::dash::motion2::wheels(kind) {
            return None;
        }
        let ps = &self.panels[i];
        Some(match kind {
            Kind::Text | Kind::Typewriter | Kind::A2ui => (*self.wheel.lines.borrow().get(&i)?, ps.offset, self.view(i)),
            _ => (self.len(i), ps.offset, self.view(i)),
        })
    }

    /// The bar on whatever scrolled last, for about a second: a popup's
    /// when `popup`, else the board's or a panel's.
    pub(super) fn draw_scrollbar(&self, f: &mut Frame, popup: bool) -> bool {
        let Some((target, axis, at)) = self.wheel.last.get() else {
            return false;
        };
        if (target == Target::Popup) != popup {
            return false;
        }
        let tick = self.tick();
        let age = tick.frame.saturating_sub(at);
        if age >= SHOWN || self.print {
            return false;
        }
        self.moving();
        let rect_of = |h: Hit| self.hits.borrow().iter().rev().find(|(_, x)| *x == h).map(|(r, _)| *r);
        let inset = |r: Rect| Rect::new(r.right().saturating_sub(1), r.y + 1, 1, r.height.saturating_sub(2));
        let (bar, (all, top, view), orientation) = match (target, axis) {
            (Target::Board, _) => {
                let (r, total) = self.wheel.board.get();
                let bar = Rect::new(r.right().saturating_sub(1), r.y, 1, r.height);
                (bar, (total, self.page.get(), r.height as usize), ScrollbarOrientation::VerticalRight)
            }
            (Target::Popup, _) => {
                // Inside the border, in the column the body leaves free.
                let Some(r) = rect_of(Hit::Popup) else {
                    return false;
                };
                let bar = Rect::new(r.right().saturating_sub(2), r.y + 1, 1, r.height.saturating_sub(2));
                (bar, self.wheel.popup.get(), ScrollbarOrientation::VerticalRight)
            }
            (Target::Panel(i), Axis::Rows) => {
                let (Some(r), Some(e)) = (rect_of(Hit::Panel(i)), self.extent_of(i)) else {
                    return false;
                };
                (inset(r), e, ScrollbarOrientation::VerticalRight)
            }
            (Target::Panel(i), Axis::Cols) => {
                let (Some(r), Some((all, shown))) = (
                    rect_of(Hit::Panel(i)),
                    self.wheel.cols.borrow().get(&i).copied(),
                ) else {
                    return false;
                };
                let bar = Rect::new(r.x + 1, r.bottom().saturating_sub(1), r.width.saturating_sub(2), 1);
                (bar, (all, self.wheel.pan(i), shown), ScrollbarOrientation::HorizontalBottom)
            }
        };
        let bar = bar.intersection(f.area());
        if all <= view || bar.is_empty() {
            return false;
        }
        // The terminal's own colour, dimmed as it goes: chrome, never data.
        let mut thumb = Style::default();
        if !tick.still && age + DIM >= SHOWN {
            thumb = thumb.add_modifier(Modifier::DIM);
        }
        let horizontal = orientation == ScrollbarOrientation::HorizontalBottom;
        let widget = Scrollbar::new(orientation)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(None)
            .thumb_symbol(if horizontal { "━" } else { "┃" })
            .thumb_style(thumb);
        let mut state = ScrollbarState::new(all.saturating_sub(view)).position(top).viewport_content_length(view);
        f.render_stateful_widget(widget, bar, &mut state);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notch_is_one_row_short_three_long_and_a_run_is_capped() {
        assert_eq!(step(1, 6), 1);
        assert_eq!(step(-1, 6), -1);
        assert_eq!(step(1, 30), 3);
        assert_eq!(step(-1, 30), -3);
        // Gentle: four notches move a little more than four times one.
        assert_eq!(step(4, 60), 15);
        // Never more than a third of the view in one frame.
        assert_eq!(step(30, 30), 10);
        assert_eq!(step(-30, 60), -20);
        assert_eq!(step(30, 6), 2);
        // A notch always moves at least its base, even in a tiny view.
        assert_eq!(step(5, 1), 1);
        assert_eq!(step(0, 30), 0);
    }
}

/// The wheel on a real board: a long table over forty full-width charts,
/// screens of them, so the layout splits it into pages.
#[cfg(test)]
mod board_tests {
    use super::*;
    use crate::dash::ui::blocks::tests::fed;
    use crate::dash::ui::body::tests::screen;
    use crate::dash::ui::motion::Clock;
    use crossterm::event::{KeyCode, KeyEvent};
    use crate::dash::spec::Chrome;
    use crossterm::event::MouseButton;
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;

    fn key(c: char) -> Event {
        Event::Key(KeyEvent::from(KeyCode::Char(c)))
    }

    fn click(at: (u16, u16)) -> Event {
        ticks(MouseEventKind::Down(MouseButton::Left), at, 1)[0].clone()
    }

    const W: u16 = 80;
    const H: u16 = 24;

    fn long() -> Dash {
        let mut panels = String::from(
            "[[panel]]\ntitle = \"Runs\"\nsource = \"s\"\nkind = \"table\"\nsize = \"full\"\n\
             columns = [{ path = \"runs[].id\", title = \"Id\" }, { path = \"runs[].name\", title = \"Name\" }]\n",
        );
        for k in 1..=10 {
            panels += &format!(
                "[[panel]]\ntitle = \"Chart {k:02}\"\nsource = \"s\"\nkind = \"column_chart\"\nlabel = \"rows[].k\"\nvalue = \"rows[].v\"\nsize = \"full\"\n"
            );
        }
        let names = |ks: std::ops::RangeInclusive<usize>| ks.map(|k| format!("\"Chart {k:02}\"")).collect::<Vec<_>>().join(", ");
        panels += &format!(
            "[[page]]\ntitle = \"Runs\"\npanels = [\"Runs\", {}]\n[[page]]\ntitle = \"More\"\npanels = [{}]\n[[page]]\ntitle = \"Last\"\npanels = [{}]\n",
            names(1..=2),
            names(3..=6),
            names(7..=10)
        );
        let runs: Vec<_> = (0..40).map(|n| json!({"id": n, "name": format!("run {n}")})).collect();
        let d = fed(&panels, json!({"rows": [{"k": "a", "v": 3}, {"k": "b", "v": 5}], "runs": runs}), 100);
        d.hold_still();
        screen(&d, W, H);
        d
    }

    /// A cell of panel `i` in the last frame, `k` of the way down its cells.
    fn on(d: &Dash, i: usize, k: f64) -> (u16, u16) {
        let cells: Vec<(u16, u16)> = (0..H)
            .flat_map(|y| (0..W).map(move |x| (x, y)))
            .filter(|&(x, y)| matches!(d.hit_at(x, y), Some(Hit::Panel(p) | Hit::Item(p, _) | Hit::Title(p)) if p == i))
            .collect();
        assert!(!cells.is_empty(), "panel {i} is not on screen");
        cells[((cells.len() - 1) as f64 * k) as usize]
    }

    fn ticks(kind: MouseEventKind, (x, y): (u16, u16), n: usize) -> Vec<Event> {
        let m = MouseEvent { kind, column: x, row: y, modifiers: KeyModifiers::NONE };
        vec![Event::Mouse(m); n]
    }

    fn down(at: (u16, u16), n: usize) -> Vec<Event> {
        ticks(MouseEventKind::ScrollDown, at, n)
    }

    fn view(d: &Dash) -> usize {
        d.wheel.board.get().0.height as usize
    }

    #[test]
    fn thirty_queued_ticks_make_one_draw_and_one_step() {
        let mut d = long();
        let t0 = Instant::now();
        let chart = on(&d, 2, 0.5);
        let mut term = Terminal::with_options(
            ratatui::backend::CrosstermBackend::new(Vec::<u8>::new()),
            ratatui::TerminalOptions { viewport: ratatui::Viewport::Fixed(Rect::new(0, 0, W, H)) },
        )
        .unwrap();
        let mut frames = super::super::Frames::default();
        frames.draw(&mut term, &d).unwrap();
        let drawn = frames.drawn;
        // The loop: one drained batch, then one draw.
        frames.touch();
        let (effects, input) = d.batch_at(&down(chart, 30), t0);
        frames.draw(&mut term, &d).unwrap();
        assert_eq!(frames.drawn, drawn + 1, "one draw for the batch");
        assert!(effects.is_empty() && !input);
        assert_eq!(d.page.get() as i64, step(30, view(&d)), "the sum, stepped once");
        assert_eq!(d.page.get(), view(&d) / 3, "a fast run moves a third of the view");
    }

    #[test]
    fn the_board_moves_by_rows_and_nothing_reflows() {
        let mut d = long();
        let before = screen(&d, W, H);
        let chart = on(&d, 2, 0.5);
        d.batch_at(&down(chart, 1), Instant::now());
        assert_eq!(d.page.get(), 3, "a notch on a long board is three rows");
        let after = screen(&d, W, H);
        // Every body row moved up three, the panel cut at the top included;
        // the last column holds the scrollbar.
        let cut = |s: &str| s.lines().map(|l| l.chars().take(W as usize - 1).collect::<String>()).collect::<Vec<_>>();
        let (b, a) = (cut(&before), cut(&after));
        let body = 2..(H as usize - 1 - 3);
        for y in body {
            assert_eq!(a[y].trim_end(), b[y + 3].trim_end(), "row {y}:\n{before}\n---\n{after}");
        }
        assert!(after.lines().nth(1).unwrap().starts_with(" 1 Runs"), "the tab row stays:\n{after}");
    }

    #[test]
    fn the_tab_row_follows_the_page_in_view_and_digits_still_jump() {
        let mut d = long();
        let pages = d.tabs().len();
        assert!(pages >= 2, "{pages} pages");
        let chart = on(&d, 2, 0.5);
        let mut t = Instant::now();
        // Gesture after gesture until the second page is mostly in view.
        while d.tab.get() == 0 {
            d.batch_at(&down(chart, 1), t);
            screen(&d, W, H);
            t += Duration::from_millis(40);
        }
        assert_eq!(d.tab.get(), 1);
        let s = screen(&d, W, H);
        assert!(s.lines().nth(1).unwrap().contains(&d.tabs()[1].name), "{s}");
        assert_eq!(d.focus, 0, "the wheel leaves the focus where it was");
        d.key(KeyEvent::from(KeyCode::Char('1')));
        screen(&d, W, H);
        assert_eq!((d.tab.get(), d.page.get()), (0, 0), "a digit brings its page to the top");
    }

    #[test]
    fn a_swipe_stays_on_the_table_it_started_on() {
        let mut d = long();
        let t0 = Instant::now();
        let at = on(&d, 0, 0.9);
        d.batch_at(&down(at, 1), t0);
        assert_eq!((d.panels[0].offset, d.page.get()), (1, 0), "the table scrolls, not the board");
        // The board moves under the still pointer: a chart is there now.
        d.page.set(12);
        screen(&d, W, H);
        assert_ne!(d.hit_at(at.0, at.1), Some(Hit::Panel(0)));
        d.batch_at(&down(at, 2), t0 + Duration::from_millis(100));
        assert_eq!((d.panels[0].offset, d.page.get()), (3, 12), "the gesture keeps its table");
        // Still for longer than the latch: a new gesture, under the pointer now.
        d.batch_at(&down(at, 1), t0 + Duration::from_millis(100) + LATCH);
        assert_eq!((d.panels[0].offset, d.page.get()), (3, 15));
    }

    #[test]
    fn the_end_of_a_panel_does_not_spill_into_the_board() {
        let mut d = long();
        let t0 = Instant::now();
        let at = on(&d, 0, 0.9);
        let max = d.len(0) - d.view(0);
        d.panels[0].offset = max - 1;
        d.batch_at(&down(at, 1), t0);
        assert_eq!(d.panels[0].offset, max);
        for k in 1..5 {
            d.batch_at(&down(at, 1), t0 + Duration::from_millis(40 * k));
        }
        assert_eq!(d.page.get(), 0, "the rest of the swipe stops at the table's end");
        // A new gesture at the end goes to the board.
        d.batch_at(&down(at, 1), t0 + Duration::from_millis(160) + LATCH);
        assert_eq!((d.panels[0].offset, d.page.get()), (max, 3));
        let up = ticks(MouseEventKind::ScrollUp, at, 1);
        let t1 = t0 + Duration::from_millis(170) + LATCH;
        d.batch_at(&[Event::Key(KeyEvent::from(KeyCode::Char('?')))], t1);
        d.key(KeyEvent::from(KeyCode::Esc));
        d.batch_at(&up, t1);
        // Within the latch the board would have moved; the key ended the
        // gesture, so the table under the pointer takes the tick.
        assert_eq!((d.panels[0].offset, d.page.get()), (max - 1, 3), "a key ends a gesture");
    }

    #[test]
    fn a_fast_run_on_a_table_is_capped_at_a_third_of_its_view() {
        let mut d = long();
        let at = on(&d, 0, 0.5);
        let view = d.view(0);
        d.batch_at(&down(at, 30), Instant::now());
        assert_eq!(d.panels[0].offset as i64, step(30, view));
        assert_eq!(d.panels[0].offset, (view / 3).max(if view >= LONG { 3 } else { 1 }));
    }

    #[test]
    fn wheel_ticks_and_moves_are_not_input_but_keys_and_focus_are() {
        let mut d = long();
        let at = on(&d, 2, 0.5);
        let moved = Event::Mouse(MouseEvent { kind: MouseEventKind::Moved, column: at.0, row: at.1, modifiers: KeyModifiers::NONE });
        let mut events = down(at, 5);
        events.push(moved);
        events.extend(ticks(MouseEventKind::ScrollLeft, at, 2));
        assert!(!d.batch(&events).1, "a swipe is not input: nothing stale refreshes");
        assert!(d.batch(&[Event::FocusGained]).1);
        assert!(d.batch(&[Event::Key(KeyEvent::from(KeyCode::Char('j')))]).1);
    }

    #[test]
    fn the_bar_shows_while_scrolling_and_fades_in_a_second() {
        let mut d = long();
        let chart = on(&d, 2, 0.5);
        d.clock.set(Clock { still: false, ..d.clock.get() });
        d.batch_at(&down(chart, 1), Instant::now());
        let bar = |d: &Dash, frame: u64| {
            d.clock.set(Clock { pinned: Some(frame), ..d.clock.get() });
            let mut t = Terminal::new(TestBackend::new(W, H)).unwrap();
            t.draw(|f| d.draw(f)).unwrap();
            let buf = t.backend().buffer().clone();
            (2..H - 1).map(|y| buf[(W - 1, y)].clone()).filter(|c| c.symbol() == "┃").collect::<Vec<_>>()
        };
        let now = bar(&d, 100);
        assert!(!now.is_empty() && now.iter().all(|c| !c.modifier.contains(Modifier::DIM)), "{now:?}");
        assert!(d.clock.get().moving, "it keeps drawing until it is gone");
        assert!(bar(&d, 107).iter().all(|c| c.modifier.contains(Modifier::DIM)), "it dims");
        assert!(bar(&d, 110).is_empty(), "and goes: chrome is never there at rest");
    }

    #[test]
    fn with_chrome_hidden_the_bar_still_shows_while_scrolling_and_cut_pages_stay_bare() {
        let mut d = long();
        d.dash.chrome = crate::dash::spec::Chrome::Minimal;
        d.clock.set(Clock { still: false, ..d.clock.get() });
        let rest = screen(&d, W, H);
        assert!(!rest.contains('╭'), "{rest}");
        let chart = on(&d, 2, 0.5);
        d.batch_at(&down(chart, 2), Instant::now());
        assert!(d.page.get() > 0);
        // The first page cut at the top, the second at the bottom: their
        // chrome is hidden where they are drawn, off screen.
        let s = screen(&d, W, H);
        assert!(!s.contains('╭') && !s.contains('╰'), "{s}");
        let col = |s: &str| s.lines().filter(|l| l.chars().nth(W as usize - 1) == Some('┃')).count();
        assert!(col(&s) > 0, "the bar is chrome that shows while scrolling:\n{s}");
        d.clock.set(Clock { pinned: Some(100 + SHOWN), ..d.clock.get() });
        assert_eq!(col(&screen(&d, W, H)), 0, "but not at rest");
    }

    #[test]
    fn a_popup_scrolls_by_the_same_step() {
        let mut d = long();
        let lines: Vec<String> = (0..200).map(|n| format!("line {n}")).collect();
        d.popup = Some(Popup::Detail { title: "Log".into(), lines, scroll: 0, panel: None });
        screen(&d, W, H);
        let view = d.wheel.popup.get().2;
        assert!(view > 0);
        let at = on_popup(&d);
        d.batch_at(&down(at, 1), Instant::now());
        d.batch_at(&down(at, 30), Instant::now());
        let Some(Popup::Detail { scroll, .. }) = &d.popup else { panic!() };
        assert_eq!(*scroll as i64, step(1, view) + step(30, view));
        assert_eq!(d.page.get(), 0, "nothing behind a popup moves");
    }

    #[test]
    fn help_wheel_stops_at_the_edges_and_leaves_the_board_alone() {
        let mut d = long();
        d.batch(&[key('j')]);
        let before = screen(&d, W, H);
        d.batch(&[key('?')]);
        let first = screen(&d, 54, 14);
        let at = on_popup(&d);
        d.batch(&down(at, 1));
        let next = screen(&d, 54, 14);
        assert_ne!(first, next);
        let (_, top, view) = d.wheel.popup.get();
        assert_eq!(top as i64, step(1, view));
        d.batch(&ticks(MouseEventKind::ScrollUp, at, 30));
        screen(&d, 54, 14);
        assert_eq!(d.wheel.popup.get().1, 0);
        d.batch(&[Event::Key(KeyEvent::from(KeyCode::End))]);
        let last = screen(&d, 54, 14);
        d.batch(&down(at, 30));
        assert_eq!(screen(&d, 54, 14), last);
        d.batch(&[key('?')]);
        assert_eq!(screen(&d, W, H), before);
    }

    fn on_popup(d: &Dash) -> (u16, u16) {
        (0..H)
            .flat_map(|y| (0..W).map(move |x| (x, y)))
            .find(|&(x, y)| d.hit_at(x, y) == Some(Hit::Popup))
            .unwrap()
    }

    #[test]
    fn a_wide_table_scrolls_sideways_with_shift_or_the_side_wheel() {
        let cols: Vec<String> = (0..10).map(|c| format!("{{ path = \"rows[].c{c}\", title = \"Col{c}\" }}")).collect();
        let panels = format!("[[panel]]\ntitle = \"Wide\"\nsource = \"s\"\nkind = \"table\"\nsize = \"full\"\ncolumns = [{}]\n", cols.join(", "));
        let rows: Vec<_> = (0..5)
            .map(|n| (0..10).map(|c| (format!("c{c}"), json!(format!("value-{c}-{n}-wide")))).collect::<serde_json::Map<_, _>>())
            .collect();
        let mut d = fed(&panels, json!({"rows": rows}), 100);
        d.hold_still();
        let s = screen(&d, W, H);
        assert!(s.contains("Col0") && !s.contains("Col9"), "{s}");
        let at = on(&d, 0, 0.5);
        let t0 = Instant::now();
        d.batch_at(&ticks(MouseEventKind::ScrollRight, at, 1), t0);
        let s = screen(&d, W, H);
        let head = s.lines().nth(2).unwrap();
        assert!(!head.contains("Col0") && head.contains("Col1"), "{s}");
        let shift = Event::Mouse(MouseEvent { kind: MouseEventKind::ScrollDown, column: at.0, row: at.1, modifiers: KeyModifiers::SHIFT });
        d.batch_at(&[shift], t0 + LATCH * 2);
        assert_eq!(d.wheel.pan(0), 2, "Shift turns the wheel sideways");
        d.batch_at(&ticks(MouseEventKind::ScrollLeft, at, 5), t0 + LATCH * 4);
        assert_eq!(d.wheel.pan(0), 1, "a sideways step is one column a frame");
        // A gesture keeps its axis: a vertical swipe's drift never pans.
        d.batch_at(&down(at, 1), t0 + LATCH * 6);
        d.batch_at(&ticks(MouseEventKind::ScrollLeft, at, 1), t0 + LATCH * 6 + Duration::from_millis(20));
        assert_eq!(d.wheel.pan(0), 1);
    }

    #[test]
    fn palette_click_uses_the_command_on_screen() {
        let mut d = long();
        d.batch(&[key(':')]);
        screen(&d, W, H);
        let at = (0..H)
            .flat_map(|y| (0..W).map(move |x| (x, y)))
            .find(|&(x, y)| matches!(d.hit_at(x, y), Some(Hit::Command(0))))
            .unwrap();
        let (effects, _) = d.batch(&[key('q'), click(at)]);
        assert!(!effects.contains(&Effect::Quit), "the visible row was Runs, not Quit");
    }

    #[test]
    fn a_refresh_queued_behind_an_action_sees_it_running() {
        let mut d = crate::dash::ui::tests::sample();
        d.key(KeyEvent::from(KeyCode::Char('e')));
        assert!(matches!(d.popup, Some(Popup::Confirm { .. })));
        // Drawn whole, so the confirmation has been read, a while ago.
        screen(&d, 100, 50);
        d.a_moment_later();
        let mut effects = vec![];
        d.batch_with(
            &[key('y'), key('r')],
            Instant::now(),
            &mut |d, e| {
                // As the loop does: a run marks the board busy at once.
                if matches!(e, Effect::Run { .. }) {
                    d.action_running = true;
                }
                effects.push(e);
                true
            },
        );
        assert!(matches!(effects[..], [Effect::Run { .. }]), "{effects:?}");
    }

    #[test]
    fn pointer_move_before_focus_lost_stays_hidden() {
        let mut d = long();
        d.dash.chrome = Chrome::Minimal;
        // Moves reveal only when the board says so.
        d.reveal = crate::dash::spec::Reveal::Hover;
        d.clock.set(Clock { still: false, ..d.clock.get() });
        let moved = ticks(MouseEventKind::Moved, (4, 4), 1)[0].clone();
        d.batch(&[Event::FocusGained, moved, Event::FocusLost]);
        assert!(!screen(&d, W, H).contains('╭'));
    }

    fn refresh_button(d: &Dash) -> (u16, u16) {
        (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).find(|&(x, y)| d.hit_at(x, y) == Some(Hit::Refresh)).unwrap()
    }

    #[test]
    fn hidden_refresh_cant_be_clicked() {
        let mut d = long();
        let at = refresh_button(&d);
        d.dash.chrome = Chrome::None;
        screen(&d, W, H);
        let (effects, _) = d.batch(&[click(at)]);
        assert!(effects.is_empty(), "{effects:?}");
    }

    #[test]
    fn a_press_on_a_blank_hover_frame_only_reveals_even_after_focus_in_the_same_batch() {
        let mut d = long();
        let at = refresh_button(&d);
        d.dash.chrome = Chrome::Minimal;
        assert!(!screen(&d, W, H).contains("refresh"));
        let (effects, _) = d.batch(&[Event::FocusGained, click(at)]);
        assert!(effects.is_empty(), "{effects:?}");
    }

    #[test]
    fn modal_stops_the_latched_table() {
        let mut d = long();
        let at = on(&d, 0, 0.5);
        let t = Instant::now();
        d.batch_at(&down(at, 1), t);
        let before = d.panels[0].offset;
        let help = (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).find(|&(x, y)| d.hit_at(x, y) == Some(Hit::Help)).unwrap();
        d.batch_at(&[click(help)], t + Duration::from_millis(20));
        screen(&d, W, H);
        assert!(matches!(d.popup, Some(Popup::Help { .. })));
        d.batch_at(&down((W / 2, H / 2), 1), t + Duration::from_millis(40));
        assert_eq!(d.panels[0].offset, before);
    }

    #[test]
    fn board_bar_cannot_cover_a_confirmation() {
        let spec = r#"[[panel]]
title = "Left"
source = "s"
kind = "table"
size = "small"
columns = [{path = "runs[].id", title = "Id"}]
[[panel]]
title = "Right"
source = "s"
kind = "table"
size = "small"
columns = [{path = "runs[].id", title = "Id"}]
"#;
        let runs: Vec<_> = (0..100).map(|id| json!({"id": id})).collect();
        let mut d = fed(spec, json!({"runs": runs}), 100);
        d.hold_still();
        screen(&d, W, H);
        let at = on(&d, 0, 0.5);
        d.batch(&down(at, 1));
        assert!(d.panels[0].offset > 0);
        d.popup = Some(Popup::ReadOnly {
            tools: vec!["long-tool-name-with-a-long-description".into(); 8],
            commands: vec![],
            servers: vec![],
            sessions: false,
            scroll: 0,
            review: Default::default(),
        });
        let with_bar = screen(&d, W, H);
        d.wheel.last.set(None);
        let without_bar = screen(&d, W, H);
        for y in 0..H {
            for x in 0..W {
                if d.hit_at(x, y) == Some(Hit::Popup) {
                    let cell = |s: &str| s.lines().nth(y as usize).unwrap().chars().nth(x as usize);
                    assert_eq!(cell(&with_bar), cell(&without_bar), "popup cell {x},{y}");
                }
            }
        }
    }

    #[test]
    fn a_popup_bar_stays_inside_its_border() {
        let mut d = long();
        let lines: Vec<String> = (0..200).map(|n| format!("line {n}")).collect();
        d.popup = Some(Popup::Detail { title: "Log".into(), lines, scroll: 0, panel: None });
        screen(&d, W, H);
        d.batch(&down(on_popup(&d), 1));
        let s = screen(&d, W, H);
        let rows: Vec<Vec<char>> = s.lines().map(|l| l.chars().collect()).collect();
        let bar: Vec<(usize, usize)> = (0..H as usize)
            .flat_map(|y| (0..W as usize).map(move |x| (x, y)))
            .filter(|&(x, y)| rows[y].get(x) == Some(&'┃'))
            .collect();
        assert!(!bar.is_empty(), "{s}");
        for (x, y) in bar {
            assert_eq!(rows[y].get(x + 1).copied().unwrap_or(' '), '│', "the border at {},{y} stays:\n{s}", x + 1);
        }
    }

    fn rewrap(kind: &str) {
        let spec = format!("[[panel]]\ntitle = \"Notes\"\nsource = \"s\"\nkind = \"{kind}\"\nvalue = \"body\"\n");
        let body = format!("{}ENDMARKER", "word ".repeat(160));
        let mut d = fed(&spec, json!({"body": body}), 100);
        d.hold_still();
        d.set_zoom(true);
        assert!(screen(&d, 24, 10).contains("word"));
        for _ in 0..100 {
            d.key(KeyEvent::from(KeyCode::Down));
        }
        assert!(screen(&d, 24, 10).contains("ENDMARKER"));
        assert!(screen(&d, 120, 18).contains("ENDMARKER"));
    }

    #[test]
    fn text_rewrap_keeps_the_last_lines_visible() {
        rewrap("text");
    }

    #[test]
    fn typewriter_rewrap_keeps_the_last_lines_visible() {
        rewrap("typewriter");
    }

    #[test]
    fn a_page_cut_by_the_wheel_keeps_the_board_background() {
        use crate::theme::{Palette, Preset};
        let mut d = long();
        d.palette = Palette::preset(Preset::TokensLight);
        let bg = d.palette.background;
        assert_ne!(bg, ratatui::style::Color::Reset);
        let bgs = |d: &Dash| {
            let mut t = Terminal::new(TestBackend::new(W, H)).unwrap();
            t.draw(|f| d.draw(f)).unwrap();
            let buf = t.backend().buffer().clone();
            move |x: u16, y: u16| buf[(x, y)].bg
        };
        let before = bgs(&d);
        d.batch(&down(on(&d, 2, 0.5), 1));
        assert_eq!(d.page.get(), 3);
        // Every body row moved up three, the page cut at the top included;
        // the last column holds the scrollbar.
        let after = bgs(&d);
        for y in 2..H - 1 - 3 {
            for x in 0..W - 1 {
                assert_eq!(after(x, y), before(x, y + 3), "{x},{y}");
            }
        }
    }

    fn cell_of(d: &Dash, hit: Hit) -> (u16, u16) {
        (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).find(|&(x, y)| d.hit_at(x, y) == Some(hit)).unwrap()
    }

    #[test]
    fn a_queued_board_click_cannot_approve_a_new_confirm() {
        let sample = crate::dash::ui::tests::sample;
        let mut preview = sample();
        preview.hold_still();
        preview.key(KeyEvent::from(KeyCode::Char('e')));
        screen(&preview, 100, 50);
        let at = (0..50).flat_map(|y| (0..100).map(move |x| (x, y))).find(|&(x, y)| preview.hit_at(x, y) == Some(Hit::Yes)).unwrap();
        let mut d = sample();
        d.hold_still();
        screen(&d, 100, 50);
        assert_ne!(d.hit_at(at.0, at.1), Some(Hit::Yes));
        // No draw happens inside a batch: the click is the board's.
        let (effects, _) = d.batch(&[key('e'), click(at)]);
        assert!(effects.is_empty(), "the board click approved the new modal");
    }

    #[test]
    fn escape_after_help_in_one_batch_leaves_the_board_on_screen() {
        let mut d = long();
        d.clock.set(Clock { now: Some(100), ..d.clock.get() });
        for source in &mut d.sources {
            source.done_at = None;
        }
        let mut term = Terminal::with_options(
            ratatui::backend::CrosstermBackend::new(Vec::<u8>::new()),
            ratatui::TerminalOptions { viewport: ratatui::Viewport::Fixed(Rect::new(0, 0, W, H)) },
        )
        .unwrap();
        let mut frames = super::super::Frames::default();
        frames.draw(&mut term, &d).unwrap();
        let drawn = frames.drawn;
        let moved = ticks(MouseEventKind::Moved, (4, 4), 1)[0].clone();
        frames.touch();
        // The batch has no way to draw: Help never reaches the screen.
        d.batch(&[key('?'), moved, Event::Key(KeyEvent::from(KeyCode::Esc))]);
        assert!(d.popup.is_none(), "Esc closed Help in state");
        assert_eq!(frames.drawn, drawn, "nothing drew during the batch");
        frames.draw(&mut term, &d).unwrap();
        assert_eq!(frames.drawn, drawn + 1, "one draw after it");
        assert!(!screen(&d, W, H).contains("keys"), "the board, not Help");
    }

    #[test]
    fn a_queued_sort_and_click_keep_the_visible_row_identity() {
        let mut d = long();
        let at = (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).find(|&(x, y)| matches!(d.hit_at(x, y), Some(Hit::Item(0, 0)))).unwrap();
        assert_eq!(d.panels[0].data.as_ref().unwrap().row(0).unwrap()["id"], 0);
        d.batch(&[key('s'), click(at)]);
        assert_eq!(d.selected_row(0).unwrap()["id"], 0, "row 0 on screen was id 0");
    }

    #[test]
    fn a_refresh_that_reorders_rows_before_a_click_selects_the_row_on_screen() {
        let mut d = long();
        let at = cell_of(&d, Hit::Item(0, 2));
        let drawn = d.panels[0].data.as_ref().unwrap().row(2).unwrap();
        // New data lands between the draw and the click, rows reversed.
        if let Ok(crate::dash::model::PanelData::Table { rows, cells, .. }) = &mut d.panels[0].data {
            rows.reverse();
            cells.reverse();
        }
        d.batch(&[click(at)]);
        assert_eq!(d.selected_row(0), Some(drawn));
    }

    #[test]
    fn a_confirm_takes_no_answer_until_it_has_been_on_screen_a_moment() {
        let mut d = crate::dash::ui::tests::sample();
        d.hold_still();
        d.key(KeyEvent::from(KeyCode::Char('e')));
        screen(&d, 100, 50);
        assert!(d.review().unwrap().why_not().is_none(), "read whole");
        // Queued before it could be seen: neither answer counts.
        let (effects, _) = d.batch(&[key('y')]);
        assert!(effects.is_empty() && d.popup.is_some(), "{effects:?}");
        d.batch(&[key('n')]);
        assert!(d.popup.is_some(), "n waits too");
        let yes = cell_in(&d, Hit::Yes, 100, 50);
        assert!(d.batch(&[click(yes)]).0.is_empty(), "and so does a click on Yes");
        d.a_moment_later();
        let (effects, _) = d.batch(&[key('y')]);
        assert!(matches!(effects[..], [Effect::Run { .. }]), "{effects:?}");
    }

    fn cell_in(d: &Dash, hit: Hit, w: u16, h: u16) -> (u16, u16) {
        (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).find(|&(x, y)| d.hit_at(x, y) == Some(hit)).unwrap()
    }

    #[test]
    fn a_failed_draw_cannot_authorize_an_action() {
        #[derive(Clone, Default)]
        struct Writer(std::rc::Rc<Cell<bool>>);
        impl io::Write for Writer {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if self.0.get() {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut d = crate::dash::ui::tests::sample();
        d.hold_still();
        let out = Writer::default();
        let mut term = Terminal::with_options(
            ratatui::backend::CrosstermBackend::new(out.clone()),
            ratatui::TerminalOptions { viewport: ratatui::Viewport::Fixed(Rect::new(0, 0, 100, 50)) },
        )
        .unwrap();
        let mut frames = super::super::Frames::default();
        frames.draw(&mut term, &d).unwrap();
        d.batch(&[key('e')]);
        // The confirm's frame never reaches the terminal.
        out.0.set(true);
        frames.touch();
        let unwritten = frames.draw(&mut term, &d).err();
        assert_eq!(unwritten.unwrap().kind(), io::ErrorKind::BrokenPipe);
        assert!(d.review().unwrap().why_not().is_some(), "nothing of it counts as seen");
        d.a_moment_later();
        let (effects, _) = d.batch(&[key('y')]);
        assert!(effects.is_empty(), "an action was authorized after the draw failed");
    }

    #[test]
    fn noop_key_preserves_visible_click() {
        let mut d = long();
        let at = cell_of(&d, Hit::Refresh);
        let (effects, _) = d.batch(&[Event::Key(KeyEvent::from(KeyCode::F(12))), click(at)]);
        assert_eq!(effects, vec![Effect::Refresh(vec![0])]);
    }

    #[test]
    fn confirm_guard_starts_after_successful_output() {
        #[derive(Clone, Default)]
        struct Writer(std::rc::Rc<Cell<bool>>);
        impl io::Write for Writer {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if self.0.replace(false) {
                    std::thread::sleep(crate::dash::command::GUARD + Duration::from_millis(20));
                }
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut d = crate::dash::ui::tests::sample();
        d.hold_still();
        let out = Writer::default();
        let mut term = Terminal::with_options(
            ratatui::backend::CrosstermBackend::new(out.clone()),
            ratatui::TerminalOptions { viewport: ratatui::Viewport::Fixed(Rect::new(0, 0, 100, 50)) },
        )
        .unwrap();
        let mut frames = super::super::Frames::default();
        frames.draw(&mut term, &d).unwrap();
        d.batch(&[key('e')]);
        frames.touch();
        out.0.set(true);
        assert!(frames.draw(&mut term, &d).unwrap());
        assert!(d.batch(&[key('y')]).0.is_empty(), "the just-written confirm must still be guarded");
    }

    #[test]
    fn a_refresh_with_the_same_ids_preserves_the_clicked_row() {
        let mut d = long();
        let at = cell_of(&d, Hit::Item(0, 2));
        let runs: Vec<_> = (0..40).rev().map(|id| json!({"id": id, "name": format!("updated run {id}")})).collect();
        d.set_fetched(
            0,
            super::super::Fetched {
                at: crate::views::now(),
                result: json!({"structuredContent": {"rows": [{"k": "a", "v": 3}], "runs": runs}}),
            },
        );
        assert_eq!(d.panels[0].data.as_ref().unwrap().row(37).unwrap()["id"], 2);
        d.batch(&[click(at)]);
        assert_eq!(d.selected_row(0).unwrap()["id"], 2);
    }

    #[test]
    fn last_click_does_not_treat_a_new_row_as_a_double_click() {
        let mut d = long();
        let at = cell_of(&d, Hit::Item(0, 0));
        d.batch(&[click(at)]);
        let runs: Vec<_> = (0..40).rev().map(|id| json!({"id": id, "name": format!("run {id}")})).collect();
        d.set_fetched(
            0,
            super::super::Fetched {
                at: crate::views::now(),
                result: json!({"structuredContent": {"rows": [{"k": "a", "v": 3}], "runs": runs}}),
            },
        );
        screen(&d, W, H);
        assert_eq!(d.hit_at(at.0, at.1), Some(Hit::Item(0, 0)));
        assert_eq!(d.panels[0].data.as_ref().unwrap().row(0).unwrap()["id"], 39);
        d.batch(&[click(at)]);
        assert!(d.popup.is_none(), "two different rows are not a double click");
    }

    /// A frame writer over a fixed size, for the confirm guard tests.
    fn writer(w: u16, h: u16) -> Terminal<ratatui::backend::CrosstermBackend<Vec<u8>>> {
        Terminal::with_options(
            ratatui::backend::CrosstermBackend::new(Vec::<u8>::new()),
            ratatui::TerminalOptions { viewport: ratatui::Viewport::Fixed(Rect::new(0, 0, w, h)) },
        )
        .unwrap()
    }

    #[test]
    fn rows_sharing_a_key_keep_the_clicked_row_across_a_reorder() {
        let spec = "[[panel]]\ntitle = \"Tasks\"\nsource = \"s\"\nkind = \"table\"\nsize = \"full\"\nkey = \"slug\"\n\
                    columns = [{ path = \"rows[].name\", title = \"Name\" }]\n";
        let d = fed(spec, json!({"rows": [{"slug": "task", "name": "Alpha"}, {"slug": "task", "name": "Beta"}]}), 100);
        let mut d = d;
        d.hold_still();
        screen(&d, W, H);
        let beta = cell_of(&d, Hit::Item(0, 1));
        assert_eq!(d.panels[0].data.as_ref().unwrap().row(1).unwrap()["name"], "Beta");
        // A refresh reverses the unchanged rows between the draw and the click.
        if let Ok(crate::dash::model::PanelData::Table { rows, cells, .. }) = &mut d.panels[0].data {
            rows.reverse();
            cells.reverse();
        }
        d.batch(&[click(beta)]);
        assert_eq!(d.selected_row(0).unwrap()["name"], "Beta", "the row on screen, not the first with its key");
    }

    #[test]
    fn the_guard_starts_on_a_readable_confirm_not_on_the_too_small_hint() {
        let mut d = crate::dash::ui::tests::sample();
        d.hold_still();
        let mut frames = super::super::Frames::default();
        let mut small = writer(100, 6);
        frames.draw(&mut small, &d).unwrap();
        d.batch(&[key('e')]);
        frames.touch();
        assert!(frames.draw(&mut small, &d).unwrap(), "the hint is written");
        std::thread::sleep(crate::dash::command::GUARD + Duration::from_millis(20));
        // The pane grows: the preview and its buttons show for the first time.
        let mut big = writer(100, 50);
        frames.touch();
        assert!(frames.draw(&mut big, &d).unwrap());
        assert!(d.review().unwrap().why_not().is_none(), "read whole");
        let (effects, _) = d.batch(&[key('y')]);
        assert!(effects.is_empty(), "y came before the preview had been on screen a moment: {effects:?}");
    }

    #[test]
    fn an_identical_confirm_redraw_still_counts_as_shown() {
        let mut d = crate::dash::ui::tests::sample();
        d.hold_still();
        d.dash.chrome = crate::dash::spec::Chrome::None;
        let mut frames = super::super::Frames::default();
        let mut term = writer(100, 50);
        frames.draw(&mut term, &d).unwrap();
        d.batch(&[key('e')]);
        frames.touch();
        assert!(frames.draw(&mut term, &d).unwrap());
        // Closed and opened again in one batch: the same cells.
        d.batch(&[Event::Key(KeyEvent::from(KeyCode::Esc)), key('e')]);
        assert!(d.popup.is_some());
        frames.touch();
        frames.draw(&mut term, &d).unwrap();
        std::thread::sleep(crate::dash::command::GUARD + Duration::from_millis(20));
        frames.touch();
        frames.draw(&mut term, &d).unwrap();
        d.batch(&[key('n')]);
        assert!(d.popup.is_none(), "n answers a confirm that has been on screen past the guard");
    }

    #[test]
    fn an_unbound_key_keeps_a_click_on_the_popups_own_button() {
        let mut d = crate::dash::ui::tests::sample();
        d.hold_still();
        d.key(KeyEvent::from(KeyCode::Char('e')));
        screen(&d, 100, 50);
        d.a_moment_later();
        let no = cell_in(&d, Hit::No, 100, 50);
        d.batch(&[Event::Key(KeyEvent::from(KeyCode::F(11))), click(no)]);
        assert!(d.popup.is_none(), "the click on No, drawn and unchanged, closes it");
    }
}
