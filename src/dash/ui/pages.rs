//! Pages: a spec's own `[[page]]` blocks, or, when more than a third of the
//! panels would be out of sight (from 40 columns), automatic pages that each
//! fit. A tab row
//! names them; digits, Tab past a page's last panel, a click or the command
//! palette switch pages. The pages stack into one board the wheel scrolls
//! through a row at a time, and the tab row follows the page in view.
//! `--print` draws every panel and no pages.

use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{Dash, Hit};
use crate::dash::layout::{self, Mode, Need, Plan};

/// Everything an automatic split into pages is made from.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct TabsKey {
    w: u16,
    h: u16,
    mode: Mode,
    focus: usize,
    needs: Vec<layout::Need>,
    /// Each number's label and the width of its value, for the strip.
    strip: Vec<(String, usize)>,
}

/// A page as drawn: its name and its panels in order.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Tab {
    pub name: String,
    pub panels: Vec<usize>,
}

impl Dash {
    /// The plan for some panels, in panel numbers.
    pub(super) fn plan_of(&self, ids: &[usize], w: u16, h: u16, mode: Mode) -> Plan {
        let needs = self.needs_of(ids, w, mode);
        self.plan_needs(ids, needs, h, mode)
    }

    /// `plan_of` with each panel's need already measured, from `all` (one
    /// per panel of the board): a split plans many runs of the same panels.
    fn plan_from(&self, all: &[Need], ids: &[usize], h: u16, mode: Mode) -> Plan {
        self.plan_needs(ids, ids.iter().map(|&i| all[i]).collect(), h, mode)
    }

    fn plan_needs(&self, ids: &[usize], needs: Vec<Need>, h: u16, mode: Mode) -> Plan {
        let focus = ids.iter().position(|&i| i == self.slot(self.focus)).unwrap_or(0);
        let mut plan = layout::plan(&needs, focus, h, mode);
        for i in plan.strip.iter_mut().chain(&mut plan.folded) {
            *i = ids[*i];
        }
        for row in &mut plan.rows {
            for (i, _) in &mut row.panels {
                *i = ids[*i];
            }
        }
        plan
    }

    /// How many panels a plan leaves out of sight in a body of `width` by
    /// `h`: folded, cut from the strip, or in rows the body cannot draw
    /// (priority-one panels never fold, so their rows run off the bottom).
    fn out_of_sight(&self, plan: &Plan, width: u16, h: u16) -> usize {
        let room = h.saturating_sub(u16::from(!plan.strip.is_empty()) + u16::from(!plan.folded.is_empty()));
        let mut y = 0;
        let mut below = 0;
        for row in &plan.rows {
            y += row.height;
            if y > room {
                below += row.panels.len();
            }
        }
        plan.folded.len() + plan.strip.len() - self.strip_cut(&plan.strip, width) + below
    }

    /// The pages for a body of `w` by `h`: none when every panel fits.
    pub(super) fn tabs_for(&self, w: u16, h: u16, mode: Mode) -> Vec<Tab> {
        if self.print {
            return vec![];
        }
        if !self.dash.pages.is_empty() {
            return self.spec_tabs();
        }
        // Under 40 columns one-line summaries already show more at once
        // than a page of boxes would.
        if mode == Mode::Tiny {
            return vec![];
        }
        // The split below plans every growing page: on a big board that
        // costs more than the frame, so the last split stands while what it
        // was made from holds.
        let key = TabsKey {
            w,
            h,
            mode,
            focus: self.focus,
            needs: self.needs(w, mode),
            strip: (0..self.dash.panels.len())
                .filter(|&i| self.is_number(i))
                .map(|i| {
                    let (label, value) = self.strip_pair(i);
                    (label, value.iter().map(Span::width).sum())
                })
                .collect(),
        };
        if let Some((k, tabs)) = &*self.tabs_memo.borrow()
            && *k == key
        {
            return tabs.clone();
        }
        let tabs = self.split_tabs(w, h, mode, &key.needs);
        *self.tabs_memo.borrow_mut() = Some((key, tabs.clone()));
        tabs
    }

