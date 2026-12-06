//! A data table: the table kind with `facets` and `select`, after shadcn's
//! data table and its tasks example. A toolbar of facet chips with counts
//! (`Status ◐ working 3  ✓ done 5`), `c` for a column checklist, space to
//! tick rows (`☑`), and a footer with the count ticked and the page.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    text::Span,
};

use super::super::motion::{State, classify};
use super::super::{Dash, Effect, Hit};
use super::cells as width;
use crate::dash::model::PanelData;
use serde_json::Value;

impl Dash {
    pub(in crate::dash::ui) fn is_data_table(&self, i: usize) -> bool {
        self.dash.panels.get(i).is_some_and(|p| !p.facets.is_empty() || p.select)
    }

    /// Rows a data table adds to a table: the toolbar and the footer.
    pub(in crate::dash::ui) fn data_rows(&self, i: usize) -> u16 {
        let p = &self.dash.panels[i];
        u16::from(!p.facets.is_empty()) + u16::from(p.select)
    }

    /// A chip as it reads: "◐ working 3" for a state word, "high 4" else.
    fn chip_text(value: &str, n: usize) -> String {
        match classify(value) {
            State::Unknown => format!("{value} {n}"),
            st => format!("{} {value} {n}", st.glyph()),
        }
    }

    /// Every chip in toolbar order: (column, value as typed, text, count).
    fn chips(&self, i: usize) -> Vec<(usize, Value, String, usize)> {
        self.charts.arrange.get(&i).map_or(vec![], |a| {
            a.counts.iter().flat_map(|(j, vs)| vs.iter().map(move |(v, t, n)| (*j, v.clone(), t.clone(), *n))).collect()
        })
    }

