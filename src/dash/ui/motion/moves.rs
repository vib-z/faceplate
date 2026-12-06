//! Motion for things that move between places: a digit that rolls to its
//! new value, a pulse that travels a path once, a slide between two
//! positions, a path that traces itself in, and a row that fades out.
//!
//! Each is a pure function of the frames since the change (`s`, 100 ms a
//! frame) and returns its rest value once done, so reduced motion and
//! `--print` (which pass no frames) draw the still frame. Steps are
//! quantised, as cell-motion asks: a roll in four steps, a pulse in five, a
//! turn in six.

/// Steps a roll, a slide or a settle takes: four within 300 ms.
pub const STEPS: u64 = 4;

/// How far along a change is after `s` frames of `steps`: 1/steps on the
/// first frame, 1 once done. `None` (still) is done.
pub fn along(s: Option<u64>, steps: u64) -> f64 {
    match s {
        Some(s) if s + 1 < steps => (s + 1) as f64 / steps.max(1) as f64,
        _ => 1.0,
    }
}

/// An odometer digit: where the wheel stands `s` frames after it began to
/// turn from `from` to `to`, as a digit position (a fraction is between two
/// digits). Up for a rise, through the digits between (9 wraps to 0); down
/// for a fall. Four steps, then the new digit.
pub fn roll(from: u8, to: u8, up: bool, s: Option<u64>) -> f64 {
    let (a, b) = (f64::from(from % 10), f64::from(to % 10));
    let d = if up {
        (b - a).rem_euclid(10.0)
    } else {
        -(a - b).rem_euclid(10.0)
    };
    (a + d * along(s, STEPS)).rem_euclid(10.0)
}

/// A pulse travelling a path of `len` cells once, `steps` steps after a
/// change: the cell its head is on, or None once it has arrived (or when
/// still). The caller draws a two-cell trail behind the head.
pub fn travel(len: usize, steps: u64, s: Option<u64>) -> Option<usize> {
    let s = s?;
    if len == 0 || s >= steps {
        return None;
    }
    let u = (s + 1) as f64 / steps as f64;
    Some(((u * (len - 1) as f64).round() as usize).min(len - 1))
}

/// The two trail cells behind a pulse's head, nearest first.
pub fn trail(head: usize) -> [Option<usize>; 2] {
    [head.checked_sub(1), head.checked_sub(2)]
}

/// How many of `len` cells a path shows `s` frames into its entrance,
/// drawn over `frames` frames, starting after `delay` frames. Still: all.
pub fn trace(len: usize, frames: u64, delay: u64, s: Option<u64>) -> usize {
    let Some(s) = s else { return len };
    if s < delay {
        return 0;
    }
    let u = ((s - delay + 1) as f64 / frames.max(1) as f64).min(1.0);
    ((u * len as f64).ceil() as usize).min(len)
}

/// A row that left: shades for three frames after the change, then gone.
pub fn fade(s: Option<u64>) -> Option<&'static str> {
    ["▓", "▒", "░"].get(s? as usize).copied()
}

/// The shimmer on a word while work streams: one letter a step brighter,
/// left to right at 3 Hz, with a rest of two steps between sweeps. The
/// letter lit at time `t` (seconds), or None in the rest.
pub fn shimmer(t: f64, len: usize) -> Option<usize> {
    let k = ((t * 3.0) + 1e-9).floor() as usize % (len + 2);
    (k < len).then_some(k)
}

/// The angle (degrees) a turn stands at `s` frames into a turn of `steps`
/// steps from `from` to `to`, the short way round, eased.
pub fn turn(from: f64, to: f64, steps: u64, s: Option<u64>) -> f64 {
    let d = (to - from + 540.0).rem_euclid(360.0) - 180.0;
    let u = along(s, steps);
    from + d * crate::motion::ease(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_digit_rolls_through_the_digits_between_in_four_steps() {
        let up: Vec<f64> = (0..5).map(|s| roll(1, 9, true, Some(s))).collect();
        assert_eq!(up, [3.0, 5.0, 7.0, 9.0, 9.0]);
        // A rise past 9 wraps through 0; a fall goes down.
        assert_eq!(roll(8, 2, true, Some(1)), 0.0);
        let down: Vec<f64> = (0..4).map(|s| roll(5, 1, false, Some(s))).collect();
        assert_eq!(down, [4.0, 3.0, 2.0, 1.0]);
        // Still draws the new digit at once.
        assert_eq!(roll(1, 9, true, None), 9.0);
    }

    #[test]
    fn a_pulse_travels_once_and_rests() {
        let heads: Vec<Option<usize>> = (0..7).map(|s| travel(11, 5, Some(s))).collect();
        assert_eq!(heads, [Some(2), Some(4), Some(6), Some(8), Some(10), None, None]);
        assert_eq!(travel(11, 5, None), None);
        assert_eq!(travel(0, 5, Some(0)), None);
        assert_eq!(trail(6), [Some(5), Some(4)]);
        assert_eq!(trail(0), [None, None]);
    }

    #[test]
    fn a_trace_draws_in_after_its_delay_and_still_draws_whole() {
        let shown: Vec<usize> = (0..6).map(|s| trace(10, 4, 1, Some(s))).collect();
        assert_eq!(shown, [0, 3, 5, 8, 10, 10]);
        assert_eq!(trace(10, 4, 1, None), 10);
    }

    #[test]
    fn fades_shimmers_and_turns_step() {
        assert_eq!(
            (0..4).map(|s| fade(Some(s))).collect::<Vec<_>>(),
            [Some("▓"), Some("▒"), Some("░"), None]
        );
        assert_eq!(fade(None), None);
        let lit: Vec<Option<usize>> = (0..8).map(|k| shimmer(k as f64 / 3.0, 3)).collect();
        assert_eq!(lit, [Some(0), Some(1), Some(2), None, None, Some(0), Some(1), Some(2)]);
        // The short way round: 350 to 10 goes up through 0.
        assert_eq!(turn(350.0, 10.0, 6, None), 370.0);
        assert!(turn(350.0, 10.0, 6, Some(2)) > 350.0);
        assert_eq!(along(Some(0), 2), 0.5);
        assert_eq!(along(Some(1), 2), 1.0);
    }
}