    /// The spec's own pages.
    pub(super) fn spec_tabs(&self) -> Vec<Tab> {
        self.dash
            .pages
            .iter()
            .map(|p| Tab {
                name: p.title.clone(),
                panels: self.places(p.panels.iter().copied()),
            })
            .collect()
    }

    fn split_tabs(&self, w: u16, h: u16, mode: Mode, needs: &[Need]) -> Vec<Tab> {
        let all = self.places(self.board_order());
        let fits = |ids: &[usize], h: u16| {
            let plan = self.plan_from(needs, ids, h, mode);
            plan.height() <= h && self.out_of_sight(&plan, w, h) == 0
        };
        let plan = self.plan_from(needs, &all, h, mode);
        let hidden = self.out_of_sight(&plan, w, h);
        if hidden * 3 <= all.len() {
            return vec![];
        }
        // In order, as many panels to a page as fit below the tab row: the
        // longest run that fits. The search starts from a guess, what the
        // whole board shows and then the page before, and gallops out from
        // it, so a page costs a few plans near its size.
        let mut tabs: Vec<Tab> = vec![];
        let mut rest = &all[..];
        let mut guess = all.len() - hidden;
        while !rest.is_empty() {
            let fits_n = |n: usize| n == 1 || fits(&rest[..n], h.saturating_sub(1));
            let g = guess.clamp(1, rest.len());
            // `lo` fits; `hi` does not, or is one past the end.
            let (mut lo, mut hi);
            if fits_n(g) {
                (lo, hi) = (g, rest.len() + 1);
                let mut step = 1;
                while lo + step <= rest.len() {
                    if !fits_n(lo + step) {
                        hi = lo + step;
                        break;
                    }
                    lo += step;
                    step *= 2;
                }
            } else {
                (lo, hi) = (1, g);
                let mut step = 1;
                while hi - step > 1 {
                    if fits_n(hi - step) {
                        lo = hi - step;
                        break;
                    }
                    hi -= step;
                    step = (step * 2).min(hi - 1);
                }
            }
            while hi - lo > 1 {
                let mid = (lo + hi) / 2;
                if fits_n(mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            tabs.push(self.auto_tab(rest[..lo].to_vec()));
            rest = &rest[lo..];
            guess = lo;
        }
        tabs
    }

    fn auto_tab(&self, panels: Vec<usize>) -> Tab {
        Tab {
            name: self.dash.panels[panels[0]].title.clone(),
            panels,
        }
    }

    /// The page in view: the last one, unless the focus just moved off it
    /// (the wheel moves the view and leaves the focus where it was).
    pub(super) fn current_tab(&self, tabs: &[Tab]) -> usize {
        let mut t = self.tab.get().min(tabs.len() - 1);
        let focus = self.slot(self.focus);
        if self.follow_focus.get()
            && !tabs[t].panels.contains(&focus)
            && let Some(k) = tabs.iter().position(|tb| tb.panels.contains(&focus))
        {
            t = k;
        }
        self.tab.set(t);
        t
    }

    /// The pages of the last frame.
    pub(super) fn tabs(&self) -> std::cell::Ref<'_, Vec<Tab>> {
        self.tabs.borrow()
    }

    /// Show page `t` (counted from 0), keeping the focus if it is there.
    pub(super) fn go_tab(&mut self, t: usize) {
        let (n, first) = {
            let tabs = self.tabs();
            let first = tabs
                .get(t)
                .map(|tab| (!tab.panels.contains(&self.slot(self.focus))).then(|| tab.panels[0]));
            (tabs.len(), first)
        };
        let Some(first) = first else {
            self.status = Some((format!("there are {n} pages"), false));
            return;
        };
        self.tab.set(t);
        self.page.set(0);
        self.set_zoom(false);
        match first {
            Some(i) => self.set_focus(i),
            None => self.follow_focus.set(true),
        }
    }

    /// Tab and Shift-Tab with pages: through the page's panels, then on to
    /// the next page's.
    pub(super) fn cycle_tabs(&mut self, step: i64) {
        let cur = self.tab.get();
        let hidden = self.hidden();
        let order: Vec<(usize, usize)> = self
            .tabs()
            .iter()
            .enumerate()
            .flat_map(|(t, tab)| tab.panels.iter().map(move |&i| (t, i)))
            .collect();
        let n = order.len() as i64;
        let at = order
            .iter()
            .position(|&(t, i)| t == cur && i == self.slot(self.focus))
            .unwrap_or(0) as i64;
        let next = (1..=n)
            .map(|k| order[(at + step * k).rem_euclid(n) as usize])
            .find(|&(t, i)| t != cur || !hidden.contains(&i));
        if let Some((t, i)) = next {
            if t != cur {
                self.tab.set(t);
                self.page.set(0);
            }
            self.set_focus(i);
        }
    }

    /// " 1 Overview │ 2 Traffic │ 3 Meetings ": the current page reversed;
    /// pages that do not fit become `← +2` and `+3 →`.
    pub(super) fn draw_tabs(&self, f: &mut Frame, tabs: &[Tab], cur: usize, r: Rect) {
        self.chrome_row(r);
        let pal = &self.palette;
        // Terminal cells, not characters: 界 takes two.
        let cells = |s: &str| Span::raw(s).width() as u16;
        let label = |t: usize| {
            let full = &tabs[t].name;
            let mut name = String::new();
            for c in full.chars() {
                if cells(&format!("{name}{c}")) > 24 {
                    break;
                }
                name.push(c);
            }
            let cut = if name.len() < full.len() { "…" } else { "" };
            format!(" {} {name}{cut} ", t + 1)
        };
        let w = |t: usize| cells(&label(t)) + 1;
        let arrows = |lo: usize, hi: usize| {
            let l = if lo > 0 { 5 + lo.to_string().len() } else { 0 };
            let r = if hi < tabs.len() {
                5 + (tabs.len() - hi).to_string().len()
            } else {
                0
            };
            (l + r) as u16
        };
        // Grow a window around the current page while it fits.
        let (mut lo, mut hi) = (cur, cur + 1);
        let mut used = w(cur);
        loop {
            let right = hi < tabs.len() && used + w(hi) + arrows(lo, hi + 1) <= r.width;
            if right {
                used += w(hi);
                hi += 1;
            }
            let left = lo > 0 && used + w(lo - 1) + arrows(lo - 1, hi) <= r.width;
            if left {
                lo -= 1;
                used += w(lo);
            }
            if !right && !left {
                break;
            }
        }
        let mut x = r.x;
        let mut spans = vec![];
        if lo > 0 {
            let s = format!("← +{lo}  ");
            self.hit(Rect::new(x, r.y, cells(&s), 1), Hit::Tab(lo - 1));
            x += cells(&s);
            spans.push(Span::styled(s, self.st(pal.muted)));
        }
        for t in lo..hi {
            let s = label(t);
            let n = cells(&s);
            let mut st = self.st(if t == cur { pal.accent } else { pal.muted });
            if t == cur {
                st = st.add_modifier(Modifier::REVERSED | Modifier::BOLD);
            } else if self.hover == Some(Hit::Tab(t)) {
                st = st.add_modifier(Modifier::UNDERLINED);
            }
            self.hit(Rect::new(x, r.y, n, 1), Hit::Tab(t));
            spans.push(Span::styled(s, st));
            spans.push(Span::raw(" "));
            x += n + 1;
        }
        if hi < tabs.len() {
            let s = format!(" +{} →", tabs.len() - hi);
            self.hit(Rect::new(x, r.y, cells(&s), 1), Hit::Tab(hi));
            spans.push(Span::styled(s, self.st(pal.muted)));
        }
        f.render_widget(Paragraph::new(Line::from(spans)), r);
    }
}

#[cfg(test)]
mod tests {
    use super::super::body::tests::{board, screen};
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent};

