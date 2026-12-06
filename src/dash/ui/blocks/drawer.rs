//! The detail drawer, after dashboard-01's row drawer: the inspector over
//! a row of a table or list with `history` or `related`. It slides in from
//! the right edge in four steps. The row's history draws above its fields
//! as columns that trace in from the left once the drawer has arrived, and
//! again when `[` or `]` opens another row. `related` lists the rows of
//! another panel that share a text value with the row open. `--json`
//! carries each row's history; `--print` never opens a drawer.

use ratatui::{
    Frame,
    buffer::{Buffer, Cell},
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use serde_json::{Value, json};

use super::wipe;
use crate::dash::mapping::{NumFmt, fmt_num};
use crate::dash::model::PanelData;
use crate::dash::ui::Dash;

/// Frames the history takes to trace in.
const TRACE: u64 = 4;

/// The drawer on show: its panel and row, the frame it opened and the
/// frame its row last changed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::dash::ui) struct Open {
    panel: usize,
    row: usize,
    opened: u64,
    row_at: u64,
}

/// How far in a drawer is: columns still off the right edge, the frames
/// since its history began to trace, and the frames that trace waits.
pub(in crate::dash::ui) struct Motion {
    pub off: u16,
    trace: Option<u64>,
    delay: u64,
}

/// Move what was drawn in `r` right by `off`, with what was under it
/// (`under`, row by row) showing in the columns it uncovers.
fn slide_in(buf: &mut Buffer, r: Rect, under: &[Cell], off: u16) {
    for y in r.top()..r.bottom() {
        for x in (r.left()..r.right()).rev() {
            buf[(x, y)] = if x < r.x + off {
                under[((y - r.y) * r.width + (x - r.x)) as usize].clone()
            } else {
                buf[(x - off, y)].clone()
            };
        }
    }
}

impl Dash {
    /// What is under the drawer's place `r`, while it slides in.
    pub(in crate::dash::ui) fn under_drawer(&self, f: &mut Frame, r: Rect, m: Option<&Motion>) -> Vec<Cell> {
        match m {
            Some(m) if m.off > 0 => r.positions().map(|p| f.buffer_mut()[p].clone()).collect(),
            _ => vec![],
        }
    }

    /// The drawer, drawn in `r`, moved to where its slide has it.
    pub(in crate::dash::ui) fn place_drawer(&self, f: &mut Frame, r: Rect, under: &[Cell], m: Option<&Motion>) {
        if let Some(m) = m.filter(|m| m.off > 0 && under.len() == r.area() as usize) {
            slide_in(f.buffer_mut(), r, under, m.off);
        }
    }

    /// Row `k`'s history in panel `i` as the data holds it.
    fn history_of(&self, i: usize, k: usize) -> Option<Value> {
        let p = &self.dash.panels[i];
        let e = p.blocks.history.as_ref()?;
        let row = self.panels[i].data.as_ref().ok()?.row(k)?;
        Some(e.at(&row, p.rows.as_ref().map_or(0, Vec::len))).filter(Value::is_array)
    }

    /// Row `k`'s history in panel `i`: two numbers or more (numbers written
    /// as text count), or how many of its entries are not numbers. A gap is
    /// never closed up: two samples apart would chart as neighbours.
    fn row_history(&self, i: usize, k: usize) -> Option<Result<Vec<f64>, (usize, usize)>> {
        let Value::Array(xs) = self.history_of(i, k)? else { return None };
        let ns: Vec<f64> = xs.iter().filter_map(|x| crate::dash::mapping::to_number(x).filter(|n| n.is_finite())).collect();
        match xs.len() - ns.len() {
            0 => (ns.len() >= 2).then_some(Ok(ns)),
            bad => Some(Err((bad, xs.len()))),
        }
    }

