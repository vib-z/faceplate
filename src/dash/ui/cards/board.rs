//! A leaderboard: `1  ▲2  AL  Acme Ltd   acme.example   ████████▌ $12.4k`.
//! Rank, how it moved since the order last changed, initials, the name with
//! a muted second field, a bar in eighths, the value.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier},
    text::Span,
};

use super::super::motion::enter::{arrived, grown};
use super::super::{Dash, Hit, charts};
use super::cells as width;
use crate::dash::cards::{Card, Entry};
use crate::dash::mapping::fmt_num;
use crate::motion as m;

impl Dash {
    fn move_tone(&self, e: &Entry) -> Color {
        let pal = &self.palette;
        match e.moved().chars().next() {
            Some('▲') => pal.good,
            Some('▼') => pal.bad,
            Some('n') => pal.accent,
            _ => pal.muted,
        }
    }

    /// Where each row draws this frame: a row whose rank changed slides
    /// from its old place one row a frame. Rows by rank, as indexes.
    fn board_rows(&self, i: usize, b: &[Entry]) -> Vec<f64> {
        let old = match self.card_before_board(i) {
            Some(o) => o,
            None => return b.iter().map(|e| (e.rank - 1) as f64).collect(),
        };
        let s = self.since(i, self.tick());
        b.iter()
            .map(|e| {
                let to = (e.rank - 1) as f64;
                match (s, old.iter().find(|o| o.label == e.label)) {
                    (Some(s), Some(o)) if o.rank != e.rank => {
                        let from = (o.rank - 1) as f64;
                        let step = (s as f64).min((to - from).abs());
                        from + step * (to - from).signum()
                    }
                    _ => to,
                }
            })
            .collect()
    }

    fn card_before_board(&self, i: usize) -> Option<&[Entry]> {
        match &self.panels[i].before {
            Some(crate::dash::model::PanelData::Card(Card::Board(o))) => Some(o),
            _ => None,
        }
    }