    /// The toolbar above and the footer below a data table; the rest of
    /// `r` is the table's. An open column checklist takes the whole box.
    pub(in crate::dash::ui) fn data_frame(&self, f: &mut Frame, i: usize, r: Rect, cells: &[Vec<String>]) -> Rect {
        if !self.is_data_table(i) || r.height < 3 {
            return r;
        }
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let a = self.charts.arrange.get(&i);
        let buf = f.buffer_mut();
        let w = r.width as usize;
        if let Some(cur) = a.and_then(|a| a.checklist) {
            let hidden = a.map(|a| a.hidden.clone()).unwrap_or_default();
            buf.set_stringn(r.x, r.y, "Columns · space shows or hides · Esc closes", w, self.st(pal.muted));
            for (k, c) in p.columns.iter().enumerate().take(r.height as usize - 1) {
                let tick = if hidden.contains(&k) { "☐" } else { "☑" };
                let mut st = self.st(pal.text);
                if k == cur {
                    st = st.add_modifier(Modifier::REVERSED);
                }
                buf.set_stringn(r.x, r.y + 1 + k as u16, format!("{tick} {}", c.title), w, st);
            }
            return Rect::new(r.x, r.y, r.width, 0);
        }
        let mut body = r;
        if !p.facets.is_empty() {
            self.chrome_row(Rect::new(r.x, r.y, r.width, 1));
            // Chips by column: "Status ◐ working 3  ✓ done 5 · Priority high 4".
            let hints = "/ filter  c columns";
            let room = w.saturating_sub(width(hints) + 2);
            let active = a.and_then(|a| a.facet.clone());
            let mut x = r.x;
            let mut last_col = None;
            let chips = self.chips(i);
            let mut shown = 0;
            // On an update, a chip whose count moved is bold for 300 ms.
            let moved = |j: usize, v: &Value, n: usize| {
                self.updating(i, self.tick()).is_some()
                    && a.is_some_and(|a| {
                        let old = a.was.iter().find(|w| w.0 == j).and_then(|w| w.1.iter().find(|x| x.0 == *v));
                        old.map(|x| x.2) != Some(n)
                    })
            };
            for (k, (j, v, t, n)) in chips.iter().enumerate() {
                let head = if last_col != Some(*j) {
                    let sep = if last_col.is_some() { " · " } else { "" };
                    format!("{sep}{} ", p.columns[*j].title)
                } else {
                    "  ".into()
                };
                let text = Self::chip_text(t, *n);
                if (x - r.x) as usize + width(&head) + width(&text) > room {
                    break;
                }
                x = buf.set_stringn(x, r.y, &head, w, self.st(pal.muted)).0;
                let on = active.as_ref().is_some_and(|(aj, av)| aj == j && av == v);
                let mut st = if on { self.st(pal.text).add_modifier(Modifier::REVERSED) } else { self.st(pal.text) };
                if moved(*j, v, *n) {
                    st = st.add_modifier(Modifier::BOLD);
                }
                let x2 = buf.set_stringn(x, r.y, &text, w, st).0;
                self.hit(Rect::new(x, r.y, x2 - x, 1), Hit::Chip(i, k));
                x = x2;
                last_col = Some(*j);
                shown += 1;
            }
            if shown < chips.len() {
                buf.set_stringn(x, r.y, format!("  +{}", chips.len() - shown), w, self.st(pal.muted));
            }
            let hx = r.right().saturating_sub(width(hints) as u16);
            buf.set_stringn(hx, r.y, hints, width(hints), self.st(pal.muted));
            self.hit(Rect::new(hx, r.y, 8, 1), Hit::Press(KeyCode::Char('/')));
            self.hit(Rect::new(hx + 10, r.y, 9, 1), Hit::Press(KeyCode::Char('c')));
            body.y += 1;
            body.height -= 1;
        }
        if p.select && body.height >= 3 {
            let y = body.bottom() - 1;
            body.height -= 1;
            // As shadcn counts: ticked rows of the rows the filters keep,
            // folded ones included and group headers not.
            let total = self.charts.arrange.get(&i).map_or(0, |a| a.records.len());
            let ticked = self.ticked_shown(i);
            let mut parts = vec![format!("{ticked} of {total} selected")];
            for act in self.dash.actions.iter().filter(|x| x.panel == Some(i)) {
                parts.push(format!("{} {}", act.key, act.label));
            }
            if ticked > 0 {
                parts.extend(["Y copies them".into(), "Esc clears".into()]);
            } else {
                parts.extend(["space selects".into(), "a all".into()]);
            }
            // The page: rows shown of all, as the table scrolls a view at a time.
            let view = (body.height as usize).saturating_sub(1).max(1);
            let ps = &self.panels[i];
            let offset = ps.offset.min(cells.len().saturating_sub(view));
            // The range and page, the range alone, or nothing when even
            // that is wider than the panel.
            // A page number only where the view is on one: at a page's top,
            // or at the end, the last page. Between pages, the range alone.
            let right = (cells.len() > view).then(|| {
                let range = format!("{}–{} of {}", offset + 1, (offset + view).min(cells.len()), cells.len());
                let pages = cells.len().div_ceil(view);
                let page = match offset {
                    o if o + view >= cells.len() => Some(pages),
                    o if o % view == 0 => Some(o / view + 1),
                    _ => None,
                };
                page.map(|pg| format!("{range} · page {pg}/{pages}")).into_iter().chain([range]).find(|t| width(t) <= w)
            }).flatten();
            let rw = right.as_deref().map_or(0, width);
            // Whole hints only: the count first, then actions, then keys.
            let room = w.saturating_sub(rw + 2);
            let mut left = super::super::compact::cut_words(&parts[0], room);
            for p in &parts[1..] {
                if width(&left) + 3 + width(p) > room {
                    break;
                }
                left = format!("{left} · {p}");
            }
            buf.set_stringn(r.x, y, &left, w, self.st(if ticked > 0 { pal.text } else { pal.muted }));
            if let Some(right) = right {
                buf.set_stringn(r.right() - rw as u16, y, &right, rw, self.st(pal.muted));
            }
        }
        body
    }

