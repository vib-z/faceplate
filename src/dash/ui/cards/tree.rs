//! A tree: `├─ ▾ dash   ██████▌  3,300`. Guides, folds, a state glyph per
//! node, a size bar in eighths and the value at the right.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier},
    text::Span,
};

use super::cells as width;
use crate::dash::cards::Card;
use crate::dash::cards::tree::Node;
use crate::dash::mapping::fmt_num;
use crate::dash::model::PanelData;
use crate::dash::ui::motion::enter;
use crate::dash::ui::{Dash, Effect, Hit, charts};

/// The size bar's cells when there is room for it.
const BAR: usize = 10;
const NAME_CELLS: usize = 4;

impl Dash {
    fn tree_of(&self, i: usize) -> Option<&[Node]> {
        match &self.panels[i].data {
            Ok(PanelData::Card(Card::Tree(t))) => Some(t),
            _ => None,
        }
    }

    /// The nodes shown, in order: a folded node hides what is under it; a
    /// filter keeps the nodes whose names match, with their ancestors.
    pub(in crate::dash::ui) fn tree_visible(&self, i: usize, t: &[Node]) -> Vec<usize> {
        let a = self.charts.arrange.get(&i);
        let needle = a.map_or(String::new(), |a| a.filter.to_lowercase());
        if !needle.is_empty() {
            let mut keep = vec![false; t.len()];
            for k in 0..t.len() {
                if t[k].name.to_lowercase().contains(&needle) {
                    let mut j = Some(k);
                    while let Some(x) = j.filter(|&x| !keep[x]) {
                        keep[x] = true;
                        j = t[x].parent;
                    }
                }
            }
            return (0..t.len()).filter(|&k| keep[k]).collect();
        }
        let mut out = vec![];
        let mut k = 0;
        while k < t.len() {
            out.push(k);
            k = if a.is_some_and(|a| a.folded.contains(&t[k].key)) { t[k].end } else { k + 1 };
        }
        out
    }

    /// A tree's filter: the nodes whose names match, of all of them.
    pub(in crate::dash::ui) fn tree_matches(&self, i: usize) -> Option<(usize, usize)> {
        let t = self.tree_of(i)?;
        let needle = self.charts.arrange.get(&i)?.filter.to_lowercase();
        Some((t.iter().filter(|n| n.name.to_lowercase().contains(&needle)).count(), t.len()))
    }

    /// Folded nodes hiding blocked or failed ones: their count, and the
    /// first one's name.
    fn tree_hidden(&self, i: usize, t: &[Node]) -> Option<(usize, String, usize)> {
        let a = self.charts.arrange.get(&i)?;
        let shut: Vec<usize> = self.tree_visible(i, t).into_iter().filter(|&k| t[k].hides > 0 && a.folded.contains(&t[k].key)).collect();
        let first = shut.first()?;
        Some((shut.iter().map(|&k| t[k].hides).sum(), t[*first].name.clone(), shut.len()))
    }

    /// The title's one loop while a fold hides something blocked or failed.
    pub(in crate::dash::ui) fn tree_mark(&self, i: usize, t: &[Node]) -> Option<String> {
        let (n, name, folds) = self.tree_hidden(i, t)?;
        let place = if folds == 1 { name } else { format!("{folds} folds") };
        Some(format!("{} {n} blocked in {place}", self.breathe()))
    }

    pub(in crate::dash::ui) fn tree_height(&self, i: usize, t: &[Node]) -> u16 {
        (self.tree_visible(i, t).len() as u16 + 2).clamp(4, 22)
    }

