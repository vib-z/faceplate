//! Which panels show at a size, where, and how tall. Pure: the panels' needs
//! and the box go in, a plan comes out, so every decision is testable.
//!
//! When the panels do not fit, the plan degrades in a fixed order, checking
//! after each step: every panel at its comfortable minimum; priority 3 panels
//! fold into the "more" line; numbers move into a one-line strip; priority 2
//! panels collapse to one-line summaries, then fold; priority 1 panels
//! collapse. The focused panel never collapses or folds (the accordion), and
//! whatever still does not fit scrolls.

use super::spec::Size;

/// Width tiers, lowest first (`Ord` follows this order).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mode {
    /// Under 40 columns or 6 rows: one column; what does not fit stacks as
    /// one-line summaries around the focused panel.
    Tiny,
    /// 40 to 79 columns, or a tall narrow pane: one column; numbers two to a row.
    Narrow,
    /// 80 to 119 columns: two columns; full panels take the whole row and
    /// small numbers stay four to a row.
    Columns,
    /// 120 columns and up, or a short wide pane: the spec's 12-column grid.
    Grid,
}

impl Mode {
    /// The tier for a body `w` by `h` (research section 2, rules 2 to 4).
    pub fn of(w: u16, h: u16) -> Mode {
        if w < 40 || h < 6 {
            Mode::Tiny
        } else if w < 80 || (w <= 84 && h >= 44) {
            Mode::Narrow
        } else if w >= 120 || u32::from(w) >= 4 * u32::from(h) {
            Mode::Grid
        } else {
            Mode::Columns
        }
    }

    /// Like `of`, but a pane dragged narrower keeps its wider tier until it
    /// is 2 columns past the threshold, so the layout does not flap.
    pub fn settle(prev: Option<Mode>, w: u16, h: u16) -> Mode {
        let now = Mode::of(w, h);
        match prev {
            Some(p) if now < p && Mode::of(w.saturating_add(2), h) >= p => p,
            _ => now,
        }
    }

    /// For `--print`, drawn as tall as it needs: the width decides alone.
    pub fn of_width(w: u16) -> Mode {
        Mode::of(w, 40)
    }

    /// A panel's width in twelfths of the row.
    fn span(self, need: &Need) -> u16 {
        self.span_of(need.size, need.number)
    }

    fn span_of(self, size: Size, number: bool) -> u16 {
        match self {
            Mode::Tiny => 12,
            Mode::Narrow if number => 6,
            Mode::Narrow => 12,
            // Spec sizes are twelfths: small 3, medium 4, large 6, full 12.
            // Numbers keep four to a row (a tile reads at 20 columns); other
            // panels need about 30, so they take half.
            Mode::Columns => match size {
                Size::Small if number => 3,
                Size::Full => 12,
                _ => 6,
            },
            Mode::Grid => size.span(),
        }
    }
}

/// What one panel asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Need {
    pub size: Size,
    /// 1 always shown, 2 the default, 3 first to go.
    pub priority: u8,
    /// A number panel (kpi, gauge): it can sit in the strip.
    pub number: bool,
    /// Rows for its full form with all its data.
    pub natural: u16,
    /// The fewest rows its full form is comfortable in.
    pub min: u16,
    /// The most rows it can use when the screen has room.
    pub max: u16,
    /// Rows that show every one of its items; fewer cut some. 0 for a kind
    /// that does not cut items.
    pub whole: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Natural,
    Min,
    /// A one-line summary on a row of its own.
    Line,
    Strip,
    Folded,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Each panel and its width in twelfths.
    pub panels: Vec<(usize, u16)>,
    pub height: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub mode: Mode,
    /// Number panels drawn as `label value` pairs on one line at the top.
    pub strip: Vec<usize>,
    pub rows: Vec<Row>,
    /// Panels named on the "more" line at the bottom.
    pub folded: Vec<usize>,
}

impl Plan {
    /// Rows the whole plan takes, strip and "more" line included.
    pub fn height(&self) -> u16 {
        u16::from(!self.strip.is_empty())
            + self.rows.iter().map(|r| r.height).sum::<u16>()
            + u16::from(!self.folded.is_empty())
    }