    fn press(d: &mut Dash, c: KeyCode) {
        d.key(KeyEvent::from(c));
    }

    /// The board with three pages of its own.
    fn paged() -> Dash {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
        let text = std::fs::read_to_string(format!("{dir}dash_board.toml")).unwrap()
            + r#"
[[page]]
title = "Deploys"
panels = ["Deploys today", "Deploy states", "Targets", "Branches", "Latest deploys", "Build minutes by app"]

[[page]]
title = "Traffic"
panels = ["Visitors", "Signups", "Revenue", "Visits per day", "Events"]

[[page]]
title = "Meetings"
panels = ["Meetings by team", "Meeting kinds", "Meeting minutes by team", "Deploys today"]
"#;
        let mut dash = crate::dash::spec::Dashboard::parse(&text).unwrap();
        dash.dir = dir.into();
        let mut d = board();
        d.dash = dash;
        d
    }

    #[test]
    fn panels_that_never_fold_but_run_off_the_bottom_get_pages() {
        // The review's board: 24 full-width priority-one column charts.
        let panels: String = (1..=24)
            .map(|k| {
                format!(
                    "[[panel]]\ntitle = \"Panel {k:02}\"\nsource = \"s\"\nkind = \"column_chart\"\nlabel = \"rows[].k\"\nvalue = \"rows[].v\"\nsize = \"full\"\npriority = 1\n"
                )
            })
            .collect();
        let data = serde_json::json!({"rows": [{"k": "a", "v": 3}, {"k": "b", "v": 5}, {"k": "c", "v": 2}]});
        let d = super::super::blocks::tests::fed(&panels, data, 100);
        d.hold_still();
        let s = screen(&d, 80, 12);
        assert!(s.lines().nth(1).unwrap().starts_with(" 1 Panel 01 "), "a tab row:\n{s}");
        assert!(!s.contains("wheel for more"), "{s}");
        // Every panel is on a page, in order, and each page shows all of its own.
        let tabs = d.tabs().clone();
        let all: Vec<usize> = tabs.iter().flat_map(|t| t.panels.clone()).collect();
        assert_eq!(all, (0..24).collect::<Vec<_>>());
        let mut d = d;
        for t in 0..tabs.len() {
            d.go_tab(t);
            let s = screen(&d, 80, 12);
            for &i in &tabs[t].panels {
                assert!(s.contains(&format!("Panel {:02}", i + 1)), "page {}:\n{s}", t + 1);
            }
            assert!(!s.contains("wheel for more"), "page {}:\n{s}", t + 1);
        }
    }

