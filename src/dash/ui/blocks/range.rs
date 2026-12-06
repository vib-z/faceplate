//! A range toggle in a chart's top border, ` 7d · 30d ·[90d]`. `<` and `>`
//! or a click switch it: the bracket slides to the new range in four steps,
//! the chart retraces from the left and the window total settles in the
//! bottom border.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
};
use serde_json::{Value, json};

use super::{cells, fit_parts, fit_spans};
use crate::dash::blocks::{self as b, At};
use crate::dash::mapping::fmt_num;
use crate::dash::model::{PanelData, evaluate_at};
use crate::dash::ui::motion::wipe;
use crate::dash::ui::{Dash, Effect, Hit};
use crate::motion as m;

impl Dash {
    pub(super) fn evaluate_ranges(&mut self, i: usize) {
        let p = &self.dash.panels[i];
        let Some(r) = &p.blocks.range else { return };
        let result = self.result_of(i);
        let each = (0..r.spans.len())
            .map(|k| evaluate_at(p, result, At { span: Some(k), back: 0 }).ok())
            .collect();
        let before = evaluate_at(p, result, At { span: None, back: 1 });
        let covered = before.as_ref().err().is_none_or(|e| e != b::NOT_COVERED);
        let prior = before.ok();
        self.blocks.ranges.insert(i, (each, prior, covered));
    }

    /// The sum a range shows: every point of the series on show.
    /// A metric tabs panel totals what its chart shows.
    fn total_of(&self, i: usize, d: &PanelData) -> Option<f64> {
        let hidden = self.charts.hidden.get(&self.driven(i).unwrap_or(i));
        b::total(d, &|name| hidden.is_some_and(|h| h.contains(name)))
    }

    /// The data covers the window before the one on show (`all` has none).
    fn prior_covered(&self, i: usize) -> bool {
        let timed = self.dash.panels[i].blocks.range.as_ref().is_some_and(|r| r.span().secs.is_some());
        !timed || self.blocks.ranges.get(&i).is_none_or(|r| r.2)
    }

    /// The data in the window before the one on show, when it is whole.
    pub(super) fn prior_data(&self, i: usize) -> Option<&PanelData> {
        self.blocks.ranges.get(&i)?.1.as_ref()
    }

    /// Range `k`'s total, and the total of the window before when `k` is
    /// the range on show.
    pub(super) fn range_total(&self, i: usize, k: usize) -> (Option<f64>, Option<f64>) {
        let Some((each, prior, _)) = self.blocks.ranges.get(&i) else { return (None, None) };
        let active = self.dash.panels[i].blocks.range.as_ref().is_some_and(|r| r.active == k);
        let now = each.get(k).and_then(Option::as_ref).and_then(|d| self.total_of(i, d));
        let before = prior.as_ref().filter(|_| active).and_then(|d| self.total_of(i, d));
        (now, before)
    }

    /// The window's total as drawn (settling from the total before a switch,
    /// in eighths) and exact.
    fn window_total(&self, i: usize) -> Option<(f64, f64)> {
        let ps = &self.panels[i];
        let now = self.total_of(i, ps.data.as_ref().ok()?)?;
        let before = ps.before.as_ref().and_then(|d| self.total_of(i, d));
        let shown = match (self.since(i, self.tick()), before) {
            (Some(s), Some(b)) if s < m::SETTLE => m::settle(b, now, s),
            _ => now,
        };
        Some((shown, now))
    }

    /// Switch panel `i` to range `k`; metric tabs over the same chart
    /// follow it.
    pub(super) fn choose_range(&mut self, i: usize, k: usize) {
        let Some(r) = self.dash.panels[i].blocks.range.as_mut() else { return };
        if k >= r.spans.len() || k == r.active {
            return;
        }
        let from = std::mem::replace(&mut r.active, k);
        self.reevaluate(i);
        self.switched(i, from, Some(i));
        for t in self.tabs_of(i) {
            if let Some(r) = self.dash.panels[t].blocks.range.as_mut() {
                r.active = k;
                self.reevaluate(t);
            }
        }
    }

