//! The sidebar (`nav = "sidebar"`), after shadcn's sidebar blocks: the
//! board's pages in a rail down the left instead of a tab row. From 100
//! columns each page shows its glyph, title and problems (`▲ 2`) under its
//! group's heading, and the last line sums the board. From 60 the rail
//! folds to glyphs (sidebar-07). Under 60, or when the pages do not fit
//! its height, it goes and the header names the page instead:
//! `Overview ▲ 2 · 4 pages`. A click or a digit opens a page; hover names
//! it with its panel count and problems.
//!
//! Motion: the rows cascade in one a frame when the board opens; the
//! marker slides to a new page in four steps; a changed count goes bold
//! for 300 ms; another page's problems breathe. Still: the rest frame.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{cells, wipe};
use crate::dash::blocks::Nav;
use crate::dash::ui::pages::Tab;
use crate::dash::ui::{Dash, Hit};

/// The rail in full from this many columns, folded to glyphs from `FOLD`.
const FULL: u16 = 100;
const FOLD: u16 = 60;
/// The folded rail: marker, glyph, problem mark and its edge.
const GLYPHS: u16 = 4;

/// How the rail shows on a board of some size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::dash::ui) enum Rail {
    /// Glyph, title and problems: this many columns, its edge included.
    Full(u16),
    /// Glyphs alone.
    Glyphs,
    /// No rail: the header names the page.
    Away,
}

/// What the rail keeps between frames.
#[derive(Debug, Default)]
pub(in crate::dash::ui) struct Memo {
    /// This frame's rail; None on a board without a sidebar.
    form: Option<Rail>,
    /// The frame it first drew on: its rows cascade from there.
    born: Option<u64>,
    /// The page marked, the one before it, and the frame it moved.
    page: Option<(usize, usize, u64)>,
    /// Each page's problem count and the frame it last changed.
    counts: Vec<(usize, Option<u64>)>,
}

#[derive(Debug, Clone, PartialEq)]
enum Row {
    Group(String),
    Gap,
    Page(usize),
}

/// What is wrong on a page: panels whose data or source failed, and
/// panels with something waiting on the owner.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Trouble {
    failed: usize,
    blocked: usize,
}

impl Trouble {
    fn n(self) -> usize {
        self.failed + self.blocked
    }

    fn words(self) -> String {
        match (self.failed, self.blocked) {
            (0, 0) => "all clear".into(),
            (f, 0) => format!("{f} failed"),
            (0, b) => format!("{b} blocked"),
            (f, b) => format!("{f} failed · {b} blocked"),
        }
    }
}

/// `s` in at most `w` cells, cut with … when longer.
fn cut(s: &str, w: usize) -> String {
    if cells(s) as usize <= w {
        return s.to_string();
    }
    let mut out = String::new();
    for c in s.chars() {
        if cells(&out) as usize + 2 > w {
            break;
        }
        out.push(c);
    }
    if w > 0 {
        out.push('…');
    }
    out
}

impl Dash {
    /// Decide the rail for a body of `w` by `h`, before the header draws.
    pub(in crate::dash::ui) fn plan_rail(&self, w: u16, h: u16) {
        let on = self.dash.nav == Nav::Sidebar && !self.print && !self.dash.pages.is_empty();
        self.blocks.rail.borrow_mut().form = on.then(|| {
            let longest = self.dash.pages.iter().map(|p| cells(&p.title)).max().unwrap_or(0);
            match w {
                _ if w < FOLD || h < self.dash.pages.len() as u16 => Rail::Away,
                _ if w < FULL => Rail::Glyphs,
                _ => Rail::Full(longest.clamp(8, 18) + 9),
            }
        });
    }

    fn trouble(&self, panels: &[usize]) -> Trouble {
        let mut t = Trouble::default();
        for &i in panels {
            for &c in self.tab_panels(i).unwrap_or(&[i]) {
                if self.failing(c) {
                    t.failed += 1;
                } else if self.blocked_by_rev(c) {
                    t.blocked += 1;
                }
            }
        }
        t
    }