    #[test]
    fn a_spec_with_pages_shows_one_at_a_time_under_a_tab_row() {
        let mut d = paged();
        for (w, h) in [(120, 40), (80, 24), (40, 12)] {
            let s = screen(&d, w, h);
            let tabs = s.lines().nth(1).unwrap();
            assert!(tabs.starts_with(" 1 Deploys "), "{w}x{h}\n{s}");
            assert!(
                s.contains("Deploy states") && !s.contains("Visits per day"),
                "{s}"
            );
        }
        let s = screen(&d, 120, 40);
        assert!(s.contains(" 1 Deploys   2 Traffic   3 Meetings"), "{s}");
        assert!(
            screen(&d, 80, 24)
                .lines()
                .last()
                .unwrap()
                .contains("1-3 pages")
        );

        press(&mut d, KeyCode::Char('2'));
        let s = screen(&d, 120, 40);
        assert!(
            s.contains("Visits per day") && !s.contains("Deploy states"),
            "{s}"
        );
        assert_eq!(d.focus, 1, "the page's first panel takes the focus");

        // A panel on two pages keeps the focus when its other page opens.
        press(&mut d, KeyCode::Char('1'));
        assert_eq!(d.focus, 0);
        press(&mut d, KeyCode::Char('3'));
        assert_eq!(d.focus, 0);
        assert!(screen(&d, 120, 40).contains("Meeting kinds"));
        press(&mut d, KeyCode::Char('7'));
        assert_eq!(d.status.as_ref().unwrap().0, "there are 3 pages");
    }

    #[test]
    fn tab_runs_on_into_the_next_page_and_back() {
        let mut d = paged();
        screen(&d, 120, 40);
        for _ in 0..6 {
            press(&mut d, KeyCode::Tab);
            screen(&d, 120, 40);
        }
        assert_eq!(
            (d.tab.get(), d.focus),
            (1, 1),
            "past Build minutes comes Visitors"
        );
        press(&mut d, KeyCode::BackTab);
        assert_eq!((d.tab.get(), d.focus), (0, 8));
    }

