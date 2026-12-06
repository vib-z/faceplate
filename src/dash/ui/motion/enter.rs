//! Entrance: a panel's first data draws in once instead of popping in. Bars
//! grow from their baseline in eased eighths, rows arrive top down, a number
//! counts up from zero, all within half a second, in one direction, with no
//! bounce. Only the first data enters; an update settles from where it was.
//! Reduced motion and `--print` draw the rest frame at once.

use super::Tick;
use crate::dash::ui::Dash;
use crate::motion as m;

/// Frames an entrance takes: 500 ms.
pub const ENTER: u64 = 5;

/// How much of a shape is drawn `frames` into its entrance: eased, in
/// eighths, something from the first frame and all of it from the last.
pub fn drawn(frames: u64) -> f64 {
    if frames + 1 >= ENTER {
        1.0
    } else {
        m::q8(m::ease((frames + 1) as f64 / ENTER as f64)).max(0.125)
    }
}

/// How many of `n` rows show `frames` into a top-down entrance: every row
/// within `ENTER` frames, the first on the first frame.
pub fn rows_in(n: usize, frames: u64) -> usize {
    if frames + 1 >= ENTER {
        n
    } else {
        (n * (frames as usize + 1)).div_ceil(ENTER as usize)
    }
}

impl Dash {
    /// Frames into panel `i`'s entrance while its first data draws in;
    /// None at rest, after an update, and under reduced motion.
    pub(in crate::dash::ui) fn entering(&self, i: usize) -> Option<u64> {
        if self.panels[i].before.is_some() {
            return None;
        }
        self.since(i, self.tick()).filter(|s| *s < ENTER)
    }

    /// The share of panel `i`'s shape drawn: 1.0 at rest.
    pub(in crate::dash::ui) fn drawn_in(&self, i: usize) -> f64 {
        self.entering(i).map_or(1.0, drawn)
    }

    /// Frames since panel `i`'s data changed from data it already showed,
    /// while a changed number settles (300 ms); None otherwise.
    pub(in crate::dash::ui) fn updating(&self, i: usize, tick: Tick) -> Option<u64> {
        self.panels[i].before.as_ref()?;
        self.since(i, tick).filter(|s| *s < m::SETTLE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entrance_grows_in_eighths_one_way_and_rests_whole() {
        let seen: Vec<f64> = (0..8).map(drawn).collect();
        assert!(seen.windows(2).all(|w| w[0] <= w[1]), "one direction: {seen:?}");
        assert!(seen.iter().all(|v| (v * 8.0).fract() == 0.0), "eighths: {seen:?}");
        assert!(seen[0] > 0.0, "something shows on the first frame");
        assert!(seen[..ENTER as usize - 1].iter().all(|v| *v < 1.0), "{seen:?}");
        assert!(seen[ENTER as usize - 1..].iter().all(|v| *v == 1.0), "whole by the last frame: {seen:?}");
    }

    #[test]
    fn rows_arrive_top_down_and_all_within_the_entrance() {
        let seen: Vec<usize> = (0..6).map(|f| rows_in(12, f)).collect();
        assert_eq!(seen, [3, 5, 8, 10, 12, 12]);
        assert_eq!(rows_in(1, 0), 1, "one row shows at once");
        assert_eq!(rows_in(0, 0), 0);
    }
}