    pub(super) fn range_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let KeyCode::Char(c) = k.code else { return None };
        let i = self.focus;
        let p = self.dash.panels.get(i)?;
        let r = p.blocks.range.as_ref().filter(|_| p.blocks.tabs.is_none())?;
        let n = r.spans.len();
        let to = match c {
            '<' => (r.active + n - 1) % n,
            '>' => (r.active + 1) % n,
            _ => return None,
        };
        self.choose(i, to);
        Some(None)
    }

    /// The bottom border of a ranged panel: `last 30 days · total 4,604 ·
    /// ▲ +8.1% vs prior 30d · 7d 1,061 · 90d 13,910`, whole parts only.
    pub(super) fn range_caption(&self, i: usize, width: u16) -> Option<String> {
        let p = &self.dash.panels[i];
        let r = p.blocks.range.as_ref()?;
        let (shown, now) = self.window_total(i)?;
        let mut parts = vec![r.span().words(), format!("total {}", fmt_num(shown, &p.fmt))];
        if let Some((d, _)) = b::delta(now, self.range_total(i, r.active).1) {
            parts.push(format!("{d} vs prior {}", r.span().name));
        } else if !self.prior_covered(i) {
            parts.push(format!("no full {} before", r.span().name));
        }
        let others: Vec<String> = (0..r.spans.len())
            .filter(|&k| k != r.active)
            .filter_map(|k| Some(format!("{} {}", r.spans[k].name, fmt_num(self.range_total(i, k).0?, &p.fmt))))
            .collect();
        if !others.is_empty() {
            parts.push(others.join(" · "));
        }
        Some(fit_parts(parts, width.saturating_sub(6) as usize))
    }

    /// The caption while the pointer is on range `k`.
    pub(super) fn range_choice_caption(&self, i: usize, k: usize, width: u16) -> Option<String> {
        let p = &self.dash.panels[i];
        let r = p.blocks.range.as_ref()?;
        let span = r.spans.get(k)?;
        let (now, before) = self.range_total(i, k);
        let mut parts = vec![format!("{} · {}", span.name, span.words())];
        parts.push(now.map_or("no rows in this window".into(), |t| format!("total {}", fmt_num(t, &p.fmt))));
        if let Some((d, _)) = now.and_then(|t| b::delta(t, before)) {
            parts.push(format!("{d} vs prior {}", span.name));
        }
        parts.push(if k == r.active { "on show".into() } else { "click to show".into() });
        Some(fit_parts(parts, width.saturating_sub(6) as usize))
    }

    /// The one-line form: `30d · 4,604 · ▲ +8.1% · ▁▃▅█`, whole parts only.
    pub(super) fn range_line(&self, i: usize, d: &PanelData, w: usize) -> Option<Vec<Span<'static>>> {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let r = p.blocks.range.as_ref()?;
        let (shown, now) = self.window_total(i)?;
        let color = self.panel_color(i);
        let mut parts: Vec<Vec<Span<'static>>> = vec![
            vec![Span::styled(r.span().name.clone(), self.st(pal.accent))],
            vec![Span::styled(fmt_num(shown, &p.fmt), self.st(color).add_modifier(Modifier::BOLD))],
        ];
        if let Some((t, o)) = b::delta(now, self.range_total(i, r.active).1) {
            parts.push(vec![Span::styled(t, self.st(self.tone_of(o)))]);
        }
        let trend: Vec<f64> = match d {
            PanelData::Series(pts) => pts.iter().map(|x| x.value).collect(),
            PanelData::Matrix(mx) => (0..mx.labels.len()).map(|l| mx.total(l)).collect(),
            _ => vec![],
        };
        let used: usize = parts.iter().flatten().map(Span::width).sum::<usize>() + 3 * parts.len();
        if trend.len() > 1 && w > used + 4 {
            parts.push(vec![Span::styled(crate::dash::ui::compact::spark(&trend, (w - used).min(24)), self.st(color))]);
        }
        Some(fit_spans(self, parts, 2, w))
    }

    pub(super) fn range_json(&self, i: usize, o: &mut Value) {
        let Some(r) = &self.dash.panels[i].blocks.range else { return };
        let (now, prior) = self.range_total(i, r.active);
        o["range"] = json!({
            "active": r.span().name,
            "window": r.span().words(),
            "total": now,
            "prior": prior,
            "delta": now.and_then(|n| b::delta(n, prior)).map(|d| d.0),
            "prior_covered": self.prior_covered(i),
        });
        o["ranges"] = r
            .spans
            .iter()
            .enumerate()
            .map(|(k, s)| json!({"name": s.name, "window": s.words(), "total": self.range_total(i, k).0}))
            .collect();
    }

    /// The longest run of plain border in the top row of `r`: the room
    /// between the title and the corner marks.
    fn border_room(f: &mut Frame, r: Rect) -> (u16, u16) {
        let buf = f.buffer_mut();
        let plain = |x: u16| matches!(buf[(x, r.y)].symbol(), "─" | "━" | "═" | "┄" | "╌");
        let (mut best, mut run) = ((0, 0), None);
        for x in r.x + 1..r.right() {
            let end = x + 1 == r.right();
            match (plain(x) && !end, run) {
                (true, None) => run = Some(x),
                (false, Some(a)) => {
                    if x - a > best.1 - best.0 {
                        best = (a, x);
                    }
                    run = None;
                }
                _ => {}
            }
        }
        best
    }

    /// ` 7d · 30d ·[90d]` right-aligned in the free top border; `‹[30d]›`
    /// when that does not fit, nothing when that does not either. Each
    /// choice has a slot either side, so the bracket moves between slots
    /// and no label shifts. Metric tabs follow their chart's range and draw
    /// none.
    pub(super) fn range_tabs(&self, f: &mut Frame, i: usize, r: Rect) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let Some(range) = p.blocks.range.as_ref().filter(|_| p.blocks.tabs.is_none()) else { return };
        let (a, z) = Self::border_room(f, r);
        let room = (z - a).saturating_sub(1);
        let n = range.spans.len();
        let names: Vec<&str> = range.spans.iter().map(|s| s.name.as_str()).collect();
        let full: u16 = names.iter().map(|s| cells(s) + 2).sum::<u16>() + n as u16 - 1;
        let muted = |k: usize| {
            if self.hover == Some(Hit::Choice(i, k)) {
                self.st(pal.accent).add_modifier(Modifier::UNDERLINED)
            } else {
                self.st(pal.muted)
            }
        };
        let strong = self.st(pal.accent).add_modifier(Modifier::BOLD);
        if full <= room {
            let (at, trail) = match self.since_switch(i, wipe::SLIDE) {
                Some((s, from)) => wipe::slide(from, range.active, Some(s)),
                None => (range.active, None),
            };
            let mut x = z - 1 - full;
            for (k, name) in names.iter().enumerate() {
                if k > 0 {
                    f.buffer_mut().set_string(x, r.y, "·", self.st(pal.line));
                    x += 1;
                }
                let w = cells(name);
                let (open, close, edge) = if k == at {
                    ("[", "]", strong)
                } else if Some(k) == trail {
                    ("[", "]", self.st(pal.line).add_modifier(Modifier::DIM))
                } else {
                    (" ", " ", self.st(pal.line))
                };
                let label = if k == at { strong } else { muted(k) };
                let buf = f.buffer_mut();
                buf.set_string(x, r.y, open, edge);
                buf.set_string(x + 1, r.y, name, label);
                buf.set_string(x + 1 + w, r.y, close, edge);
                self.hit(Rect::new(x, r.y, w + 2, 1), Hit::Choice(i, k));
                x += w + 2;
            }
            return;
        }
        let name = names[range.active];
        let short = cells(name) + 4;
        if short > room {
            return;
        }
        let x = z - 1 - short;
        let (before, after) = ((range.active + n - 1) % n, (range.active + 1) % n);
        let line = Line::from(vec![
            Span::styled("‹", muted(before)),
            Span::styled(format!("[{name}]"), strong),
            Span::styled("›", muted(after)),
        ]);
        f.buffer_mut().set_line(x, r.y, &line, short);
        self.hit(Rect::new(x, r.y, 1, 1), Hit::Choice(i, before));
        self.hit(Rect::new(x + short - 1, r.y, 1, 1), Hit::Choice(i, after));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::ui::blocks::tests::{at, fed, key, problem, visitors};
    use crate::dash::ui::body::tests::screen;
    use serde_json::json;

    const RANGED: &str = r#"
