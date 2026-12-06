//! cell-motion in Rust: minimal motion for terminals, designed from the cell
//! grid up. A port of the pure generators in vib-z/cell-motion (MIT, see
//! NOTICE). Every component is a function of time that lights cells.
//!
//! The rules, kept from cell-motion:
//! 1. One idea per component: a spinner that also shows progress lies.
//! 2. Direction needs a trail, not speed (`hand`, `comet`).
//! 3. Resolution goes where the information is: progress gets eighths,
//!    aliveness gets one cell.
//! 4. Rhythm, not flash: stepped, deterministic in `t`, nothing above 3 Hz.
//! 5. One colour plus dim. Final states are glyphs, so a capture still reads.
//! 6. Reduced motion rests on the most informative still frame, and the
//!    text says what the motion said.
//!
//! One clock serves every component: `frame()` counts 100 ms steps since the
//! process started, so drawing stays a pure function of (data, frame).

// The whole kit is ported and tested; the dashboard draws only part of it.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::sync::OnceLock;
use std::time::Instant;

/// One frame of the animation clock. The dashboard loop polls at this rate.
pub const FRAME_MS: u64 = 100;

static START: OnceLock<Instant> = OnceLock::new();

/// Frames since the process started.
pub fn frame() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 / FRAME_MS
}

/// A frame number in seconds.
pub fn secs(frame: u64) -> f64 {
    frame as f64 * FRAME_MS as f64 / 1000.0
}

/// `FACEPLATE_REDUCED_MOTION=1` (or true, yes, on; the old
/// `MCP_VIEW_REDUCED_MOTION` still works) freezes every animation.
pub fn reduced_by_env() -> bool {
    reduced(crate::views::env("REDUCED_MOTION").as_deref())
        || reduced(std::env::var("REDUCE_MOTION").ok().as_deref())
}

fn reduced(v: Option<&str>) -> bool {
    v.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

/// JavaScript's `Math.round` (halves go up), so frames match cell-motion's.
fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// `floor` of a time ratio, safe from `0.1 * 3 = 0.30000000000000004` drift.
fn step(v: f64) -> f64 {
    (v + 1e-9).floor()
}

pub fn ease(u: f64) -> f64 {
    u * u * (3.0 - 2.0 * u)
}

/// Quantise to eighths: the terminal's sub-cell resolution.
pub fn q8(v: f64) -> f64 {
    round(v * 8.0) / 8.0
}

pub fn clamp01(v: f64) -> f64 {
    if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
}

// ---------------------------------------------------------------------------
// Rotation
// ---------------------------------------------------------------------------

/// A lit dot grid: (x, y) to alpha in (0, 1].
pub type Lit = BTreeMap<(i32, i32), f64>;

/// A segment rasterised onto a w×h dot grid at angle `theta` (radians): a
/// needle through the centre, or a `hand` from it. The centre sits on a cell
/// corner, so a half-open band (-0.5, 0.5] picks one row; the needle is two
/// half-hands, which makes it a four-dot stair like Cursor's.
pub fn rotor(theta: f64, w: i32, h: i32, len: f64, hand: bool) -> Lit {
    let mut m = Lit::new();
    let (cx, cy) = (f64::from(w - 1) / 2.0, f64::from(h - 1) / 2.0);
    let snap = |v: f64| round(v * 1e6) / 1e6;
    let mut half = |th: f64, amin: f64| {
        let (ux, uy) = (th.cos(), th.sin());
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (f64::from(x) - cx, f64::from(y) - cy);
                let a = snap(dx * ux + dy * uy);
                let s = snap(-dx * uy + dy * ux);
                if s > -0.5 && s <= 0.5 && a >= amin && a <= len {
                    m.insert((x, y), 1.0);
                }
            }
        }
    };
    if hand {
        half(theta, -0.75);
    } else {
        half(theta, 0.0);
        half(theta + PI, 0.0);
    }
    m
}

/// `steps` positions per revolution of `period` seconds.
pub fn stepped_angle(t: f64, period: f64, steps: u32) -> f64 {
    step(t / period * f64::from(steps)) / f64::from(steps) * 2.0 * PI
}

