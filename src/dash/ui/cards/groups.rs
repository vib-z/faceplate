//! A grouped table's keys, title note and one-line form. table.rs draws
//! its rows; cards/groups.rs gathers them.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::text::Span;

use crate::dash::cards::groups::{self, FOLDED};
use crate::dash::model::PanelData;
use crate::dash::ui::{Dash, Effect};

impl Dash {
    pub(in crate::dash::ui) fn is_grouped(&self, i: usize) -> bool {
        self.dash.panels.get(i).is_some_and(groups::is_grouped)
    }

    /// ← folds the selected row's group, → opens a folded one, `F` folds
    /// every group, or opens them all when all are folded.
    pub(in crate::dash::ui) fn group_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        if !self.is_grouped(i) || self.popup.is_some() || self.charts.typing.is_some() {
            return None;
        }
        let Ok(PanelData::Table { cells, .. }) = &self.panels[i].data else { return None };
        let sel = self.panels[i].selected.min(cells.len().checked_sub(1)?);
        let Ok(PanelData::Table { rows, .. }) = &self.panels[i].data else { return None };
        let at = (0..=sel).rev().find(|&k| groups::is_head(&cells[k]))?;
        let g = groups::key(rows.get(at));
        let shut = cells[at][0].starts_with(FOLDED);
        let names: Vec<String> = (0..cells.len()).filter(|&k| groups::is_head(&cells[k])).map(|k| groups::key(rows.get(k))).collect();
        let action_key = |c: char| self.dash.actions.iter().any(|a| a.key == c);
        let fold_all = !action_key('F');
        let frame = self.tick().frame;
        let a = self.charts.arrange.entry(i).or_default();
        match k.code {
            KeyCode::Left | KeyCode::Char('h') if !shut => {
                a.folded.insert(g.clone());
            }
            KeyCode::Right | KeyCode::Char('l') if shut => {
                a.folded.remove(&g);
                a.opened = Some((g.clone(), frame));
            }
            KeyCode::Char('F') if fold_all => {
                if names.iter().all(|n| a.folded.contains(n)) {
                    a.folded.clear();
                } else {
                    a.folded.extend(names);
                }
                a.opened = None;
            }
            _ => return None,
        }
        self.rearrange(i);
        let head = match &self.panels[i].data {
            Ok(PanelData::Table { cells, rows, .. }) => (0..cells.len()).position(|k| groups::is_head(&cells[k]) && groups::key(rows.get(k)) == g),
            _ => None,
        };
        if let Some(k) = head {
            self.select(i, k);
        }
        Some(None)
    }

    /// Folded groups that hide a blocked or failed row: their names and
    /// how many such rows each hides.
    pub(in crate::dash::ui) fn hidden_waiting(&self, cells: &[Vec<String>], rows: &[serde_json::Value]) -> Vec<(String, usize)> {
        cells
            .iter()
            .zip(rows)
            .filter(|(c, _)| c.first().is_some_and(|f| f.starts_with(FOLDED)))
            .filter_map(|(c, r)| {
                let n = groups::counts(Some(r)).1;
                (n > 0).then(|| (groups::name(c).to_string(), n))
            })
            .collect()
    }

    /// The title note while folded groups hide blocked or failed rows,
    /// breathing: the panel's one loop. Longest form first.
    pub(in crate::dash::ui) fn group_note(&self, hidden: &[(String, usize)]) -> Vec<Vec<Span<'static>>> {
        let Some((first, _)) = hidden.first() else { return vec![] };
        let n: usize = hidden.iter().map(|h| h.1).sum();
        let st = self.st(self.palette.bad);
        let b = self.breathe();
        let place = if hidden.len() == 1 { first.clone() } else { format!("{} folded groups", hidden.len()) };
        [format!("{b} {n} blocked or failed in {place}"), format!("{b} {n} in {place}"), format!("{b} {n}")]
            .into_iter()
            .map(|t| vec![Span::styled(t, st)])
            .collect()
    }

    /// One line: `4 groups · 68 rows · top Engineering $48.2k`, whole
    /// parts only.
    pub(in crate::dash::ui) fn group_line(&self, i: usize, w: usize) -> Option<Vec<Span<'static>>> {
        if !self.is_grouped(i) {
            return None;
        }
        let Ok(PanelData::Table { headers, cells, rows, .. }) = &self.panels[i].data else { return None };
        let pal = &self.palette;
        let heads: Vec<usize> = (0..cells.len()).filter(|&k| groups::is_head(&cells[k])).collect();
        let n: usize = heads.iter().map(|&k| groups::counts(rows.get(k)).0).sum();
        let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let mut parts = vec![(plural(heads.len(), "group", "groups"), pal.text), (plural(n, "row", "rows"), pal.muted)];
        if let Some(&top) = heads.first() {
            let sub = cells[top].iter().zip(headers).skip(1).find(|(c, _)| !c.is_empty()).map(|(c, _)| c.clone());
            parts.push((format!("top {}{}", groups::name(&cells[top]), sub.map(|s| format!(" {s}")).unwrap_or_default()), pal.text));
        }
        let hidden = self.hidden_waiting(cells, rows);
        if !hidden.is_empty() {
            parts.insert(1, (format!("▲ {} blocked", hidden.iter().map(|h| h.1).sum::<usize>()), pal.bad));
        }
        let mut out: Vec<Span<'static>> = vec![];
        let mut used = 0;
        for (t, c) in parts {
            let add = super::super::charts::cells(&t) + if out.is_empty() { 0 } else { 3 };
            if used + add > w {
                continue;
            }
            if !out.is_empty() {
                out.push(Span::styled(" · ", self.st(pal.line)));
            }
            out.push(Span::styled(t, self.st(c)));
            used += add;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, board, fed, feed, panel, styled, style_at};
    use crate::dash::model::PanelData;
    use crate::dash::ui::Dash;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use serde_json::{Value, json};

    const SPEC: &str = r#"[[panel]]
