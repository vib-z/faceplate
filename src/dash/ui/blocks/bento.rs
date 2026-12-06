//! The bento grid (`layout`), after Magic UI's and Aceternity's bento
//! grids and shadcnblocks' bento blocks: from 100 columns a board's panels sit on a grid of cells, each a
//! rectangle that may span columns and rows. Narrower, or too short for a
//! box a row, the board falls back to its plain grid in the layout's
//! reading order, and each panel keeps its own one-line form; `--print`
//! keeps that order too.
//!
//! Motion: on entrance the panels come in reading order, each with its
//! own entrance, two frames apart. A resize is immediate.

use ratatui::{Frame, layout::Rect};

use crate::dash::ui::Dash;

/// The grid shows from this many columns.
const WIDE: u16 = 100;
/// Rows a grid row needs: a box with two lines inside.
const TALL: u16 = 4;
/// The longest an entrance waits: the last panels come in together.
const LAG_MAX: u64 = 16;

impl Dash {
    /// The panels in the order a reader meets them: the layout's, else the
    /// spec's.
    pub(in crate::dash::ui) fn board_order(&self) -> Vec<usize> {
        match &self.dash.bento {
            Some(b) => b.areas.iter().map(|a| a.panel).collect(),
            None => (0..self.dash.panels.len()).collect(),
        }
    }

    /// Frames panel `i`'s entrance waits on a grid drawn this frame: two
    /// for each panel before it in reading order.
    pub(in crate::dash::ui) fn bento_lag(&self, i: usize) -> u64 {
        if !self.blocks.bento.get() {
            return 0;
        }
        let rank = self.dash.bento.as_ref().and_then(|b| b.areas.iter().position(|a| a.panel == i));
        rank.map_or(0, |k| (2 * k as u64).min(LAG_MAX))
    }

    /// Panel `i` has its first data, and its turn to come in has not.
    fn bento_waiting(&self, i: usize) -> bool {
        let lag = self.bento_lag(i);
        lag > 0 && self.panels[i].before.is_none() && self.since(i, self.tick()).is_some_and(|s| s < lag)
    }