    /// A status list's blocked items, kept by its data's rev. A card's mark
    /// can move with a fold, which keeps the rev, so it is read each time.
    fn blocked_by_rev(&self, c: usize) -> bool {
        if !matches!(self.panels[c].data, Ok(crate::dash::model::PanelData::Motion(_))) {
            return self.blocked_mark(c).is_some();
        }
        let rev = self.panels[c].rev;
        if let Some(&(r, b)) = self.blocks.blocked.borrow().get(&c) {
            if r == rev {
                return b;
            }
        }
        let b = self.blocked_mark(c).is_some();
        self.blocks.blocked.borrow_mut().insert(c, (rev, b));
        b
    }

    /// The rows for a rail `h` high: a gap and a heading where the group
    /// changes (a gap alone when folded), dropped when the pages need the room.
    fn rail_rows(&self, full: bool, h: u16) -> Vec<Row> {
        let mut rows = vec![];
        for (k, p) in self.dash.pages.iter().enumerate() {
            if k == 0 || p.group != self.dash.pages[k - 1].group {
                if k > 0 {
                    rows.push(Row::Gap);
                }
                if let (Some(g), true) = (&p.group, full) {
                    rows.push(Row::Group(g.clone()));
                }
            }
            rows.push(Row::Page(k));
        }
        if rows.len() > h as usize {
            rows.retain(|r| matches!(r, Row::Page(_)));
        }
        rows
    }

    /// Remember this frame's page and counts; give back the page the
    /// marker left with the frames since, and the frame each count changed.
    fn rail_moves(&self, cur: usize, counts: &[usize]) -> (Option<(usize, u64)>, Vec<Option<u64>>, u64) {
        let frame = self.tick().frame;
        let mut m = self.blocks.rail.borrow_mut();
        let born = *m.born.get_or_insert(frame);
        m.page = match m.page {
            Some((now, from, at)) if now == cur => Some((now, from, at)),
            Some((now, ..)) => Some((cur, now, frame)),
            None => Some((cur, cur, born)),
        };
        if m.counts.len() != counts.len() {
            m.counts = counts.iter().map(|&n| (n, None)).collect();
        }
        for (k, &n) in counts.iter().enumerate() {
            if m.counts[k].0 != n {
                m.counts[k] = (n, Some(frame));
            }
        }
        let (_, from, at) = m.page.unwrap_or_default();
        let at = (from != cur).then_some(at);
        (at.map(|at| (from, at)), m.counts.iter().map(|c| c.1).collect(), born)
    }

    /// Draw the rail down the left of `body`; give back the rest.
    /// The columns the rail takes from a body `w` by `h`: none, or its
    /// width and the gap after it.
    pub(in crate::dash::ui) fn rail_cols(&self, w: u16, h: u16) -> u16 {
        let rail = match self.blocks.rail.borrow().form {
            Some(Rail::Full(w)) => w,
            Some(Rail::Glyphs) => GLYPHS,
            _ => return 0,
        };
        if w <= rail + 1 || h == 0 { 0 } else { rail + 1 }
    }