title = "Spend"
source = "s"
kind = "table"
group_by = "rows[].team"
columns = [
  { path = "rows[].item", title = "Item" },
  { path = "rows[].status", title = "Status" },
  { path = "rows[].amount", title = "Amount", format = "int" },
]
"#;

    fn rows(cloud: f64) -> Value {
        json!({"rows": [
            {"team": "Design", "item": "Fonts", "status": "approved", "amount": 1900},
            {"team": "Eng", "item": "Cloud", "status": "approved", "amount": cloud},
            {"team": "Design", "item": "Proto tool", "status": "blocked", "amount": 2400},
            {"team": "Eng", "item": "Laptops", "status": "pending", "amount": 12600},
            {"team": "Sales", "item": "Travel", "status": "pending", "amount": 5200},
            {"item": "Stamps", "status": "approved", "amount": 40},
        ]})
    }

    fn cells(d: &Dash) -> Vec<String> {
        match &d.panels[0].data {
            Ok(PanelData::Table { cells, .. }) => cells.iter().map(|c| c.join("|")).collect(),
            other => panic!("{other:?}"),
        }
    }

    fn key(d: &mut Dash, code: KeyCode) {
        d.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    /// Verify round, new finding 3: 10 with no unit, 20 in a unit named
    /// "no unit" and 30 USD exported only {"no unit": 20, "USD": 30}.
    #[test]
    fn a_missing_unit_and_a_unit_named_no_unit_stay_apart() {
        let money = SPEC.replace("format = \"int\"", "format = \"money\"");
        let d = fed(&money, json!({"rows": [
            {"team": "Ops", "item": "a", "status": "ok", "amount": 10},
            {"team": "Ops", "item": "b", "status": "ok", "amount": 20, "unit": "no unit"},
            {"team": "Ops", "item": "c", "status": "ok", "amount": 30, "currency": "USD"},
            {"team": "Lit", "item": "d", "status": "ok", "amount": 1},
            {"team": "Lit", "item": "e", "status": "ok", "amount": 2, "unit": "(no unit)"},
        ]}), 100);
        d.hold_still();
        let (p, data) = (&d.dash.panels[0], d.panels[0].data.as_ref().unwrap());
        let j = crate::dash::cards::table_json(p, data);
        let sub = |g: &str| j["groups"].as_array().unwrap().iter().find(|x| x["group"] == g).unwrap()["subtotals"]["Amount"].clone();
        assert_eq!(sub("Ops"), json!({"": 10.0, "no unit": 20.0, "USD": 30.0}));
        let heads: Vec<String> = cells(&d).into_iter().filter(|c| c.starts_with('▾')).collect();
        assert!(heads.iter().any(|h| h.contains("10 (no unit)") && h.contains("20 no unit") && h.contains("30 USD")), "{heads:#?}");
        assert!(heads.iter().any(|h| h.contains("1 (no unit)") && h.contains("2 \"(no unit)\"")), "{heads:#?}");
    }

    /// Final check: 10 with no unit, 20 in a structured unit named "" and
    /// 30 USD exported {"": 20, "USD": 30}; an empty array did the same.
    #[test]
    fn a_unit_that_reads_empty_keeps_its_own_bucket() {
        let money = SPEC.replace("format = \"int\"", "format = \"money\"");
        let d = fed(&money, json!({"rows": [
            {"team": "Ops", "item": "a", "status": "ok", "amount": 10},
            {"team": "Ops", "item": "b", "status": "ok", "amount": 20, "unit": {"name": ""}},
            {"team": "Ops", "item": "c", "status": "ok", "amount": 30, "currency": "USD"},
            {"team": "Arr", "item": "d", "status": "ok", "amount": 1},
            {"team": "Arr", "item": "e", "status": "ok", "amount": 2, "unit": []},
            {"team": "Typed", "item": "f", "status": "ok", "amount": 3, "unit": 1},
            {"team": "Typed", "item": "g", "status": "ok", "amount": 4, "unit": "1"},
        ]}), 100);
        d.hold_still();
        let (p, data) = (&d.dash.panels[0], d.panels[0].data.as_ref().unwrap());
        let j = crate::dash::cards::table_json(p, data);
        let sub = |g: &str| j["groups"].as_array().unwrap().iter().find(|x| x["group"] == g).unwrap()["subtotals"]["Amount"].clone();
        assert_eq!(sub("Ops"), json!({"": 10.0, "{\"name\":\"\"}": 20.0, "USD": 30.0}));
        assert_eq!(sub("Arr"), json!({"": 1.0, "[]": 2.0}));
        assert_eq!(sub("Typed"), json!({"1": 3.0, "\"1\"": 4.0}));
        let heads: Vec<String> = cells(&d).into_iter().filter(|c| c.starts_with('▾')).collect();
        assert!(heads.iter().any(|h| h.contains("10 (no unit) · 20 {\"name\":\"\"} · 30 USD")), "{heads:#?}");
    }

    /// Last check, row 5: 10 with no unit, 20 in unit (no unit), 30 USD
    /// and 40 in a unit named "(no unit)" with its quotes: the 20 was lost.
    #[test]
    fn unit_names_stay_unique_when_a_fallback_meets_a_literal() {
        let money = SPEC.replace("format = \"int\"", "format = \"money\"");
        let d = fed(&money, json!({"rows": [
            {"team": "Ops", "item": "a", "status": "ok", "amount": 10},
            {"team": "Ops", "item": "b", "status": "ok", "amount": 20, "unit": "(no unit)"},
            {"team": "Ops", "item": "c", "status": "ok", "amount": 30, "currency": "USD"},
            {"team": "Ops", "item": "d", "status": "ok", "amount": 40, "unit": "\"(no unit)\""},
        ]}), 100);
        d.hold_still();
        let (p, data) = (&d.dash.panels[0], d.panels[0].data.as_ref().unwrap());
        let j = crate::dash::cards::table_json(p, data);
        let sub = j["groups"][0]["subtotals"]["Amount"].clone();
        assert_eq!(sub, json!({"": 10.0, "\"(no unit)\"": 20.0, "USD": 30.0, "\"(no unit)\" #2": 40.0}));
        let heads: Vec<String> = cells(&d).into_iter().filter(|c| c.starts_with('▾')).collect();
        assert!(heads.iter().any(|h| ["10 (no unit)", "20 \"(no unit)\"", "30 USD", "40 \"(no unit)\" #2"].iter().all(|w| h.contains(w))), "{heads:#?}");
    }

    /// Review finding 7: 1 and "1", missing and "(none)", USD and EUR.
    #[test]
    fn groups_are_their_values_as_typed_and_units_never_add_up() {
        let money = SPEC.replace("format = \"int\"", "format = \"money\"");
        let mut d = fed(&money, json!({"rows": [
            {"team": 1, "item": "a", "status": "ok", "amount": 10},
            {"team": "1", "item": "b", "status": "ok", "amount": -3},
            {"item": "c", "status": "ok", "amount": 5},
            {"team": "(none)", "item": "d", "status": "ok", "amount": 20},
            {"team": "Mixed", "item": "e", "status": "ok", "amount": 10, "currency": "USD"},
            {"team": "Mixed", "item": "f", "status": "ok", "amount": 20, "currency": "EUR"},
        ]}), 100);
        d.hold_still();
        let heads: Vec<String> = cells(&d).into_iter().filter(|c| c.starts_with('▾')).collect();
        for want in ["▾ 1||$10.00", "▾ \"1\"||-$3.00", "▾ (none)||$5.00", "▾ \"(none)\"||$20.00", "▾ Mixed||10 USD · 20 EUR"] {
            assert!(heads.contains(&want.to_string()), "{want} in {heads:#?}");
        }
        let (p, data) = (&d.dash.panels[0], d.panels[0].data.as_ref().unwrap());
        let j = crate::dash::cards::table_json(p, data);
        let mixed = j["groups"].as_array().unwrap().iter().find(|g| g["group"] == "Mixed").unwrap().clone();
        assert_eq!(mixed["subtotals"]["Amount"], json!({"USD": 10.0, "EUR": 20.0}));
        // Folding the number 1 leaves the string "1" open.
        let at = cells(&d).iter().position(|c| c.starts_with("▾ 1|")).unwrap();
        d.panels[0].selected = at;
        key(&mut d, KeyCode::Left);
        let c = cells(&d);
        assert!(c.iter().any(|c| c.starts_with("▸ 1|")) && c.iter().any(|c| c.starts_with("▾ \"1\"|")), "{c:#?}");
    }

    /// Review finding 18: 10,000 rows in 10,000 groups with a facet on the
    /// group and a range column, arranged, drawn and exported. Linear work
    /// takes under a second; the quadratic scans it had took 102 s (debug).
    #[test]
    fn ten_thousand_groups_facets_and_ranges_take_linear_time() {
        let spec = "[[panel]]\ntitle = \"Big\"\nsource = \"s\"\nkind = \"table\"\ngroup_by = \"r[].g\"\nfacets = [\"G\"]\ncolumns = [{ path = \"r[].g\", title = \"G\" }, { path = \"r[].v\", title = \"V\", range = true }]\n";
        let rows: Vec<Value> = (0..10_000).map(|k| json!({"g": format!("g{k}"), "v": (k * 37 % 1000) as f64})).collect();
        let t0 = std::time::Instant::now();
        let d = fed(spec, json!({"r": rows}), 100);
        d.hold_still();
        panel(&d, 160, 40);
        let (p, data) = (&d.dash.panels[0], d.panels[0].data.as_ref().unwrap());
        let j = crate::dash::cards::table_json(p, data);
        let took = t0.elapsed();
        assert_eq!(j["groups"].as_array().map(Vec::len), Some(10_000));
        assert!(took.as_secs() < 10, "took {took:?}");
    }

    /// The whole board drawn as a frame is, the flash count included.
    fn frame(d: &Dash, w: u16, h: u16) -> ratatui::Terminal<ratatui::backend::TestBackend> {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        t
    }

    /// Where `needle` sits on the screen: its first cell.
    fn find(t: &ratatui::Terminal<ratatui::backend::TestBackend>, needle: &str) -> (u16, u16) {
        let buf = t.backend().buffer();
        for y in 0..buf.area.height {
            let row: Vec<&str> = (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect();
            let text = row.concat();
            if let Some(b) = text.find(needle) {
                return (text[..b].chars().count() as u16, y);
            }
        }
        panic!("{needle} is not on screen");
    }

    #[test]
    fn when_most_amounts_change_only_the_subtotals_flash() {
        use ratatui::style::Modifier;
        let scaled = |k: f64| {
            let mut v = rows(18000.0);
            for r in v["rows"].as_array_mut().unwrap() {
                r["amount"] = json!((r["amount"].as_f64().unwrap() * k).round());
            }
            v
        };
        let mut d = fed(SPEC, rows(18000.0), 100);
        d.panels[0].selected = 99;
        at(&d, 200);
        // Every amount up 10%: a new picture, so no row's amount flashes,
        // while each group's subtotal does.
        feed(&mut d, scaled(1.1));
        let t = frame(&d, 80, 20);
        let buf = t.backend().buffer();
        let (x, y) = find(&t, "2,090");
        assert!(!buf[(x, y)].modifier.contains(Modifier::BOLD), "Fonts, 1,900 to 2,090, holds still");
        // Design's subtotal, 4,300 to 4,730: "730" in the panel's colour.
        let (x, y) = find(&t, "4,730");
        assert_eq!(Some(buf[(x + 2, y)].fg), d.st(d.panel_color(0)).fg, "the subtotal flashes");
        assert_ne!(Some(buf[(x, y)].fg), d.st(d.panel_color(0)).fg, "from its first changed digit");
        // One amount changes: it flashes, with its group's subtotal.
        let mut d = fed(SPEC, rows(18000.0), 100);
        d.panels[0].selected = 99;
        at(&d, 200);
        feed(&mut d, rows(18500.0));
        let t = frame(&d, 80, 20);
        let buf = t.backend().buffer();
        let (x, y) = find(&t, "18,500");
        assert!(buf[(x + 3, y)].modifier.contains(Modifier::BOLD) && !buf[(x, y)].modifier.contains(Modifier::BOLD));
        let (x, y) = find(&t, "31,100");
        assert_eq!(Some(buf[(x + 1, y)].fg), d.st(d.panel_color(0)).fg);
    }

    #[test]
    fn rows_gather_under_their_groups_with_subtotals_and_groups_go_by_subtotal() {
        let d = fed(SPEC, rows(18000.0), 100);
        assert_eq!(
            cells(&d),
            [
                "▾ Eng||30,600",
                "  Cloud|approved|18,000",
                "  Laptops|pending|12,600",
                "▾ Sales||5,200",
                "  Travel|pending|5,200",
                "▾ Design||4,300",
                "  Fonts|approved|1,900",
                "  Proto tool|blocked|2,400",
                "▾ (none)||40",
                "  Stamps|approved|40",
            ]
        );
        let p = &d.dash.panels[0];
        assert_eq!(crate::dash::cards::variant(p), Some("grouped_table"));
        let data = d.panels[0].data.as_ref().unwrap();
        assert_eq!(data.caption(5, &p.fmt).unwrap(), "Design · 2 rows · Amount: 4,300 · 1 blocked or failed");
        assert_eq!(data.caption(1, &p.fmt).unwrap(), "Item: Cloud · Status: approved · Amount: 18,000");
        // --json: the data rows alone, and each group with its rows.
        let mut j = data.json(&p.fmt);
        j.as_object_mut().unwrap().extend(crate::dash::cards::table_json(p, data));
        assert_eq!(j["rows"].as_array().unwrap().len(), 6);
        assert_eq!(j["rows"][0], json!(["Cloud", "approved", "18,000"]));
        assert_eq!(j["groups"][2]["group"], "Design");
        assert_eq!(j["groups"][2]["subtotals"]["Amount"], json!(4300.0));
        assert_eq!(j["groups"][2]["items"][1], json!(["Proto tool", "blocked", "2,400"]));
        assert_eq!(j["groups"][2]["waiting"], 1);
        // A sum or any other agg; no numbers at all: groups by size.
        let d = fed(&SPEC.replace("group_by", "agg = \"max\"\ngroup_by"), rows(18000.0), 100);
        assert_eq!(cells(&d)[0], "▾ Eng||18,000");
        let d = fed(&SPEC.replace(", format = \"int\"", "").replace("rows[].amount", "rows[].status"), rows(1.0), 100);
        let heads: Vec<String> = cells(&d).into_iter().filter(|c| c.starts_with('▾')).collect();
        assert_eq!(heads, ["▾ Design||", "▾ Eng||", "▾ (none)||", "▾ Sales||"]);
        // Nothing at all.
        let d = fed(SPEC, json!({"rows": []}), 100);
        assert!(panel(&d, 40, 6).contains("no rows"));
    }

    #[test]
    fn a_grouped_table_folds_by_key_and_a_folded_blocked_row_shows_in_the_title() {
        let mut d = fed(SPEC, rows(18000.0), 100);
        d.hold_still();
        let s = panel(&d, 50, 14);
        assert!(s.contains("│▾ Eng  2 rows                             30,600│"), "{s}");
        assert!(s.contains("│  Cloud                  approved         18,000│"), "{s}");
        // ← on a row folds its group and selects the header.
        d.panels[0].selected = 7;
        key(&mut d, KeyCode::Left);
        assert_eq!(cells(&d)[5], "▸ Design||4,300");
        assert_eq!(d.panels[0].selected, 5);
        assert!(panel(&d, 50, 14).contains("─ ▓ 1 in Design ─"), "the title says what the fold hides");
        assert!(panel(&d, 80, 14).contains("─ ▓ 1 blocked or failed in Design ─"));
        d.panels[0].selected = 0;
        let t = styled(&d, 50, 14);
        d.panels[0].selected = 5;
        assert_eq!(style_at(&t, "▸").and_then(|s| s.fg), d.st(d.palette.bad).fg, "the folded glyph takes bad");
        assert_eq!(d.compact_line(0, 80).to_string(), "4 groups · ▲ 1 blocked · 6 rows · top Eng 30,600");
        assert_eq!(d.compact_line(0, 30).to_string(), "4 groups · ▲ 1 blocked");
        // → opens it; F folds all, F again opens all.
        key(&mut d, KeyCode::Right);
        assert_eq!(cells(&d)[5], "▾ Design||4,300");
        key(&mut d, KeyCode::Char('F'));
        assert_eq!(cells(&d).len(), 4);
        assert!(cells(&d).iter().all(|c| c.starts_with('▸')));
        key(&mut d, KeyCode::Char('F'));
        assert_eq!(cells(&d).len(), 10);
        // A fetch keeps folds and sort: sorted by amount low to high, groups follow.
        key(&mut d, KeyCode::Left);
        d.charts.arrange.get_mut(&0).unwrap().sort = Some((2, false));
        feed(&mut d, rows(100.0));
        let heads: Vec<String> = cells(&d).into_iter().filter(|c| !c.starts_with("  ")).collect();
        assert_eq!(heads, ["▾ (none)||40", "▸ Design||4,300", "▾ Sales||5,200", "▾ Eng||12,700"]);
        assert!(cells(&d).contains(&"  Cloud|approved|100".to_string()));
        for (w, h) in [(30, 6), (60, 20), (160, 40), (40, 12), (20, 3), (60, 3)] {
            panel(&d, w, h);
            board(&d, w, h);
        }
    }

    #[test]
    fn headers_arrive_before_rows_and_an_opened_group_cascades_in() {
        let mut d = fed(SPEC, rows(18000.0), 100);
        let body = |d: &Dash| panel(d, 50, 14).lines().skip(2).take(10).map(|l| l.trim_matches(['│', ' ']).to_string()).collect::<Vec<_>>();
        at(&d, 101);
        let first = body(&d);
        assert!(first[0].starts_with("▾ Eng") && first[1].is_empty(), "headers first:\n{first:#?}");
        at(&d, 110);
        assert!(body(&d)[1].starts_with("Cloud"), "then rows");
        // Opening a group: its rows arrive one a frame.
        d.panels[0].selected = 5;
        key(&mut d, KeyCode::Left);
        at(&d, 200);
        key(&mut d, KeyCode::Right);
        let shown = |d: &Dash| body(d).iter().filter(|l| l.starts_with("Fonts") || l.starts_with("Proto")).count();
        let path: Vec<usize> = (200..204).map(|f| { at(&d, f); shown(&d) }).collect();
        assert_eq!(path, [0, 1, 2, 2]);
        // Reduced motion: open at once.
        key(&mut d, KeyCode::Left);
        at(&d, 300);
        key(&mut d, KeyCode::Right);
        d.hold_still();
        assert_eq!(shown(&d), 2);
    }
}