    pub(in crate::dash::ui) fn draw_board(&self, f: &mut Frame, i: usize, r: Rect, b: &[Entry], color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        if b.is_empty() {
            return self.draw_empty(f, r);
        }
        let (offset, view) = self.cut_items(f, i, r, b.len());
        let tick = self.tick();
        // Values settle on an update; the text widths come from the final ones.
        let old = self.card_before_board(i);
        let shown_value = |e: &Entry| match (self.updating(i, tick), old.and_then(|o| o.iter().find(|x| x.label == e.label))) {
            (Some(s), Some(o)) => m::settle(o.value, e.value, s),
            _ => e.value,
        };
        let values: Vec<String> = b.iter().map(|e| fmt_num(e.value, fmt)).collect();
        let value_w = values.iter().map(|v| width(v)).max().unwrap_or(1);
        let rank_w = b.len().to_string().len();
        let moves: Vec<String> = b.iter().map(Entry::moved).collect();
        let move_w = moves.iter().map(|v| width(v)).max().unwrap_or(0);
        let name_w = b.iter().map(|e| width(&e.label)).max().unwrap_or(1).clamp(4, 20);
        let detail_w = b.iter().map(|e| e.detail.as_deref().map_or(0, width)).max().unwrap_or(0).min(18);
        let w = r.width as usize;
        // What fits with whole names: the second field goes first, then the
        // initials, then the bar (the value says it), then the moves.
        let need = |detail: bool, initials: bool, moves: bool, name: usize| {
            rank_w + 2 + if moves && move_w > 0 { move_w + 2 } else { 0 } + if initials { 4 } else { 0 } + name
                + if detail && detail_w > 0 { detail_w + 2 } else { 0 } + 2 + value_w + 1
        };
        let forms = [
            (true, true, true, true),
            (false, true, true, true),
            (false, false, true, true),
            (false, false, true, false),
            (false, false, false, false),
        ];
        let (detail, initials, show_moves, has_bar) = forms
            .into_iter()
            .find(|&(d, ini, mv, bar)| need(d, ini, mv, name_w) + if bar { 4 } else { 0 } <= w)
            .unwrap_or((false, false, false, false));
        let name_w = name_w.min(w.saturating_sub(need(detail, initials, show_moves, 0)).max(4));
        let bar_w = if has_bar { w.saturating_sub(need(detail, initials, show_moves, name_w)).min(40) } else { 0 };
        let max = b.iter().map(|e| e.value).fold(0.0_f64, f64::max);
        let rows = self.board_rows(i, b);
        let landed = arrived(b.len(), self.entrance(i));
        let grow = grown(self.entrance(i));
        let focused = i == self.focus;
        // Rows that stay put first, then the ones sliding, so a moving row
        // passes over the others.
        let mut order: Vec<usize> = (0..b.len()).collect();
        order.sort_by_key(|&k| rows[k] != (b[k].rank - 1) as f64);
        for k in order {
            let e = &b[k];
            if k >= landed {
                continue;
            }
            let at = rows[k].round() as usize;
            if at < offset || at >= offset + view {
                continue;
            }
            let y = r.y + (at - offset) as u16;
            let picked = hovered == Some(k) || (focused && k == self.panels[i].selected);
            let mut x = r.x;
            let buf = f.buffer_mut();
            let mut put = |text: &str, cells: usize, st: ratatui::style::Style| {
                let t = charts::trunc(text, cells);
                buf.set_stringn(x, y, format!("{t:<cells$}"), cells, st);
                x += cells as u16;
            };
            let mut name_st = self.st(pal.text).add_modifier(Modifier::BOLD);
            if picked {
                name_st = name_st.add_modifier(if hovered == Some(k) { Modifier::UNDERLINED } else { Modifier::REVERSED });
            }
            put(&format!("{:>rank_w$}  ", e.rank), rank_w + 2, self.st(pal.muted));
            if show_moves && move_w > 0 {
                put(&format!("{}  ", moves[k]), move_w + 2, self.st(self.move_tone(e)).add_modifier(Modifier::BOLD));
            }
            if initials {
                let tone = pal.series.get(k % pal.series.len().max(1)).copied().unwrap_or(color);
                put(&format!("{}  ", e.initials()), 4, self.st(tone).add_modifier(Modifier::BOLD));
            }
            put(&e.label, name_w, name_st);
            if detail && detail_w > 0 {
                put(&format!("  {}", e.detail.as_deref().unwrap_or("")), detail_w + 2, self.st(pal.muted));
            }
            put("  ", 2, self.st(pal.text));
            let cells = if max > 0.0 { e.value.max(0.0) / max * bar_w as f64 * grow } else { 0.0 };
            let mut bar = charts::hbar(cells);
            if bar.is_empty() && e.value > 0.0 && bar_w > 0 {
                bar.push('▏');
            }
            put(&bar, bar_w, self.st(if picked { pal.accent } else { color }));
            let v = fmt_num(shown_value(e), fmt);
            let v = if self.updating(i, tick).is_some() { v } else { values[k].clone() };
            let pad = value_w.saturating_sub(width(&v));
            put(&format!(" {}{v}", " ".repeat(pad)), value_w + 1, self.st(pal.text));
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
    }

    /// One line: `#1 Acme $12.4k ▲2 · #2 Globex $9.1k`, as many as fit.
    pub(in crate::dash::ui) fn board_line(&self, i: usize, b: &[Entry], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let mut out: Vec<Span<'static>> = vec![];
        let mut used = 0;
        for e in b {
            let first = e.label.split_whitespace().next().unwrap_or(&e.label).to_string();
            // Only real moves: "═" is noise on one line.
            let mv = Some(e.moved()).filter(|m| m != "═").unwrap_or_default();
            let head = format!("#{} {first} {}", e.rank, fmt_num(e.value, fmt));
            let item_w = width(&head) + if mv.is_empty() { 0 } else { 1 + width(&mv) } + if out.is_empty() { 0 } else { 3 };
            if used + item_w > w {
                break;
            }
            if !out.is_empty() {
                out.push(Span::styled(" · ", self.st(pal.muted)));
            }
            out.push(Span::styled(head, self.st(pal.text)));
            if !mv.is_empty() {
                out.push(Span::styled(format!(" {mv}"), self.st(self.move_tone(e))));
            }
            used += item_w;
        }
        if out.is_empty() {
            out.push(Span::styled(super::super::compact::cut_words(&format!("#1 {}", b.first().map_or("", |e| e.label.as_str())), w), self.st(pal.text)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, board, feed, fed, panel};
    use crate::dash::cards::Card;
    use crate::dash::model::PanelData;
    use serde_json::{Value, json};

    const SPEC: &str = r#"[[panel]]
title = "Top"
source = "s"
kind = "bar"
label = "rows[].name"
value = "rows[].v"
rank = true
fields = { detail = "rows[].site" }
"#;

    fn rows(dune: f64) -> Value {
        json!({"rows": [
            {"name": "Cobalt & Co", "site": "cobalt.example", "v": 870},
            {"name": "Acme Ltd", "site": "acme.example", "v": 1240},
            {"name": "Dune Labs", "site": "dunelabs.example", "v": dune},
            {"name": "Blue Finch", "site": "bluefinch.example", "v": 910},
        ]})
    }

    fn entries(d: &crate::dash::ui::Dash) -> Vec<(usize, String, String)> {
        match &d.panels[0].data {
            Ok(PanelData::Card(Card::Board(b))) => b.iter().map(|e| (e.rank, e.label.clone(), e.moved())).collect(),
            other => panic!("{other:?}"),
        }
    }

    /// Review finding 6: two entries named Same, the selected one falls.
    #[test]
    fn a_leaderboard_knows_its_rows_by_more_than_their_names() {
        let same = |a: f64, b: f64| json!({"rows": [
            {"name": "Same", "site": "a.example", "v": a},
            {"name": "Same", "site": "b.example", "v": b},
            {"name": "Other", "site": "o.example", "v": 50},
        ]});
        let mut d = fed(SPEC, same(100.0, 60.0), 100);
        assert_eq!(d.panels[0].selected, 0);
        feed(&mut d, same(10.0, 60.0));
        let b = match &d.panels[0].data {
            Ok(PanelData::Card(Card::Board(b))) => b.clone(),
            other => panic!("{other:?}"),
        };
        let sel = &b[d.panels[0].selected];
        assert_eq!((sel.detail.as_deref(), sel.rank), (Some("a.example"), 3), "the selection stays on a.example");
        assert_eq!((b[0].detail.as_deref(), b[0].moved()), (Some("b.example"), "▲1".to_string()), "the new leader came from #2");
    }

    #[test]
    fn a_leaderboard_ranks_high_to_low_and_keeps_its_moves_until_the_next_reorder() {
        let mut d = fed(SPEC, rows(800.0), 100);
        let names: Vec<String> = entries(&d).into_iter().map(|e| e.1).collect();
        assert_eq!(names, ["Acme Ltd", "Blue Finch", "Cobalt & Co", "Dune Labs"]);
        assert!(entries(&d).iter().all(|e| e.2.is_empty()), "no moves on first data");
        assert_eq!(crate::dash::cards::variant(&d.dash.panels[0]), Some("leaderboard"));
        // Dune Labs passes Cobalt and Blue Finch: ▲2, they each ▼1.
        feed(&mut d, rows(950.0));
        let moved: Vec<(String, String)> = entries(&d).into_iter().map(|e| (e.1, e.2)).collect();
        assert_eq!(moved[1], ("Dune Labs".into(), "▲2".into()));
        assert_eq!(moved[2], ("Blue Finch".into(), "▼1".into()));
        assert_eq!(moved[0].1, "═");
        // A new fetch in the same order keeps the moves.
        feed(&mut d, rows(960.0));
        assert_eq!(entries(&d)[1].2, "▲2", "kept while the order holds");
        let data = d.panels[0].data.as_ref().unwrap();
        let p = &d.dash.panels[0];
        assert_eq!(data.caption(1, &p.fmt).unwrap(), "#2 Dune Labs · dunelabs.example · 960 · ▲2, was #4");
        let j = data.json(&p.fmt);
        assert_eq!((j["rows"][1]["rank"].clone(), j["rows"][1]["prev_rank"].clone()), (json!(2), json!(4)));
        // A newcomer reads "new"; initials take two words or two letters.
        let mut grown = rows(960.0);
        grown["rows"].as_array_mut().unwrap().push(json!({"name": "globex", "v": 5}));
        feed(&mut d, grown);
        assert_eq!(entries(&d).last().unwrap().2, "new");
        let Ok(PanelData::Card(Card::Board(b))) = &d.panels[0].data else { panic!() };
        let ini: Vec<String> = b.iter().map(|e| e.initials()).collect();
        assert_eq!(ini, ["AL", "DL", "BF", "CC", "GL"]);
        // Spec errors.
        let parse = |p: &str| crate::dash::spec::Dashboard::parse(&format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{p}"));
        let e = parse("[[panel]]\ntitle = \"x\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"v\"\nrank = true\n").unwrap_err();
        assert!(format!("{e:#}").contains("rank works on bar panels"), "{e:#}");
        let e = parse(&SPEC.replace("detail =", "who =")).unwrap_err();
        assert!(format!("{e:#}").contains("\"who\" is not a role of a leaderboard (roles: detail)"), "{e:#}");
    }

    #[test]
    fn a_leaderboard_draws_every_column_it_has_room_for() {
        let mut d = fed(SPEC, rows(800.0), 100);
        feed(&mut d, rows(950.0));
        d.hold_still();
        let s = panel(&d, 80, 7);
        assert!(s.contains("1  ═   AL  Acme Ltd     acme.example       "), "{s}");
        assert!(s.contains("2  ▲2  DL  Dune Labs    dunelabs.example   "), "{s}");
        assert!(s.contains('█') && s.contains(" 1,240"), "{s}");
        // Rows only: the caption on the border names the second field.
        let inner = |w| panel(&d, w, 7).lines().filter(|l| l.starts_with('│')).collect::<Vec<_>>().join("\n");
        let narrow = inner(40);
        assert!(narrow.contains("1  ═   AL  Acme Ltd") && !narrow.contains("acme.example"), "the second field goes first:\n{narrow}");
        let tiny = inner(30);
        assert!(tiny.contains("1  ═   Acme Ltd") && !tiny.contains("AL "), "then the initials:\n{tiny}");
        let tinier = inner(24);
        assert!(tinier.contains("1  Acme Ltd      1,240") && !tinier.contains('█'), "then the bar and moves, before names cut:\n{tinier}");
        assert_eq!(d.compact_line(0, 80).to_string(), "#1 Acme 1,240 · #2 Dune 950 ▲2 · #3 Blue 910 ▼1 · #4 Cobalt 870 ▼1");
        assert_eq!(d.compact_line(0, 30).to_string(), "#1 Acme 1,240 · #2 Dune 950 ▲2");
        for (w, h) in [(30, 6), (60, 20), (160, 40), (40, 12), (20, 3), (60, 3)] {
            panel(&d, w, h);
            board(&d, w, h);
        }
    }

    #[test]
    fn a_leaderboard_enters_top_down_and_a_passing_row_slides_a_row_a_frame() {
        let mut d = fed(SPEC, rows(800.0), 100);
        let lines = |d: &crate::dash::ui::Dash| panel(d, 60, 6).lines().skip(1).take(4).map(|l| l.to_string()).collect::<Vec<_>>();
        let first = lines(&d);
        assert!(first[0].contains("Acme") && first[3].trim_matches(['│', ' ']).is_empty(), "rows arrive top down:\n{first:?}");
        at(&d, 104);
        assert!(lines(&d)[3].contains("Dune"), "all rows by the end");
        // Dune Labs climbs from 4th to 2nd: a row a frame.
        at(&d, 200);
        feed(&mut d, rows(950.0));
        let row_of = |d: &crate::dash::ui::Dash| lines(d).iter().position(|l| l.contains("Dune")).unwrap();
        let path: Vec<usize> = (200..204).map(|f| { at(&d, f); row_of(&d) }).collect();
        assert_eq!(path, [3, 2, 1, 1]);
        // Reduced motion: straight to its place.
        d.hold_still();
        assert_eq!(row_of(&d), 1);
    }
}