    pub(in crate::dash::ui) fn draw_rail(&self, f: &mut Frame, body: Rect) -> Rect {
        let cols = self.rail_cols(body.width, body.height);
        if cols == 0 {
            return body;
        }
        let w = cols - 1;
        let full = w > GLYPHS;
        let pal = &self.palette;
        let tabs: Vec<Tab> = self.spec_tabs();
        let cur = self.current_tab(&tabs);
        let trouble: Vec<Trouble> = tabs.iter().map(|t| self.trouble(&t.panels)).collect();
        let rows = self.rail_rows(full, body.height);
        let foot = full && rows.len() as u16 + 2 <= body.height;
        let counts: Vec<usize> = trouble.iter().map(|t| t.n()).collect();
        let (moved, changed, born) = self.rail_moves(cur, &counts);
        // In: a row a frame, top down, the board's sum last.
        let shown = self.running(born, rows.len() as u64 + 1).map_or(usize::MAX, |s| s as usize + 1);
        let pos = |k: usize| rows.iter().position(|r| *r == Row::Page(k)).unwrap_or(0);
        let (mark, trail) = match moved {
            Some((from, at)) => wipe::slide(pos(from), pos(cur), self.running(at, wipe::SLIDE)),
            None => (pos(cur), None),
        };
        let still = self.tick().still;
        let edge = self.st(pal.line);
        for y in body.y..body.bottom() {
            f.render_widget(Paragraph::new(Span::styled("│", edge)), Rect::new(body.x + w - 1, y, 1, 1));
        }
        for (r, row) in rows.iter().enumerate().take(shown.min(body.height as usize)) {
            let y = body.y + r as u16;
            let mut spans = vec![];
            let marker = match r {
                _ if r == mark => Span::styled("▌", self.st(pal.accent)),
                _ if Some(r) == trail => Span::styled("▌", self.st(pal.muted)),
                _ => Span::raw(" "),
            };
            match row {
                Row::Gap => continue,
                Row::Group(g) => spans.push(Span::styled(format!(" {}", cut(g, w as usize - 2)), self.st(pal.muted))),
                Row::Page(k) => {
                    let k = *k;
                    let page = &self.dash.pages[k];
                    let on = k == cur;
                    let hover = self.hover == Some(Hit::Tab(k));
                    let n = trouble[k].n();
                    // Another page's problems breathe; a new count goes bold.
                    let sign = if on || still { "▲" } else if n > 0 { self.breathe() } else { "▲" };
                    let mut count = self.st(pal.warn);
                    if changed[k].is_some_and(|at| self.running(at, crate::motion::SETTLE).is_some()) {
                        count = count.add_modifier(Modifier::BOLD);
                    }
                    spans.push(marker);
                    spans.push(Span::styled(page.glyph.to_string(), self.st(if on { pal.accent } else { pal.muted })));
                    if full {
                        let tw = w as usize - 9;
                        let mut st = Style::default().fg(pal.text);
                        if on {
                            st = st.fg(pal.accent).add_modifier(Modifier::BOLD);
                        }
                        if hover {
                            st = st.add_modifier(Modifier::UNDERLINED);
                        }
                        let title = cut(&page.title, tw);
                        let pad = tw - cells(&title) as usize;
                        spans.push(Span::raw(" "));
                        spans.push(Span::styled(title, st));
                        spans.push(Span::raw(" ".repeat(pad)));
                        let c = if n > 0 { format!("{sign} {n}") } else { String::new() };
                        spans.push(Span::styled(format!("{c:>4}"), count));
                    } else if n > 0 {
                        spans.push(Span::styled(sign, count));
                    }
                    self.hit(Rect::new(body.x, y, w - 1, 1), Hit::Tab(k));
                }
            }
            f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(body.x, y, w - 1, 1));
        }
        if foot && shown > rows.len() {
            let all = self.trouble(&self.places(0..self.dash.panels.len()));
            let room = w as usize - 2;
            let (text, color) = if all.n() == 0 {
                ("✓ all clear".to_string(), pal.good)
            } else {
                let fits = [format!("▲ {}", all.words()), format!("▲ {} problems", all.n()), format!("▲ {}", all.n())];
                (fits.into_iter().find(|t| cells(t) as usize <= room).unwrap_or_default(), pal.warn)
            };
            let r = Rect::new(body.x + 1, body.bottom() - 1, w - 2, 1);
            f.render_widget(Paragraph::new(Span::styled(text, self.st(color))), r);
        }
        Rect::new(body.x + cols, body.y, body.width - cols, body.height)
    }

    /// Hovering a page in the rail: its title, panel count and problems,
    /// beside it.
    pub(in crate::dash::ui) fn draw_rail_tip(&self, f: &mut Frame, area: Rect) -> bool {
        let Some(Hit::Tab(k)) = self.hover else {
            return false;
        };
        if !matches!(self.blocks.rail.borrow().form, Some(Rail::Full(_) | Rail::Glyphs)) {
            return false;
        }
        let Some(at) = self.hits.borrow().iter().find(|(_, h)| *h == Hit::Tab(k)).map(|(r, _)| *r) else {
            return false;
        };
        let Some(tab) = self.spec_tabs().into_iter().nth(k) else {
            return false;
        };
        let n = tab.panels.iter().map(|&i| self.tab_panels(i).map_or(1, <[usize]>::len)).sum::<usize>();
        let t = self.trouble(&tab.panels);
        let plural = if n == 1 { "" } else { "s" };
        let x = at.right() + 2;
        let room = area.right().saturating_sub(x) as usize;
        let text = cut(&format!(" {} · {n} panel{plural} · {} ", tab.name, t.words()), room);
        let r = Rect::new(x, at.y, cells(&text), 1);
        if r.is_empty() {
            return false;
        }
        self.clear(f, r);
        let color = if t.n() > 0 { self.palette.warn } else { self.palette.text };
        f.render_widget(Paragraph::new(Span::styled(text, self.st(color).add_modifier(Modifier::REVERSED))), r);
        true
    }

    /// The page on show while the rail is away: the header keeps room for it.
    pub(in crate::dash::ui) fn nav_name(&self) -> Option<String> {
        if self.blocks.rail.borrow().form != Some(Rail::Away) {
            return None;
        }
        let tabs = self.spec_tabs();
        Some(tabs[self.current_tab(&tabs)].name.clone())
    }

    /// The header's title while the rail is away: the page, its problems
    /// and how many pages, as fit `at`. A click there opens the next page.
    pub(in crate::dash::ui) fn nav_title(&self, at: Rect) -> Option<Vec<Span<'static>>> {
        if self.blocks.rail.borrow().form != Some(Rail::Away) {
            return None;
        }
        let pal = &self.palette;
        let tabs = self.spec_tabs();
        let cur = self.current_tab(&tabs);
        let n = self.trouble(&tabs[cur].panels).n();
        let title = &tabs[cur].name;
        let count = (n > 0).then(|| Span::styled(format!(" ▲ {n}"), self.st(pal.warn)));
        let pages = Span::styled(format!(" · {} pages", tabs.len()), self.st(pal.muted));
        let room = at.width as usize;
        let bold = Style::default().fg(pal.text).add_modifier(Modifier::BOLD);
        let tails = [vec![count.clone(), Some(pages)], vec![count.clone()]];
        let tail: Vec<Span> = tails
            .into_iter()
            .map(|t| t.into_iter().flatten().collect::<Vec<_>>())
            .find(|t| cells(title) as usize + t.iter().map(Span::width).sum::<usize>() <= room)
            .unwrap_or_else(|| count.into_iter().collect());
        let tw = room.saturating_sub(tail.iter().map(Span::width).sum());
        let mut spans = vec![Span::styled(cut(title, tw), bold)];
        spans.extend(tail);
        let w = spans.iter().map(Span::width).sum::<usize>() as u16;
        self.hit(Rect::new(at.x, at.y, w.min(at.width), 1), Hit::Tab((cur + 1) % tabs.len()));
        Some(spans)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::ui::blocks::tests::{fed_board, key};
    use crate::dash::ui::body::tests::screen;
    use crossterm::event::KeyCode;
    use serde_json::{Value, json};

    const PANELS: &str = r#"
