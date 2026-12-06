//! A compare table: options across, features down under their groups, ✓
//! and —, the starred option bold, and `▲ best` on each number row's best.
//! Narrow, one option at a time.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use super::cells as width;

use crate::dash::cards::Card;
use crate::dash::cards::compare::{Cell, Compare};
use crate::dash::model::PanelData;
use crate::dash::ui::motion::enter;
use crate::dash::ui::{Dash, Effect, Hit};

/// A body row: a group's subheading, or a feature.
enum Row<'a> {
    Group(&'a str),
    Feature(usize),
}

impl Dash {
    fn compare_before(&self, i: usize) -> Option<&Compare> {
        match &self.panels[i].before {
            Some(PanelData::Card(Card::Compare(c))) => Some(c),
            _ => None,
        }
    }

    pub(in crate::dash::ui) fn compare_height(c: &Compare) -> u16 {
        let groups = Self::compare_rows(c).len() - c.features.len();
        (c.features.len() + groups) as u16 + 3
    }

    fn compare_rows(c: &Compare) -> Vec<Row<'_>> {
        let mut out = vec![];
        let mut last: Option<&str> = None;
        for (k, f) in c.features.iter().enumerate() {
            if let Some(g) = f.group.as_deref()
                && last != Some(g)
            {
                out.push(Row::Group(g));
                last = Some(g);
            }
            out.push(Row::Feature(k));
        }
        out
    }

    pub(in crate::dash::ui) fn draw_compare(&self, f: &mut Frame, i: usize, r: Rect, c: &Compare, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let ps = &self.panels[i];
        let (w, h) = (r.width as usize, r.height as usize);
        if c.options.is_empty() || c.features.is_empty() || h == 0 {
            return self.quiet(f, r, "nothing to compare");
        }
        let n = c.options.len();
        let focused = self.picked(i);
        let (sel_f, sel_o) = c.at(ps.selected.min(c.len() - 1));
        let grouped = c.features.iter().any(|f| f.group.is_some());
        let indent = if grouped { 2 } else { 0 };
        let names_w = c.features.iter().map(|f| width(&f.name)).max().unwrap_or(0) + indent;
        let head = |o: usize| if c.recommended == Some(o) { format!("★ {}", c.options[o]) } else { c.options[o].clone() };
        // An option's width with a marker of `mark` cells beside any number
        // that could be best, so a moving mark never moves the columns.
        let ranked = |f: &crate::dash::cards::compare::Feature, o: usize| {
            matches!(f.cells[o], Cell::Num(..))
                && f.cells.iter().filter(|c| matches!(c, Cell::Num(..))).count() >= 2
                && !f.cells.iter().any(|c| matches!(c, Cell::Text(_)))
        };
        let col_w = |o: usize, mark: usize| {
            let cells = c.features.iter().map(|f| width(f.cells[o].text()) + if ranked(f, o) { mark } else { 0 });
            cells.max().unwrap_or(0).max(width(&head(o)))
        };
        // Every option with `▲ best`, then with `▲`, then one option at a
        // time; the feature names give way first.
        let forms = [(7, 3), (2, 2)];
        let fit = forms.iter().find_map(|&(mark, gap)| {
            let cols: Vec<usize> = (0..n).map(|o| col_w(o, mark)).collect();
            let need = cols.iter().sum::<usize>() + gap * n;
            (need + names_w.min(12) <= w).then_some((mark, gap, cols, need))
        });
        let (mark, gap, shown, cols): (usize, usize, Vec<usize>, Vec<usize>) = match fit {
            Some((mark, gap, cols, _)) => (mark, gap, (0..n).collect(), cols),
            None => {
                let mark = if col_w(sel_o, 7) + 3 + names_w.min(10) <= w { 7 } else { 2 };
                (mark, 2, vec![sel_o], vec![col_w(sel_o, mark)])
            }
        };
        let single = shown.len() == 1 && n > 1;
        let names_w = w.saturating_sub(cols.iter().sum::<usize>() + gap * cols.len()).min(names_w.max(4));
        let x_of = |k: usize| r.x + (names_w + gap + cols[..k].iter().sum::<usize>() + gap * k) as u16;
        let rows = Self::compare_rows(c);
        let body = h.saturating_sub(1);
        // The body rows around the selected feature.
        let sel_row = rows.iter().position(|x| matches!(x, Row::Feature(k) if *k == sel_f)).unwrap_or(0);
        let top = (sel_row + 1).saturating_sub(body).min(rows.len().saturating_sub(body));
        // In: the rows a few a frame, top down; the best marks once they
        // have all arrived.
        let u = self.entrance(i);
        let reach = enter::arrived(rows.len(), u);
        let marks = u.is_none();
        let tick = self.tick();
        let since = self.since(i, tick);
        let before = self.compare_before(i);
        let buf = f.buffer_mut();
        let muted = self.st(pal.muted);
        // The header: the options, the starred one bold with its ★; narrow,
        // the option shown and where it sits.
        for (k, &o) in shown.iter().enumerate() {
            let mut st = self.st(pal.text).add_modifier(Modifier::BOLD);
            if focused && o == sel_o && !single {
                st = st.add_modifier(Modifier::REVERSED);
            }
            let x = x_of(k);
            if c.recommended == Some(o) {
                buf.set_string(x, r.y, "★ ", self.st(color).patch(Style::default().add_modifier(st.add_modifier)));
                buf.set_stringn(x + 2, r.y, &c.options[o], cols[k].saturating_sub(2), st);
            } else {
                buf.set_stringn(x, r.y, &c.options[o], cols[k], st);
            }
        }
        if single {
            let at = format!("‹{}/{n}›", sel_o + 1);
            if width(&at) < names_w {
                buf.set_string(r.x, r.y, &at, muted);
            }
        }
        for (dy, row) in rows.iter().enumerate().skip(top).take(body) {
            if dy >= reach {
                break;
            }
            let y = r.y + 1 + (dy - top) as u16;
            let fi = match row {
                Row::Group(g) => {
                    buf.set_stringn(r.x, y, g, w, self.st(pal.text).add_modifier(Modifier::BOLD));
                    continue;
                }
                Row::Feature(fi) => *fi,
            };
            let ft = &c.features[fi];
            let name = super::super::charts::trunc(&ft.name, names_w.saturating_sub(indent));
            buf.set_string(r.x + indent as u16, y, name, self.st(pal.text));
            // Where the best mark was, so a moved mark steps across.
            let old = before.and_then(|b| b.features.iter().find(|x| x.name == ft.name));
            let was_best = old.and_then(|o| match o.best.as_slice() {
                [one] => before.and_then(|b| c.options.iter().position(|x| *x == b.options[*one])),
                _ => None,
            });
            let stepping = match (was_best, ft.best.as_slice(), since) {
                (Some(a), [b], Some(s)) if a != *b && (s as usize) < a.abs_diff(*b) => {
                    self.moving();
                    Some(if a < *b { a + s as usize } else { a - s as usize })
                }
                _ => None,
            };
            for (k, &o) in shown.iter().enumerate() {
                let cell = &ft.cells[o];
                let item = fi * n + o;
                let x = x_of(k);
                let mut base = Style::default();
                if c.recommended == Some(o) {
                    base = base.add_modifier(Modifier::BOLD);
                }
                if focused && item == ps.selected {
                    base = base.add_modifier(Modifier::REVERSED);
                } else if hovered == Some(item) {
                    base = base.add_modifier(Modifier::BOLD);
                }
                let tone = match cell {
                    Cell::Yes => pal.good,
                    Cell::No | Cell::Missing => pal.muted,
                    _ => pal.text,
                };
                let was = old.and_then(|of| {
                    let bo = before?.options.iter().position(|x| *x == c.options[o])?;
                    Some(of.cells.get(bo)?.text().to_string())
                });
                let spans = self.flash(i, was.as_deref(), cell.text(), self.st(tone).patch(base));
                let end = buf.set_line(x, y, &Line::from(spans), cols[k] as u16).0;
                let best_here = match stepping {
                    Some(at) => at == o,
                    None => ft.best.contains(&o),
                };
                if marks && best_here {
                    let m = if mark == 7 && stepping.is_none() { " ▲ best" } else { " ▲" };
                    buf.set_stringn(end, y, m, (x + cols[k] as u16).saturating_sub(end) as usize, self.st(pal.good).patch(base));
                }
                self.hit(Rect::new(x, y, cols[k] as u16, 1), Hit::Item(i, item));
            }
        }
    }

    /// ←→ an option (narrow, the option shown), ↑↓ a feature.
    pub(in crate::dash::ui) fn compare_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        let Ok(PanelData::Card(Card::Compare(c))) = &self.panels[i].data else { return None };
        if self.popup.is_some() || self.charts.typing.is_some() || c.len() == 0 {
            return None;
        }
        let (n, len) = (c.options.len(), c.len());
        let cur = self.panels[i].selected.min(len - 1);
        let next = match k.code {
            KeyCode::Left | KeyCode::Char('h') => if cur % n > 0 { cur - 1 } else { cur },
            KeyCode::Right | KeyCode::Char('l') => if cur % n + 1 < n { cur + 1 } else { cur },
            KeyCode::Up | KeyCode::Char('k') => cur.checked_sub(n).unwrap_or(cur),
            KeyCode::Down | KeyCode::Char('j') => Some(cur + n).filter(|&x| x < len).unwrap_or(cur),
            _ => return None,
        };
        self.select(i, next);
        Some(None)
    }

    /// One line: `3 options · best value Pro · 12 features`, whole parts.
    pub(in crate::dash::ui) fn compare_line(&self, c: &Compare, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let mut parts = c.parts();
        while parts.len() > 1 && width(&parts.join(" · ")) > w {
            // The count of features goes first, then the options.
            parts.remove(if parts.len() == 3 { 2 } else { 0 });
        }
        let mut out = vec![];
        for (k, p) in parts.into_iter().enumerate() {
            if k > 0 {
                out.push(Span::styled(" · ", self.st(pal.line)));
            }
            let st = if p.starts_with('★') || p.starts_with("best") { self.st(pal.text).add_modifier(Modifier::BOLD) } else { self.st(pal.muted) };
            out.push(Span::styled(p, st));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, board, fed, feed, panel, style_at, styled};
    use crate::dash::cards::Card;
    use crate::dash::cards::compare::Compare;
    use crate::dash::model::PanelData;
    use crate::dash::ui::Dash;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::style::Modifier;
    use serde_json::{Value, json};

    const SPEC: &str = r#"[[panel]]
title = "Plans"
source = "s"
kind = "table"
versus = true
recommend = "Pro"
columns = [
  { path = "p[].name", title = "Plan" },
  { path = "p[].price", title = "Price", format = "int", prefix = "$", good = "down", group = "Billing" },
  { path = "p[].seats", title = "Seats", format = "int", group = "Usage" },
  { path = "p[].api", title = "API", format = "int", group = "Usage" },
  { path = "p[].sso", title = "SSO", group = "Security" },
]
"#;

    /// Three made-up plans; Team's API allowance moves.
    fn plans(team_api: i64) -> Value {
        json!({"p": [
            {"name": "Free", "price": 0, "seats": 1, "api": 1000, "sso": false},
            {"name": "Pro", "price": 12, "seats": 10, "api": 50000, "sso": {"value": true, "note": "Google only"}},
            {"name": "Team", "price": 30, "seats": 10, "api": team_api, "sso": true},
        ]})
    }

    fn compare(d: &Dash) -> Compare {
        match &d.panels[0].data {
            Ok(PanelData::Card(Card::Compare(c))) => c.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn key(d: &mut Dash, code: KeyCode) {
        d.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn rows(d: &Dash, w: u16, h: u16) -> Vec<String> {
        panel(d, w, h)
            .lines()
            .filter(|l| l.starts_with('│'))
            .map(|l| l.chars().skip(1).collect::<String>().strip_suffix('│').unwrap_or_default().trim_end().to_string())
            .collect()
    }

    /// Review finding 15: two options named Pro, a price written "0", and
    /// a feature given as false beside one not given at all.
    #[test]
    fn a_recommendation_names_one_option_and_missing_is_not_false() {
        let d = fed(SPEC, json!({"p": [{"name": "Pro", "price": 15}, {"name": "Pro", "price": 9}, {"name": "Basic", "price": "0"}]}), 100);
        match &d.panels[0].data {
            Err(e) => assert!(e.contains("recommend = \"Pro\" names 2 options"), "{e}"),
            other => panic!("{other:?}"),
        }
        let d = fed(SPEC, json!({"p": [
            {"name": "Pro", "price": 15, "sso": false}, {"name": "Lite", "price": 9}, {"name": "Basic", "price": "0", "sso": true},
        ]}), 100);
        let c = compare(&d);
        assert_eq!((c.features[0].cells[2].text(), c.features[0].best.clone()), ("$0", vec![2]), "\"0\" is the lowest price");
        let j = d.panels[0].data.as_ref().unwrap().json(&Default::default());
        assert_eq!(j["features"][3]["values"], json!([false, null, true]));
        assert_eq!(c.caption(10).unwrap(), "Lite · SSO · no value given");
    }

    #[test]
    fn a_compare_table_turns_rows_into_options_and_marks_the_best() {
        let d = fed(SPEC, plans(40000), 100);
        let c = compare(&d);
        assert_eq!(c.options, ["Free", "Pro", "Team"]);
        let best: Vec<Vec<usize>> = c.features.iter().map(|f| f.best.clone()).collect();
        // Price: lowest is best. Seats: a tie, both marked. SSO: no numbers.
        assert_eq!(best, [vec![0], vec![1, 2], vec![1], vec![]]);
        assert_eq!((c.recommended, c.leader()), (Some(1), Some(1)));
        assert_eq!(c.caption(4).unwrap(), "Pro · Seats · 10 · ▲ best");
        assert_eq!(c.caption(10).unwrap(), "Pro · SSO · included · Google only");
        assert_eq!(c.caption(9).unwrap(), "Free · SSO · not included");
        assert_eq!(c.parts(), ["3 options", "★ Pro", "4 features"]);
        let j = c.json();
        assert_eq!(j["recommended"], "Pro");
        assert_eq!(j["features"][1], json!({"name": "Seats", "group": "Usage", "values": [1.0, 10.0, 10.0], "notes": [null, null, null], "best": ["Pro", "Team"]}));
        assert_eq!(j["features"][3]["values"], json!([false, true, true]));
        // Without a star, the option most often best; a word in a row (an
        // allowance "unlimited") leaves it without a best.
        let d = fed(&SPEC.replace("recommend = \"Pro\"\n", ""), json!({"p": [
            {"name": "Free", "price": 0, "seats": 1, "api": 1000},
            {"name": "Pro", "price": 12, "seats": 10, "api": "unlimited"},
        ]}), 100);
        let c = compare(&d);
        assert_eq!(c.features[2].best, Vec::<usize>::new());
        assert_eq!(c.parts(), ["2 options", "best value Free", "4 features"]);
        // Spec errors and nothing at all.
        let parse = |p: &str| crate::dash::spec::Dashboard::parse(&format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{p}"));
        for (spec, want) in [
            (SPEC.replace("kind = \"table\"", "kind = \"list\"\nlabel = \"p[].name\""), "versus works on table panels"),
            (SPEC.replace("versus = true\n", ""), "recommend works on a compare table"),
            (SPEC.replace("good = \"down\"", "good = \"less\""), "a column's good is \"up\" or \"down\""),
        ] {
            let e = parse(&spec).unwrap_err();
            assert!(format!("{e:#}").contains(want), "{e:#}");
        }
        assert!(panel(&fed(SPEC, json!({"p": []}), 100), 40, 8).contains("nothing to compare"));
    }

    #[test]
    fn a_compare_table_stars_its_pick_moves_by_cell_and_shows_one_option_when_narrow() {
        let mut d = fed(SPEC, plans(40000), 100);
        d.touch();
        d.hold_still();
        let r = rows(&d, 60, 12);
        assert_eq!(r[0], "          Free           ★ Pro           Team");
        assert_eq!(r[1], "Billing");
        assert_eq!(r[2], "  Price   $0 ▲ best      $12             $30");
        assert_eq!(r[4], "  Seats   1              10 ▲ best       10 ▲ best");
        assert_eq!(r[7], "  SSO     —              ✓               ✓");
        // Tighter, the mark alone.
        assert_eq!(rows(&d, 50, 12)[2], "  Price  $0 ▲     $12       $30");
        // The starred option bold; the selected cell and its header
        // reversed; ✓ in the good role, — muted, the best mark good.
        let t = styled(&d, 60, 12);
        let pal = &d.palette;
        assert!(style_at(&t, "$12").unwrap().add_modifier.contains(Modifier::BOLD));
        assert!(!style_at(&t, "$30").unwrap().add_modifier.contains(Modifier::BOLD));
        assert!(style_at(&t, "$0").unwrap().add_modifier.contains(Modifier::REVERSED));
        assert!(style_at(&t, "Free").unwrap().add_modifier.contains(Modifier::REVERSED));
        assert_eq!(style_at(&t, "✓").unwrap().fg, d.st(pal.good).fg);
        assert_eq!(style_at(&t, "—").unwrap().fg, d.st(pal.muted).fg);
        assert_eq!(style_at(&t, "▲ best").unwrap().fg, d.st(pal.good).fg);
        // ←→ an option, ↑↓ a feature, stopping at the edges.
        for (k, want) in [(KeyCode::Left, 0), (KeyCode::Right, 1), (KeyCode::Right, 2), (KeyCode::Right, 2), (KeyCode::Down, 5), (KeyCode::Up, 2), (KeyCode::Up, 2)] {
            key(&mut d, k);
            assert_eq!(d.panels[0].selected, want, "{k:?}");
        }
        // Narrow: the selected option alone, and where it sits.
        let r = rows(&d, 30, 8);
        assert_eq!(r[0], "‹3/3›    Team");
        assert_eq!(r[4], "  Seats  10 ▲ best");
        key(&mut d, KeyCode::Left);
        assert_eq!(rows(&d, 30, 8)[0], "‹2/3›    ★ Pro");
        // One line, whole parts.
        assert_eq!(d.compact_line(0, 80).to_string(), "3 options · ★ Pro · 4 features");
        assert_eq!(d.compact_line(0, 20).to_string(), "3 options · ★ Pro");
        for (w, h) in [(30, 6), (60, 20), (160, 40), (40, 12), (20, 3), (60, 3), (12, 5)] {
            panel(&d, w, h);
            board(&d, w, h);
        }
    }

    #[test]
    fn a_compare_table_cascades_its_rows_then_draws_its_marks_and_steps_a_moved_one() {
        let mut d = fed(SPEC, plans(40000), 100);
        at(&d, 100);
        let first = rows(&d, 60, 12);
        assert!(first[1] == "Billing" && first[4].is_empty(), "rows arrive top down:\n{first:#?}");
        assert!(!first.iter().any(|l| l.contains('▲')), "marks wait for the rows");
        at(&d, 104);
        let rest = rows(&d, 60, 12);
        assert_eq!(rest[5], "  API     1,000          50,000 ▲ best   40,000");
        // Team's allowance passes Pro's: the cell flashes and the mark
        // steps from Pro to Team.
        at(&d, 200);
        feed(&mut d, plans(60000));
        let r = rows(&d, 60, 12);
        assert_eq!(r[5], "  API     1,000          50,000 ▲        60,000");
        let t = styled(&d, 60, 12);
        assert!(style_at(&t, "60,000").is_some());
        let buf = t.backend().buffer();
        let y = (0..12).find(|&y| (0..60).map(|x| buf[(x, y)].symbol()).collect::<String>().contains("60,000")).unwrap();
        let x = (0..60).find(|&x| buf[(x, y)].symbol() == "6").unwrap();
        assert!(buf[(x, y)].modifier.contains(Modifier::BOLD), "the changed cell flashes");
        at(&d, 201);
        assert_eq!(rows(&d, 60, 12)[5], "  API     1,000          50,000          60,000 ▲ best");
        d.hold_still();
        assert_eq!(rows(&d, 60, 12)[5], "  API     1,000          50,000          60,000 ▲ best");
    }
}
