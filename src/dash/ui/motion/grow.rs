//! A chart's entrance and settle. The first data draws in once: columns
//! grow from their baseline one after another, lines and bands trace left
//! to right, rings sweep from twelve o'clock, within 500 ms and in one
//! direction, on the board's one entrance clock (`Dash::entry`). A later change settles each value in eighths of the distance
//! from where it was (`m::settle`). A chart with no data yet shows its own
//! shape in shades with the scan across it.
//!
//! The generators are pure functions of frames since the change, so a test
//! steps them; `Dash::chart_motion` says which one a panel is in. Reduced
//! motion and `--print` are always at rest.

use ratatui::{
    Frame,
    layout::Rect,
    text::Span,
    widgets::Paragraph,
};

use crate::dash::model::PanelData;
use crate::dash::spec::Kind;
use crate::dash::ui::Dash;
use crate::motion as m;

/// Frames an entrance takes from the first data to the rest frame: the
/// board's (500 ms).
pub const ENTRANCE: u64 = super::enter::ENTER;
/// Frames one item takes to grow inside a staggered entrance.
const GROW: f64 = 2.0;

/// How far along an entrance is `frames` after the first data: a fifth a
/// frame (0.2 to 0.8), as `enter::entering`, then 1 at rest.
fn along(frames: u64) -> f64 {
    super::enter::entering(frames).unwrap_or(1.0)
}

/// How far an entrance has drawn `frames` after the first data, 0 to 1,
/// eased so it lands without a bounce. The first frame already shows a
/// little, so nothing blinks blank.
pub fn sweep(frames: u64) -> f64 {
    m::ease(along(frames))
}

/// Item `k` of `n` in a staggered entrance: each starts a little after the
/// one before (one a frame while they fit), and grows over two frames.
/// Every item is whole on the entrance's last frame.
pub fn wave(frames: u64, k: usize, n: usize) -> f64 {
    if frames + 1 >= ENTRANCE {
        return 1.0;
    }
    let spread = ENTRANCE as f64 - 1.0 - GROW;
    let delay = if n > 1 { (k as f64).min((n - 1) as f64) * (spread / (n - 1) as f64).min(1.0) } else { 0.0 };
    m::ease(((frames as f64 + 1.0 - delay) / GROW).clamp(0.0, 1.0))
}

/// The part `[from, to)` of an entrance (as fractions of it), 0 to 1: for
/// entrances in stages, such as columns first and then the line over them.
pub fn stage(frames: u64, from: f64, to: f64) -> f64 {
    m::ease(((along(frames) - from) / (to - from).max(1e-9)).clamp(0.0, 1.0))
}

/// A sweep in 24 steps of the clock face (15° each), never past `frac`.
pub fn clock24(frac: f64) -> f64 {
    (m::clamp01(frac) * 24.0 + 1e-9).floor() / 24.0
}

/// Changed values flash only while few change at once: over a quarter
/// changing together is a new picture, not news about one number. One
/// change is always news, even among three rings or one.
pub fn few_changed(changed: usize, total: usize) -> bool {
    changed == 1 || (changed > 0 && changed * 4 <= total)
}

/// Where a chart is in its motion.
#[derive(Clone, Copy, Debug)]
pub enum Motion<'a> {
    /// Drawing in, this many frames after the first data.
    Enter(u64),
    /// Settling from the data shown before the change, this many frames on.
    Settle(&'a PanelData, u64),
    Rest,
}

impl Motion<'_> {
    /// The entrance's frames, or the rest frame's (past the end).
    pub fn entering(self) -> u64 {
        match self {
            Motion::Enter(s) => s,
            _ => ENTRANCE,
        }
    }

    /// A value settling from `before` (when it had one) to `now`.
    pub fn settle(self, before: Option<f64>, now: f64) -> f64 {
        match (self, before) {
            (Motion::Settle(_, s), Some(b)) if s < m::SETTLE && b.is_finite() => m::settle(b, now, s),
            (Motion::Settle(_, s), None) if s < m::SETTLE => now * sweep(s * 2),
            _ => now,
        }
    }
}

impl Dash {
    /// The motion panel `i` is in: entering after its first data, settling
    /// after a change, or at rest. Reduced motion is always at rest.
    pub(in crate::dash::ui) fn chart_motion(&self, i: usize) -> Motion<'_> {
        if let Some(s) = self.entry(i) {
            return Motion::Enter(s);
        }
        match (self.since(i, self.tick()), &self.panels[i].before) {
            (Some(s), Some(b)) if s < m::SETTLE => Motion::Settle(b, s),
            _ => Motion::Rest,
        }
    }

    /// A charts2 kind's shape in shade glyphs while its first data loads,
    /// with the scan sweeping across it, and the word `loading`.
    pub(in crate::dash::ui) fn draw_shape_loading(&self, f: &mut Frame, i: usize, r: Rect, t: f64) {
        let pal = &self.palette;
        let kind = self.dash.panels[i].kind;
        let (w, h) = (r.width as usize, r.height.saturating_sub(1) as usize);
        let sweep = m::scan(t, w, 1.6);
        for y in 0..h {
            let row: String = (0..w)
                .map(|x| match shape(kind, x, y, w, h) {
                    false => " ",
                    true if sweep[x] > 0.0 => m::SHADES[(sweep[x] * 4.0).round().clamp(2.0, 4.0) as usize],
                    true => m::SHADES[1],
                })
                .collect();
            f.render_widget(
                Paragraph::new(Span::styled(row, self.st(pal.line))),
                Rect::new(r.x, r.y + y as u16, r.width, 1),
            );
        }
        f.render_widget(
            Paragraph::new(Span::styled("loading", self.st(pal.muted))).alignment(ratatui::layout::Alignment::Right),
            Rect::new(r.x, r.bottom() - 1, r.width, 1),
        );
    }
}

