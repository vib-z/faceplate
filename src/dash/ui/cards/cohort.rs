//! A cohort table: a row per cohort, a column per period, each cell a shade
//! and a percent, and a weighted average row at the foot.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier},
    text::Span,
};
use super::cells as width;

use crate::dash::cards::Card;
use crate::dash::cards::cohort::{Cohort, shade};
use crate::dash::mapping::fmt_num;
use crate::dash::model::PanelData;
use crate::dash::ui::motion::enter;
use crate::dash::ui::{Dash, Effect, Hit};

/// A cell: its shade and a percent up to 3 digits.
const CELL: usize = 4;

/// The shade follows the number shown, so `25` always reads `▒`. A share
/// shows 0 or 100 only when it is (`<1`, `>99`), and one below zero or
/// over 100 is no retention: `!` in place of the shade.
fn cell_text(v: f64) -> (char, String) {
    let r = v.round();
    let num = match v {
        v if v < 0.0 => "<0".to_string(),
        v if r == 0.0 && v > 0.0 => "<1".into(),
        v if r == 100.0 && v != 100.0 => ">99".into(),
        _ if r >= 1000.0 => "1k+".into(),
        _ => (r as i64).to_string(),
    };
    let g = if !(0.0..=100.0).contains(&v) { '!' } else { shade(if r == 0.0 { v } else { r }) };
    (g, format!("{num:>3}"))
}

impl Dash {
    fn cohort_before(&self, i: usize) -> Option<&Cohort> {
        match &self.panels[i].before {
            Some(PanelData::Card(Card::Cohort(c))) => Some(c),
            _ => None,
        }
    }