    /// The drawer's motion on panel `i`, `w` wide, noting it is on show;
    /// None for an inspector without history or related.
    pub(in crate::dash::ui) fn drawer_motion(&self, i: usize, w: u16) -> Option<Motion> {
        let b = &self.dash.panels[i].blocks;
        if b.history.is_none() && b.related.is_none() {
            return None;
        }
        let frame = self.tick().frame;
        let row = self.panels[i].selected;
        let open = match self.blocks.drawer.get() {
            Some(o) if o.panel == i && o.row == row => o,
            Some(o) if o.panel == i => Open { row, row_at: frame, ..o },
            _ => Open { panel: i, row, opened: frame, row_at: frame },
        };
        self.blocks.drawer.set(Some(open));
        let came = wipe::along(self.running(open.opened, wipe::SLIDE), wipe::SLIDE);
        let off = w - (f64::from(w) * came).round() as u16;
        let delay = if open.row_at == open.opened { wipe::SLIDE } else { 0 };
        Some(Motion { off, trace: self.running(open.row_at, delay + TRACE), delay })
    }

    /// The drawer closed: forget it, so it slides in when it opens again.
    pub(in crate::dash::ui) fn drawer_frame(&self) {
        if !matches!(self.popup, Some(crate::dash::ui::Popup::Detail { panel: Some(_), .. })) {
            self.blocks.drawer.set(None);
        }
    }

    /// The row's history at the top of `r`: a line of words, then columns
    /// in eighths, three rows tall when there is room. Gives back the rows
    /// it took.
    pub(in crate::dash::ui) fn draw_history(&self, f: &mut Frame, i: usize, r: Rect, m: &Motion) -> u16 {
        let Some(history) = self.row_history(i, self.panels[i].selected) else { return 0 };
        let tall: u16 = match r.height {
            0..=7 => return 0,
            8..=13 => 1,
            _ => 3,
        };
        let pal = &self.palette;
        let all = match history {
            Ok(all) => all,
            Err((bad, of)) => {
                let what = if bad == 1 { "is not a number" } else { "are not numbers" };
                let line = format!("history · {bad} of {of} entries {what}: not charted");
                f.render_widget(Paragraph::new(Span::styled(line, self.st(pal.muted))), Rect::new(r.x, r.y, r.width, 1));
                return 2;
            }
        };
        // One value a column, sampled evenly when the drawer is narrow.
        let n = all.len().min(r.width as usize);
        let ns: Vec<f64> = (0..n).map(|k| all[if n == 1 { 0 } else { k * (all.len() - 1) / (n - 1) }]).collect();
        let (lo, hi) = all.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        let (first, last) = (all[0], all[all.len() - 1]);
        let num = |v: f64| fmt_num(v, &NumFmt::default());
        let change = match last - first {
            d if d > 0.0 => format!("▲ +{}", num(d)),
            d if d < 0.0 => format!("▼ −{}", num(-d)),
            _ => "no change".into(),
        };
        let words = vec![
            Span::styled(format!("history · {} points · {}–{} · now ", all.len(), num(lo), num(hi)), self.st(pal.muted)),
            Span::styled(num(last), Style::default().fg(pal.text).add_modifier(Modifier::BOLD)),
            Span::styled(format!(" {change}"), self.st(pal.muted)),
        ];
        f.render_widget(Paragraph::new(Line::from(words)), Rect::new(r.x, r.y, r.width, 1));
        let wide = (r.width as usize / n).clamp(1, 3);
        let base = lo.min(0.0);
        let shown = wipe::trace(n, TRACE, m.delay, m.trace);
        let color = self.st(self.panel_color(i));
        for (k, v) in ns.iter().enumerate().take(shown) {
            let level = if hi > base { (v - base) / (hi - base) } else { 0.0 };
            let mut eighths = (level * f64::from(tall) * 8.0).round() as i64;
            if *v > base && eighths == 0 {
                eighths = 1;
            }
            for y in 0..tall {
                let fill = (eighths - i64::from(tall - 1 - y) * 8).clamp(0, 8) as usize;
                let cell = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"][fill].repeat(wide);
                f.buffer_mut().set_string(r.x + (k * wide) as u16, r.y + 1 + y, cell, color);
            }
        }
        2 + tall
    }