[[panel]]
title = "Visitors"
source = "s"
kind = "area"
label = "days[].date | day"
series = ["days[].desktop", "days[].mobile"]
ranges = ["7d", "30d", "90d"]
range_by = "days[].date"
range = "30d"
"#;

    /// Verify finding 5: a window keeps a time's precision below the
    /// millisecond. Codex's one-second window ending at 12:00:01.000700:
    /// 12:00:00.000800 is inside it, 12:00:00.000600 is not.
    #[test]
    fn a_window_keeps_times_below_the_millisecond() {
        let kpi = "[[panel]]\ntitle = \"P\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"rows[].n\"\nagg = \"sum\"\nranges = [\"1s\", \"all\"]\nrange = \"1s\"\nrange_by = \"rows[].at\"\n";
        let total = |older: &str| {
            let rows = json!({"rows": [{"at": "2026-02-10T12:00:01.000700Z", "n": 1}, {"at": older, "n": 9}]});
            crate::dash::json_view(&fed(kpi, rows, 100))["panels"][0]["range"]["total"].clone()
        };
        assert_eq!(total("2026-02-10T12:00:00.000800Z"), json!(10.0), "inside by 100 µs");
        assert_eq!(total("2026-02-10T12:00:00.000600Z"), json!(1.0), "outside by 100 µs");
        assert_eq!(total("2026-02-10T12:00:00.000700Z"), json!(1.0), "the edge itself is the window before's");
        // Re-verify 2: a number past any date is an unreadable time, not
        // a crash.
        let rows = json!({"rows": [{"at": "2026-02-10T12:00:01Z", "n": 1}, {"at": 1e40, "n": 9}, {"at": -1e40, "n": 9}]});
        assert_eq!(crate::dash::json_view(&fed(kpi, rows, 100))["panels"][0]["range"]["total"], json!(1.0));
    }

    /// Review finding 13: the window before is judged by what the data
    /// covers, not by its row count; one the data starts inside says so;
    /// and a change from zero takes the new value's sign.
    #[test]
    fn the_window_before_counts_when_the_data_covers_it() {
        let kpi = |span: &str| format!("[[panel]]\ntitle = \"P\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"rows[].n\"\nagg = \"sum\"\nranges = [\"{span}\", \"all\"]\nrange = \"{span}\"\nrange_by = \"rows[].at\"\n");
        let rows = |days: &[(u32, i64)]| json!({"rows": days.iter().map(|(d, n)| json!({"at": format!("2026-02-{d:02}T12:00:00Z"), "n": n})).collect::<Vec<_>>()});
        let range = |d: &Dash| crate::dash::json_view(d)["panels"][0]["range"].clone();
        let d = fed(&kpi("2d"), rows(&[(5, 8), (7, 5), (9, 6), (10, 4)]), 100);
        let r = range(&d);
        assert_eq!((&r["total"], &r["prior"], &r["delta"], &r["prior_covered"]), (&json!(10.0), &json!(5.0), &json!("▲ +100.0%"), &json!(true)), "{r}");
        let d = fed(&kpi("1d"), rows(&[(8, 0), (9, 0), (10, -5)]), 100);
        assert_eq!(range(&d)["delta"], "▼ new");
        // The data starts inside the window before: no change, and it says why.
        let d = fed(&kpi("2d"), rows(&[(9, 6), (10, 4)]), 100);
        let r = range(&d);
        assert_eq!((&r["prior"], &r["prior_covered"]), (&Value::Null, &json!(false)), "{r}");
        assert!(d.range_caption(0, 120).unwrap().contains("total 10 · no full 2d before"), "{:?}", d.range_caption(0, 120));
    }

    /// Review finding 7: a span too long to count is a spec error, and the
    /// longest one that loads windows without overflowing.
    #[test]
    fn a_span_too_long_to_count_is_refused_and_the_longest_still_windows() {
        let panel = |span: &str| format!("[[panel]]\ntitle = \"P\"\nsource = \"s\"\nkind = \"bar\"\nlabel = \"rows[].day\"\nvalue = \"rows[].n\"\nranges = [\"{span}\", \"all\"]\nrange = \"{span}\"\nrange_by = \"rows[].date\"\n");
        let e = super::super::tests::problem(&panel("584942417356y"));
        assert!(e.contains("range \"584942417356y\" is longer than a dashboard can count"), "{e}");
        let rows = json!({"rows": [{"day": "a", "date": "2026-01-05", "n": 4}, {"day": "b", "date": "2026-02-05", "n": 6}]});
        let d = fed(&panel("292000000y"), rows, 100);
        let o = &crate::dash::json_view(&d)["panels"][0];
        assert_eq!((&o["range"]["total"], &o["range"]["prior"]), (&json!(10.0), &Value::Null), "{o}");
    }

    /// Review finding 6: trades never saw the window, so ranges are refused
    /// there; combo and a summed gauge give their window's total.
    #[test]
    fn a_range_is_refused_where_it_cannot_window_and_totals_every_kind_it_takes() {
        let ranged = "ranges = [\"1s\", \"all\"]\nrange = \"1s\"\nrange_by = \"rows[].date\"\n";
        let e = super::super::tests::problem(&format!("[[panel]]\ntitle = \"T\"\nsource = \"s\"\nkind = \"trades\"\nitems = \"rows\"\n{ranged}"));
        assert!(e.contains("a trades panel cannot window its rows"), "{e}");
        let rows = json!({"rows": [
            {"date": "2026-01-05T12:00:00Z", "month": "Jan", "revenue": 97, "margin": 40, "n": 97},
            {"date": "2026-02-05T12:00:00Z", "month": "Feb", "revenue": 3, "margin": 30, "n": 3},
        ], "budget": 100});
        for (panel, now, all) in [
            ("kind = \"combo\"\nlabel = \"rows[].month\"\nseries = [\"rows[].revenue\", \"rows[].margin\"]", 3.0, 100.0),
            ("kind = \"gauge\"\nvalue = \"rows[].n\"\nagg = \"sum\"\nmax = 100", 3.0, 100.0),
        ] {
            let d = fed(&format!("[[panel]]\ntitle = \"P\"\nsource = \"s\"\n{panel}\n{ranged}"), rows.clone(), 100);
            let o = &crate::dash::json_view(&d)["panels"][0];
            assert_eq!((&o["range"]["total"], &o["ranges"][1]["total"]), (&json!(now), &json!(all)), "{panel}: {o}");
        }
    }

    /// Review finding 5: a window compares times to the millisecond, so
    /// two readings 150 ms apart in different seconds share a 1s window.
    #[test]
    fn a_window_keeps_the_times_own_precision() {
        let panel = "[[panel]]\ntitle = \"Readings\"\nsource = \"s\"\nkind = \"bar\"\nlabel = \"rows[].day\"\nvalue = \"rows[].n\"\nranges = [\"1s\", \"all\"]\nrange = \"1s\"\nrange_by = \"rows[].date\"\n";
        let rows = json!({"rows": [
            {"day": "a", "date": "2026-02-05T12:00:00.950Z", "n": 9},
            {"day": "b", "date": "2026-02-05T13:00:01.100+01:00", "n": 1},
            {"day": "c", "n": 100},
        ]});
        let d = fed(panel, rows, 100);
        let o = &crate::dash::json_view(&d)["panels"][0];
        assert_eq!((&o["range"]["total"], &o["range"]["delta"]), (&json!(10.0), &Value::Null), "{}", o["range"]);
        assert_eq!(o["ranges"][1]["total"], json!(110.0));
        // A civil time without an offset keeps its fraction too.
        assert_eq!(crate::dash::collab::epoch_ms(&json!("2026-02-05 12:00:00.950")).map(|t| t % 1000), Some(950));
    }

    #[test]
    fn a_range_windows_the_rows_and_its_caption_gives_the_total_and_the_change() {
        let d = fed(RANGED, visitors(), 100);
        let Ok(PanelData::Matrix(m)) = &d.panels[0].data else { panic!("{:?}", d.panels[0].data) };
        assert_eq!(m.labels.len(), 30, "30 days of 91");
        let days = visitors()["days"].as_array().unwrap().clone();
        let sum = |from: usize, to: usize| -> f64 {
            days[from..to].iter().map(|r| r["desktop"].as_f64().unwrap() + r["mobile"].as_f64().unwrap()).sum()
        };
        assert_eq!(d.range_total(0, 1), (Some(sum(61, 91)), Some(sum(31, 61))));
        assert_eq!(d.range_total(0, 0).0, Some(sum(84, 91)));
        assert_eq!(d.range_total(0, 2).0, Some(sum(1, 91)), "90 days back from the newest");
        let cap = d.range_caption(0, 200).unwrap();
        assert!(cap.starts_with("last 30 days · total 13,910 · ▲ +"), "{cap}");
        assert!(cap.ends_with("· 7d 3,255 · 90d 38,531"), "{cap}");
        // A hidden series leaves the total too.
        let mut d = d;
        d.charts.hidden.entry(0).or_default().insert("mobile".into());
        assert_eq!(d.range_total(0, 1).0, Some(days[61..].iter().map(|r| r["desktop"].as_f64().unwrap()).sum()));
    }

    #[test]
    fn a_changed_total_settles_through_whole_visitors() {
        let mut d = fed(RANGED, visitors(), 100);
        let mut v = visitors();
        // 1,234 more: its eighths are a quarter off whole.
        let newest = v["days"][90]["desktop"].as_i64().unwrap();
        v["days"][90]["desktop"] = json!(newest + 1234);
        let pin = |d: &Dash, frame| d.clock.set(crate::dash::ui::motion::Clock { pinned: Some(frame), ..Default::default() });
        pin(&d, 200);
        let result = json!({"content": [{"type": "text", "text": v.to_string()}]});
        d.set_fetched(0, crate::dash::ui::Fetched { at: crate::views::now(), result });
        let total = |d: &Dash| -> String {
            let s = screen(d, 80, 24);
            let line = s.lines().find(|l| l.contains("total ")).unwrap_or_else(|| panic!("{s}")).to_string();
            line.split("total ").nth(1).unwrap().split(' ').next().unwrap().to_string()
        };
        let mut seen = vec![];
        for frame in 200..204 {
            pin(&d, frame);
            let t = total(&d);
            assert!(!t.contains('.'), "frame {frame}: {t}, a count with a fraction");
            seen.push(t);
        }
        assert_eq!(seen[3], "15,144", "{seen:?}");
        assert!(seen[..3].iter().any(|t| t != "13,910" && t != "15,144"), "it settles on the way: {seen:?}");
    }

    #[test]
    fn the_toggle_sits_in_the_top_border_at_every_size() {
        let mut d = fed(RANGED, visitors(), 100);
        d.hold_still();
        let big = screen(&d, 160, 40);
        // The board's only panel: no box, the toggle where its border was.
        assert!(big.lines().nth(1).unwrap().ends_with(" 7d ·[30d]· 90d"), "{big}");
        assert!(big.contains("last 30 days · total 13,910 · ▲ +9.6% vs prior 30d · 7d 3,255 · 90d 38,531"), "{big}");
        let mid = screen(&d, 60, 20);
        assert!(mid.contains("7d ·[30d]· 90d"), "{mid}");
        assert!(mid.contains(" last 30 days · total 13,910 · ▲ +9.6% vs prior 30d"), "{mid}");
        let narrow = screen(&d, 24, 12);
        assert!(narrow.lines().nth(1).unwrap().contains("‹[30d]›"), "{narrow}");
        let line: String = d.compact_line(0, 40).spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(line.starts_with("30d · 13,910 · ▲ +9.6% · "), "the one-line form: {line}");
        let line: String = d.compact_line(0, 20).spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(line, "30d · 13,910", "whole parts only");
        // A switch by key: the bracket, the window and the words follow.
        d.focus = 0;
        key(&mut d, KeyCode::Char('<'));
        let big = screen(&d, 160, 40);
        assert!(big.contains("[7d]· 30d · 90d"), "{big}");
        assert!(big.contains("last 7 days · total 3,255"), "{big}");
        key(&mut d, KeyCode::Char('<'));
        assert!(screen(&d, 160, 40).contains(" 7d · 30d ·[90d]"), "wraps to the last");
    }

    #[test]
    fn a_click_or_a_hover_on_a_range_switches_or_names_it() {
        let mut d = fed(RANGED, visitors(), 100);
        d.hold_still();
        let shown = screen(&d, 100, 20);
        let row = shown.lines().nth(1).unwrap();
        let x = row.chars().position(|c| c == '9').unwrap() as u16;
        let y = 1;
        assert_eq!(d.hit_at(x, y), Some(Hit::Choice(0, 2)));
        d.hover = Some(Hit::Choice(0, 2));
        let hovered = screen(&d, 100, 20);
        assert!(hovered.contains("90d · last 90 days · total 38,531 · click to show"), "{hovered}");
        d.click(Some(Hit::Choice(0, 2)));
        assert_eq!(d.dash.panels[0].blocks.range.as_ref().unwrap().active, 2);
        let Ok(PanelData::Matrix(m)) = &d.panels[0].data else { panic!() };
        assert_eq!(m.labels.len(), 90);
    }

    #[test]
    fn a_switch_slides_the_bracket_and_retraces_then_rests() {
        let mut d = fed(RANGED, visitors(), 100);
        d.focus = 0;
        let rest = screen(&d, 100, 20);
        key(&mut d, KeyCode::Char('>'));
        let top = |d: &Dash, f: u64| {
            at(d, f);
            screen(d, 100, 20)
        };
        // Frame 0 after the switch: the bracket is on 90d already with its
        // dim trail on 30d, a third of the chart is traced, the rest blank.
        let first = top(&d, 100);
        assert!(first.lines().nth(1).unwrap().contains(" 7d ·[30d]·[90d]"), "{first}");
        assert!(top(&d, 101).lines().nth(1).unwrap().contains(" 7d · 30d ·[90d]"), "the trail lasts a frame");
        // The baseline row of the area: blank past the trace, whole after it.
        let base = |s: &str| -> String { s.lines().find(|l| l.contains("  0┤")).unwrap().chars().skip(40).take(57).collect() };
        assert!(base(&first).trim().is_empty(), "the trace has not reached the right: {first}");
        let third = top(&d, 103);
        assert!(!base(&third).contains(' '), "whole again: {third}");
        assert!(third.contains("total 38,531"), "{third}");
        // The settle passes through values between the two totals.
        let mid = top(&d, 101);
        let total = mid.split("total ").nth(1).unwrap().split(' ').next().unwrap().replace(',', "");
        let total: f64 = total.parse().unwrap();
        assert!(total > 13_910.0 && total < 38_531.0, "settling: {total}");
        assert_ne!(rest, first);
        // Reduced motion: the rest frame at once.
        let mut still = fed(RANGED, visitors(), 100);
        still.hold_still();
        still.focus = 0;
        key(&mut still, KeyCode::Char('>'));
        let now = screen(&still, 100, 20);
        assert!(now.contains("total 38,531") && !base(&now).contains(' '), "{now}");
    }

    #[test]
    fn odd_rows_and_odd_specs_give_words_never_a_panic() {
        // Rows without a time are left out; none at all is an empty window.
        let d = fed(RANGED, json!({"days": [{"date": "soon", "desktop": 1, "mobile": 2}]}), 100);
        assert_eq!(d.panels[0].data.as_ref().map(PanelData::len), Ok(0));
        let shown = screen(&d, 60, 20);
        assert!(!shown.contains("NaN"), "{shown}");
        // One row: a total, and the window before is not covered.
        let d = fed(RANGED, json!({"days": [{"date": "2026-12-05", "desktop": 1, "mobile": 2}]}), 100);
        assert_eq!(d.range_caption(0, 200).unwrap(), "last 30 days · total 3 · no full 30d before · 7d 3 · 90d 3");
        // `all` has no window before it.
        let all = RANGED.replace(r#"["7d", "30d", "90d"]"#, r#"["30d", "all"]"#).replace("range = \"30d\"", "range = \"all\"");
        let d = fed(&all, visitors(), 100);
        assert_eq!(d.range_caption(0, 200).unwrap(), "all time · total 38,933 · 30d 13,910");
        for (bad, why) in [
            (RANGED.replace("range_by = \"days[].date\"\n", ""), "need range_by"),
            (RANGED.replace(r#"ranges = ["7d", "30d", "90d"]"#, ""), "needs ranges"),
            (RANGED.replace("\"7d\"", "\"7x\""), "unit"),
            (RANGED.replace("\"7d\"", "\"30d\""), "twice"),
            (RANGED.replace("range = \"30d\"", "range = \"1y\""), "not one of"),
        ] {
            let e = problem(&bad);
            assert!(e.contains(why), "{why}: {e}");
        }
    }

    #[test]
    fn hidden_range_toggle_cannot_be_clicked() {
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
        for chrome in [crate::dash::spec::Chrome::None, crate::dash::spec::Chrome::Minimal] {
            let mut d = fed(RANGED, visitors(), 100);
            d.hold_still();
            let shown = screen(&d, 100, 20);
            let x = shown.lines().nth(1).unwrap().chars().position(|c| c == '9').unwrap() as u16;
            assert_eq!(d.hit_at(x, 1), Some(Hit::Choice(0, 2)));
            d.dash.chrome = chrome;
            // Under hover reveal a click acts at once, as with chrome on.
            d.reveal = crate::dash::spec::Reveal::Hover;
            assert!(!screen(&d, 100, 20).lines().nth(1).unwrap().contains("90d"), "{chrome:?}");
            d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: 1, modifiers: crossterm::event::KeyModifiers::NONE });
            assert_eq!(d.dash.panels[0].blocks.range.as_ref().unwrap().active, 1, "{chrome:?}");
        }
    }
}