[[panel]]
title = "Requests"
source = "s"
kind = "kpi"
value = "requests"

[[panel]]
title = "Errors"
source = "s"
kind = "kpi"
value = "errors"

[[panel]]
title = "Deploys"
source = "s"
kind = "status"
label = "deploys[].label"
value = "deploys[].state"

[[panel]]
title = "Latency"
source = "edge"
kind = "kpi"
value = "p95"

[[page]]
title = "Overview"
glyph = "◆"
group = "Service"
panels = ["Requests", "Errors"]

[[page]]
title = "Releases"
group = "Service"
panels = ["Deploys"]

[[page]]
title = "Latency"
glyph = "∿"
group = "Edge"
panels = ["Latency"]
"#;

    /// Deploys has one blocked, and the edge source failed.
    fn data() -> Value {
        json!({
            "requests": 1200, "errors": 3,
            "deploys": [{"label": "api", "state": "blocked"}, {"label": "web", "state": "done"}],
        })
    }

    fn sided(frame: u64) -> Dash {
        let edge = "[[source]]\nid = \"edge\"\nfile = \"edge.json\"\n";
        let mut d = fed_board("nav = \"sidebar\"\n", &format!("{edge}{PANELS}"), data(), frame);
        d.sources[1].error = Some("edge.json: no such file".into());
        d
    }

    #[test]
    fn the_rail_lists_each_group_of_pages_with_their_problems_and_sums_the_board() {
        let d = sided(100);
        d.hold_still();
        let s = screen(&d, 120, 16);
        let rail: Vec<String> = s.lines().skip(1).map(|l| l.chars().take(17).collect()).collect();
        assert_eq!(rail[0].trim_end(), " Service        │", "{s}");
        assert_eq!(rail[1].trim_end(), "▌◆ Overview     │", "{s}");
        assert_eq!(rail[2].trim_end(), " R Releases ▲ 1 │", "{s}");
        assert_eq!(rail[3].trim_end(), "                │", "{s}");
        assert_eq!(rail[4].trim_end(), " Edge           │", "{s}");
        assert_eq!(rail[5].trim_end(), " ∿ Latency  ▲ 1 │", "{s}");
        assert_eq!(rail[13].trim_end(), " ▲ 2 problems   │", "the board's sum, as fits\n{s}");
        assert!(s.lines().nth(1).unwrap().contains("╭ Requests"), "the page's panels sit right of it\n{s}");
        assert!(!s.contains(" 1 Overview "), "no tab row\n{s}");
        assert!(!s.contains("Deploys"), "{s}");
    }

    #[test]
    fn it_folds_to_glyphs_then_goes_and_the_header_names_the_page() {
        let mut d = sided(100);
        d.hold_still();
        let s = screen(&d, 80, 16);
        let rail: Vec<String> = s.lines().skip(1).take(6).map(|l| l.chars().take(4).collect()).collect();
        assert_eq!(rail, ["▌◆ │", " R▲│", "   │", " ∿▲│", "   │", "   │"], "{s}");
        for (w, h) in [(50, 12), (40, 12), (30, 6), (120, 3)] {
            let s = screen(&d, w, h);
            let head = s.lines().next().unwrap();
            assert!(head.starts_with(" ✕ Overview"), "{w}x{h}\n{s}");
            assert!(!s.contains("│ ╭") && !s.contains('▌'), "no rail at {w}x{h}\n{s}");
        }
        assert!(screen(&d, 58, 12).starts_with(" ✕ Overview · 3 pages"), "{}", screen(&d, 58, 12));
        key(&mut d, KeyCode::Char('2'));
        let s = screen(&d, 58, 12);
        assert!(s.starts_with(" ✕ Releases ▲ 1 · 3 pages"), "{s}");
        assert!(s.contains("Deploys"), "{s}");
    }

    #[test]
    fn a_click_or_a_digit_opens_a_page_and_hover_names_it() {
        let mut d = sided(100);
        d.hold_still();
        screen(&d, 120, 16);
        key(&mut d, KeyCode::Char('3'));
        let s = screen(&d, 120, 16);
        assert!(s.lines().nth(6).unwrap().starts_with("▌∿ Latency"), "{s}");
        let at = |d: &Dash, k| d.hits.borrow().iter().find(|(_, h)| *h == Hit::Tab(k)).map(|(r, _)| *r).unwrap();
        let r = at(&d, 1);
        d.mouse(crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: r.x + 3,
            row: r.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        });
        let s = screen(&d, 120, 16);
        assert!(s.lines().nth(3).unwrap().starts_with("▌R Releases"), "{s}");
        assert!(s.contains("Deploys"), "{s}");
        d.hover = Some(Hit::Tab(0));
        let s = screen(&d, 120, 16);
        assert!(s.lines().nth(2).unwrap().contains("│  Overview · 2 panels · all clear "), "{s}");
        // The header, with the rail away: a click there opens the next page.
        d.hover = None;
        screen(&d, 50, 12);
        let r = at(&d, 2);
        assert_eq!((r.x, r.y), (3, 0));
    }

    #[test]
    fn rows_cascade_in_the_marker_slides_and_a_new_count_flashes() {
        let mut d = sided(100);
        let rail = |d: &Dash| -> Vec<String> {
            screen(d, 120, 16).lines().skip(1).map(|l| l.chars().take(16).collect::<String>().trim_end().to_string()).collect()
        };
        let first = rail(&d);
        assert_eq!(first[0], " Service", "{first:?}");
        assert_eq!(first[1], "", "one row a frame");
        d.clock.set(crate::dash::ui::motion::Clock { pinned: Some(102), ..Default::default() });
        let r = rail(&d);
        assert!(r[2].starts_with(" R Releases") && r[4].is_empty(), "{r:?}");
        d.clock.set(crate::dash::ui::motion::Clock { pinned: Some(200), ..Default::default() });
        assert!(rail(&d)[5].starts_with(" ∿ Latency"));
        key(&mut d, KeyCode::Char('3'));
        let r = rail(&d);
        assert!(r[1].starts_with("▌◆") && r[2].starts_with("▌R"), "a step on, its trail dim: {r:?}");
        d.clock.set(crate::dash::ui::motion::Clock { pinned: Some(203), ..Default::default() });
        let r = rail(&d);
        assert!(r[5].starts_with("▌∿") && !r[1].starts_with('▌'), "{r:?}");
        // Another page's problems breathe while motion runs.
        assert!(!r[2].ends_with("▲ 1"), "{r:?}");
        d.hold_still();
        assert!(rail(&d)[2].ends_with("▲ 1"));
    }

    #[test]
    fn a_sidebar_needs_pages_and_its_marks_are_one_narrow_character() {
        let head = "nav = \"sidebar\"\n";
        let fails = |top: &str, extra: &str| {
            let s = format!("title = \"t\"\n{top}[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[source]]\nid = \"edge\"\nfile = \"e.json\"\n{PANELS}{extra}");
            crate::dash::spec::Dashboard::parse(&s).err().map(|e| format!("{e:#}")).unwrap_or_default()
        };
        assert_eq!(fails(head, ""), "");
        let none = format!("title = \"t\"\n{head}[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[panel]]\ntitle = \"a\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"x\"\n");
        assert!(format!("{:#}", crate::dash::spec::Dashboard::parse(&none).err().unwrap()).contains("add [[page]] blocks"));
        assert!(fails("", "").contains("set nav = \"sidebar\""));
        assert!(fails(head, "[[page]]\ntitle = \"More\"\ngroup = \"Service\"\npanels = [\"Requests\"]\n").contains("is split"));
        assert!(fails(head, "[[page]]\ntitle = \"More\"\nglyph = \"界\"\npanels = [\"Requests\"]\n").contains("one narrow character"));
        // Without a glyph, a page takes its title's first letter.
        let d = sided(100);
        assert_eq!(d.dash.pages[1].glyph, 'R');
    }
}