/// The six outer dots of a braille cell, clockwise from the top left.
pub const COMET_RING: [(i32, i32); 6] = [(0, 0), (1, 0), (1, 1), (1, 2), (0, 2), (0, 1)];

/// Codex's comet: three dots round the six outer dots, head to tail fading.
pub fn comet(t: f64, period: f64) -> Lit {
    let i = step(t / period * 6.0) as usize % 6;
    let r = |k: usize| COMET_RING[k % 6];
    Lit::from([(r(i + 1), 1.0), (r(i), 0.55), (r(i + 5), 0.22)])
}

// ---------------------------------------------------------------------------
// One-dimensional
// ---------------------------------------------------------------------------

/// A bright head with a three-cell trail, sweeping and bouncing. An alpha per
/// cell; 0 is unlit.
pub fn scan(t: f64, cells: usize, period: f64) -> Vec<f64> {
    let u = (t / period) % 1.0;
    let x = ease(if u < 0.5 { u * 2.0 } else { 2.0 - u * 2.0 }) * (cells as f64 - 1.0);
    let d = if u < 0.5 { 1.0 } else { -1.0 };
    (0..cells)
        .map(|i| {
            let b = (x - i as f64) * d;
            if !(0.0..=3.0).contains(&b) {
                0.0
            } else {
                1.0 - b / 3.5
            }
        })
        .collect()
}

/// A determinate bar: each segment's fill in eighths. `value` is 0 to 1.
pub fn bar(value: f64, segments: usize) -> Vec<f64> {
    (0..segments)
        .map(|i| q8(clamp01(value * segments as f64 - i as f64)))
        .collect()
}

/// The last `bars` samples of a made-up signal, in eighths. Deterministic in t.
pub fn level(t: f64, bars: usize, seed: i64, rate: f64) -> Vec<f64> {
    (0..bars)
        .map(|i| {
            let k = (step(t * rate) as i64 - (bars as i64 - 1 - i as i64) + seed) as f64;
            q8(0.55 + 0.45 * (k * 0.9).sin() * (k * 0.37 + 1.0).sin())
        })
        .collect()
}

/// Three dots trading weight (0, 1 or 2 each).
pub fn thinking(t: f64, period: f64) -> [u8; 3] {
    [0, 1, 2].map(|i| {
        round((0.5 + 0.5 * (t / period * 2.0 * PI - f64::from(i) * 1.1).sin()) * 2.0) as u8
    })
}

/// A four-level shade at 0.4 Hz: 0 to 3.
pub fn breathe(t: f64, period: f64) -> u8 {
    round((0.5 + 0.5 * (t / period * 2.0 * PI).sin()) * 3.0) as u8
}

/// Up and down as eighths.
pub fn transfer(up: f64, down: f64) -> (f64, f64) {
    (q8(clamp01(up)), q8(clamp01(down)))
}

/// A quarter-moon phase: 0, 0.25, 0.5, 0.75 or 1.
pub fn moon(phase: f64) -> f64 {
    round(clamp01(phase) * 4.0) / 4.0
}

/// A travelling pulse whose brightness decays with the age (s) of the last
/// ping; at `stale` it is a flat, quiet line. Alphas per cell.
pub fn heartbeat(t: f64, cells: usize, period: f64, age: f64, stale: f64) -> Vec<f64> {
    let u = (t / period) % 1.0;
    let x = u * (cells as f64 + 3.0) - 3.0;
    let fresh = (1.0 - age / stale).max(0.15);
    (0..cells)
        .map(|i| {
            let b = x - i as f64;
            if !(0.0..=3.0).contains(&b) {
                0.14
            } else {
                0.14 + 0.86 * (1.0 - b / 3.2) * fresh
            }
        })
        .collect()
}

/// A symmetric meter, louder in the middle, in eighths.
pub fn listening(t: f64, bars: usize, rate: f64) -> Vec<f64> {
    let mid = (bars as f64 - 1.0) / 2.0;
    let k = step(t * rate);
    (0..bars)
        .map(|i| {
            let i = i as f64;
            let d = (i - mid).abs() / mid;
            q8(0.25
                + 0.75
                    * (1.0 - d)
                    * (0.55 + 0.45 * (k * 0.8 + i * 0.9).sin() * (k * 0.31 + 2.0).sin()))
        })
        .collect()
}

