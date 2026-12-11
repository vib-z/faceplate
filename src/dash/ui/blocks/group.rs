//! A tab group: panels in one box, one at a time, under a row of tabs in
//! the top border. Each panel stays a whole panel (its own source,
//! selection and scroll); the group only chooses which one draws, and the
//! focus always rests on that one, so its keys and clicks work unchanged.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use serde_json::{Value, json};

use super::wipe;
use crate::dash::layout::Need;
use crate::dash::model::PanelData;
use crate::dash::spec::Kind;
use crate::dash::ui::{Dash, Effect, Hit};

fn width(spans: &[Span]) -> u16 {
    spans.iter().map(|s| s.width() as u16).sum()
}

impl Dash {
    /// The panels group `g` shows, when `g` is a group.
    pub(in crate::dash::ui) fn tab_panels(&self, g: usize) -> Option<&[usize]> {
        Some(&self.dash.panels.get(g)?.blocks.group.as_ref()?.children)
    }

    /// The group that holds panel `i`.
    pub(in crate::dash::ui) fn tab_group_of(&self, i: usize) -> Option<usize> {
        (0..self.dash.panels.len()).find(|&g| self.tab_panels(g).is_some_and(|c| c.contains(&i)))
    }

    /// The place panel `i` takes on the board: its group's when it is in
    /// one. In print every panel takes its own.
    pub(in crate::dash::ui) fn slot(&self, i: usize) -> usize {
        if self.print { i } else { self.tab_group_of(i).unwrap_or(i) }
    }

    fn tab_of(&self, g: usize) -> usize {
        let n = self.tab_panels(g).map_or(1, <[usize]>::len);
        self.blocks.active.get(&g).copied().unwrap_or(0).min(n - 1)
    }

    /// The panel group `g` shows now.
    pub(in crate::dash::ui) fn shown_child(&self, g: usize) -> Option<usize> {
        self.tab_panels(g).map(|c| c[self.tab_of(g)])
    }

    /// The places `ids` take on the board, in order: a group's for its
    /// panels; in print a group's panels each in its place instead.
    pub(in crate::dash::ui) fn places(&self, ids: impl IntoIterator<Item = usize>) -> Vec<usize> {
        let mut out: Vec<usize> = vec![];
        for i in ids {
            let add = match self.tab_panels(i) {
                Some(kids) if self.print => kids.to_vec(),
                _ if self.print && self.tab_group_of(i).is_some() => vec![],
                _ => vec![self.slot(i)],
            };
            for a in add {
                if !out.contains(&a) {
                    out.push(a);
                }
            }
        }
        out
    }

    /// Where the focus goes for panel `i`: a group's panel on show; a
    /// group's other panel brings its tab up first.
    pub(in crate::dash::ui) fn focus_for(&mut self, i: usize) -> usize {
        if let Some(c) = self.shown_child(i) {
            return c;
        }
        if let Some(g) = self.tab_group_of(i)
            && let Some(k) = self.tab_panels(g).and_then(|c| c.iter().position(|&c| c == i))
        {
            self.switch_tab_group(g, k);
        }
        i
    }

    /// Show tab `k` of group `g`; the focus follows to its panel.
    pub(super) fn switch_tab_group(&mut self, g: usize, k: usize) {
        let from = self.tab_of(g);
        if k != from && self.tab_panels(g).is_some_and(|c| k < c.len()) {
            self.blocks.active.insert(g, k);
            self.switched(g, from, None);
        }
        if let Some(c) = self.shown_child(g) {
            self.focus = c;
            self.follow_focus.set(true);
        }
    }