    pub(in crate::dash::ui) fn draw_tree(&self, f: &mut Frame, i: usize, r: Rect, t: &[Node], color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let hide_values = self.dash.panels[i].cards.as_ref().is_some_and(|c| c.hide_tree_values);
        let ps = &self.panels[i];
        let mut vis = self.tree_visible(i, t);
        if t.is_empty() || vis.is_empty() || r.height == 0 {
            return self.quiet(f, r, if t.is_empty() { "nothing yet" } else { "nothing matches" });
        }
        let (w, h) = (r.width as usize, r.height as usize);
        // Printed: open to the depth that fits, then count the rest.
        let mut more = 0;
        if self.print && vis.len() > h {
            let room = h.saturating_sub(1).max(1);
            let all = vis.len();
            if let Some(d) = (0..).take_while(|&d| vis.iter().filter(|&&k| t[k].depth <= d).count() <= room).last() {
                vis.retain(|&k| t[k].depth <= d);
            }
            vis.truncate(room);
            more = all - vis.len();
        }
        let view = h - usize::from(more > 0);
        let pos = vis.iter().position(|&k| k == ps.selected).unwrap_or(0);
        let offset = (pos + 1).saturating_sub(view);
        // Each parent's last child shown: the guides end there.
        let mut last: HashMap<Option<usize>, usize> = HashMap::new();
        for &k in &vis {
            last.insert(t[k].parent, k);
        }
        let has_next = |k: usize| last.get(&t[k].parent) != Some(&k);
        let open = |p: usize| vis.get(p + 1).is_some_and(|&j| t[j].parent == Some(vis[p]));
        let branch_width = |n: &Node| if n.depth > 0 { 3 } else { 0 };
        let marks = |k: usize| {
            let n = &t[k];
            let fold = if n.folder(k) { 2 } else { 0 };
            let state = if !n.folder(k) || n.state().is_some() { 2 } else { 0 };
            branch_width(n) + fold + state
        };
        // The right side: a bar while there is room, and the value.
        let values: Vec<String> = if hide_values {
            Vec::new()
        } else {
            vis.iter().map(|&k| fmt_num(t[k].value, fmt)).collect()
        };
        // Leave room for row marks and a few name cells. Values that do
        // not fit stay in the caption, and the bar goes before the values.
        let min_left = vis.iter()
            .map(|&k| marks(k) + width(&t[k].name).min(NAME_CELLS))
            .max()
            .unwrap_or(0)
            .max(6);
        let vw = values.iter().map(|v| width(v)).max().unwrap_or(0);
        let vw = if vw + min_left + 1 <= w { vw } else { 0 };
        let bar_w = match w {
            _ if vw == 0 => 0,
            40.. if vw + BAR + min_left + 2 <= w => BAR,
            30.. if vw + 6 + min_left + 2 <= w => 6,
            _ => 0,
        };
        let right = vw + if bar_w > 0 { bar_w + 1 } else { 0 };
        let name_end = w.saturating_sub(right + 1);
        let top = t.iter().filter(|n| n.depth == 0).map(|n| n.value).fold(0.0, f64::max);
        // Motion: rows arrive depth first and bars grow; after an update a
        // new node arrives a row a frame; an opened node's rows cascade in.
        let entering = self.entrance(i);
        let landed = enter::arrived(view.min(vis.len() - offset), entering);
        let grow = enter::grown(entering);
        let tick = self.tick();
        let since = self.since(i, tick);
        let before: Option<HashMap<&str, f64>> = match (&ps.before, self.updating(i, tick)) {
            (Some(PanelData::Card(Card::Tree(b))), Some(_)) => Some(b.iter().map(|n| (n.key.as_str(), n.value)).collect()),
            _ => None,
        };
        // The node last opened, by place: its descendants run to its end.
        let opened = self
            .charts
            .arrange
            .get(&i)
            .and_then(|a| a.opened.clone())
            .filter(|_| !tick.still)
            .and_then(|(g, t0)| t.iter().position(|n| n.key == g).map(|o| (o, t0)));
        let mut new_seen = 0;
        let mut opened_seen = 0;
        let buf = f.buffer_mut();
        for (row, p) in (offset..vis.len().min(offset + view)).enumerate() {
            let k = vis[p];
            let n = &t[k];
            if row >= landed {
                break;
            }
            let fresh = before.as_ref().is_some_and(|b| !b.contains_key(n.key.as_str()));
            if fresh {
                new_seen += 1;
                if since.is_none_or(|s| (s as usize) < new_seen) {
                    self.moving();
                    continue;
                }
            }
            if let Some((o, t0)) = &opened
                && k > *o
                && k < t[*o].end
            {
                opened_seen += 1;
                if (tick.frame.saturating_sub(*t0) as usize) < opened_seen {
                    self.moving();
                    continue;
                }
            }
            let y = r.y + row as u16;
            let picked = self.picked(i) && ps.selected == k;
            let mut st = self.st(pal.text);
            if picked {
                st = st.add_modifier(Modifier::REVERSED);
                buf.set_string(r.x, y, " ".repeat(w), st);
            } else if hovered == Some(k) {
                st = st.add_modifier(Modifier::BOLD);
            }
            let keep = |s| if picked { st } else { s };
            // Keep the guides nearest the row's own branch.
            let mut guide = String::new();
            let mut up = n.parent;
            let mut chain = vec![];
            while let Some(a) = up {
                chain.push(a);
                up = t[a].parent;
            }
            let name_cells = width(&n.name)
                .min(NAME_CELLS)
                .min(name_end.saturating_sub(branch_width(n)));
            let ancestors = name_end.saturating_sub(marks(k) + name_cells) / 3;
            let skip = chain.len().saturating_sub(ancestors).max(1);
            for &a in chain.iter().rev().skip(skip) {
                guide.push_str(if has_next(a) { "│  " } else { "   " });
            }
            if n.depth > 0 {
                guide.push_str(if has_next(k) { "├─ " } else { "└─ " });
            }
            let marks_end = name_end.saturating_sub(name_cells);
            let mut x = buf.set_stringn(r.x, y, &guide, marks_end, keep(self.st(pal.line))).0;
            let room = |x: u16| name_end.saturating_sub((x - r.x) as usize);
            let marker_fits = |x: u16| room(x) >= name_cells + 2;
            if n.folder(k) && marker_fits(x) {
                let shut = !open(p);
                let g_st = if shut && n.hides > 0 { self.st(pal.bad) } else { self.st(color) };
                x = buf.set_stringn(x, y, if shut { "▸ " } else { "▾ " }, room(x), keep(g_st)).0;
            }
            if marker_fits(x) {
                match n.state() {
                    Some(s) => {
                        let (g, c) = self.task_glyph(s);
                        x = buf.set_stringn(x, y, format!("{g} "), room(x), keep(self.st(c))).0;
                    }
                    None if !n.folder(k) => x = buf.set_stringn(x, y, "· ", room(x), keep(self.st(pal.muted))).0,
                    None => {}
                }
            }
            let name_st = if n.folder(k) { st.add_modifier(Modifier::BOLD) } else { st };
            buf.set_stringn(x, y, charts::trunc(&n.name, room(x)), room(x), name_st);
            // The bar, as a share of the largest root, and the value.
            let vx = r.x + (w - vw) as u16;
            if bar_w > 0 {
                let cells = if top > 0.0 { n.value.max(0.0) / top * bar_w as f64 * grow } else { 0.0 };
                let mut bar = charts::hbar(cells);
                if bar.is_empty() && n.value > 0.0 {
                    bar.push('▏');
                }
                buf.set_stringn(vx - (bar_w + 1) as u16, y, bar, bar_w, keep(self.st(color)));
            }
            if vw > 0
                && let Some(v) = values.get(p)
            {
                let vx = vx + vw.saturating_sub(width(v)) as u16;
                let end = buf.set_stringn(vx, y, v, vw, st).0;
                // A changed value: bold from its first changed digit.
                if let Some(was) = before.as_ref().and_then(|b| b.get(n.key.as_str())).filter(|&&o| o != n.value) {
                    let old = fmt_num(*was, fmt);
                    let same = old.chars().zip(v.chars()).take_while(|(a, b)| a == b).count();
                    let tail: String = v.chars().skip(same).collect();
                    buf.set_stringn(end - width(&tail) as u16, y, &tail, vw, st.add_modifier(Modifier::BOLD));
                }
            }
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
        if more > 0 {
            buf.set_stringn(r.x, r.bottom() - 1, format!("+{more} more"), w, self.st(pal.muted));
        }
    }

    /// ↑↓ walk the nodes shown; ← folds a node or goes to its parent; →
    /// opens a folded node or goes to its first child.
    pub(in crate::dash::ui) fn tree_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        let t = self.tree_of(i)?;
        if self.popup.is_some() || self.charts.typing.is_some() || t.is_empty() {
            return None;
        }
        let vis = self.tree_visible(i, t);
        // A filter that matches nothing: moving goes nowhere, and every
        // other key (Esc clears the filter) is handed on.
        if vis.is_empty() {
            return match k.code {
                KeyCode::Up | KeyCode::Down | KeyCode::Left | KeyCode::Right | KeyCode::PageUp | KeyCode::PageDown | KeyCode::Home | KeyCode::End => Some(None),
                KeyCode::Char('j' | 'k' | 'h' | 'l' | 'g' | 'G') => Some(None),
                _ => None,
            };
        }
        let sel = self.panels[i].selected;
        let p = vis.iter().position(|&k| k == sel).unwrap_or(0);
        let open = vis.get(p + 1).is_some_and(|&j| t[j].parent == Some(vis[p]));
        let node = t[vis[p]].clone();
        let page = self.visible.borrow().get(i).copied().unwrap_or(1).max(1);
        let frame = self.tick().frame;
        let go = match k.code {
            KeyCode::Up | KeyCode::Char('k') => vis[p.saturating_sub(1)],
            KeyCode::Down | KeyCode::Char('j') => vis[(p + 1).min(vis.len() - 1)],
            KeyCode::PageUp => vis[p.saturating_sub(page)],
            KeyCode::PageDown => vis[(p + page).min(vis.len() - 1)],
            KeyCode::Home | KeyCode::Char('g') => vis[0],
            KeyCode::End | KeyCode::Char('G') => vis[vis.len() - 1],
            KeyCode::Left | KeyCode::Char('h') if node.folder(vis[p]) && open => {
                let key = node.key.clone();
                self.charts.arrange.entry(i).or_default().folded.insert(key);
                vis[p]
            }
            KeyCode::Left | KeyCode::Char('h') => node.parent.unwrap_or(vis[p]),
            KeyCode::Right | KeyCode::Char('l') if node.folder(vis[p]) && !open => {
                let key = node.key.clone();
                let a = self.charts.arrange.entry(i).or_default();
                a.folded.remove(&key);
                a.opened = Some((key, frame));
                vis[p]
            }
            KeyCode::Right | KeyCode::Char('l') => vis.get(p + 1).copied().filter(|_| open).unwrap_or(vis[p]),
            _ => return None,
        };
        self.panels[i].selected = go;
        self.panels[i].unpicked = false;
        self.panels[i].rev = super::super::next_rev();
        Some(None)
    }