/// A value 0 to 1 as a dial angle from -135° to +135°, stepped.
pub fn gauge(value: f64, steps: u32) -> f64 {
    (-0.75 + 1.5 * round(clamp01(value) * f64::from(steps)) / f64::from(steps)) * PI
}

/// A one-shot ring: step 0 to 3 in the first 0.6 s of each `every`, else -1.
pub fn ping(t: f64, every: f64) -> i32 {
    let u = (t % every) / 0.6;
    if u < 1.0 { step(u * 4.0) as i32 } else { -1 }
}

/// The queue head's swell (0 to 1) at `rate` items a second.
pub fn queue(t: f64, rate: f64) -> f64 {
    q8(1.0 - (t * rate) % 1.0)
}

/// Stepped interpolation for tickers, toggles and dials: `from` to `to` in
/// `steps` eased increments as `u` goes 0 to 1.
pub fn step_to(from: f64, to: f64, u: f64, steps: u32) -> f64 {
    from + (to - from) * (round(ease(clamp01(u)) * f64::from(steps)) / f64::from(steps))
}

// ---------------------------------------------------------------------------
// Text renderers
// ---------------------------------------------------------------------------

const BRAILLE_BITS: [[u32; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

/// A lit w×h dot grid as braille, w/2 cells wide and h/4 rows tall. A dot is
/// on when its alpha is over `threshold`.
pub fn braille(lit: &Lit, w: i32, h: i32, threshold: f64) -> String {
    let mut rows = vec![];
    for cy in (0..h).step_by(4) {
        let mut row = String::new();
        for cx in (0..w).step_by(2) {
            let mut bits = 0;
            for (y, line) in BRAILLE_BITS.iter().enumerate() {
                for (x, bit) in line.iter().enumerate() {
                    if lit.get(&(cx + x as i32, cy + y as i32)).copied().unwrap_or(0.0) > threshold
                    {
                        bits |= bit;
                    }
                }
            }
            row.push(char::from_u32(0x2800 + bits).unwrap_or(' '));
        }
        rows.push(row);
    }
    rows.join("\n")
}

pub const EIGHTHS_H: [&str; 9] = [" ", "▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];
pub const EIGHTHS_V: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
pub const SHADES: [&str; 5] = [" ", "░", "▒", "▓", "█"];
pub const MOONS: [&str; 5] = ["○", "◔", "◑", "◕", "●"];
pub const DOTS3: [&str; 3] = ["·", "•", "●"];

/// A progress bar in eighths, `width` cells, padded with spaces.
pub fn bar_text(value: f64, width: usize) -> String {
    let v = clamp01(value) * width as f64;
    let f = v.floor() as usize;
    let mut s = "█".repeat(f);
    if f < width {
        s.push_str(EIGHTHS_H[round((v - f as f64) * 8.0) as usize]);
    }
    s + &" ".repeat(width.saturating_sub(f + 1))
}

/// A meter: the eighths bar, then a shade track so an empty meter still shows
/// its length. Returns (fill, track); colour them apart. Always `width` cells.
pub fn meter_text(value: f64, width: usize) -> (String, String) {
    let v = clamp01(value) * width as f64;
    let f = v.floor() as usize;
    let part = if f < width {
        round((v - f as f64) * 8.0) as usize
    } else {
        0
    };
    let mut fill = "█".repeat(f);
    if part > 0 {
        fill.push_str(EIGHTHS_H[part]);
    }
    let n = fill.chars().count();
    (fill, SHADES[1].repeat(width.saturating_sub(n)))
}

/// Vertical eighths, one cell per level; a zero still shows the floor (▁).
pub fn level_text(levels: &[f64]) -> String {
    levels
        .iter()
        .map(|v| EIGHTHS_V[(round(v * 8.0) as usize).clamp(1, 8)])
        .collect()
}

/// Alphas as shades; 0 is a space.
pub fn scan_text(alphas: &[f64]) -> String {
    alphas
        .iter()
        .map(|a| {
            if *a <= 0.0 {
                " "
            } else {
                SHADES[(round(a * 4.0) as usize).clamp(1, 4)]
            }
        })
        .collect()
}

pub fn thinking_text(w: [u8; 3]) -> String {
    w.iter().map(|i| DOTS3[usize::from(*i).min(2)]).collect()
}

/// cell-motion's Toggle in two braille cells: a thin track and a knob one
/// dot column wide at one of four places, 0 (off) to 3 (on), so a flip
/// moves in four steps.
pub fn toggle(place: usize) -> String {
    let k = place.min(3);
    // Dot bits by column: the knob fills all four rows, the track the middle two.
    let col = |c: usize| match (c == k, c % 2 == 0) {
        (true, true) => 0x47,
        (true, false) => 0xB8,
        (false, true) => 0x06,
        (false, false) => 0x30,
    };
    (0..2)
        .filter_map(|cell| char::from_u32(0x2800 + col(2 * cell) + col(2 * cell + 1)))
        .collect()
}

/// cell-motion's Thinking as three cells (`·•●` rolling, 1.2 s): the mark for
/// work in flight with no progress to show, such as an agent that is working.
pub fn thinking_cells(t: f64) -> String {
    thinking_text(thinking(t, 1.2))
}

pub fn breathe_text(lvl: u8) -> &'static str {
    SHADES[1 + usize::from(lvl).min(3)]
}

pub fn moon_text(phase: f64) -> &'static str {
    MOONS[round(moon(phase) * 4.0) as usize]
}

// ---------------------------------------------------------------------------
// Terminal frames: one string per instant
// ---------------------------------------------------------------------------

/// Cursor's two-cell braille needle (`cells` = 1), or the 2×2-cell radar.
pub fn needle(t: f64, period: f64, steps: u32, cells: i32) -> String {
    let w = 4 * cells;
    braille(
        &rotor(stepped_angle(t, period, steps), w, w, 1.1 * 2.0 * f64::from(cells), false),
        w,
        w,
        0.3,
    )
}

/// The one-sided needle: it shows which way it turns.
pub fn hand(t: f64, period: f64, steps: u32, cells: i32) -> String {
    let w = 4 * cells;
    braille(
        &rotor(stepped_angle(t, period, steps), w, w, 1.1 * 2.0 * f64::from(cells), true),
        w,
        w,
        0.3,
    )
}

/// One braille cell: Codex's ⠋⠙⠸⠴⠦⠇ exactly.
pub fn comet_cell(t: f64, period: f64) -> String {
    let lit: Lit = comet(t, period)
        .into_iter()
        .map(|(k, a)| (k, if a > 0.2 { 1.0 } else { 0.0 }))
        .collect();
    braille(&lit, 2, 3, 0.3)
}

/// A pulse that dims with the age of the last ping; flat and quiet at `stale`.
pub fn heartbeat_text(t: f64, cells: usize, period: f64, age: f64, stale: f64) -> String {
    scan_text(&heartbeat(t, cells, period, age, stale))
}

// ---------------------------------------------------------------------------
// New components in cell-motion's spirit
// ---------------------------------------------------------------------------

/// The check draws itself once, a stroke a frame, and stays as a glyph.
pub const CHECK_DRAW: [&str; 4] = ["⠄", "⢄", "⢤", "⢼"];
pub const CHECK: &str = "✓";

/// The check `frames` after it was earned.
pub fn check(frames: u64) -> &'static str {
    CHECK_DRAW.get(frames as usize).copied().unwrap_or(CHECK)
}