    pub(in crate::dash::ui) fn draw_cohort(&self, f: &mut Frame, i: usize, r: Rect, c: &Cohort, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let ps = &self.panels[i];
        let (w, h) = (r.width as usize, r.height as usize);
        if c.cohorts.is_empty() || c.periods.is_empty() || h == 0 {
            return self.quiet(f, r, "no cohorts yet");
        }
        let np = c.periods.len();
        // The label: the cohort and its size, or the cohort alone when the
        // size would leave fewer than three periods.
        let size = |r: usize| c.size(r).map(|n| fmt_num(n, fmt)).unwrap_or_default();
        let (name_w, size_w) = (0..c.cohorts.len()).fold((0, 0), |(a, b), r| (a.max(width(&c.cohorts[r])), b.max(width(&size(r)))));
        let label = |r: usize, sized: bool| match sized {
            true => format!("{}{} · {:>size_w$}", c.cohorts[r], " ".repeat(name_w - width(&c.cohorts[r])), size(r)),
            false => c.cohorts[r].clone(),
        };
        let label_w = |sized: bool| (0..c.cohorts.len()).map(|r| width(&label(r, sized))).max().unwrap_or(0).max(3);
        let fits = |lw: usize, gap: usize| (w.saturating_sub(lw)) / (CELL + gap);
        let (sized, gap) = [(true, 2), (false, 2), (false, 1)]
            .into_iter()
            .find(|&(s, g)| fits(label_w(s), g) >= np.min(3))
            .unwrap_or((false, 1));
        let lw = label_w(sized).min(w.saturating_sub(CELL + gap));
        let shown = fits(lw, gap).clamp(1, np);
        let x_of = |p: usize| r.x + (lw + gap + p * (CELL + gap)) as u16;
        // Rows: the header, the cohorts that fit around the selection, and
        // the average pinned at the foot when there is room for it.
        let head = h >= 3;
        let foot = h >= 4;
        let room = h - usize::from(head) - usize::from(foot);
        let sel_row = ps.selected / np;
        let offset = (sel_row + 1).saturating_sub(room).min(c.cohorts.len().saturating_sub(room));
        let buf = f.buffer_mut();
        let muted = self.st(pal.muted);
        // On the board's shared entrance clock, a column at a time, its
        // shade first, then its number.
        let steps = enter::arrived(2 * np, self.entrance(i));
        let tick = self.tick();
        let since = self.since(i, tick);
        let before = self.cohort_before(i).filter(|_| self.updating(i, tick).is_some());
        let mut y = r.y;
        if head {
            if lw >= 6 {
                buf.set_stringn(r.x, y, "cohort", lw, muted);
            }
            for p in 0..shown {
                let name = super::super::charts::trunc(&c.periods[p], CELL);
                let x = x_of(p) + (CELL - width(&name)) as u16;
                buf.set_stringn(x, y, name, CELL, muted);
            }
            if shown < np {
                let more = format!("+{}", np - shown);
                buf.set_stringn(r.right().saturating_sub(width(&more) as u16), y, more, 4, muted);
            }
            y += 1;
        }
        // One cell: shade then number, the number bold from its first
        // changed digit after an update.
        let draw_cell = |buf: &mut ratatui::buffer::Buffer, x: u16, y: u16, v: f64, was: Option<f64>, step: usize, st: ratatui::style::Style| {
            let (g, num) = cell_text(v);
            if steps <= 2 * step {
                return;
            }
            let glyph_st = match g {
                _ if st.add_modifier.contains(Modifier::REVERSED) => st,
                '!' => self.st(pal.warn),
                _ => self.st(color),
            };
            buf.set_stringn(x, y, g.to_string(), 1, glyph_st);
            if steps <= 2 * step + 1 {
                return;
            }
            let x = buf.set_stringn(x + 1, y, &num, 3, st).0;
            if let Some(old) = was.map(|o| cell_text(o).1).filter(|o| *o != num) {
                let same = old.chars().zip(num.chars()).take_while(|(a, b)| a == b).count();
                let tail: String = num.chars().skip(same).collect();
                buf.set_stringn(x - tail.chars().count() as u16, y, tail, 3, st.add_modifier(Modifier::BOLD));
            }
        };
        for row in offset..(offset + room).min(c.cohorts.len()) {
            // A new cohort on an update: its cells arrive a column a frame.
            let old_row = before.and_then(|b| b.cohorts.iter().position(|x| *x == c.cohorts[row]));
            let fresh = before.is_some() && old_row.is_none();
            let reach = match (fresh, since) {
                (true, Some(s)) => {
                    if (s as usize) <= np {
                        self.moving();
                    }
                    s as usize
                }
                _ => usize::MAX,
            };
            let lab = label(row, sized);
            let x = buf.set_stringn(r.x, y, super::super::charts::trunc(&c.cohorts[row], lw), lw, self.st(pal.text)).0;
            if sized && width(&lab) <= lw {
                buf.set_stringn(x, y, &lab[c.cohorts[row].len()..], lw - width(&c.cohorts[row]), muted);
            }
            for p in 0..shown.min(reach) {
                let k = row * np + p;
                let Some(v) = c.share(row, p) else { continue };
                let mut st = self.st(pal.text);
                if i == self.focus && ps.selected == k {
                    st = st.add_modifier(Modifier::REVERSED);
                } else if hovered == Some(k) {
                    st = st.add_modifier(Modifier::BOLD);
                }
                let was = old_row.and_then(|o| before?.share(o, p));
                draw_cell(buf, x_of(p), y, v, was, p, st);
                self.hit(Rect::new(x_of(p), y, CELL as u16, 1), Hit::Item(i, k));
            }
            y += 1;
        }
        if foot {
            let y = r.bottom() - 1;
            buf.set_stringn(r.x, y, "avg", lw, muted);
            for p in 0..shown {
                if let Some(v) = c.average(p) {
                    let was = before.and_then(|b| b.average(p));
                    draw_cell(buf, x_of(p), y, v, was, p, self.st(pal.text).add_modifier(Modifier::BOLD));
                }
            }
        }
    }