    /// The panels drawn as panels, top to bottom.
    #[cfg(test)]
    pub fn in_rows(&self) -> impl Iterator<Item = usize> + '_ {
        self.rows
            .iter()
            .flat_map(|r| r.panels.iter().map(|(i, _)| *i))
    }
}

fn height(need: &Need, level: Level) -> u16 {
    match level {
        Level::Natural => need.natural.max(1),
        Level::Min => need.min.min(need.natural).max(1),
        Level::Line => 1,
        Level::Strip | Level::Folded => 0,
    }
}

fn build(needs: &[Need], levels: &[Level], mode: Mode) -> Plan {
    let mut rows: Vec<Row> = vec![];
    let mut used = 12;
    let mut strip = vec![];
    let mut folded = vec![];
    for (i, (need, level)) in needs.iter().zip(levels).enumerate() {
        match level {
            Level::Strip => strip.push(i),
            Level::Folded => folded.push(i),
            Level::Line => {
                rows.push(Row {
                    panels: vec![(i, 12)],
                    height: 1,
                });
                used = 12; // the next panel starts a new row
            }
            Level::Natural | Level::Min => {
                let span = mode.span(need);
                if used + span > 12 {
                    rows.push(Row {
                        panels: vec![],
                        height: 0,
                    });
                    used = 0;
                }
                let row = rows.last_mut().expect("pushed");
                row.panels.push((i, span));
                row.height = row.height.max(height(need, *level));
                used += span;
            }
        }
    }
    Plan {
        mode,
        strip,
        rows,
        folded,
    }
}

/// `build(..).height()` without building: `plan` asks it at every step of
/// its ladder, so a board of n panels asks it about n times.
fn tall(needs: &[Need], levels: &[Level], mode: Mode) -> u16 {
    let (mut total, mut row, mut used) = (0, 0, 12);
    let (mut strip, mut folded) = (false, false);
    for (need, level) in needs.iter().zip(levels) {
        match level {
            Level::Strip => strip = true,
            Level::Folded => folded = true,
            Level::Line => {
                total += row;
                row = 1;
                used = 12;
            }
            Level::Natural | Level::Min => {
                let span = mode.span(need);
                if used + span > 12 {
                    total += row;
                    row = 0;
                    used = 0;
                }
                row = row.max(height(need, *level));
                used += span;
            }
        }
    }
    u16::from(strip) + total + row + u16::from(folded)
}

/// Each panel's width in columns of a body `w` wide when every one is a
/// box: the rows `build` fills, each shared by its panels' spans as
/// `draw_page` shares it, so a short last row stretches. `shapes` is each
/// panel's size and whether it is a number.
pub fn widths(shapes: &[(Size, bool)], w: u16, mode: Mode) -> Vec<u16> {
    let spans: Vec<u16> = shapes.iter().map(|&(size, number)| mode.span_of(size, number)).collect();
    let mut out = Vec::with_capacity(spans.len());
    let mut start = 0;
    while start < spans.len() {
        let mut end = start + 1;
        let mut used = spans[start];
        while end < spans.len() && used + spans[end] <= 12 {
            used += spans[end];
            end += 1;
        }
        let x = |acc: u16| (u32::from(w) * u32::from(acc) / u32::from(used)) as u16;
        let mut acc = 0;
        for &s in &spans[start..end] {
            out.push(x(acc + s) - x(acc));
            acc += s;
        }
        start = end;
    }
    out
}

/// Rows the panels take at their natural heights: `--print` draws this tall.
pub fn natural_height(needs: &[Need], mode: Mode) -> u16 {
    build(needs, &vec![Level::Natural; needs.len()], mode).height()
}