/// Ping, in one cell: a ring four steps out, two frames a step, then gone.
pub const PING: [&str; 4] = ["·", "∘", "○", "◌"];

/// The ping `frames` after an arrival; None once it has passed.
pub fn ping_glyph(frames: u64) -> Option<&'static str> {
    PING.get(frames as usize / 2).copied()
}

/// A ring of dots on a w×h grid, clockwise from twelve o'clock; `frac` of
/// them lit (rounded up, so any time left shows a dot). A 4×4 grid gives the
/// twelve dots of a clock face in two cells.
pub fn ring(frac: f64, w: i32, h: i32) -> Lit {
    let (cx, cy) = (f64::from(w - 1) / 2.0, f64::from(h - 1) / 2.0);
    let outer = cx.min(cy) + 0.25;
    let inner = outer - if w <= 4 { 1.0 } else { 1.3 };
    let mut dots: Vec<(f64, (i32, i32))> = vec![];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (f64::from(x) - cx, f64::from(y) - cy);
            let d = dx.hypot(dy);
            if (w <= 4 && d > inner) || (d > inner && d <= outer + 0.5) {
                dots.push(((dx.atan2(-dy)).rem_euclid(2.0 * PI), (x, y)));
            }
        }
    }
    dots.sort_by(|a, b| a.0.total_cmp(&b.0));
    let lit = (clamp01(frac) * dots.len() as f64 - 1e-9).ceil().max(0.0) as usize;
    dots.into_iter().take(lit).map(|(_, k)| (k, 1.0)).collect()
}