    #[test]
    fn a_click_or_the_palette_opens_a_page() {
        let mut d = paged();
        let s = screen(&d, 120, 40);
        let x = s.lines().nth(1).unwrap().find("3 Meetings").unwrap() as u16;
        d.mouse(crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: x,
            row: 1,
            modifiers: crossterm::event::KeyModifiers::NONE,
        });
        assert_eq!(d.tab.get(), 2);
        press(&mut d, KeyCode::Char(':'));
        for c in "traffic".chars() {
            press(&mut d, KeyCode::Char(c));
        }
        assert!(screen(&d, 120, 40).contains("page"));
        press(&mut d, KeyCode::Enter);
        assert_eq!(d.tab.get(), 1);
    }

    #[test]
    fn a_wide_character_tab_name_keeps_its_clicks_under_its_cells() {
        let mut d = paged();
        d.dash.pages[0].title = "界界界界".into();
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 40)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let two = (0..120)
            .find(|&x| t.backend().buffer()[(x, 1)].symbol() == "2")
            .unwrap();
        let click = |d: &mut Dash, x: u16| {
            d.mouse(crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: x,
                row: 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            });
            d.tab.get()
        };
        // " 1 界界界界 " is twelve cells: every one of them is page 1.
        assert_eq!(two, 14);
        for x in 0..12 {
            assert_eq!(click(&mut d, x), 0, "column {x}");
        }
        assert_eq!(click(&mut d, two), 1);
    }

    #[test]
    fn a_short_wide_pane_pages_the_board_by_itself() {
        let mut d = board();
        // From 40 columns, once over a third of the panels would be folded.
        let s = screen(&d, 40, 12);
        let n = d.tabs().len();
        assert!(n > 1 && s.contains(&format!("1-{n} pages")), "{s}");
        assert!(
            s.lines()
                .nth(1)
                .unwrap()
                .ends_with(&format!("+{} →", n - 1)),
            "{s}"
        );
        assert!(!s.contains('▾'), "a page folds nothing:\n{s}");
        let tabs = d.tabs().clone();
        let mut seen = vec![];
        for t in 0..n {
            press(&mut d, KeyCode::Char(char::from(b'1' + t as u8)));
            let s = screen(&d, 40, 12);
            assert!(d.hidden().is_empty(), "page {}:\n{s}", t + 1);
            seen.extend(tabs[t].panels.iter().copied());
        }
        seen.sort_unstable();
        assert_eq!(
            seen,
            (0..14).collect::<Vec<_>>(),
            "every panel is on a page"
        );
        // Roomy enough, or under 40 columns: no pages.
        screen(&d, 120, 40);
        assert!(d.tabs().is_empty());
        screen(&d, 30, 6);
        assert!(d.tabs().is_empty());
    }
}

#[cfg(test)]
mod split_tests {
    /// A cold split of the gallery at 200x60 (117 panels, two pages): each
    /// panel measured once, and a few plans a page near its size, not a
    /// doubling search from two for each page.
    #[test]
    fn a_split_measures_each_panel_once_and_plans_a_few_runs_a_page() {
        let d = crate::dash::ui::motion::tests::load("gallery/gallery.toml", 10, &[]);
        let _ = crate::dash::ui::body::tests::screen(&d, 200, 60);
        assert_eq!(d.tabs().len(), 2, "two pages");
        let mode = crate::dash::layout::Mode::of_width(200);
        *d.tabs_memo.borrow_mut() = None;
        let count = || (crate::dash::layout::PLANS.with(|n| n.get()), crate::dash::ui::body::MEASURED.with(|n| n.get()));
        let was = count();
        let tabs = d.tabs_for(200, 58, mode);
        let (plans, measured) = (count().0 - was.0, count().1 - was.1);
        assert_eq!(tabs.len(), 2);
        println!("split: {plans} plans, {measured} measures, {} panels", d.dash.panels.len());
        let was = count().1;
        let _ = d.needs(200, mode);
        assert_eq!(measured, count().1 - was, "one measure of the board");
        assert!(plans <= 12, "{plans} plans");
    }
}
