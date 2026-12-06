//! A trace over a whole drawn box, and a slide between choices. A chart
//! retraces from the left when its window or its series change: its marks
//! in the columns the trace has not reached are hidden and those in the two
//! behind its edge are dim (direction needs a trail). Words (the legend,
//! the axis, labels) stay put, so only the shape moves. A bracket slides from one choice to another
//! a step at a time, its last place dim for a frame. Both are functions of
//! the frames since the change; still (`None`) is the rest frame.

use ratatui::{buffer::Buffer, layout::Rect, style::Modifier};

// ponytail: `along` and `trace` copy motion2's `moves.rs`, which lands
// first this round; once main has it, these two go and callers use moves.

/// How far along a change is after `s` frames of `steps`.
pub fn along(s: Option<u64>, steps: u64) -> f64 {
    match s {
        Some(s) if s + 1 < steps => (s + 1) as f64 / steps.max(1) as f64,
        _ => 1.0,
    }
}

/// How many of `len` cells a path shows `s` frames into its entrance.
pub fn trace(len: usize, frames: u64, delay: u64, s: Option<u64>) -> usize {
    let Some(s) = s else { return len };
    if s < delay {
        return 0;
    }
    let u = ((s - delay + 1) as f64 / frames.max(1) as f64).min(1.0);
    ((u * len as f64).ceil() as usize).min(len)
}

/// Frames a retrace takes: whole within 300 ms.
pub const RETRACE: u64 = 3;

/// Frames a slide takes.
pub const SLIDE: u64 = 4;

/// Where a bracket sliding from choice `from` to `to` stands `s` frames
/// after the switch, and where it stood the frame before (its dim trail).
pub fn slide(from: usize, to: usize, s: Option<u64>) -> (usize, Option<usize>) {
    let at = |s: u64| {
        let d = to as f64 - from as f64;
        let moved = d * along(Some(s), SLIDE);
        (from as f64 + if d > 0.0 { moved.ceil() } else { moved.floor() }) as usize
    };
    let Some(s) = s.filter(|&s| s < SLIDE) else { return (to, None) };
    let now = at(s);
    let before = if s == 0 { from } else { at(s - 1) };
    (now, (before != now).then_some(before))
}

/// A chart's mark: a braille dot cell or a block element (bars, shades).
fn mark(symbol: &str) -> bool {
    symbol.chars().next().is_some_and(|c| matches!(c, '\u{2800}'..='\u{28FF}' | '\u{2580}'..='\u{259F}'))
}

/// Hide the marks in the columns of `r` past the first `shown` and dim
/// those in the two before them. A whole trace changes nothing.
pub fn retrace(buf: &mut Buffer, r: Rect, shown: u16) {
    let r = r.intersection(buf.area);
    if shown >= r.width {
        return;
    }
    let edge = r.x + shown;
    for y in r.top()..r.bottom() {
        for x in edge.saturating_sub(2).max(r.x)..r.right() {
            if !mark(buf[(x, y)].symbol()) {
                continue;
            }
            if x < edge {
                buf[(x, y)].modifier.insert(Modifier::DIM);
            } else {
                let bg = buf[(x, y)].bg;
                buf[(x, y)].reset();
                buf[(x, y)].bg = bg;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retrace_draws_in_from_the_left_with_a_dim_trail_in_three_frames() {
        let cols: Vec<usize> = (0..4).map(|s| trace(30, RETRACE, 0, Some(s))).collect();
        assert_eq!(cols, [10, 20, 30, 30], "within 300 ms, one direction");
        assert_eq!(trace(30, RETRACE, 0, None), 30, "still: whole at once");

        let mut buf = Buffer::with_lines(["⡪⡪⡪⡪⡪⡪⡪█", "0┤ Sat 5"]);
        retrace(&mut buf, Rect::new(0, 0, 8, 2), 4);
        let text = |y: u16| -> String { (0..8).map(|x| buf[(x, y)].symbol()).collect() };
        assert_eq!(text(0), "⡪⡪⡪⡪    ");
        assert_eq!(text(1), "0┤ Sat 5", "words and the axis stay");
        assert!(buf[(3, 0)].modifier.contains(Modifier::DIM) && !buf[(1, 0)].modifier.contains(Modifier::DIM));
        assert!(!buf[(3, 1)].modifier.contains(Modifier::DIM), "words are never dimmed");
        let mut whole = Buffer::with_lines(["⡪⡪⡪⡪⡪⡪⡪⡪"]);
        retrace(&mut whole, Rect::new(0, 0, 8, 1), 8);
        assert!(!whole[(7, 0)].modifier.contains(Modifier::DIM), "a whole trace leaves no trail");
    }

    #[test]
    fn a_bracket_slides_in_four_steps_leaving_its_last_place_dim_a_frame() {
        let hop: Vec<(usize, Option<usize>)> = (0..5).map(|s| slide(0, 1, Some(s))).collect();
        assert_eq!(hop, [(1, Some(0)), (1, None), (1, None), (1, None), (1, None)]);
        let far: Vec<(usize, Option<usize>)> = (0..5).map(|s| slide(3, 0, Some(s))).collect();
        assert_eq!(far, [(2, Some(3)), (1, Some(2)), (0, Some(1)), (0, None), (0, None)]);
        assert_eq!(slide(3, 0, None), (0, None), "still: at rest at once");
        let steps: Vec<f64> = (0..5).map(|s| along(Some(s), SLIDE)).collect();
        assert_eq!(steps, [0.25, 0.5, 0.75, 1.0, 1.0]);
    }
}