    /// The tick box before a row in a table that selects.
    pub(in crate::dash::ui) fn tick_box(&self, i: usize, k: usize) -> Option<&'static str> {
        if !self.dash.panels[i].select {
            return None;
        }
        // A group's header is no record: no box.
        let a = self.charts.arrange.get(&i)?;
        let id = a.ids.get(k)?.as_ref()?;
        Some(if a.ticked.contains(id) { "☑ " } else { "☐ " })
    }

    pub(in crate::dash::ui) fn chip_click(&mut self, i: usize, k: usize) {
        self.set_focus(i);
        let Some((j, v, _, _)) = self.chips(i).into_iter().nth(k) else { return };
        let a = self.charts.arrange.entry(i).or_default();
        a.facet = if a.facet.as_ref() == Some(&(j, v.clone())) { None } else { Some((j, v)) };
        self.rearrange(i);
    }

    /// A data table's own keys, when no spec action takes them.
    pub(in crate::dash::ui) fn data_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        if !self.is_data_table(i) || self.popup.is_some() || self.charts.typing.is_some() {
            return None;
        }
        let p = &self.dash.panels[i];
        let (facets, select) = (!p.facets.is_empty(), p.select);
        let ncols = p.columns.len();
        let ours = |c: char| !self.dash.actions.iter().any(|a| a.key == c);
        // The checklist takes every key while it is open.
        if let Some(cur) = self.charts.arrange.get(&i).and_then(|a| a.checklist) {
            let a = self.charts.arrange.entry(i).or_default();
            match k.code {
                KeyCode::Up | KeyCode::Char('k') => a.checklist = Some(cur.saturating_sub(1)),
                KeyCode::Down | KeyCode::Char('j') => a.checklist = Some((cur + 1).min(ncols - 1)),
                KeyCode::Char(' ') => {
                    // One column always stays.
                    if !a.hidden.remove(&cur) && a.hidden.len() + 1 < ncols {
                        a.hidden.insert(cur);
                    }
                }
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('c') => a.checklist = None,
                _ => {}
            }
            return Some(None);
        }
        // PgUp and PgDn go by whole pages, so every page, the last
        // included, is one the footer can name.
        if matches!(k.code, KeyCode::PageDown | KeyCode::PageUp) {
            let (view, len) = (self.view(i), self.len(i));
            let o = self.panels[i].offset;
            let top = match k.code {
                KeyCode::PageDown => (o / view + 1) * view,
                _ if o % view == 0 => o.saturating_sub(view),
                _ => o / view * view,
            };
            let top = top.min(len.saturating_sub(1) / view * view);
            let ps = &mut self.panels[i];
            ps.offset = top.min(len.saturating_sub(view));
            ps.selected = top;
            ps.unpicked = false;
            return Some(None);
        }
        let selected = self.panels[i].selected;
        let a = self.charts.arrange.entry(i).or_default();
        let row = a.ids.get(selected).cloned().flatten();
        let shown: Vec<String> = a.records.iter().map(|r| r.0.clone()).collect();
        match k.code {
            KeyCode::Char(' ') if select && ours(' ') => {
                if let Some(id) = row
                    && !a.ticked.remove(&id)
                {
                    a.ticked.insert(id);
                }
            }
            KeyCode::Char('a') if select && ours('a') => {
                if shown.iter().all(|id| a.ticked.contains(id)) {
                    shown.iter().for_each(|id| {
                        a.ticked.remove(id);
                    });
                } else {
                    a.ticked.extend(shown);
                }
            }
            KeyCode::Char('Y') if select && ours('Y') => {
                let text = self.ticked_text(i);
                self.status = Some((format!("copied {} rows", text.lines().count().saturating_sub(1)), false));
                return Some(Some(Effect::Copy(text)));
            }
            KeyCode::Esc if !a.ticked.is_empty() => a.ticked.clear(),
            KeyCode::Esc if a.facet.is_some() => {
                a.facet = None;
                self.rearrange(i);
            }
            KeyCode::Char('f') if facets && ours('f') => {
                let chips = self.chips(i);
                let a = self.charts.arrange.entry(i).or_default();
                let at = a.facet.as_ref().and_then(|(j, v)| chips.iter().position(|c| c.0 == *j && c.1 == *v));
                a.facet = match at {
                    None => chips.first().map(|c| (c.0, c.1.clone())),
                    Some(k) => chips.get(k + 1).map(|c| (c.0, c.1.clone())),
                };
                self.rearrange(i);
            }
            KeyCode::Char('c') if ours('c') => a.checklist = Some(0),
            _ => return None,
        }
        Some(None)
    }

    /// Ticked rows among the rows the filters keep.
    fn ticked_shown(&self, i: usize) -> usize {
        let Some(a) = self.charts.arrange.get(&i) else { return 0 };
        a.records.iter().filter(|r| a.ticked.contains(&r.0)).count()
    }

    /// The ticked rows as tab-separated text, with a header row.
    fn ticked_text(&self, i: usize) -> String {
        let Ok(PanelData::Table { headers, .. }) = &self.panels[i].data else { return String::new() };
        let Some(a) = self.charts.arrange.get(&i) else { return String::new() };
        std::iter::once(headers.join("\t"))
            .chain(a.records.iter().filter(|r| a.ticked.contains(&r.0)).map(|r| r.1.join("\t")))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The one-line form's additions: " · 3 selected · Status: open".
    pub(in crate::dash::ui) fn data_line(&self, i: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let Some(a) = self.charts.arrange.get(&i) else { return vec![] };
        let mut out = vec![];
        let ticked = self.ticked_shown(i);
        if ticked > 0 {
            out.push(Span::styled(format!(" · {ticked} selected"), self.st(pal.text)));
        }
        if let Some((j, v)) = &a.facet {
            let title = self.dash.panels[i].columns.get(*j).map_or("", |c| c.title.as_str());
            // The chip's text as it reads now; a value no row holds any
            // more reads as written.
            let t = a.counts.iter().filter(|c| c.0 == *j).flat_map(|c| &c.1).find(|x| x.0 == *v).map_or_else(|| v.to_string(), |x| x.1.clone());
            out.push(Span::styled(format!(" · {title}: {t}"), self.st(pal.text)));
        }
        out
    }

    /// Whether a column is hidden by the checklist.
    pub(in crate::dash::ui) fn column_hidden(&self, i: usize, j: usize) -> bool {
        self.charts.arrange.get(&i).is_some_and(|a| a.hidden.contains(&j))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, board, feed, fed, panel, style_at, styled};
    use crate::dash::ui::Effect;
    use crossterm::event::{KeyCode, KeyEvent};
    use ratatui::style::Modifier;
    use serde_json::{Value, json};

    const SPEC: &str = r#"[[panel]]
title = "Tasks"
source = "s"
kind = "table"
columns = [{ path = "tasks[].id", title = "Task" }, { path = "tasks[].status", title = "Status" }, { path = "tasks[].priority", title = "Priority" }]
facets = ["Status", "tasks[].priority"]
select = true
"#;

    fn tasks(blocked: usize) -> Value {
        let st = ["done", "done", "working", "done", "todo", "working", "done", "todo", "done", "working", "todo", "done"];
        let rows: Vec<Value> = (0..12)
            .map(|k| {
                let s = if k < blocked { "blocked" } else { st[k] };
                let pr = ["low", "high", "medium"][k % 3];
                json!({"id": format!("T-{}", 100 + k), "status": s, "priority": pr})
            })
            .collect();
        json!({ "tasks": rows })
    }

    fn press(d: &mut crate::dash::ui::Dash, c: KeyCode) -> Option<Effect> {
        d.key(KeyEvent::from(c))
    }

    /// Review finding 5: two records that draw the same, and an edit.
    #[test]
    fn a_tick_belongs_to_its_record_not_to_what_it_draws() {
        let spec = "[[panel]]\ntitle = \"Rows\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [{ path = \"r[].name\", title = \"Name\" }, { path = \"r[].state\", title = \"State\" }]\nselect = true\n";
        let mut d = fed(spec, json!({"r": [{"id": "a", "name": "Same", "state": "open"}, {"id": "b", "name": "Same", "state": "open"}]}), 100);
        d.hold_still();
        press(&mut d, KeyCode::Char(' '));
        assert!(panel(&d, 60, 8).contains("1 of 2 selected"), "{}", panel(&d, 60, 8));
        // An edit keeps the tick with the id.
        let mut d = fed(spec, json!({"r": [{"id": "a", "name": "Alpha", "state": "open"}, {"id": "b", "name": "Beta", "state": "open"}]}), 100);
        d.hold_still();
        press(&mut d, KeyCode::Down);
        press(&mut d, KeyCode::Char(' '));
        feed(&mut d, json!({"r": [{"id": "a", "name": "Alpha", "state": "open"}, {"id": "b", "name": "Beta", "state": "closed"}]}));
        let p = panel(&d, 60, 8);
        assert!(p.contains("☑ Beta") && p.contains("1 of 2 selected"), "{p}");
        // Without ids, equal rows are still two, and 1 and "1" differ.
        let mut d = fed(spec, json!({"r": [{"name": "Same", "state": "open"}, {"name": "Same", "state": "open"}, {"id": 1, "name": "One"}, {"id": "1", "name": "One"}]}), 100);
        d.hold_still();
        press(&mut d, KeyCode::Char(' '));
        press(&mut d, KeyCode::Down);
        press(&mut d, KeyCode::Down);
        press(&mut d, KeyCode::Char(' '));
        assert!(panel(&d, 60, 8).contains("2 of 4 selected"), "{}", panel(&d, 60, 8));
    }

    #[test]
    fn the_focused_row_stays_on_its_task_when_one_is_inserted_above() {
        let mut d = fed(SPEC, tasks(0), 100);
        let id = |d: &crate::dash::ui::Dash| d.panels[0].data.as_ref().ok().and_then(|x| x.row(d.panels[0].selected)).map(|r| r["id"].clone());
        d.panels[0].selected = 1;
        assert_eq!(id(&d), Some(json!("T-101")));
        let mut more = tasks(0);
        more["tasks"].as_array_mut().unwrap().insert(0, json!({"id": "T-099", "status": "todo", "priority": "low"}));
        feed(&mut d, more);
        assert_eq!(id(&d), Some(json!("T-101")), "focus stays on T-101");
        // T-101 leaves: focus falls to the task that followed it.
        let mut fewer = tasks(0);
        fewer["tasks"].as_array_mut().unwrap().remove(1);
        feed(&mut d, fewer);
        assert_eq!(id(&d), Some(json!("T-102")));
    }

    /// Cards verify, new finding 1: a refresh that replaces every record
    /// leaves the row action no target until a row is picked again.
    #[test]
    fn a_full_refresh_leaves_the_row_action_no_target_until_a_fresh_pick() {
        let spec = "[[panel]]\nid = \"recs\"\ntitle = \"Recs\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [{ path = \"r[].name\", title = \"Name\" }]\n\n[[action]]\nkey = \"x\"\nlabel = \"Echo\"\nexec = [\"echo\", \"{id}\"]\npanel = \"recs\"\n";
        let recs = |names: &[&str]| json!({"r": names.iter().map(|n| json!({"id": n.to_lowercase(), "name": n})).collect::<Vec<_>>()});
        let mut d = fed(spec, recs(&["Alpha", "Beta", "Gamma", "Delta"]), 100);
        d.interactive = true;
        d.hold_still();
        press(&mut d, KeyCode::Down);
        assert_eq!(d.selected_row(0).unwrap()["name"], "Beta");
        feed(&mut d, recs(&["Xray", "Alpha", "Beta", "Gamma", "Delta"]));
        assert_eq!(d.selected_row(0).unwrap()["name"], "Beta");
        feed(&mut d, recs(&["One", "Two", "Three", "Four"]));
        assert_eq!(d.selected_row(0), None, "no record the owner picked");
        d.request_action(0);
        assert!(d.popup.is_none(), "the action is not armed: {:?}", d.status);
        // A fresh pick arms it again.
        press(&mut d, KeyCode::Down);
        assert_eq!(d.selected_row(0).unwrap()["name"], "Four");
        d.request_action(0);
        assert!(d.popup.is_some());
    }

    /// Final charts2 check, new finding 1: a failed refresh between two good
    /// ones keeps the picked identity, so the good one still finds it gone.
    #[test]
    fn a_failed_refresh_keeps_the_pick_for_the_next_good_one_to_check() {
        let spec = "[[panel]]\nid = \"recs\"\ntitle = \"Recs\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [{ path = \"r[].name\", title = \"Name\" }]\n\n[[action]]\nkey = \"x\"\nlabel = \"Echo\"\nexec = [\"echo\", \"{id}\"]\npanel = \"recs\"\n";
        let recs = |names: &[&str]| json!({"r": names.iter().map(|n| json!({"id": n.to_lowercase(), "name": n})).collect::<Vec<_>>()});
        let fail = |d: &mut crate::dash::ui::Dash| {
            let result = json!({"isError": true, "content": [{"type": "text", "text": "the server failed"}]});
            d.set_fetched(0, crate::dash::ui::Fetched { at: 1_796_500_000, result });
        };
        let mut d = fed(spec, recs(&["Alpha", "Beta", "Gamma", "Delta"]), 100);
        d.interactive = true;
        d.hold_still();
        press(&mut d, KeyCode::Down);
        assert_eq!(d.selected_row(0).unwrap()["name"], "Beta");
        fail(&mut d);
        assert!(d.panels[0].data.is_err(), "{:?}", d.panels[0].data);
        feed(&mut d, recs(&["One", "Two", "Three", "Four"]));
        assert_eq!(d.selected_row(0), None, "no record the owner picked");
        d.request_action(0);
        assert!(d.popup.is_none(), "the action is not armed: {:?}", d.status);
        // Beta back after a failure is still Beta, still armed.
        let mut d = fed(spec, recs(&["Alpha", "Beta", "Gamma"]), 100);
        d.hold_still();
        press(&mut d, KeyCode::Down);
        fail(&mut d);
        feed(&mut d, recs(&["Xray", "Alpha", "Beta", "Gamma"]));
        assert_eq!(d.selected_row(0).unwrap()["name"], "Beta");
    }

    #[test]
    fn a_spec_key_keeps_the_focus_on_a_row_whose_values_change() {
        let spec = "[[panel]]\ntitle = \"Svc\"\nsource = \"s\"\nkind = \"table\"\nkey = \"name\"\ncolumns = [\"svc[].name\", \"svc[].p95\"]\n";
        let rows = |names: &[(&str, i64)]| json!({"svc": names.iter().map(|(n, p)| json!({"name": n, "p95": p})).collect::<Vec<_>>()});
        let mut d = fed(spec, rows(&[("alpha", 10), ("beta", 20)]), 100);
        d.panels[0].selected = 1;
        feed(&mut d, rows(&[("new", 5), ("alpha", 11), ("beta", 25)]));
        let row = d.panels[0].data.as_ref().ok().and_then(|x| x.row(d.panels[0].selected)).unwrap();
        assert_eq!(row["name"], "beta", "{row}");
    }

    /// Review finding 8: three records in two groups, in a table that selects.
    #[test]
    fn group_headers_are_not_records_to_select() {
        let spec = "[[panel]]\ntitle = \"Rows\"\nsource = \"s\"\nkind = \"table\"\ngroup_by = \"r[].team\"\ncolumns = [{ path = \"r[].name\", title = \"Name\" }, { path = \"r[].n\", title = \"N\" }]\nselect = true\n";
        let mut d = fed(spec, json!({"r": [
            {"team": "A", "name": "one", "n": 1}, {"team": "A", "name": "two", "n": 2}, {"team": "B", "name": "three", "n": 3},
        ]}), 100);
        d.hold_still();
        let p = panel(&d, 60, 12);
        assert!(p.contains("0 of 3 selected"), "{p}");
        assert!(!p.lines().any(|l| l.contains("☐ ▾")), "a header has no box:\n{p}");
        press(&mut d, KeyCode::Char('a'));
        assert!(panel(&d, 60, 12).contains("3 of 3 selected"), "{}", panel(&d, 60, 12));
        // Folded, the records are still there and still ticked.
        press(&mut d, KeyCode::Char('F'));
        let p = panel(&d, 60, 12);
        assert!(p.contains("▸ A") && p.contains("3 of 3 selected"), "{p}");
        match press(&mut d, KeyCode::Char('Y')) {
            Some(Effect::Copy(t)) => assert_eq!(t, "Name\tN\none\t1\ntwo\t2\nthree\t3"),
            other => panic!("{other:?}"),
        }
        press(&mut d, KeyCode::Esc);
        assert!(panel(&d, 60, 12).contains("0 of 3 selected"), "{}", panel(&d, 60, 12));
    }

    /// Review finding 14: amounts −5, 5 and 10 with a facet on them, and
    /// 1 beside "1".
    #[test]
    fn facet_chips_keep_signs_and_types_apart() {
        let spec = "[[panel]]\ntitle = \"Pay\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [{ path = \"r[].name\", title = \"Name\" }, { path = \"r[].amount\", title = \"Amount\" }]\nfacets = [\"Amount\"]\n";
        let mut d = fed(spec, json!({"r": [{"name": "neg", "amount": -5}, {"name": "pos", "amount": 5}, {"name": "ten", "amount": 10}]}), 100);
        d.hold_still();
        let counts: Vec<(String, usize)> = d.charts.arrange[&0].counts[0].1.iter().map(|x| (x.1.clone(), x.2)).collect();
        assert_eq!(counts, [("-5".to_string(), 1), ("5".into(), 1), ("10".into(), 1)]);
        press(&mut d, KeyCode::Char('f'));
        let p = panel(&d, 60, 10);
        assert!(p.contains("neg") && !p.contains("pos"), "the -5 chip keeps -5 alone:\n{p}");
        let d = fed(spec, json!({"r": [{"name": "num", "amount": 1}, {"name": "text", "amount": "1"}]}), 100);
        let counts: Vec<(String, usize)> = d.charts.arrange[&0].counts[0].1.iter().map(|x| (x.1.clone(), x.2)).collect();
        assert_eq!(counts, [("\"1\"".to_string(), 1), ("1".into(), 1)]);
    }

    /// Verify round, new finding 2: string "1" and number 2, the "1" chip
    /// on, then a refresh adds number 1.
    #[test]
    fn an_active_facet_stays_on_its_typed_value_across_a_refresh() {
        let spec = "[[panel]]\ntitle = \"Pay\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [{ path = \"r[].name\", title = \"Name\" }, { path = \"r[].amount\", title = \"Amount\" }]\nfacets = [\"Amount\"]\n";
        let mut d = fed(spec, json!({"r": [{"name": "text", "amount": "1"}, {"name": "two", "amount": 2}]}), 100);
        d.hold_still();
        press(&mut d, KeyCode::Char('f'));
        assert_eq!(d.charts.arrange[&0].facet, Some((1, json!("1"))));
        feed(&mut d, json!({"r": [{"name": "text", "amount": "1"}, {"name": "two", "amount": 2}, {"name": "num", "amount": 1}]}));
        d.hold_still();
        let p = panel(&d, 70, 10);
        assert!(p.contains("text") && !p.contains("num") && !p.contains("two"), "still the string \"1\":\n{p}");
        assert_eq!(d.charts.arrange[&0].facet, Some((1, json!("1"))));
        // Its chip now reads quoted, and it is the one lit.
        let t = styled(&d, 70, 10);
        assert!(style_at(&t, "\"1\" 1").unwrap().add_modifier.contains(Modifier::REVERSED), "{p}");
    }

    /// Review finding 16: 17 rows, six to a page (85x11 here, with the
    /// toolbar; the review's 85x12 had none).
    #[test]
    fn page_keys_reach_every_page_and_the_footer_names_it() {
        let rows: Vec<Value> = (0..17).map(|k| json!({"id": format!("T-{}", 100 + k), "status": "todo", "priority": "low"})).collect();
        let mut d = fed(SPEC, json!({"tasks": rows}), 100);
        d.hold_still();
        let foot = |d: &crate::dash::ui::Dash| {
            let p = panel(d, 85, 11);
            p.lines().rev().find(|l| l.contains(" of 17")).map(|l| l.trim_matches(|c: char| c == '│' || c == ' ').to_string()).unwrap_or(p)
        };
        assert!(foot(&d).ends_with("1–6 of 17 · page 1/3"), "{}", foot(&d));
        press(&mut d, KeyCode::PageDown);
        assert!(foot(&d).ends_with("7–12 of 17 · page 2/3"), "{}", foot(&d));
        press(&mut d, KeyCode::PageDown);
        assert!(foot(&d).ends_with("12–17 of 17 · page 3/3"), "{}", foot(&d));
        press(&mut d, KeyCode::PageUp);
        assert!(foot(&d).ends_with("7–12 of 17 · page 2/3"), "{}", foot(&d));
        // Between pages, the range alone.
        for _ in 0..6 {
            press(&mut d, KeyCode::Down);
        }
        assert!(foot(&d).ends_with("8–13 of 17"), "{}", foot(&d));
    }

    #[test]
    fn a_data_table_footer_fits_its_page_range_or_drops_it() {
        let d = fed(SPEC, tasks(0), 100);
        d.hold_still();
        // A panel narrower than "1–6 of 12 · page 1/2": no overflow, the
        // range alone, then nothing.
        for w in 3..=40 {
            panel(&d, w, 12);
        }
        let foot = |d: &crate::dash::ui::Dash, w: u16| panel(d, w, 12).lines().rev().nth(1).unwrap_or_default().to_string();
        assert!(foot(&d, 40).contains("of 12 · page 1/"), "{}", foot(&d, 40));
        assert!(foot(&d, 16).contains("of 12") && !foot(&d, 16).contains("page"), "{}", foot(&d, 16));
        let mut b = d;
        b.print = true;
        board(&b, 20, 40);
    }

    #[test]
    fn a_data_table_counts_facets_and_filters_by_a_chip() {
        let mut d = fed(SPEC, tasks(0), 100);
        d.hold_still();
        let s = panel(&d, 100, 18);
        assert!(s.contains("Status ✓ done 6  ○ todo 3  ◐ working 3 · Priority high 4  low 4  medium 4"), "{s}");
        assert!(s.contains("/ filter  c columns"), "{s}");
        assert!(s.contains("☐ T-100") && s.contains("0 of 12 selected · space selects · a all"), "{s}");
        // `f` steps through the chips: first done, then working.
        press(&mut d, KeyCode::Char('f'));
        let s = panel(&d, 100, 18);
        assert_eq!(s.matches("☐ T-").count(), 6, "{s}");
        assert!(!s.contains("working  "), "only done rows:\n{s}");
        assert!(s.contains("0 of 6 selected"), "{s}");
        assert_eq!(d.compact_line(0, 80).to_string().matches("Status: done").count(), 1);
        press(&mut d, KeyCode::Char('f'));
        assert_eq!(panel(&d, 100, 18).matches("☐ T-").count(), 3);
        // A click on the chip that is on turns it off; Esc does too.
        d.chip_click(0, 0);
        assert_eq!(panel(&d, 100, 18).matches("☐ T-").count(), 6);
        d.chip_click(0, 0);
        assert_eq!(panel(&d, 100, 18).matches("☐ T-").count(), 12);
        d.chip_click(0, 3);
        press(&mut d, KeyCode::Esc);
        assert_eq!(panel(&d, 100, 18).matches("☐ T-").count(), 12);
        // Spec errors.
        let bad = "[[panel]]\ntitle = \"x\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [\"a\"]\nfacets = [\"nope\"]\n";
        let e = crate::dash::spec::Dashboard::parse(&format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{bad}")).unwrap_err();
        assert!(format!("{e:#}").contains("\"nope\" is not a column (columns: a)"), "{e:#}");
        let bar = "[[panel]]\ntitle = \"x\"\nsource = \"s\"\nkind = \"bar\"\nvalue = \"v\"\nselect = true\n";
        let e = crate::dash::spec::Dashboard::parse(&format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{bar}")).unwrap_err();
        assert!(format!("{e:#}").contains("facets and select work on table panels"), "{e:#}");
    }

    #[test]
    fn a_data_table_ticks_rows_copies_them_and_hides_columns() {
        let mut d = fed(SPEC, tasks(0), 100);
        d.hold_still();
        press(&mut d, KeyCode::Char(' '));
        press(&mut d, KeyCode::Down);
        press(&mut d, KeyCode::Down);
        press(&mut d, KeyCode::Char(' '));
        let s = panel(&d, 100, 18);
        assert!(s.contains("☑ T-100") && s.contains("☐ T-101") && s.contains("☑ T-102"), "{s}");
        assert!(s.contains("2 of 12 selected · Y copies them · Esc clears"), "{s}");
        assert!(d.compact_line(0, 80).to_string().contains(" · 2 selected"));
        let Some(Effect::Copy(text)) = press(&mut d, KeyCode::Char('Y')) else { panic!("Y copies") };
        assert_eq!(text, "Task\tStatus\tPriority\nT-100\tdone\tlow\nT-102\tworking\tmedium");
        // A facet hides a ticked row: the footer counts what is shown.
        d.chip_click(0, 0);
        assert!(panel(&d, 100, 18).contains("1 of 6 selected"));
        press(&mut d, KeyCode::Esc);
        press(&mut d, KeyCode::Esc);
        assert!(panel(&d, 100, 18).contains("0 of 12 selected"), "Esc clears the ticks");
        press(&mut d, KeyCode::Char('a'));
        assert!(panel(&d, 100, 18).contains("12 of 12 selected"));
        press(&mut d, KeyCode::Char('a'));
        assert!(panel(&d, 100, 18).contains("0 of 12 selected"));
        // The column checklist: down to Status, space hides it.
        press(&mut d, KeyCode::Char('c'));
        press(&mut d, KeyCode::Down);
        press(&mut d, KeyCode::Char(' '));
        let s = panel(&d, 60, 8);
        assert!(s.contains("☑ Task") && s.contains("☐ Status") && s.contains("Esc closes"), "{s}");
        press(&mut d, KeyCode::Esc);
        let s = panel(&d, 100, 18);
        assert!(s.lines().nth(2).unwrap().contains("Task") && !s.lines().nth(2).unwrap().contains("Status"), "{s}");
        // Every size, and the one-line forms.
        for (w, h) in [(30, 6), (60, 20), (160, 40), (40, 12), (20, 3), (60, 3)] {
            panel(&d, w, h);
            board(&d, w, h);
        }
        assert!(d.compact_line(0, 40).to_string().chars().count() <= 40);
    }

    #[test]
    fn a_data_table_bolds_a_moved_count_and_its_cell_on_an_update() {
        let mut d = fed(SPEC, tasks(0), 100);
        at(&d, 200);
        feed(&mut d, tasks(2));
        at(&d, 201);
        let t = styled(&d, 100, 18);
        let moved = style_at(&t, "▲ blocked 2").unwrap();
        assert!(moved.add_modifier.contains(Modifier::BOLD), "{moved:?}");
        let still = style_at(&t, "◐ working 3").unwrap();
        assert!(!still.add_modifier.contains(Modifier::BOLD), "an unchanged count stays plain");
        at(&d, 230);
        let t = styled(&d, 100, 18);
        assert!(!style_at(&t, "▲ blocked 2").unwrap().add_modifier.contains(Modifier::BOLD), "rests plain");
    }
}