    /// One line: `src 4,210 · 42 items · largest dash 78%`, whole parts
    /// only, with what a fold hides first.
    pub(in crate::dash::ui) fn tree_line(&self, i: usize, t: &[Node], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let full = crate::dash::cards::tree::summary(t, &self.dash.panels[i].fmt);
        let mut parts: Vec<(String, Color)> = full.split(" · ").map(|s| (s.to_string(), pal.text)).collect();
        if let Some((n, _, _)) = self.tree_hidden(i, t) {
            parts.insert(1.min(parts.len()), (format!("▲ {n} blocked"), pal.bad));
        }
        let mut out = vec![];
        let mut used = 0;
        for (s, c) in parts {
            let add = width(&s) + if out.is_empty() { 0 } else { 3 };
            if used + add > w {
                break;
            }
            if !out.is_empty() {
                out.push(Span::styled(" · ", self.st(pal.line)));
            }
            out.push(Span::styled(s, self.st(c)));
            used += add;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, board, fed, feed, panel, styled, style_at};
    use crate::dash::cards::Card;
    use crate::dash::model::PanelData;
    use crate::dash::ui::Dash;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use serde_json::{Value, json};

    const SPEC: &str = r#"[[panel]]
title = "Repo"
source = "s"
kind = "tree"
label = "files[].path"
value = "files[].lines"
fields = { state = "files[].status" }
format = "int"
"#;

    fn files(cards: i64, extra: bool) -> Value {
        let mut f = vec![
            json!({"path": "app/src/ui/table.rs", "lines": 1500, "status": "done"}),
            json!({"path": "app/src/ui/cards.rs", "lines": cards, "status": "working"}),
            json!({"path": "app/src/main.rs", "lines": 200, "status": "done"}),
            json!({"path": "app/tests/gallery.rs", "lines": 100, "status": "blocked"}),
            json!({"path": "/app/README.md/", "lines": 50}),
        ];
        if extra {
            f.push(json!({"path": "app/src/ui/tree.rs", "lines": 120, "status": "working"}));
        }
        json!({"files": f})
    }

    fn nodes(d: &Dash) -> Vec<crate::dash::cards::tree::Node> {
        match &d.panels[0].data {
            Ok(PanelData::Card(Card::Tree(t))) => t.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn key(d: &mut Dash, code: KeyCode) {
        d.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn rows(d: &Dash, w: u16, h: u16) -> Vec<String> {
        // Inside the border only: the guides keep their own │.
        panel(d, w, h)
            .lines()
            .filter(|l| l.starts_with('│'))
            .map(|l| l.chars().skip(1).collect::<String>().strip_suffix('│').unwrap_or_default().trim_end().to_string())
            .collect()
    }

    #[test]
    fn a_tree_can_use_the_bar_and_value_space_for_its_names() {
        let data = json!({"files": [{"path": "team/Operations and support", "lines": 4321, "status": "done"}]});
        let mut hidden = fed(&format!("{SPEC}bars = false\n"), data.clone(), 100);
        let mut shown = fed(&format!("{SPEC}bars = true\n"), data.clone(), 100);
        let mut default = fed(SPEC, data, 100);
        for dash in [&mut hidden, &mut shown, &mut default] {
            dash.hold_still();
        }
        let hidden_rows = rows(&hidden, 44, 6).join("\n");
        let shown_rows = rows(&shown, 44, 6).join("\n");
        assert!(hidden_rows.contains("└─ ✓ Operations and support"), "{hidden_rows}");
        for mark in ["█", "4,321"] {
            assert!(!hidden_rows.contains(mark), "{hidden_rows}");
            assert!(shown_rows.contains(mark), "{shown_rows}");
        }
        assert_eq!(rows(&shown, 44, 6), rows(&default, 44, 6));
        assert_eq!(nodes(&hidden)[0].value, 4321.0);
    }

    #[test]
    fn a_narrow_tree_keeps_the_branch_and_name_of_deep_rows() {
        for bars in [true, false] {
            let mut d = fed(&format!("{SPEC}bars = {bars}\n"), files(900, false), 100);
            d.hold_still();
            for w in [12, 14, 16] {
                let r = rows(&d, w, 12);
                assert!(r[3].contains("├─ ✓ tab"), "width {w}, bars {bars}: {r:?}");
            }
            let r = rows(&d, 14, 12);
            assert!(!r[3].starts_with("│  │"), "{r:?}");
        }
    }

    #[test]
    fn a_tree_reads_paths_or_ids_and_adds_folders_up() {
        let d = fed(SPEC, files(900, false), 100);
        let t = nodes(&d);
        let line: Vec<String> = t.iter().map(|n| format!("{}{} {}", "  ".repeat(n.depth), n.name, n.value)).collect();
        assert_eq!(
            line,
            ["app 2750", "  src 2600", "    ui 2400", "      table.rs 1500", "      cards.rs 900", "    main.rs 200", "  tests 100", "    gallery.rs 100", "  README.md 50"]
        );
        assert_eq!((t[0].leaves, t[0].hides, t[1].hides, t[0].end), (5, 1, 0, 9));
        let p = &d.dash.panels[0];
        let data = d.panels[0].data.as_ref().unwrap();
        assert_eq!(data.caption(4, &p.fmt).unwrap(), "app/src/ui/cards.rs · 900 · 33% of app · working");
        assert_eq!(data.caption(6, &p.fmt).unwrap(), "app/tests · 100 · 4% of app · 1 blocked or failed inside");
        let j = data.json(&p.fmt);
        assert_eq!(j["tree"][0]["children"][0]["children"][0]["name"], "ui");
        assert_eq!(j["tree"][0]["children"][1]["children"][0], json!({"name": "gallery.rs", "path": "app/tests/gallery.rs", "value": 100.0, "state": "blocked"}));
        // id and parent, a cycle and an unknown parent; no value: each row counts one.
        let spec = r#"[[panel]]
title = "Org"
source = "s"
kind = "tree"
label = "n[].name"
fields = { id = "n[].id", parent = "n[].up" }
"#;
        let d = fed(spec, json!({"n": [
            {"id": 1, "name": "CEO"}, {"id": 2, "name": "CTO", "up": 1}, {"id": 3, "name": "Dev", "up": 2},
            {"id": 4, "name": "Loop A", "up": 5}, {"id": 5, "name": "Loop B", "up": 4}, {"id": 6, "name": "Lost", "up": 99}
        ]}), 100);
        let names: Vec<(String, usize, f64)> = nodes(&d).iter().map(|n| (n.name.clone(), n.depth, n.value)).collect();
        assert_eq!(names[..3], [("CEO".into(), 0, 3.0), ("CTO".into(), 1, 2.0), ("Dev".into(), 2, 1.0)]);
        assert_eq!(names.len(), 6, "every row once, a cycle included");
        assert!(names.contains(&("Lost".into(), 0, 1.0)));
        // Spec errors and nothing at all.
        let parse = |p: &str| crate::dash::spec::Dashboard::parse(&format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{p}"));
        let e = parse(&SPEC.replace("state =", "colour =")).unwrap_err();
        assert!(format!("{e:#}").contains("\"colour\" is not a role of a tree (roles: id, parent, state)"), "{e:#}");
        let e = parse(&spec.replace(", parent = \"n[].up\"", "")).unwrap_err();
        assert!(format!("{e:#}").contains("id needs parent"), "{e:#}");
        assert!(panel(&fed(SPEC, json!({"files": []}), 100), 40, 6).contains("nothing yet"));
    }

    #[test]
    fn an_action_on_g_or_big_g_wins_over_the_trees_top_and_bottom() {
        for c in ['g', 'G'] {
            let spec = format!("{SPEC}[[action]]\nkey = \"{c}\"\nlabel = \"Go\"\nexec = [\"echo\", \"go\"]\n");
            let mut d = fed(&spec, files(900, false), 100);
            d.interactive = true;
            d.hold_still();
            panel(&d, 50, 12);
            key(&mut d, KeyCode::Down);
            let sel = d.panels[0].selected;
            key(&mut d, KeyCode::Char(c));
            assert!(matches!(d.popup, Some(crate::dash::ui::Popup::Confirm { action: 0, .. })), "{c}: {:?} {:?}", d.popup, d.status);
            assert_eq!(d.panels[0].selected, sel, "{c}: the tree did not move");
        }
        // Without one, they still go to the top and bottom.
        let mut d = fed(SPEC, files(900, false), 100);
        d.hold_still();
        panel(&d, 50, 12);
        key(&mut d, KeyCode::Char('G'));
        assert_ne!(d.panels[0].selected, 0);
        key(&mut d, KeyCode::Char('g'));
        assert_eq!(d.panels[0].selected, 0);
    }

    #[test]
    fn a_tree_folds_filters_and_marks_a_fold_that_hides_a_blocked_node() {
        let mut d = fed(SPEC, files(900, false), 100);
        d.hold_still();
        let r = rows(&d, 50, 12);
        assert_eq!(r[0], "▾ app                           ██████████ 2,750");
        assert_eq!(r[2], "│  ├─ ▾ ui                      ████████▊  2,400");
        assert_eq!(r[3], "│  │  ├─ ✓ table.rs             █████▌     1,500");
        assert_eq!(r[7], "│  └─ ▲ gallery.rs              ▍            100");
        assert_eq!(r[8], "└─ · README.md                  ▏             50");
        // ↓ to tests, ← folds it: its ▸ turns bad and the title breathes.
        for _ in 0..6 {
            key(&mut d, KeyCode::Down);
        }
        key(&mut d, KeyCode::Left);
        let r = rows(&d, 50, 12);
        assert_eq!(r[6], "├─ ▸ tests                      ▍            100");
        assert!(panel(&d, 50, 12).contains("▓ 1 blocked in tests"), "{}", panel(&d, 50, 12));
        d.panels[0].selected = 0;
        let t = styled(&d, 50, 12);
        assert_eq!(style_at(&t, "▸").and_then(|s| s.fg), d.st(d.palette.bad).fg);
        assert_eq!(d.compact_line(0, 80).to_string(), "app 2,750 · ▲ 1 blocked · 5 items · largest src 95%");
        assert_eq!(d.compact_line(0, 24).to_string(), "app 2,750 · ▲ 1 blocked");
        // ← on a leaf goes to its parent; → opens and then walks in.
        d.panels[0].selected = 3;
        key(&mut d, KeyCode::Left);
        assert_eq!(d.panels[0].selected, 2);
        d.panels[0].selected = 6;
        key(&mut d, KeyCode::Right);
        key(&mut d, KeyCode::Right);
        assert_eq!(d.panels[0].selected, 7);
        // A filter keeps the matches and their ancestors.
        d.charts.arrange.entry(0).or_default().filter = "card".into();
        let kept: Vec<String> = rows(&d, 50, 12).into_iter().filter(|l| !l.is_empty()).collect();
        assert_eq!(kept.len(), 5, "app, src, ui, cards.rs and the filter: {kept:#?}");
        assert_eq!(kept[3], "      └─ ◐ cards.rs             ███▎         900");
        assert!(kept[4].starts_with("/ card  1 of 9"), "{}", kept[4]);
        d.charts.arrange.entry(0).or_default().filter.clear();
        // Printed: open to the depth that fits, then count the rest.
        let mut d2 = fed(SPEC, files(900, false), 100);
        d2.print = true;
        let printed = rows(&d2, 50, 7);
        assert_eq!(printed.len(), 5);
        assert!(printed[1].starts_with("├─ ▸ src") && printed[3].starts_with("└─ · README.md"), "{printed:#?}");
        assert_eq!(printed[4], "+5 more");
        // Narrow: the bar goes before names cut.
        assert_eq!(rows(&d, 26, 12)[0], "▾ app              2,750");
        for (w, h) in [(30, 6), (60, 20), (160, 40), (40, 12), (20, 3), (60, 3)] {
            panel(&d, w, h);
            board(&d, w, h);
        }
    }

    /// Polish's hostile sweep: a 60-character title, prefix and suffix.
    #[test]
    fn a_tree_with_long_decorations_fits_or_leaves_its_values_to_hover() {
        let long = "x".repeat(60);
        let spec = SPEC.replace("title = \"Repo\"", &format!("title = \"{long}\"")).replace("format = \"int\"", &format!("format = \"int\"\nprefix = \"{long}\"\nsuffix = \"{long}\""));
        let d = fed(&spec, files(900, false), 100);
        for (w, h) in [(20, 12), (20, 50), (40, 12), (40, 50), (60, 20), (160, 40), (200, 12)] {
            for f in [100, 202, 400] {
                at(&d, f);
                panel(&d, w, h);
                board(&d, w, h);
            }
        }
        d.hold_still();
        // Too wide to show: the names keep the row, the values go to hover.
        assert_eq!(rows(&d, 60, 12)[0], "▾ app");
        let p = &d.dash.panels[0];
        assert!(d.panels[0].data.as_ref().unwrap().caption(0, &p.fmt).unwrap().contains("2,750"));
        // Wide enough: the value, then the bar too.
        assert!(rows(&d, 160, 12)[0].ends_with(&format!("{long}2,750{long}")));
        assert!(rows(&d, 200, 12)[0].contains("██████████"));
    }

    /// Review finding 6: two roots of one name, and ids 1 and "1".
    #[test]
    fn nodes_are_known_by_their_ids_not_their_names() {
        let spec = "[[panel]]\ntitle = \"Org\"\nsource = \"s\"\nkind = \"tree\"\nlabel = \"n[].name\"\nvalue = \"n[].v\"\nfields = { id = \"n[].id\", parent = \"n[].up\" }\n";
        let mut d = fed(spec, json!({"n": [
            {"id": "a", "name": "Same", "v": 1}, {"id": "a1", "name": "kid", "up": "a", "v": 1},
            {"id": "b", "name": "Same", "v": 1}, {"id": "b1", "name": "kid", "up": "b", "v": 1},
        ]}), 100);
        d.hold_still();
        assert_eq!(rows(&d, 40, 8).iter().filter(|r| r.contains("kid")).count(), 2);
        key(&mut d, KeyCode::Left);
        let r = rows(&d, 40, 8);
        assert_eq!(r.iter().filter(|r| r.contains("kid")).count(), 1, "one Same folds:\n{r:#?}");
        // 1 and "1" are two nodes; the child names the number.
        let d = fed(spec, json!({"n": [
            {"id": 1, "name": "One", "v": 3}, {"id": "1", "name": "Uno", "v": 4}, {"id": 2, "name": "kid", "up": 1, "v": 2},
        ]}), 100);
        let t = nodes(&d);
        let v = |name: &str| t.iter().find(|n| n.name == name).unwrap().value;
        assert_eq!((t.len(), v("One"), v("Uno")), (3, 5.0, 4.0));
    }

    /// Review finding 1: an empty search, kept with Enter, then `j`.
    #[test]
    fn moving_in_a_search_that_matches_nothing_goes_nowhere_and_esc_clears_it() {
        let mut d = fed(SPEC, json!({"files": [{"path": "root/leaf", "lines": 1}]}), 100);
        d.hold_still();
        key(&mut d, KeyCode::Char('/'));
        for c in "no-such-node".chars() {
            key(&mut d, KeyCode::Char(c));
        }
        key(&mut d, KeyCode::Enter);
        assert!(panel(&d, 40, 6).contains("nothing matches"));
        for code in [KeyCode::Char('j'), KeyCode::Char('k'), KeyCode::Down, KeyCode::Up, KeyCode::Left, KeyCode::Right, KeyCode::End, KeyCode::PageDown] {
            key(&mut d, code);
        }
        assert!(panel(&d, 40, 6).contains("nothing matches"));
        key(&mut d, KeyCode::Esc);
        let r = rows(&d, 40, 6);
        assert!(r[0].starts_with("▾ root") && r[1].starts_with("└─ · leaf"), "{r:#?}");
    }

    #[test]
    fn a_tree_enters_depth_first_and_a_new_node_arrives_under_its_parent() {
        let mut d = fed(SPEC, files(900, false), 100);
        at(&d, 100);
        let first = rows(&d, 50, 12);
        assert!(first[0].starts_with("▾ app") && first[3].is_empty(), "rows arrive top down:\n{first:#?}");
        at(&d, 104);
        assert!(rows(&d, 50, 12)[8].contains("README.md"));
        // An update: the new node waits a frame, the changed values go bold.
        at(&d, 200);
        feed(&mut d, files(950, true));
        let r = rows(&d, 50, 12);
        assert!(!r.iter().any(|l| l.contains("tree.rs")), "{r:#?}");
        let t = styled(&d, 50, 12);
        let buf = t.backend().buffer();
        let bold = |x: u16, y: u16| buf[(x, y)].modifier.contains(ratatui::style::Modifier::BOLD);
        let y = (0..12).find(|&y| (0..50).map(|x| buf[(x, y)].symbol()).collect::<String>().contains(" 950")).unwrap();
        let x = (0..47).find(|&x| buf[(x, y)].symbol() == "9" && buf[(x + 1, y)].symbol() == "5").unwrap();
        assert!(!bold(x, y) && bold(x + 1, y) && bold(x + 2, y), "900 → 950: bold from the changed digit");
        at(&d, 201);
        assert!(rows(&d, 50, 12).iter().any(|l| l.contains("tree.rs")));
        // The selection follows its node when a new one comes in before it.
        d.panels[0].selected = nodes(&d).iter().position(|n| n.path == "app/src/main.rs").unwrap();
        feed(&mut d, files(950, false));
        assert_eq!(nodes(&d)[d.panels[0].selected].path, "app/src/main.rs");
        feed(&mut d, files(950, true));
        assert_eq!(nodes(&d)[d.panels[0].selected].path, "app/src/main.rs");
        // Opening a fold cascades its rows in, one a frame.
        d.panels[0].selected = 2;
        key(&mut d, KeyCode::Left);
        at(&d, 300);
        key(&mut d, KeyCode::Right);
        let shown = |d: &Dash| rows(d, 50, 12).iter().filter(|l| l.contains(".rs") && l.contains("│  │")).count();
        let path: Vec<usize> = (300..305).map(|f| { at(&d, f); shown(&d) }).collect();
        assert_eq!(path, [0, 1, 2, 3, 3]);
        d.hold_still();
        assert_eq!(shown(&d), 3);
    }
}