/// Whether cell (x, y) of a w×h box is part of a kind's loading shape:
/// columns for the column kinds, rows of bars for the row kinds, a ring
/// for the round ones.
pub fn shape(kind: Kind, x: usize, y: usize, w: usize, h: usize) -> bool {
    const HEIGHTS: [f64; 9] = [0.45, 0.7, 0.55, 0.9, 0.65, 0.8, 0.5, 0.95, 0.6];
    const WIDTHS: [f64; 7] = [0.92, 0.7, 0.84, 0.55, 0.76, 0.4, 0.64];
    match kind {
        Kind::ColumnChart | Kind::Combo | Kind::Waterfall | Kind::Depth => {
            let (col, gap) = (x / 3, x % 3 == 2);
            let top = h as f64 * (1.0 - HEIGHTS[col % HEIGHTS.len()]);
            !gap && y as f64 >= top
        }
        Kind::ShareArea | Kind::Bump => true,
        // Bands of tiles, more of them a level down.
        Kind::Icicle => {
            let n = 1 << (y / 2).min(3);
            y % 2 == 0 && (1..n).all(|k| x != w * k / n)
        }
        Kind::Radial | Kind::Radar => {
            let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
            let r = cy.min(cx / 2.0).max(1.0);
            let (dx, dy) = ((x as f64 + 0.5 - cx) / 2.0, y as f64 + 0.5 - cy);
            (dx.hypot(dy) - r * 0.8).abs() < 0.6
        }
        _ => (x as f64) < w as f64 * WIDTHS[y % WIDTHS.len()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entrance_grows_one_way_and_lands_on_the_rest_frame() {
        // Four frames drawing in, the fifth at rest, as the board's entrance.
        let frames: Vec<f64> = (0..ENTRANCE).map(sweep).collect();
        assert!(frames[0] > 0.0 && frames[0] < 0.2, "the first frame shows a little: {frames:?}");
        assert!(frames.windows(2).all(|w| w[0] < w[1]), "never back, never a bounce: {frames:?}");
        assert_eq!(frames[ENTRANCE as usize - 1], 1.0);
        // Staggered: the first item leads, the last follows, all whole at the end.
        for s in 0..ENTRANCE {
            assert!(wave(s, 0, 12) >= wave(s, 11, 12));
        }
        assert!(wave(0, 0, 12) > 0.0 && wave(0, 11, 12) == 0.0);
        assert!((0..12).all(|k| wave(ENTRANCE - 2, k, 12) > 0.99 && wave(ENTRANCE - 1, k, 12) == 1.0));
        // A two-column chart staggers one a frame.
        assert!(wave(0, 1, 2) == 0.0 && wave(1, 1, 2) > 0.0);
        // Stages: the second part starts once the first is through.
        assert_eq!(stage(1, 0.5, 1.0), 0.0);
        assert!(stage(3, 0.5, 1.0) > 0.5);
    }

    #[test]
    fn sweeps_step_by_the_hour_of_a_clock_and_flashes_are_rationed() {
        assert_eq!(clock24(0.0), 0.0);
        assert_eq!(clock24(0.05), 1.0 / 24.0);
        assert_eq!(clock24(0.999), 23.0 / 24.0);
        assert_eq!(clock24(1.0), 1.0);
        assert!(few_changed(1, 4) && !few_changed(2, 4) && !few_changed(0, 4));
        assert!(few_changed(1, 3) && few_changed(1, 1) && !few_changed(2, 3));
        // A value settles in steps, there within SETTLE frames.
        let before = PanelData::Text(String::new());
        let steps: Vec<f64> = (0..=m::SETTLE).map(|s| Motion::Settle(&before, s).settle(Some(0.0), 8.0)).collect();
        assert_eq!(steps[0], 0.0);
        assert!(steps.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(steps[m::SETTLE as usize], 8.0);
        assert_eq!(Motion::Rest.settle(Some(0.0), 8.0), 8.0);
    }

    #[test]
    fn loading_shapes_say_what_is_coming() {
        let cells = |k: Kind| (0..10).flat_map(|y| (0..30).map(move |x| (x, y))).filter(|&(x, y)| shape(k, x, y, 30, 10)).count();
        // Columns leave gaps, a ring leaves its middle, an area fills.
        assert!(cells(Kind::ColumnChart) < 300 * 3 / 4);
        assert!(!shape(Kind::Radial, 15, 5, 30, 10));
        assert_eq!(cells(Kind::ShareArea), 300);
    }
}