    /// ↑↓ move by cohort, ←→ by period, inside the row.
    pub(in crate::dash::ui) fn cohort_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        let Ok(PanelData::Card(Card::Cohort(c))) = &self.panels[i].data else { return None };
        if self.popup.is_some() || self.charts.typing.is_some() {
            return None;
        }
        let (np, n) = (c.periods.len().max(1), c.len());
        let cur = self.panels[i].selected.min(n.saturating_sub(1));
        let next = match k.code {
            KeyCode::Up | KeyCode::Char('k') => cur.checked_sub(np).unwrap_or(cur),
            KeyCode::Down | KeyCode::Char('j') => Some(cur + np).filter(|&x| x < n).unwrap_or(cur),
            KeyCode::Left | KeyCode::Char('h') if cur % np > 0 => cur - 1,
            KeyCode::Right | KeyCode::Char('l') if cur % np + 1 < np && cur + 1 < n => cur + 1,
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Right | KeyCode::Char('l') => cur,
            _ => return None,
        };
        self.select(i, next);
        Some(None)
    }

    /// One line: `W1 62% · W4 41% · W8 18% avg`, whole parts only.
    pub(in crate::dash::ui) fn cohort_line(&self, c: &Cohort, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let full = c.summary();
        let mut parts: Vec<&str> = full.trim_end_matches(" avg").split(" · ").collect();
        while parts.len() > 1 && width(&parts.join(" · ")) + 4 > w {
            parts.pop();
        }
        let mut out = vec![];
        for (k, p) in parts.iter().enumerate() {
            if k > 0 {
                out.push(Span::styled(" · ", self.st(pal.line)));
            }
            out.push(Span::styled(p.to_string(), self.st(pal.text)));
        }
        if full.ends_with(" avg") {
            out.push(Span::styled(" avg", self.st(pal.muted)));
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
    use ratatui::style::Modifier;
    use serde_json::{Value, json};

    const SPEC: &str = r#"[[panel]]
title = "Retention"
source = "s"
kind = "heatmap"
group_by = "rows[].cohort"
split_by = "rows[].week"
value = "rows[].active"
cohort = true
"#;

    /// Three cohorts: 1,000 people keep 600 then 400; 500 keep 250; 200 new.
    fn rows(last: i64, newest: bool) -> Value {
        let mut r = vec![
            json!({"cohort": "W1", "week": "W0", "active": 1000}),
            json!({"cohort": "W1", "week": "W1", "active": 600}),
            json!({"cohort": "W1", "week": "W2", "active": 400}),
            json!({"cohort": "W2", "week": "W0", "active": 500}),
            json!({"cohort": "W2", "week": "W1", "active": last}),
        ];
        if newest {
            r.push(json!({"cohort": "W3", "week": "W0", "active": 200}));
        }
        json!({"rows": r})
    }

    fn cohort(d: &Dash) -> crate::dash::cards::cohort::Cohort {
        match &d.panels[0].data {
            Ok(PanelData::Card(Card::Cohort(c))) => c.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn key(d: &mut Dash, code: KeyCode) {
        d.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    /// Review finding 10: 9,999 and 1 of 10,000, a negative count, 202 of 200.
    #[test]
    fn a_share_reads_0_or_100_only_when_it_is_and_out_of_range_says_so() {
        let mut d = fed(SPEC, json!({"rows": [
            {"cohort": "A", "week": "W0", "active": 10000}, {"cohort": "A", "week": "W1", "active": 9999}, {"cohort": "A", "week": "W2", "active": 1},
            {"cohort": "B", "week": "W0", "active": 200}, {"cohort": "B", "week": "W1", "active": 202}, {"cohort": "B", "week": "W2", "active": -4},
        ]}), 100);
        d.hold_still();
        let data = d.panels[0].data.as_ref().unwrap().clone();
        let j = data.json(&Default::default());
        assert_eq!(j["cells"], json!([[100.0, 99.99, 0.01], [100.0, 101.0, -2.0]]));
        let p = panel(&d, 40, 8);
        let row = |name: &str| p.lines().find(|l| l.contains(&format!("{name} ·"))).unwrap_or_default().to_string();
        assert!(row("A").contains("█>99") && row("A").contains("░ <1"), "{p}");
        assert!(row("B").contains("!101") && row("B").contains("! <0"), "{p}");
        let fmt = &d.dash.panels[0].fmt;
        assert_eq!(data.caption(1, fmt).unwrap(), "A · W1 · >99% · 9,999 of 10,000");
        assert_eq!(data.caption(2, fmt).unwrap(), "A · W2 · <1% · 1 of 10,000");
        assert_eq!(data.caption(4, fmt).unwrap(), "B · W1 · 101% · 202 of 200 · more than the cohort started with");
        assert_eq!(data.caption(5, fmt).unwrap(), "B · W2 · -2% · -4 of 200 · below zero");
        let s = styled(&d, 40, 8);
        let bang = style_at(&s, "!").and_then(|st| st.fg);
        assert_eq!(bang, d.st(d.palette.warn).fg, "the out-of-range mark takes warn");
    }

    /// Review finding 3: long-form rows that name a later period first.
    #[test]
    fn periods_run_in_their_own_order_so_the_first_is_the_baseline() {
        let d = fed(SPEC, json!({"rows": [
            {"cohort": "Alpha", "week": "W1", "active": 25},
            {"cohort": "Alpha", "week": "W0", "active": 100},
            {"cohort": "Beta", "week": "W0", "active": 20},
            {"cohort": "Beta", "week": "W1", "active": 10},
            {"cohort": "Gamma", "week": "W1", "active": 5},
        ]}), 100);
        let c = cohort(&d);
        assert_eq!(c.periods, ["W0", "W1"]);
        assert_eq!((c.share(0, 1), c.share(1, 1)), (Some(25.0), Some(50.0)));
        let j = d.panels[0].data.as_ref().unwrap().json(&Default::default());
        assert_eq!(j["average"][0], json!(100.0));
        assert!((j["average"][1].as_f64().unwrap() - 35.0 / 120.0 * 100.0).abs() < 1e-9, "{}", j["average"]);
        // Without its baseline a cohort has no share, and says so.
        assert_eq!((c.size(2), c.share(2, 1)), (None, None));
        assert_eq!(c.caption(5, &Default::default()).unwrap(), "Gamma · W1 · 5 · no W0 count to compare with");
        // Dates order by date; labels that are not one kind keep their order.
        let d = fed(SPEC, json!({"rows": [
            {"cohort": "A", "week": "2026-11-09", "active": 5},
            {"cohort": "A", "week": "2026-11-02", "active": 10},
        ]}), 100);
        assert_eq!(cohort(&d).periods, ["2026-11-02", "2026-11-09"]);
        let d = fed(SPEC, json!({"rows": [
            {"cohort": "A", "week": "start", "active": 10},
            {"cohort": "A", "week": "W2", "active": 5},
            {"cohort": "A", "week": "W1", "active": 6},
        ]}), 100);
        assert_eq!(cohort(&d).periods, ["start", "W2", "W1"]);
    }

    #[test]
    fn a_cohort_reads_each_cell_as_a_share_of_its_first_period() {
        let d = fed(SPEC, rows(250, true), 100);
        let c = cohort(&d);
        assert_eq!((c.cohorts.len(), c.periods.len()), (3, 3));
        assert_eq!(c.share(0, 1), Some(60.0));
        assert_eq!(c.share(1, 1), Some(50.0));
        assert_eq!(c.share(1, 2), None, "not reached yet");
        // Weighted by size: (600 + 250) / (1,000 + 500).
        assert!((c.average(1).unwrap() - 56.666).abs() < 0.01);
        assert_eq!(c.average(2), Some(40.0));
        let p = &d.dash.panels[0];
        assert_eq!(crate::dash::cards::variant(p), Some("cohort"));
        let data = d.panels[0].data.as_ref().unwrap();
        assert_eq!(data.caption(1, &p.fmt).unwrap(), "W1 · W1 · 60% · 600 of 1,000");
        assert_eq!(data.caption(5, &p.fmt).unwrap(), "W2 · W2 · not reached yet");
        assert_eq!(c.summary(), "W1 57% · W2 40% avg");
        let j = data.json(&p.fmt);
        assert_eq!(j["cells"][1], json!([100.0, 50.0, null]));
        assert_eq!(j["cohorts"][2], json!({"cohort": "W3", "size": 200.0}));
        assert!((j["average"][1].as_f64().unwrap() - 850.0 / 15.0).abs() < 1e-9, "{}", j["average"]);
        // Percentages in, percentages out; a cohort with no first period
        // has no share.
        let d = fed(SPEC, json!({"rows": [{"cohort": "A", "week": "0", "active": 100}, {"cohort": "A", "week": "1", "active": 41}, {"cohort": "B", "week": "1", "active": 9}]}), 100);
        let c = cohort(&d);
        assert_eq!((c.share(0, 1), c.share(1, 1)), (Some(41.0), None));
        assert!(panel(&fed(SPEC, json!({"rows": []}), 100), 40, 6).contains("no cohorts yet"));
        let parse = |p: &str| crate::dash::spec::Dashboard::parse(&format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{p}"));
        let e = parse("[[panel]]\ntitle = \"x\"\nsource = \"s\"\nkind = \"bar\"\nvalue = \"r[].v\"\ncohort = true\n").unwrap_err();
        assert!(format!("{e:#}").contains("cohort works on heatmap panels"), "{e:#}");
    }

    #[test]
    fn a_cohort_table_draws_a_triangle_with_an_average_and_moves_by_cell() {
        let mut d = fed(SPEC, rows(250, true), 100);
        d.hold_still();
        let s = panel(&d, 40, 7);
        assert!(s.contains("│cohort        W0    W1    W2"), "{s}");
        assert!(s.contains("│W1 · 1,000  █100  ▓ 60  ▒ 40"), "{s}");
        assert!(s.contains("│W2 ·   500  █100  ▓ 50        "), "{s}");
        assert!(s.contains("│W3 ·   200  █100              "), "{s}");
        assert!(s.contains("│avg         █100  ▓ 57  ▒ 40"), "{s}");
        assert_eq!(super::cell_text(24.6), ('▒', " 25".to_string()), "the shade follows the number shown");
        // Narrow: the sizes go before periods do, then the gaps narrow.
        assert!(panel(&d, 26, 7).contains("│W1   █100  ▓ 60  ▒ 40   │"), "{}", panel(&d, 26, 7));
        assert!(panel(&d, 20, 7).contains("│W1  █100 ▓ 60 ▒ 40│"), "{}", panel(&d, 20, 7));
        let tiny = panel(&d, 14, 7);
        assert!(tiny.contains("│      W0  +2│") && tiny.contains("│W1  █100    │"), "{tiny}");
        // Never colour alone: the shade glyph carries the share.
        let t = styled(&d, 40, 7);
        assert_eq!(style_at(&t, "▓").and_then(|s| s.fg), Some(d.panel_color(0)));
        // ↑↓ by cohort, ←→ by period, inside the row.
        key(&mut d, KeyCode::Right);
        key(&mut d, KeyCode::Right);
        key(&mut d, KeyCode::Right);
        assert_eq!(d.panels[0].selected, 2, "stays in the row");
        key(&mut d, KeyCode::Down);
        assert_eq!(d.panels[0].selected, 5);
        key(&mut d, KeyCode::Down);
        key(&mut d, KeyCode::Down);
        assert_eq!(d.panels[0].selected, 8);
        key(&mut d, KeyCode::Up);
        key(&mut d, KeyCode::Left);
        assert_eq!(d.panels[0].selected, 4);
        assert_eq!(d.compact_line(0, 80).to_string(), "W1 57% · W2 40% avg");
        assert_eq!(d.compact_line(0, 12).to_string(), "W1 57% avg");
        for (w, h) in [(30, 6), (60, 20), (160, 40), (40, 12), (20, 3), (60, 3)] {
            panel(&d, w, h);
            board(&d, w, h);
        }
    }

    #[test]
    fn a_cohort_reveals_a_column_at_a_time_and_a_new_cohort_arrives_cell_by_cell() {
        let mut d = fed(SPEC, rows(250, false), 100);
        let row = |d: &Dash, k: usize| panel(d, 40, 7).lines().nth(k).unwrap().to_string();
        // Shade first, then number, a column at a time.
        at(&d, 100);
        let first = row(&d, 2);
        assert!(first.contains("█100") && !first.contains('▓'), "{first}");
        at(&d, 101);
        let next = row(&d, 2);
        assert!(next.contains('▓') && !next.contains("▓ 60"), "the shade, then the number:\n{next}");
        at(&d, 102);
        assert!(row(&d, 2).contains("▓ 60") && !row(&d, 2).contains("▒ 40"), "the last column waits");
        at(&d, 104);
        assert!(row(&d, 2).contains("▒ 40"));
        // An update: the changed digits go bold, a new cohort arrives a
        // column a frame.
        at(&d, 200);
        feed(&mut d, rows(275, true));
        let t = styled(&d, 40, 7);
        let buf = t.backend().buffer();
        let bold = |x: u16, y: u16| buf[(x, y)].modifier.contains(Modifier::BOLD);
        let y = (0..7).find(|&y| (0..40).map(|x| buf[(x, y)].symbol()).collect::<String>().contains("▓ 55")).unwrap();
        let x = (0..37).find(|&x| buf[(x, y)].symbol() == "▓" && buf[(x + 2, y)].symbol() == "5").unwrap();
        assert!(!bold(x + 2, y) && bold(x + 3, y), "W2's W1 went 50 → 55: bold from the changed digit");
        assert!(!style_at(&t, "▓ 60").is_some_and(|s| s.add_modifier.contains(Modifier::BOLD)));
        assert!(row(&d, 4).contains("W3") && !row(&d, 4).contains("█100"), "{}", row(&d, 4));
        at(&d, 201);
        assert!(row(&d, 4).contains("█100"));
        d.hold_still();
        assert!(row(&d, 4).contains("█100"));
    }
}