#[cfg(test)]
thread_local! {
    /// How many plans were made, for the page split's test.
    pub static PLANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Lay out `needs` in `h` rows, keeping `focus` whole.

pub fn plan(needs: &[Need], focus: usize, h: u16, mode: Mode) -> Plan {
    #[cfg(test)]
    PLANS.with(|n| n.set(n.get() + 1));
    let n = needs.len();
    let mut levels = vec![Level::Natural; n];
    let fits = |levels: &[Level]| tall(needs, levels, mode) <= h;
    let numbers: Vec<usize> = (0..n).filter(|&i| needs[i].number).collect();
    if !fits(&levels) {
        for level in levels.iter_mut().filter(|l| **l == Level::Natural) {
            *level = Level::Min;
        }
    }
    // The ladder, cheapest loss first. Each step is kept with its rank and
    // the levels it replaced.
    let mut done: Vec<(usize, Vec<(usize, Level)>)> = vec![];
    if !fits(&levels) && !numbers.is_empty() {
        done.push((0, numbers.iter().map(|&i| (i, levels[i])).collect()));
        for &i in &numbers {
            levels[i] = Level::Strip;
        }
    }
    let full = [Level::Min, Level::Natural];
    let rungs: [(u8, &[Level], Level); 4] = [
        (3, &full, Level::Folded),
        (2, &full, Level::Line),
        (2, &[Level::Line], Level::Folded),
        (1, &full, Level::Line),
    ];
    for (rank, (priority, from, to)) in rungs.into_iter().enumerate() {
        // One panel at a time, bottom up, until everything fits.
        while !fits(&levels) {
            let Some(i) = (0..n).rev().find(|&i| {
                i != focus && needs[i].priority == priority && from.contains(&levels[i])
            }) else {
                break;
            };
            done.push((rank + 1, vec![(i, levels[i])]));
            levels[i] = to;
        }
    }
    // A later step can make an earlier one unneeded: undo those, newest
    // first, but never undo a loss while a costlier one stays.
    let mut kept = 0;
    for (rank, step) in done.into_iter().rev() {
        if rank >= kept {
            let now: Vec<Level> = step.iter().map(|&(i, _)| levels[i]).collect();
            for &(i, before) in &step {
                levels[i] = before;
            }
            if fits(&levels) {
                continue;
            }
            for (&(i, _), level) in step.iter().zip(now) {
                levels[i] = level;
            }
        }
        kept = kept.max(rank);
    }
    // Rows left over: a one-line panel gets its box back if it fits, the
    // most important first.
    let mut lines: Vec<usize> = (0..n).filter(|&i| levels[i] == Level::Line).collect();
    lines.sort_by_key(|&i| (needs[i].priority, i != focus, i));
    for i in lines {
        levels[i] = Level::Min;
        if !fits(&levels) {
            levels[i] = Level::Line;
        }
    }

    let mut plan = build(needs, &levels, mode);
    let total = plan.height();
    if total > h {
        // Still too tall: the focused panel's row gives up what it must and
        // draws its compact form; anything left over scrolls.
        if let Some(row) = plan
            .rows
            .iter_mut()
            .find(|r| r.panels.iter().any(|(i, _)| *i == focus))
        {
            let others = total - row.height;
            row.height = row.height.min(h.saturating_sub(others).max(1));
        }
    } else {
        grow(&mut plan, needs, h - total);
    }
    plan
}

/// Give spare rows to the panels that can use them, a row at a time from
/// the top: first to boxes that cut items until they show them all, then
/// to any that can grow; then one-line panels take a second row, for the
/// whole title.
fn grow(plan: &mut Plan, needs: &[Need], mut spare: u16) {
    let most = |r: &Row, rows: fn(&Need) -> u16| {
        r.panels
            .iter()
            .map(|(i, _)| rows(&needs[*i]))
            .max()
            .unwrap_or(0)
    };
    let cut: fn(&Need) -> u16 = |n| n.whole.min(n.max);
    let any: fn(&Need) -> u16 = |n| n.max;
    for rows in [cut, any] {
        while spare > 0 {
            let mut gave = false;
            for r in plan.rows.iter_mut().filter(|r| r.height > 1) {
                if spare > 0 && r.height < most(r, rows) {
                    r.height += 1;
                    spare -= 1;
                    gave = true;
                }
            }
            if !gave {
                break;
            }
        }
    }
    for r in plan.rows.iter_mut().filter(|r| r.height == 1) {
        if spare == 0 {
            break;
        }
        r.height = 2;
        spare -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `tall` is `build`'s height, for every mix of sizes, levels and modes.
    #[test]
    fn tall_is_the_height_build_gives() {
        let sizes = [Size::Small, Size::Medium, Size::Large, Size::Full];
        let levels = [Level::Natural, Level::Min, Level::Line, Level::Strip, Level::Folded];
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for _ in 0..2000 {
            let n = 1 + next(30);
            let needs: Vec<Need> = (0..n)
                .map(|_| Need { number: next(3) == 0, ..need(sizes[next(4)], 1 + next(20) as u16, 1 + next(6) as u16, 30) })
                .collect();
            let lv: Vec<Level> = (0..n).map(|_| levels[next(5)]).collect();
            for mode in [Mode::Tiny, Mode::Narrow, Mode::of_width(120), Mode::of_width(200)] {
                assert_eq!(tall(&needs, &lv, mode), build(&needs, &lv, mode).height(), "{needs:?} {lv:?} {mode:?}");
            }
        }
    }

    fn need(size: Size, natural: u16, min: u16, max: u16) -> Need {
        Need {
            size,
            priority: 2,
            number: false,
            natural,
            min,
            max,
            whole: 0,
        }
    }

    /// The shape of the owner's 14-panel pulse dashboard: four KPIs, three
    /// pies, a line and a bar, three pies, a table and a bar.
    fn pulse() -> Vec<Need> {
        let kpi = Need {
            number: true,
            ..need(Size::Small, 6, 5, 6)
        };
        let pie = need(Size::Medium, 9, 7, 16);
        vec![
            kpi,
            kpi,
            kpi,
            kpi,
            pie,
            pie,
            pie,
            need(Size::Large, 12, 8, 30),
            need(Size::Large, 10, 5, 10),
            pie,
            pie,
            pie,
            need(Size::Large, 13, 6, 13),
            need(Size::Large, 12, 5, 12),
        ]
    }

    /// The plan for a whole pane: one header and one footer row.
    fn at(needs: &[Need], focus: usize, w: u16, h: u16) -> Plan {
        let body = h - 2;
        plan(needs, focus, body, Mode::of(w, body))
    }

    fn lines(p: &Plan) -> Vec<usize> {
        p.rows
            .iter()
            .filter(|r| r.height == 1)
            .map(|r| r.panels[0].0)
            .collect()
    }

    #[test]
    fn breakpoints_by_width_and_aspect() {
        assert_eq!(Mode::of(30, 20), Mode::Tiny);
        assert_eq!(Mode::of(100, 5), Mode::Tiny);
        assert_eq!(Mode::of(50, 30), Mode::Narrow);
        assert_eq!(Mode::of(79, 22), Mode::Narrow);
        assert_eq!(Mode::of(80, 22), Mode::Columns);
        assert_eq!(Mode::of(84, 50), Mode::Narrow, "portrait: one column");
        assert_eq!(
            Mode::of(100, 20),
            Mode::Grid,
            "short and wide: use the width"
        );
        assert_eq!(Mode::of(160, 40), Mode::Grid);
        assert_eq!(Mode::of_width(100), Mode::Columns);
        assert_eq!(
            Mode::settle(Some(Mode::Columns), 79, 30),
            Mode::Columns,
            "held 1 below"
        );
        assert_eq!(
            Mode::settle(Some(Mode::Columns), 77, 30),
            Mode::Narrow,
            "drops 3 below"
        );
        assert_eq!(
            Mode::settle(Some(Mode::Narrow), 80, 30),
            Mode::Columns,
            "moves up at once"
        );
    }

    #[test]
    fn full_screen_shows_everything_and_grows_into_the_spare_rows() {
        let p = at(&pulse(), 0, 200, 60);
        assert_eq!(p.mode, Mode::Grid);
        assert!(p.strip.is_empty() && p.folded.is_empty());
        assert_eq!(p.in_rows().count(), 14);
        assert_eq!(
            p.rows.len(),
            5,
            "kpis, pies, line and bar, pies, table and bar"
        );
        assert_eq!(p.height(), 58, "the body is filled");
        assert_eq!(p.rows[0].height, 6, "a KPI does not grow past its max");
    }

    #[test]
    fn wide_screen_shrinks_to_comfortable_minimums_before_hiding_anything() {
        let p = at(&pulse(), 0, 120, 40);
        assert_eq!(p.in_rows().count(), 14);
        assert!(p.strip.is_empty() && p.folded.is_empty());
        assert!(p.height() <= 38);
        assert!(p.rows.iter().all(|r| r.height >= 5));
    }

    #[test]
    fn a_standard_terminal_strips_numbers_and_collapses_from_the_bottom() {
        let p = at(&pulse(), 0, 80, 24);
        assert_eq!(p.mode, Mode::Columns);
        assert_eq!(p.strip, [0, 1, 2, 3]);
        assert!(p.folded.is_empty(), "one-line summaries before folding");
        assert_eq!(lines(&p), [8, 9, 10, 11, 12, 13]);
        assert_eq!(p.rows[0].panels, [(4, 6), (5, 6)], "two columns");
        assert_eq!(p.rows[1].panels, [(6, 6), (7, 6)]);
        assert!(p.height() <= 22);
    }

    #[test]
    fn a_small_pane_folds_what_cannot_fit_into_the_more_line() {
        let p = at(&pulse(), 0, 40, 12);
        assert_eq!(p.strip, [0, 1, 2, 3]);
        assert_eq!(lines(&p), [4, 5, 6, 7, 8, 9, 10, 11]);
        assert_eq!(p.folded, [12, 13]);
        assert_eq!(p.height(), 10);
    }

    #[test]
    fn the_focused_panel_never_collapses() {
        let p = at(&pulse(), 7, 40, 12);
        assert!(p.rows.iter().any(|r| r.panels == [(7, 12)] && r.height > 1));
        assert!(!p.folded.contains(&7));
        assert!(p.height() <= 10);
        let p = at(&pulse(), 12, 80, 24);
        assert!(
            p.rows
                .iter()
                .any(|r| r.panels.contains(&(12, 6)) && r.height >= 6)
        );
    }

    #[test]
    fn priorities_decide_what_goes_first_and_what_stays() {
        let mut needs = pulse();
        needs[4].priority = 3;
        needs[13].priority = 1;
        for (w, h) in (8..80).flat_map(|h| [(100, h), (120, h)]) {
            let p = at(&needs, 0, w, h);
            let p2_lost = (5..13).any(|i| p.folded.contains(&i) || lines(&p).contains(&i));
            if p2_lost {
                assert!(
                    p.folded.contains(&4),
                    "priority 3 goes before priority 2 at {w}x{h}"
                );
            }
            if p.folded.contains(&4) {
                assert!(
                    !p.strip.is_empty(),
                    "the strip hides nothing, so it comes first"
                );
            }
        }
        assert!(
            (8..80).any(|h| at(&needs, 0, 100, h).folded == [4]),
            "some height folds only the priority 3 panel"
        );
        assert!(
            at(&needs, 0, 120, 32).folded.is_empty(),
            "no fold when the strip alone makes room"
        );
        let p = at(&needs, 0, 40, 12);
        assert!(!p.folded.contains(&13), "priority 1 never folds");
        assert!(
            p.rows
                .iter()
                .any(|r| r.panels == [(13, 12)] && r.height > 1),
            "priority 2 lines fold before priority 1 collapses"
        );
    }

    #[test]
    fn tiny_boxes_never_panic_and_always_fit_or_scroll() {
        for (w, h) in [(20, 3), (30, 6), (39, 11), (60, 20), (160, 40), (300, 100)] {
            for focus in [0, 5, 13] {
                let p = at(&pulse(), focus, w, h);
                let mut all: Vec<usize> = p.strip.iter().chain(&p.folded).copied().collect();
                all.extend(p.in_rows());
                all.sort();
                assert_eq!(
                    all,
                    (0..14).collect::<Vec<_>>(),
                    "every panel has a place at {w}x{h}"
                );
                assert!(p.height() <= h - 2 || h < 6, "{w}x{h} focus {focus}: {p:?}");
            }
        }
        let p = at(&pulse(), 0, 30, 6);
        assert_eq!(p.mode, Mode::Tiny);
        assert_eq!(p.strip, [0, 1, 2, 3]);
        assert_eq!(p.height(), 4);
        assert!(plan(&[], 0, 10, Mode::Grid).rows.is_empty());
    }
}