/// How many dots `ring` has on a w×h grid.
pub fn ring_len(w: i32, h: i32) -> usize {
    ring(1.0, w, h).len()
}

/// A marquee's offset into a looped strip `len` cells long, shown `view`
/// cells wide: one cell every other frame, none when it fits.
pub fn marquee(len: usize, view: usize, frame: u64) -> usize {
    if len <= view || len == 0 {
        0
    } else {
        (frame / 2) as usize % len
    }
}

/// How many of `len` characters a typewriter shows `frames` after it started
/// at `from`: a calm chunk a frame, done within about 1.2 s.
pub fn reveal(from: usize, len: usize, frames: u64) -> usize {
    let rate = (len.saturating_sub(from)).div_ceil(12).max(4);
    (from + rate * frames as usize).min(len)
}

/// The only blink allowed: a caret at 1 Hz with hard steps.
pub fn caret(t: f64) -> bool {
    step(t * 2.0) as u64 % 2 == 0
}

/// Frames a changed number takes to settle, and a changed value stays BOLD:
/// 300 ms, inside the research report's 320 ms for a ticker.
pub const SETTLE: u64 = 3;

/// A number settling on a new value in eased eighths, there within `SETTLE`.
/// It starts on `from` and ends on `to` exactly, and every frame between
/// two finite ends is finite. It never shows more decimals than its ends
/// hold: between two whole counts it stays whole, between two prices it
/// keeps the cents.
pub fn settle(from: f64, to: f64, frames: u64) -> f64 {
    if frames >= SETTLE || !from.is_finite() || !to.is_finite() {
        return to;
    }
    if frames == 0 {
        return from;
    }
    // Each end weighted: `to - from` can overflow, and adding it back can
    // lose `to`.
    let k = step_to(0.0, 1.0, frames as f64 / SETTLE as f64, 8);
    let v = from * (1.0 - k) + to * k;
    let scale = 10f64.powi(places(from).max(places(to)));
    let rounded = (v * scale).round() / scale;
    if rounded.is_finite() { rounded } else { v }
}