    /// The lines that name the related panel's rows whose key equals the
    /// key of panel `i`'s row open, for the drawer's fields.
    pub(in crate::dash::ui) fn related_lines(&self, i: usize) -> Vec<String> {
        let Some(rel) = &self.dash.panels[i].blocks.related else { return vec![] };
        let Some(row) = self.panels[i].data.as_ref().ok().and_then(|d| d.row(self.panels[i].selected)) else {
            return vec![];
        };
        let skip = |k: usize| self.dash.panels[k].rows.as_ref().map_or(0, Vec::len);
        let key = rel.here.at(&row, skip(i));
        let title = &self.dash.panels[rel.panel].title;
        if key.is_null() {
            return vec![String::new(), format!("{title}: this row has no {}", rel.here.src)];
        }
        let Ok(other) = &self.panels[rel.panel].data else {
            return vec![format!("{title}: not loaded")];
        };
        let found: Vec<Value> = (0..other.len())
            .filter_map(|j| other.row(j).filter(|r| rel.there.at(r, skip(rel.panel)) == key).map(|r| (j, r)))
            .map(|(j, r)| match other {
                PanelData::Table { headers, cells, .. } => {
                    Value::Object(headers.iter().cloned().zip(cells[j].iter().map(|c| json!(c))).collect())
                }
                _ => r,
            })
            .collect();
        vec![String::new(), match found.len() {
            0 => format!("{title}: none with {} {key}", rel.there.src),
            _ => format!("{title}: {}", Value::Array(found)),
        }]
    }