    /// Draw the board on its grid in `body`; false when it has none, or
    /// the body is too narrow or short for it.
    pub(in crate::dash::ui) fn draw_bento(&self, f: &mut Frame, body: Rect) -> bool {
        let Some(b) = &self.dash.bento else { return false };
        if self.print || body.width < WIDE || body.height < b.rows * TALL {
            return false;
        }
        self.blocks.bento.set(true);
        self.hidden.borrow_mut().clear();
        self.tabs.borrow_mut().clear();
        self.more_below.set(false);
        let x = |c: u16| body.x + (u32::from(body.width) * u32::from(c) / u32::from(b.cols)) as u16;
        let y = |r: u16| body.y + (u32::from(body.height) * u32::from(r) / u32::from(b.rows)) as u16;
        for a in &b.areas {
            if self.bento_waiting(a.panel) {
                continue;
            }
            let r = Rect::new(x(a.x), y(a.y), x(a.x + a.w) - x(a.x), y(a.y + a.h) - y(a.y));
            self.draw_panel(f, a.panel, r);
            self.after_panel(f, a.panel, r);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{fed_board, problem};
    use crate::dash::ui::Dash;
    use crate::dash::ui::body::tests::screen;
    use serde_json::json;

    const PANELS: &str = r#"
[[panel]]
title = "Alpha"
source = "s"
kind = "kpi"
value = "a"
[[panel]]
title = "Bravo"
source = "s"
kind = "kpi"
value = "b"
[[panel]]
title = "Charlie"
source = "s"
kind = "kpi"
value = "c"
[[panel]]
title = "Delta"
source = "s"
kind = "kpi"
value = "d"
"#;

    fn grid(layout: &str, frame: u64) -> Dash {
        fed_board(&format!("layout = {layout}\n"), PANELS, json!({"a": 1, "b": 2, "c": 3, "d": 4}), frame)
    }

    /// Where a panel's top-left corner is: (column, row).
    fn corner(s: &str, title: &str) -> Option<(usize, usize)> {
        let needle = format!("╭ {title} ");
        s.lines().enumerate().find_map(|(y, l)| l.find(&needle).map(|b| (l[..b].chars().count(), y)))
    }

    /// Review finding 11: a group holds its panels' place, so the layout
    /// gives cells to the group and none to the panels it holds.
    #[test]
    fn a_layout_places_a_group_and_never_the_panels_it_holds() {
        let panels = "[[panel]]\ntitle = \"Group\"\nkind = \"tab_group\"\npanels = [\"First\", \"Second\"]\n[[panel]]\ntitle = \"First\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"a\"\n[[panel]]\ntitle = \"Second\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"b\"\n";
        let spec = format!("title = \"t\"\nlayout = [\"abc\"]\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{panels}");
        let e = format!("{:#}", crate::dash::spec::Dashboard::parse(&spec).unwrap_err());
        assert!(e.contains("layout: 'b' (\"First\") is a tab of the group \"Group\", which holds its place; give its cells to the group"), "{e}");
        let d = fed_board("layout = [\"aa\"]\n", panels, json!({"a": 1, "b": 2}), 100);
        let shown = screen(&d, 120, 20);
        assert_eq!(shown.matches("╭").count(), 1, "one box, the group's: {shown}");
        assert_eq!(d.board_order(), [0]);
    }

    #[test]
    fn a_layout_puts_each_panel_on_its_cells() {
        let d = grid(r#"["abb", "acd"]"#, 100);
        d.hold_still();
        let s = screen(&d, 120, 20);
        assert_eq!(corner(&s, "Alpha"), Some((0, 1)), "{s}");
        assert_eq!(corner(&s, "Bravo"), Some((40, 1)), "{s}");
        assert_eq!(corner(&s, "Charlie"), Some((40, 10)), "{s}");
        assert_eq!(corner(&s, "Delta"), Some((80, 10)), "{s}");
        let alpha_bottom = s.lines().position(|l| l.starts_with('╰')).unwrap();
        assert_eq!(alpha_bottom, 18, "Alpha spans both rows\n{s}");
        assert!(!s.contains("wheel for more"), "{s}");
    }

    #[test]
    fn narrow_short_or_printed_it_is_the_plain_grid_in_reading_order() {
        let d = grid(r#"["baa", "bcd"]"#, 100);
        d.hold_still();
        for (w, h) in [(80, 24), (60, 20), (40, 12), (30, 6), (160, 6)] {
            let s = screen(&d, w, h);
            let (b, a) = (s.find("Bravo").unwrap(), s.find("Alpha").unwrap());
            assert!(b < a, "Bravo comes first, as the layout reads\n{s}");
        }
        let s = screen(&d, 160, 40);
        assert_eq!(corner(&s, "Bravo"), Some((0, 1)), "{s}");
        assert_eq!(corner(&s, "Alpha"), Some((53, 1)), "{s}");
        let mut p = grid(r#"["baa", "bcd"]"#, 100);
        p.print = true;
        let s = screen(&p, 160, 40);
        assert!(s.find("Bravo").unwrap() < s.find("Alpha").unwrap(), "{s}");
    }

    #[test]
    fn panels_enter_in_reading_order_two_frames_apart() {
        let mut d = grid(r#"["abb", "acd"]"#, 100);
        d.enter();
        let at = |d: &Dash, frame| {
            d.clock.set(crate::dash::ui::motion::Clock { pinned: Some(frame), ..Default::default() });
            let s = screen(d, 120, 20);
            ["Alpha", "Bravo", "Charlie", "Delta"].iter().filter(|t| corner(&s, t).is_some()).count()
        };
        let shown: Vec<usize> = (100..108).map(|f| at(&d, f)).collect();
        assert_eq!(shown, [1, 1, 2, 2, 3, 3, 4, 4], "one every two frames");
    }

    #[test]
    fn a_layout_is_rectangles_of_the_boards_panels() {
        let spec = |layout: &str| {
            let s = format!("title = \"t\"\nlayout = {layout}\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{PANELS}");
            Some(crate::dash::spec::Dashboard::parse(&s).err().map(|e| format!("{e:#}")).unwrap_or_default())
        };
        assert_eq!(spec(r#"["abb", "acd"]"#).unwrap(), "");
        assert_eq!(spec(r#"["ab.", "acd"]"#).unwrap(), "", "an empty cell");
        assert!(spec(r#"["aab", "acd"]"#).unwrap().contains("'a' (\"Alpha\") is not a rectangle"));
        assert!(spec(r#"["abc", "ab"]"#).unwrap().contains("every row is as long"));
        assert!(spec(r#"["abe", "acd"]"#).unwrap().contains("'e' is panel 5, and the board has 4"));
        assert!(spec(r#"["abb", "acc"]"#).unwrap().contains("panel 4 \"Delta\" has no cells"));
        assert!(spec(r#"["ab#", "acd"]"#).unwrap().contains("'#' is not a panel"));
        let paged = format!("{PANELS}[[page]]\ntitle = \"All\"\npanels = [\"Alpha\", \"Bravo\", \"Charlie\", \"Delta\"]\n");
        let s = format!("title = \"t\"\nlayout = [\"abb\", \"acd\"]\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{paged}");
        assert!(format!("{:#}", crate::dash::spec::Dashboard::parse(&s).err().unwrap()).contains("has no layout"));
        assert_eq!(problem(PANELS), "");
    }
}