/// The decimal places `v` is written with, up to fifteen. A digit counts
/// against the value's own size, so 0.0000005 has seven.
fn places(v: f64) -> i32 {
    (0..15)
        .find(|&d| {
            let x = v * 10f64.powi(d);
            (x.round() - x).abs() <= x.abs() * 1e-9
        })
        .unwrap_or(15)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review finding 10: the review's own inputs at frames 0 to 4. Each
    /// frame is finite, starts on `from` and ends exactly on `to`.
    #[test]
    fn settle_keeps_its_ends_and_stays_finite() {
        let frames = |from: f64, to: f64| (0..=4).map(|f| settle(from, to, f)).collect::<Vec<f64>>();
        let tiny = frames(0.0, 0.0000005);
        assert_eq!((tiny[0], tiny[3], tiny[4]), (0.0, 0.0000005, 0.0000005), "{tiny:?}");
        assert!(tiny[1] > 0.0 && tiny[1] < tiny[2] && tiny[2] < 0.0000005, "between, rising: {tiny:?}");
        let down = frames(1e16, 1.0);
        assert_eq!((down[0], down[3], down[4]), (1e16, 1.0, 1.0), "{down:?}");
        let wide = frames(-1e308, 1e308);
        assert!(wide.iter().all(|v| v.is_finite()), "{wide:?}");
        assert_eq!((wide[0], wide[3], wide[4]), (-1e308, 1e308, 1e308));
        assert!(wide.windows(2).all(|w| w[0] <= w[1]), "{wide:?}");
        // The review's controls still land, on the decimals their ends hold.
        let mixed = frames(-12.35, 2.10);
        assert_eq!((mixed[0], mixed[3]), (-12.35, 2.10));
        assert!(mixed[1..3].iter().all(|v| ((v * 100.0).round() - v * 100.0).abs() < 1e-9), "{mixed:?}");
        let whole = frames(-40.0, -7.0);
        assert_eq!((whole[0], whole[3]), (-40.0, -7.0));
        assert!(whole.iter().all(|v| v.fract() == 0.0), "{whole:?}");
    }

    /// Frames at (i / n) * seconds, as cell-motion's `tui.bake` samples them.
    fn bake(f: impl Fn(f64) -> String, n: usize, seconds: f64) -> Vec<String> {
        (0..n).map(|i| f(i as f64 / n as f64 * seconds)).collect()
    }

    fn dots(s: &str) -> u32 {
        s.chars()
            .map(|c| (c as u32).saturating_sub(0x2800).count_ones())
            .sum()
    }

    // The expected frames below were baked from cell-motion's own build
    // (`tui.bake` in dist/terminal), so these pin the port to the original.

    #[test]
    fn eighths_quantisation() {
        assert_eq!(q8(0.3), 0.25);
        assert_eq!(q8(0.33), 0.375);
        assert_eq!(q8(1.0), 1.0);
    }

    #[test]
    fn bar_fills_segments_in_eighths() {
        assert_eq!(bar(0.5, 4), [1.0, 1.0, 0.0, 0.0]);
        let g = bar(0.66, 24);
        assert_eq!(g.iter().filter(|x| **x == 1.0).count(), 15);
        assert_eq!(g[15], 0.875);
        assert_eq!(bar_text(0.5, 4), "██  ");
        assert_eq!(bar_text(0.66, 4).chars().count(), 4);
        let want = ["          ", "▎         ", "███▎      ", "█████     ", "██████▋   ", "██████████", "██████████"];
        for (v, w) in [0.0, 0.02, 0.33, 0.5, 0.66, 0.999, 1.0].iter().zip(want) {
            assert_eq!(bar_text(*v, 10), w, "{v}");
        }
    }

    #[test]
    fn needle_matches_cell_motion_and_cursor() {
        let frames = bake(|t| needle(t, 1.2, 12, 1), 12, 1.2);
        assert_eq!(
            frames,
            ["⠒⠤", "⠒⠤", "⠘⡄", "⢠⠃", "⢠⠃", "⠤⠒", "⠒⠤", "⠒⠤", "⠘⡄", "⢠⠃", "⢠⠃", "⠤⠒"]
        );
        let eight = bake(|t| needle(t, 0.8, 8, 1), 8, 0.8);
        assert_eq!(eight, ["⠒⠤", "⠑⢄", "⢠⠃", "⡠⠊", "⠒⠤", "⠑⢄", "⢠⠃", "⡠⠊"]);
        assert!(eight.iter().all(|f| f.chars().count() == 2), "two cells wide");
        assert!(eight.iter().all(|f| dots(f) == 4), "four dots at every angle");
        let radar = needle(0.3, 1.2, 12, 2);
        assert_eq!(radar, "⠀⠀⡇⠀\n⠀⢸⠀⠀");
    }

    #[test]
    fn hand_is_asymmetric_and_needle_is_symmetric() {
        let theta = stepped_angle(0.3, 1.2, 12);
        assert_eq!(rotor(theta, 4, 4, 2.2, false), rotor(theta + PI, 4, 4, 2.2, false));
        assert_ne!(rotor(theta, 4, 4, 2.2, true), rotor(theta + PI, 4, 4, 2.2, true));
        assert_eq!(
            bake(|t| hand(t, 0.8, 8, 1), 8, 0.8),
            ["⠠⠤", "⠐⢄", "⢰⠀", "⡠⠂", "⠒⠂", "⠑⠄", "⠀⠇", "⠠⠊"]
        );
    }

    #[test]
    fn comet_is_codexs_dots_spinner() {
        assert_eq!(bake(|t| comet_cell(t, 0.6), 6, 0.6).concat(), "⠋⠙⠸⠴⠦⠇");
        let lit = comet(0.0, 0.8);
        assert_eq!(lit.len(), 3);
        assert_eq!(lit.get(&(1, 0)), Some(&1.0), "head at frame 0");
    }

    #[test]
    fn scan_has_one_head_and_a_trail_and_bounces() {
        let a = scan(0.2, 12, 1.6);
        let head = a.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).unwrap().0;
        assert!(head > 0 && head < 11);
        assert!(a.iter().filter(|v| **v > 0.0).count() <= 4, "head and ≤3 trail cells");
        assert_eq!(
            bake(|t| scan_text(&scan(t, 12, 1.6)), 16, 1.6),
            [
                "█           ", "▓           ", "▒▓          ", " ░▒▓        ", "   ░▒▓      ",
                "     ░▒▓    ", "       ░▓█  ", "        ░▒▓ ", "           █", "           ▓",
                "          ▓▒", "        ▓▒░ ", "      ▓▒░   ", "    ▓▒░     ", "  █▓░       ",
                " ▓▒░        "
            ]
        );
    }

    #[test]
    fn moon_phases_are_quarters() {
        let got: Vec<f64> = [0.0, 0.1, 0.3, 0.6, 0.9, 1.0].into_iter().map(moon).collect();
        assert_eq!(got, [0.0, 0.0, 0.25, 0.5, 1.0, 1.0]);
        assert_eq!(moon_text(0.5), "◑");
        assert_eq!(
            bake(|t| moon_text((t / 1.5) % 1.0).into(), 15, 1.5).concat(),
            "○○◔◔◔◔◑◑◑◑◕◕◕◕●"
        );
    }

    #[test]
    fn thinking_breathe_and_level_match() {
        assert_eq!(
            bake(|t| thinking_text(thinking(t, 1.2)), 12, 1.2),
            ["•··", "●··", "●•·", "●•·", "●●•", "●●•", "•●●", "·●●", "·•●", "·•●", "··•", "··•"]
        );
        assert_ne!(thinking(0.0, 1.2), thinking(0.3, 1.2));
        assert_eq!(
            bake(|t| breathe_text(breathe(t, 2.5)).into(), 25, 2.5).concat(),
            "▓▓▓███████▓▓▓▒▒▒░░░░░░░▒▒"
        );
        let l = level(1.0, 8, 0, 8.0);
        assert_eq!(l, [0.875, 1.0, 0.75, 0.375, 0.375, 0.625, 0.5, 0.25]);
        assert_eq!(level_text(&l), "▇█▆▃▃▅▄▂");
        assert_eq!(level_text(&listening(0.5, 9, 12.0)), "▂▃▃▃▄▄▄▃▂");
    }

    #[test]
    fn gauge_ping_queue_and_step_to() {
        assert!((gauge(0.0, 24) + 0.75 * PI).abs() < 1e-9);
        assert!((gauge(1.0, 24) - 0.75 * PI).abs() < 1e-9);
        assert_eq!(gauge(0.51, 24), gauge(0.5, 24));
        let pings: Vec<i32> = (0..10).map(|i| ping(i as f64 / 10.0, 3.0)).collect();
        assert_eq!(pings, [0, 0, 1, 2, 2, 3, -1, -1, -1, -1]);
        let q: Vec<f64> = (0..10).map(|i| queue(i as f64 / 10.0, 1.2)).collect();
        assert_eq!(q, [1.0, 0.875, 0.75, 0.625, 0.5, 0.375, 0.25, 0.125, 0.0, 0.875]);
        let s: Vec<f64> = (0..9).map(|i| step_to(0.0, 100.0, i as f64 / 8.0, 8)).collect();
        assert_eq!(s, [0.0, 0.0, 12.5, 37.5, 50.0, 62.5, 87.5, 100.0, 100.0]);
        assert_eq!(transfer(0.34, 2.0), (0.375, 1.0));
    }

    #[test]
    fn braille_encodes_a_full_cell() {
        let lit: Lit = (0..4)
            .flat_map(|y| (0..2).map(move |x| ((x, y), 1.0)))
            .collect();
        assert_eq!(braille(&lit, 2, 4, 0.3), "⣿");
    }

    #[test]
    fn meter_is_eighths_on_a_track_always_full_width() {
        assert_eq!(meter_text(0.0, 4), ("".into(), "░░░░".into()));
        assert_eq!(meter_text(0.5, 4), ("██".into(), "░░".into()));
        assert_eq!(meter_text(1.0, 4), ("████".into(), "".into()));
        assert_eq!(meter_text(0.02, 10).0, "▎", "2% is still a visible sliver");
        for v in [0.0, 0.02, 0.33, 0.5, 0.999, 1.0, 1.7, -1.0, f64::NAN] {
            let (a, b) = meter_text(v, 10);
            assert_eq!(a.chars().count() + b.chars().count(), 10, "{v}");
        }
        assert_eq!(meter_text(0.34, 10), ("███▍".into(), "░░░░░░".into()));
    }

    #[test]
    fn heartbeat_pulses_when_fresh_and_lies_flat_when_stale() {
        assert_eq!(heartbeat_text(0.8, 6, 1.6, 6.0, 6.0), "░░░░░░");
        assert!(heartbeat_text(0.8, 6, 1.6, 0.0, 6.0).contains(['▒', '▓', '█']));
        assert_eq!(
            bake(|t| heartbeat_text(t, 8, 1.6, 0.0, 6.0), 16, 1.6)[5..10],
            ["█░░░░░░░", "▓█░░░░░░", "▒▓░░░░░░", "░▒▓░░░░░", "░▒▓█░░░░"]
        );
        assert_eq!(
            bake(|t| heartbeat_text(t, 8, 1.6, 3.0, 6.0), 16, 1.6)[5..10],
            ["▒░░░░░░░", "▒▒░░░░░░", "░▒░░░░░░", "░░▒░░░░░", "░░▒▒░░░░"]
        );
    }

    #[test]
    fn new_components_step_and_end_on_glyphs() {
        let drawn: Vec<&str> = (0..6).map(check).collect();
        assert_eq!(drawn, ["⠄", "⢄", "⢤", "⢼", "✓", "✓"]);
        let pinged: Vec<Option<&str>> = (0..10).map(ping_glyph).collect();
        assert_eq!(pinged[0], Some("·"));
        assert_eq!(pinged[7], Some("◌"));
        assert_eq!(pinged[8], None, "one-shot: gone after four steps");
        assert_eq!(ring_len(4, 4), 12, "a clock face: twelve dots in two cells");
        assert_eq!(braille(&ring(1.0, 4, 4), 4, 4, 0.3), "⣏⣹");
        assert_eq!(ring(0.5, 4, 4).len(), 6);
        assert_eq!(ring(0.01, 4, 4).len(), 1, "any time left shows a dot");
        assert!(ring(0.0, 4, 4).is_empty());
        assert!(ring_len(8, 8) >= 20);
        assert_eq!(marquee(10, 20, 99), 0, "no scroll when it fits");
        assert_eq!(marquee(30, 20, 6), 3);
        assert_eq!(marquee(30, 20, 62), 1, "loops");
        assert_eq!(reveal(0, 100, 0), 0);
        assert_eq!(reveal(0, 100, 12), 100, "done in 1.2 s");
        assert_eq!(reveal(90, 100, 1), 94, "new text only, at least four a frame");
        assert!(caret(0.0) && !caret(0.5) && caret(1.0));
        assert_eq!(settle(0.0, 100.0, 0), 0.0);
        let path: Vec<f64> = (0..=SETTLE).map(|f| settle(0.0, 100.0, f)).collect();
        assert!(path.windows(2).all(|w| w[0] <= w[1]), "monotone: {path:?}");
        assert!(path.iter().all(|v| (v / 12.5).fract() == 0.0), "eighths: {path:?}");
        assert_eq!(settle(10.0, 20.0, SETTLE), 20.0);
    }

    #[test]
    fn toggle_moves_its_knob_in_four_steps() {
        let all: Vec<String> = (0..4).map(toggle).collect();
        assert_eq!(all, ["⡷⠶", "⢾⠶", "⠶⡷", "⠶⢾"]);
        assert_eq!(toggle(9), "⠶⢾");
    }
}