    /// `--json`: each row's history beside the panel's rows.
    pub(super) fn drawer_json(&self, i: usize, o: &mut Value) {
        let p = &self.dash.panels[i];
        if let Some(rel) = &p.blocks.related {
            let r = &self.dash.panels[rel.panel];
            o["related"] = json!(r.id.clone().unwrap_or_else(|| r.title.clone()));
        }
        if p.blocks.history.is_none() {
            return;
        }
        let n = self.panels[i].data.as_ref().map_or(0, PanelData::len);
        let history: Vec<Value> = (0..n).map(|k| self.history_of(i, k).unwrap_or(Value::Null)).collect();
        if let Some(d) = o.get_mut("data").filter(|d| d.is_object()) {
            d["history"] = json!(history);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{fed, key, problem};
    use crate::dash::ui::body::tests::screen;
    use crate::dash::ui::{Dash, Popup};
    use crossterm::event::KeyCode;
    use serde_json::{Value, json};

    const OUTLINE: &str = r#"
[[panel]]
id = "outline"
title = "Outline"
source = "s"
kind = "table"
history = "outline[].history"
related = "people"
related_by = ["outline[].reviewer", "people[].name"]
columns = [{ path = "outline[].header", title = "Header" }, { path = "outline[].reviewer", title = "Reviewer" }]
[[panel]]
id = "people"
title = "Key personnel"
source = "s"
kind = "table"
columns = [{ path = "people[].name", title = "Name" }, { path = "people[].role", title = "Role" }]
"#;

    /// Review finding 15: a history with an entry that is not a number is
    /// not charted with the gap closed up; the drawer says why.
    #[test]
    fn a_history_with_a_gap_is_not_charted_and_says_why() {
        let board = "[[panel]]\ntitle = \"Rows\"\nsource = \"s\"\nkind = \"table\"\nhistory = \"rows[].h\"\ncolumns = [{ path = \"rows[].name\", title = \"Name\" }]\n";
        let open = |h: Value| {
            let mut d = fed(board, json!({"rows": [{"name": "one", "h": h}]}), 100);
            d.focus = 0;
            d.open_detail(0);
            screen(&d, 120, 30);
            d.clock.set(crate::dash::ui::motion::Clock { pinned: Some(200), ..Default::default() });
            screen(&d, 120, 30)
        };
        let s = open(json!(["1", 3, null, "4", 8]));
        assert!(s.contains("history · 1 of 5 entries is not a number: not charted"), "{s}");
        assert_eq!(bars(&s), 0, "{s}");
        let s = open(json!(["1", 3, "4", 8]));
        assert!(s.contains("history · 4 points · 1–8 · now 8 ▲ +7"), "numbers written as text count: {s}");
    }

    /// Review finding 12: related rows share the declared key, not any
    /// text: a healthy Search audit is not Billing's.
    #[test]
    fn related_rows_share_the_key_the_spec_names() {
        let board = r#"
[[panel]]
title = "Services"
source = "s"
kind = "table"
related = "audits"
related_by = ["services[].name", "audits[].service"]
columns = [{ path = "services[].name", title = "Service" }, { path = "services[].state", title = "State" }]
[[panel]]
id = "audits"
title = "Audits"
source = "s"
kind = "table"
columns = [{ path = "audits[].service", title = "Service" }, { path = "audits[].state", title = "State" }, { path = "audits[].on", title = "On" }]
"#;
        let data = json!({
            "services": [{"name": "Billing", "state": "healthy"}],
            "audits": [
                {"service": "Billing", "state": "healthy", "on": "2026-02-01"},
                {"service": "Search", "state": "healthy", "on": "2026-02-02"},
            ],
        });
        let mut d = fed(board, data, 100);
        d.focus = 0;
        d.open_detail(0);
        let lines = d.related_lines(0).join("\n");
        assert!(lines.contains("2026-02-01") && !lines.contains("Search"), "{lines}");
        for (bad, why) in [
            (board.replace("related_by = [\"services[].name\", \"audits[].service\"]\n", ""), "related needs related_by"),
            (board.replace("[\"services[].name\", \"audits[].service\"]", "[\"services[].name\"]"), "related_by is two paths"),
            (board.replace("related = \"audits\"\n", ""), "related_by is for related"),
        ] {
            assert!(problem(&bad).contains(why), "{why}: {}", problem(&bad));
        }
    }

    fn proposal() -> Value {
        serde_json::from_str(include_str!("../../../../gallery/data/proposal.json")).unwrap()
    }

    /// The board, with the outline row of the section most written lately open.
    fn opened(frame: u64) -> (Dash, Value) {
        let data = proposal();
        let mut d = fed(OUTLINE, data.clone(), frame);
        let rows = data["outline"].as_array().unwrap();
        let spread = |r: &Value| {
            let h = r["history"].as_array().unwrap();
            h[h.len() - 1].as_f64().unwrap() - h[0].as_f64().unwrap()
        };
        let k = (0..rows.len()).max_by(|&a, &b| spread(&rows[a]).total_cmp(&spread(&rows[b]))).unwrap();
        d.focus = 0;
        d.panels[0].selected = k;
        d.open_detail(0);
        (d, rows[k].clone())
    }

    /// Bar cells in the `rows` chart rows under the drawer's history line.
    fn chart(s: &str, rows: usize) -> usize {
        let lines: Vec<&str> = s.lines().collect();
        let Some(at) = lines.iter().position(|l| l.contains("history ·")) else { return 0 };
        lines[at + 1..at + 1 + rows].iter().flat_map(|l| l.chars()).filter(|c| ('▁'..='█').contains(c)).count()
    }

    fn bars(s: &str) -> usize {
        chart(s, 3)
    }

    #[test]
    fn the_drawer_draws_the_rows_history_over_its_fields_and_lists_related_rows() {
        let (d, row) = opened(100);
        d.hold_still();
        let s = screen(&d, 120, 30);
        let h = row["history"].as_array().unwrap();
        let first = h[0].as_f64().unwrap();
        let last = h[h.len() - 1].as_f64().unwrap();
        assert!(s.contains(&format!("history · 16 points · {first}–{last} · now {last} ▲ +{}", last - first)), "{s}");
        assert!(bars(&s) > 16, "three rows of columns:\n{s}");
        let who = row["reviewer"].as_str().unwrap();
        let known = proposal()["people"].as_array().unwrap().iter().any(|p| p["name"] == who);
        if known {
            assert!(s.contains(&format!("• Name {who} · Role")), "{s}");
        } else {
            assert!(s.contains("none share a value"), "{s}");
        }
        // The drawer keeps the right half from 100 columns; narrower, the board.
        let line = s.lines().find(|l| l.contains("history ·")).unwrap();
        assert!(line.find("history").unwrap() > 60, "{line}");
        for (w, h) in [(30, 6), (40, 12), (60, 20), (160, 40)] {
            let s = screen(&d, w, h);
            assert!(s.contains(row["header"].as_str().unwrap().split(' ').next().unwrap()), "{w}x{h}\n{s}");
        }
        let s = screen(&d, 60, 12);
        assert!(chart(&s, 1) > 0 && chart(&s, 2) == chart(&s, 1), "one row of columns:\n{s}");
        assert!(!screen(&d, 60, 8).contains("history ·"), "no room: the fields alone");
    }

    #[test]
    fn it_slides_in_from_the_right_then_the_history_traces_and_retraces_on_another_row() {
        let (mut d, _) = opened(100);
        let at = |d: &Dash, frame| {
            d.clock.set(crate::dash::ui::motion::Clock { pinned: Some(frame), ..Default::default() });
            screen(d, 120, 30)
        };
        let edge = |s: &str| s.lines().nth(1).unwrap().rfind('╭').map(|b| s.lines().nth(1).unwrap()[..b].chars().count());
        let lefts: Vec<Option<usize>> = (100..104).map(|f| edge(&at(&d, f))).collect();
        assert!(lefts.windows(2).all(|w| w[0] > w[1]), "it moves left each frame: {lefts:?}");
        assert_eq!(lefts[3], Some(60), "then rests on the right half");
        let traced: Vec<usize> = (103..110).map(|f| bars(&at(&d, f))).collect();
        assert_eq!(traced[0], 0, "the history waits for the drawer: {traced:?}");
        assert!(traced.windows(2).all(|w| w[0] <= w[1]) && traced[6] > traced[2], "{traced:?}");
        // Another row: no slide, the history traces again.
        key(&mut d, KeyCode::Char(']'));
        assert_eq!(edge(&at(&d, 120)), Some(60));
        let again = bars(&at(&d, 120));
        assert!(again < bars(&at(&d, 130)), "{again}");
        // Closed and opened again, it slides in again.
        d.popup = None;
        at(&d, 140);
        d.open_detail(0);
        assert!(edge(&at(&d, 141)).unwrap() > 60);
        assert!(matches!(d.popup, Some(Popup::Detail { .. })));
    }

    #[test]
    fn json_carries_each_rows_history_and_the_related_panel() {
        let (d, _) = opened(100);
        let mut o = json!({"data": d.panels[0].data.as_ref().unwrap().json(&d.dash.panels[0].fmt)});
        d.blocks_json(0, &mut o);
        let rows = proposal()["outline"].as_array().unwrap().clone();
        assert_eq!(o["data"]["history"].as_array().unwrap().len(), rows.len());
        assert_eq!(o["data"]["history"][3], rows[3]["history"]);
        assert_eq!(o["related"], "people");
    }

    #[test]
    fn history_and_related_name_rows_of_a_table_or_list() {
        assert!(problem(&OUTLINE.replace("kind = \"table\"\nhistory", "kind = \"kpi\"\nvalue = \"sections\"\nhistory")).contains("for table and list panels"));
        assert!(problem(&OUTLINE.replace("related = \"people\"", "related = \"nobody\"")).contains("related \"nobody\", and no panel"));
        assert!(problem(&OUTLINE.replace("related = \"people\"", "related = \"outline\"")).contains("the panel itself"));
        assert!(problem(&OUTLINE.replace("outline[].history", "past[].value")).contains("walks the same rows"));
        assert_eq!(problem(OUTLINE), "");
    }
}