    /// `[` and `]` on a group's panel: the tab before or after, round. A
    /// diff keeps them for its hunks.
    pub(super) fn tab_group_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let step = match k.code {
            KeyCode::Char('[') => -1,
            KeyCode::Char(']') => 1,
            _ => return None,
        };
        let g = self.tab_group_of(self.focus)?;
        if self.dash.panels[self.focus].kind == Kind::Diff {
            return None;
        }
        let n = self.tab_panels(g)?.len() as i64;
        self.switch_tab_group(g, (self.tab_of(g) as i64 + step).rem_euclid(n) as usize);
        Some(None)
    }

    pub(super) fn tab_group_keys(&self, i: usize) -> Option<(&'static str, &'static str)> {
        (self.tab_group_of(i).is_some() && self.dash.panels[i].kind != Kind::Diff)
            .then_some(("[ ]", "the group's tab before or after (or click a tab)"))
    }

    /// A group's room: the most any of its panels wants, so switching tabs
    /// never moves the board.
    pub(in crate::dash::ui) fn tab_group_need(&self, g: usize, w: u16) -> Option<Need> {
        let needs: Vec<Need> = self.tab_panels(g)?.iter().map(|&c| self.need(c, w)).collect();
        let most = |f: fn(&Need) -> u16| needs.iter().map(f).max().unwrap_or(1);
        let p = &self.dash.panels[g];
        Some(Need {
            size: p.size,
            priority: p.priority,
            number: false,
            natural: most(|n| n.natural),
            min: most(|n| n.min),
            max: most(|n| n.max),
            whole: most(|n| n.whole),
        })
    }

    /// How many items a panel holds, for one whose items are its point.
    fn tab_count(&self, c: usize) -> Option<usize> {
        match &self.panels[c].data {
            Ok(d @ (PanelData::Table { .. } | PanelData::List(_) | PanelData::Collab(_))) => Some(d.len()),
            _ => None,
        }
    }

    /// A panel whose data or last fetch failed.
    pub(super) fn failing(&self, c: usize) -> bool {
        matches!(&self.panels[c].data, Err(e) if e != "no data yet")
            || self.dash.panels[c].source.is_some_and(|s| self.sources[s].error.is_some())
    }

    /// Tab `k`: the panel's title and its count. A hidden tab whose panel
    /// failed says `✕`, breathing while motion runs; a count that just
    /// changed flashes from its first changed digit.
    fn tab_spans(&self, g: usize, k: usize, style: Style) -> Vec<Span<'static>> {
        let c = self.tab_panels(g).map_or(0, |kids| kids[k]);
        let mut out = vec![];
        if k != self.tab_of(g) && self.failing(c) {
            let glyph = if self.tick().still { "✕" } else { self.breathe() };
            out.push(Span::styled(format!("{glyph} "), self.st(self.palette.bad)));
        }
        out.push(Span::styled(self.dash.panels[c].title.clone(), style));
        if let Some(n) = self.tab_count(c) {
            let old = self.panels[c].before.as_ref().map(|d| d.len().to_string());
            out.push(Span::styled(" ", style));
            out.extend(self.flash(c, old.as_deref(), &n.to_string(), style));
        }
        out
    }

    /// The tabs over the panel on show, drawn in `r` already: from the
    /// corner over its title and the plain border after it. Each tab has a
    /// slot either side, so the bracket slides between slots and no label
    /// shifts. `‹[Outline 12]›` when they do not fit, the panel's own title
    /// when that does not either.
    pub(super) fn tab_group_tabs(&self, f: &mut Frame, g: usize, r: Rect) {
        let pal = &self.palette;
        let Some(kids) = self.tab_panels(g) else { return };
        let active = self.tab_of(g);
        let (at, trail) = match self.since_switch(g, wipe::SLIDE) {
            Some((s, from)) => wipe::slide(from, active, Some(s)),
            None => (active, None),
        };
        let strong = self.st(pal.accent).add_modifier(Modifier::BOLD);
        let tabs: Vec<Vec<Span>> = (0..kids.len())
            .map(|k| {
                let style = if k == at {
                    strong
                } else if self.hover == Some(Hit::Choice(g, k)) {
                    self.st(pal.accent).add_modifier(Modifier::UNDERLINED)
                } else {
                    self.st(pal.muted)
                };
                self.tab_spans(g, k, style)
            })
            .collect();
        let full: u16 = tabs.iter().map(|t| width(t) + 2).sum::<u16>() + kids.len() as u16 - 1;
        let short = width(&self.tab_spans(g, active, strong)) + 4;
        let buf = f.buffer_mut();
        let edge = buf[(r.x, r.y)].style();
        let end = r.right() - 1;
        let mut z = r.x + 2;
        while z < end && buf[(z, r.y)].symbol() != "─" {
            z += 1;
        }
        while z < end && buf[(z, r.y)].symbol() == "─" {
            z += 1;
        }
        let room = z.saturating_sub(r.x + 2);
        let x0 = r.x + 1;
        if short > room {
            return;
        }
        for x in x0..z {
            buf[(x, r.y)].set_symbol("─").set_style(edge);
        }
        if full > room {
            let n = kids.len();
            let more = format!(" +{}", n - 1);
            let short = if short + super::cells(&more) <= room { short + super::cells(&more) } else { short };
            let (before, after) = ((active + n - 1) % n, (active + 1) % n);
            let arrow = |k: usize| {
                if self.hover == Some(Hit::Choice(g, k)) {
                    self.st(pal.accent).add_modifier(Modifier::UNDERLINED)
                } else {
                    self.st(pal.muted)
                }
            };
            let mut spans = vec![Span::styled("‹", arrow(before)), Span::styled("[", strong)];
            spans.extend(self.tab_spans(g, active, strong));
            spans.extend([Span::styled("]", strong), Span::styled("›", arrow(after))]);
            let arrows = width(&spans);
            spans.push(Span::styled(more, self.st(pal.muted)));
            buf.set_line(x0, r.y, &Line::from(spans), short);
            self.hit(Rect::new(x0, r.y, 1, 1), Hit::Choice(g, before));
            self.hit(Rect::new(x0 + arrows - 1, r.y, 1, 1), Hit::Choice(g, after));
            return;
        }
        let mut x = x0;
        let mut ends = vec![];
        // Entrance: whole tabs, one a frame from the corner; a tab takes
        // clicks once it is drawn.
        let entering = self.entry(g);
        let shows = |k: usize| entering.is_none_or(|s| k <= s as usize);
        for (k, t) in tabs.into_iter().enumerate() {
            if k > 0 {
                buf.set_string(x, r.y, "·", edge);
                x += 1;
            }
            let w = width(&t);
            let (open, close, es) = if k == at {
                ("[", "]", strong)
            } else if Some(k) == trail {
                ("[", "]", edge.add_modifier(Modifier::DIM))
            } else {
                (" ", " ", edge)
            };
            buf.set_string(x, r.y, open, es);
            buf.set_line(x + 1, r.y, &Line::from(t), w);
            buf.set_string(x + 1 + w, r.y, close, es);
            if shows(k) {
                self.hit(Rect::new(x, r.y, w + 2, 1), Hit::Choice(g, k));
            }
            x += w + 2;
            ends.push(x);
        }
        // The tabs not in yet blank, each taking the separator before it;
        // never a name cut mid-word.
        if let Some(s) = entering {
            let shown = ends[(s as usize).min(ends.len() - 1)];
            for x in shown..x0 + full {
                buf[(x, r.y)].set_symbol("─").set_style(edge);
            }
        }
    }

    /// The caption while the pointer is on tab `k`: that panel's own line.
    pub(super) fn tab_group_caption(&self, g: usize, k: usize, width: u16) -> Option<String> {
        let c = *self.tab_panels(g)?.get(k)?;
        let title = &self.dash.panels[c].title;
        let room = width.saturating_sub(title.chars().count() as u16 + 7);
        let line: String = self.compact_line(c, room).spans.iter().map(|s| s.content.as_ref()).collect();
        Some(format!("{title} · {}", line.trim()))
    }

    /// One line: every tab, `Outline 12 on show · Past performance 3 · Key
    /// personnel 2`, then `Outline 12 · 2 more tabs` with a failed hidden tab
    /// named when there is room, then `Outline 12 +2`, then the tab alone.
    pub(super) fn tab_group_line(&self, g: usize, w: usize) -> Option<Vec<Span<'static>>> {
        let pal = &self.palette;
        let kids = self.tab_panels(g)?;
        let k = self.tab_of(g);
        let lead = self.tab_spans(g, k, self.st(pal.text).add_modifier(Modifier::BOLD));
        let more = kids.len() - 1;
        let tabs = if more == 1 { "tab" } else { "tabs" };
        let muted = self.st(pal.muted);
        let failed = kids.iter().enumerate().find(|&(j, &c)| j != k && self.failing(c));
        let mut every = vec![Span::styled(" on show", muted)];
        for j in (0..kids.len()).filter(|&j| j != k) {
            every.push(Span::styled(" · ", self.st(pal.line)));
            every.extend(self.tab_spans(g, j, muted));
        }
        let tails = [
            Some(every),
            failed.map(|(_, &c)| {
                vec![
                    Span::styled(format!(" · {more} more {tabs} · "), muted),
                    Span::styled(format!("✕ {}", self.dash.panels[c].title), self.st(pal.bad)),
                ]
            }),
            Some(vec![Span::styled(format!(" · {more} more {tabs}"), muted)]),
            Some(vec![Span::styled(format!(" +{more}"), muted)]),
        ];
        for tail in tails.into_iter().flatten() {
            let mut spans = lead.clone();
            spans.extend(tail);
            if width(&spans) as usize <= w {
                return Some(spans);
            }
        }
        Some(lead)
    }

    /// `--json`: the group's data is its tabs, each panel's id, title and
    /// count and whether it is on show, and the title of the one on show.
    pub(super) fn tab_group_json(&self, g: usize, o: &mut Value) {
        let Some(kids) = self.tab_panels(g) else { return };
        let on = self.tab_of(g);
        let tabs: Vec<Value> = kids
            .iter()
            .enumerate()
            .map(|(k, &c)| {
                let p = &self.dash.panels[c];
                json!({"panel": p.id, "title": p.title, "count": self.tab_count(c), "shown": k == on})
            })
            .collect();
        o["data"] = json!({"tabs": tabs, "shown": self.dash.panels[kids[on]].title});
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{fed, key, problem};
    use crate::dash::ui::body::tests::screen;
    use crate::dash::ui::{Dash, Hit};
    use crossterm::event::KeyCode;
    use serde_json::{Value, json};

    const GROUP: &str = r#"
[[panel]]
title = "Proposal"
kind = "tab_group"
panels = ["outline", "past", "people"]
size = "full"
[[panel]]
id = "outline"
title = "Outline"
source = "s"
kind = "table"
columns = [{ path = "outline[].header", title = "Header" }, { path = "outline[].status", title = "Status" }]
[[panel]]
id = "past"
title = "Past performance"
source = "s"
kind = "table"
columns = [{ path = "past[].project", title = "Project" }, { path = "past[].rating", title = "Rating" }]
[[panel]]
id = "people"
title = "Key personnel"
source = "s"
kind = "table"
columns = [{ path = "people[].name", title = "Name" }, { path = "people[].role", title = "Role" }]
"#;

    const KPI: &str = r#"
[[panel]]
title = "Sections"
source = "s"
kind = "kpi"
value = "sections"
"#;

    /// Review finding 16: a tab takes clicks only once its entrance has
    /// drawn it.
    #[test]
    fn a_tab_takes_clicks_only_once_it_shows() {
        let mut d = fed(GROUP, proposal(), 100);
        d.enter();
        let tabs = |d: &Dash| -> Vec<usize> {
            let mut ks: Vec<usize> = d.hits.borrow().iter().filter_map(|(_, h)| match h { Hit::Choice(0, k) => Some(*k), _ => None }).collect();
            ks.sort();
            ks
        };
        let first = screen(&d, 120, 30);
        assert_eq!(tabs(&d), [0], "only the tab drawn: {first}");
        for (frame, ks) in [(101, vec![0, 1]), (102, vec![0, 1, 2]), (110, vec![0, 1, 2])] {
            d.clock.set(crate::dash::ui::motion::Clock { pinned: Some(frame), ..Default::default() });
            screen(&d, 120, 30);
            assert_eq!(tabs(&d), ks, "frame {frame}");
        }
    }

    fn proposal() -> Value {
        serde_json::from_str(include_str!("../../../../gallery/data/proposal.json")).unwrap()
    }

    fn line(d: &Dash, w: usize) -> String {
        d.tab_group_line(0, w).unwrap().iter().map(|s| s.content.to_string()).collect()
    }

    #[test]
    fn a_group_shows_one_panel_under_its_tabs_and_each_keeps_its_place() {
        let mut d = fed(GROUP, proposal(), 100);
        d.hold_still();
        let s = screen(&d, 80, 20);
        assert!(s.contains("╭[Outline 16]· Past performance 3 · Key personnel 2 ─"), "{s}");
        assert!(s.contains("Cover page") && !s.contains("Records portal"), "{s}");
        assert_eq!(d.focus, 1, "the focus rests on the panel on show");
        key(&mut d, KeyCode::Down);
        key(&mut d, KeyCode::Down);
        key(&mut d, KeyCode::Char(']'));
        let s = screen(&d, 80, 20);
        assert!(s.contains(" Outline 16 ·[Past performance 3]·"), "{s}");
        assert!(s.contains("Records portal") && !s.contains("Cover page"), "{s}");
        assert_eq!(d.focus, 2);
        key(&mut d, KeyCode::Char('['));
        assert_eq!((d.focus, d.panels[1].selected), (1, 2), "the outline keeps its selection");
        key(&mut d, KeyCode::Char('['));
        assert_eq!(d.focus, 3, "round from the first tab to the last");
        d.click(Some(Hit::Choice(0, 0)));
        assert_eq!(d.focus, 1, "a click on a tab shows it");
        screen(&d, 80, 20);
        d.hover = Some(Hit::Choice(0, 2));
        let s = screen(&d, 80, 20);
        assert!(s.contains("Key personnel · 2 rows"), "a hovered tab gives its panel's line:\n{s}");
    }

    #[test]
    fn the_tabs_enter_whole_one_a_frame() {
        let mut d = fed(GROUP, proposal(), 100);
        d.enter();
        let row = |frame| {
            d.clock.set(crate::dash::ui::motion::Clock { pinned: Some(frame), ..Default::default() });
            let s = screen(&d, 80, 20);
            s.lines().find(|l| l.starts_with('╭')).unwrap().to_string()
        };
        let rows: Vec<String> = (100..104).map(row).collect();
        assert!(rows[0].starts_with("╭[Outline 16]────"), "{rows:#?}");
        assert!(rows[1].starts_with("╭[Outline 16]· Past performance 3 ────"), "{rows:#?}");
        assert!(rows[2].starts_with("╭[Outline 16]· Past performance 3 · Key personnel 2 ─"), "{rows:#?}");
        assert_eq!(rows[3], rows[2], "at rest");
    }

    #[test]
    fn tab_walks_the_board_and_a_hidden_panel_brings_its_tab_up() {
        let mut d = fed(&format!("{KPI}{GROUP}"), proposal(), 100);
        d.hold_still();
        screen(&d, 100, 30);
        assert_eq!(d.focus, 0);
        key(&mut d, KeyCode::Tab);
        assert_eq!(d.focus, 2, "Tab goes to the group's panel on show");
        key(&mut d, KeyCode::Tab);
        assert_eq!(d.focus, 0, "and on past the hidden ones");
        d.set_focus(4);
        assert_eq!((d.focus, d.tab_of(1)), (4, 2), "focusing a hidden panel shows its tab");
        assert!(screen(&d, 100, 30).contains("[Key personnel 2]"));
    }

    #[test]
    fn print_draws_every_panel_and_one_line_counts_the_rest() {
        let mut d = fed(GROUP, proposal(), 100);
        d.hold_still();
        d.print = true;
        let s = screen(&d, 100, 40);
        for t in ["Outline", "Past performance", "Key personnel"] {
            assert!(s.contains(&format!("╭ {t} ")), "{t}:\n{s}");
        }
        d.print = false;
        assert_eq!(line(&d, 80), "Outline 16 on show · Past performance 3 · Key personnel 2");
        assert_eq!(line(&d, 40), "Outline 16 · 2 more tabs");
        assert_eq!(line(&d, 20), "Outline 16 +2");
        assert_eq!(line(&d, 8), "Outline 16");
    }

    #[test]
    fn a_hidden_tab_whose_panel_failed_says_so() {
        let mut d = fed(GROUP, proposal(), 100);
        d.hold_still();
        d.sources[0].error = Some("timed out".into());
        let s = screen(&d, 90, 20);
        assert!(s.contains("[Outline 16]· ✕ Past performance 3 · ✕ Key personnel 2"), "{s}");
        assert_eq!(line(&d, 60), "Outline 16 · 2 more tabs · ✕ Past performance");
    }

    #[test]
    fn every_size_shows_the_tab_on_show() {
        let d = fed(&format!("{KPI}{GROUP}"), proposal(), 100);
        d.hold_still();
        for (w, h) in [(30, 6), (40, 12), (60, 20), (160, 40), (20, 3)] {
            let s = screen(&d, w, h);
            assert!(h < 6 || s.contains("Outline 16"), "{w}x{h}:\n{s}");
        }
        assert!(screen(&d, 40, 12).contains("‹[Outline 16]› +2"));
    }

    #[test]
    fn json_lists_the_tabs_and_the_one_on_show() {
        let mut d = fed(GROUP, proposal(), 100);
        key(&mut d, KeyCode::Char(']'));
        let mut o = json!({});
        d.blocks_json(0, &mut o);
        assert_eq!(o["data"]["shown"], "Past performance");
        assert_eq!(o["data"]["tabs"][0], json!({"panel": "outline", "title": "Outline", "count": 16, "shown": false}));
        assert_eq!(o["data"]["tabs"][1]["shown"], true);
        assert_eq!(d.panel_summary(0), "Past performance 3 on show · Outline 16 · Key personnel 2");
    }

    #[test]
    fn a_group_names_panels_that_exist_once() {
        let group = |panels: &str| format!("[[panel]]\ntitle = \"G\"\nkind = \"tab_group\"\npanels = {panels}\n{KPI}");
        assert!(problem(&group(r#"["Sections"]"#)).contains("two or more"));
        assert!(problem(&group(r#"["Sections", "Nope"]"#)).contains("no panel has that id or title"));
        assert!(problem(&group(r#"["Sections", "G"]"#)).contains("not groups"));
        assert!(problem(&group(r#"["Sections", "Sections"]"#)).contains("twice"));
        let other = "[[panel]]\ntitle = \"Done\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"done\"\n";
        let h = "[[panel]]\ntitle = \"H\"\nkind = \"tab_group\"\npanels = [\"Done\", \"Sections\"]\n";
        let two = format!("{}{other}{h}", group(r#"["Sections", "Done"]"#));
        assert!(problem(&two).contains("already in the group \"G\""), "{}", problem(&two));
        assert!(problem(&format!("{KPI}panels = [\"x\"]\n")).contains("panels is for tab_group"));
        assert_eq!(problem(GROUP), "");
    }
}
