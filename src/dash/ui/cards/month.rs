//! A month grid: seven columns of days, each its number and value, a total
//! per week on the right, and the month in one line at the foot.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Span,
};
use super::cells as width;

use crate::dash::cards::Card;
use crate::dash::cards::month::{Month, short};
use crate::dash::charts_model::days_from_civil;
use crate::dash::model::PanelData;
use crate::dash::ui::motion::enter;
use crate::dash::ui::{Dash, Effect, Hit};
use crate::motion as m;

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
/// An amount's share of the month's best day, when no day is a loss.
const SHADES: [&str; 5] = ["·", "░", "▒", "▓", "█"];

/// Text drawn right-aligned to end at `end`; from its first changed digit
/// on, bold, while an update settles.
fn right(buf: &mut Buffer, end: u16, y: u16, text: &str, old: Option<&str>, st: Style) {
    let x = end.saturating_sub(width(text) as u16);
    buf.set_string(x, y, text, st);
    if let Some(old) = old.filter(|o| *o != text) {
        let lead = text.chars().zip(old.chars()).take_while(|(a, b)| a == b).count();
        let tail: String = text.chars().skip(lead).collect();
        buf.set_string(end.saturating_sub(width(&tail) as u16), y, tail, st.add_modifier(Modifier::BOLD));
    }
}

/// A figure on its way to `to`, as whole as `to` is, so a cell's width
/// holds while it grows or settles.
fn toward(from: Option<f64>, to: f64, grow: f64, fr: Option<u64>) -> f64 {
    let v = match (from, fr) {
        (Some(b), Some(fr)) if b != to => m::settle(b, to, fr),
        _ => to * grow,
    };
    if to.fract() == 0.0 { v.round() } else { v }
}

impl Dash {
    fn month_before(&self, i: usize) -> Option<&Month> {
        match &self.panels[i].before {
            Some(PanelData::Card(Card::Month(b))) => Some(b),
            _ => None,
        }
    }

    /// Today on the local calendar, in days since 1970.
    fn today(&self) -> Option<i64> {
        let d = jiff::Timestamp::from_second(self.wall()).ok()?.to_zoned_datetime(crate::dash::collab::local()).date();
        Some(days_from_civil(i64::from(d.year()), d.month() as u32, d.day() as u32))
    }

    /// A day's glyph: ▲ ▼ in a month with losses, else a shade of the best.
    fn month_glyph(m: &Month, v: f64) -> &'static str {
        if m.signed() {
            return if v > 0.0 { "▲" } else if v < 0.0 { "▼" } else { "·" };
        }
        let max = m.values.iter().flatten().fold(0.0, |a: f64, b| a.max(*b));
        if v <= 0.0 || max <= 0.0 { SHADES[0] } else { SHADES[((v / max * 4.0).ceil() as usize).clamp(1, 4)] }
    }

    /// A value's role: past `bad` or `warn` first, then gain or loss.
    fn month_tone(&self, i: usize, m: &Month, v: f64) -> Color {
        let pal = &self.palette;
        match self.tone(i, v) {
            Some((c, _)) => c,
            None if !m.signed() => pal.text,
            None if v > 0.0 => pal.good,
            None if v < 0.0 => pal.bad,
            None => pal.muted,
        }
    }

    pub(in crate::dash::ui) fn draw_month(&self, f: &mut Frame, i: usize, r: Rect, mo: &Month, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let ps = &self.panels[i];
        let (w, h) = (r.width as usize, r.height as usize);
        if mo.len() == 0 || h == 0 || w < 7 {
            return self.quiet(f, r, &mo.invalid().unwrap_or_else(|| "nothing yet".into()));
        }
        let s = mo.signed();
        let weeks = mo.weeks();
        let text = |v: f64| short(v, fmt, s);
        // The week column, while each day keeps three cells.
        let totals: Vec<Option<String>> = (0..weeks).map(|k| mo.week(k).map(text)).collect();
        let ww = totals.iter().flatten().map(|t| width(t)).max().unwrap_or(0).max(4);
        let week_col = w >= 7 * 4 + ww + 1;
        let vw = mo.values.iter().flatten().map(|v| width(&text(*v))).max().unwrap_or(1);
        // A day is never wider than its value and a few cells: the grid
        // keeps its shape on a wide screen.
        let cw = ((if week_col { w - ww - 1 } else { w }) / 7).min((vw + 4).max(6));
        let cc = cw.saturating_sub(1).max(1);
        let week_end = r.x + (7 * cw + ww) as u16;
        // Two lines a week (the day, then its value) when they all fit.
        let two = cc >= 2 && h >= 2 * weeks + 2;
        let lines = if two { 2 } else { 1 };
        let head = h >= 2;
        let foot = h >= lines * weeks + 2;
        let room = (h - usize::from(head) - usize::from(foot)) / lines;
        let shown = room.clamp(1, weeks);
        let today = self.today().map(|t| t - mo.first).filter(|t| (0..mo.len() as i64).contains(t)).map(|t| t as usize);
        let anchor = if self.picked(i) { Some(ps.selected) } else { today.or(mo.latest()) };
        let offset = anchor.map_or(0, |k| (mo.at(k.min(mo.len() - 1)).0 + 1).saturating_sub(shown)).min(weeks - shown);
        // What a day cell holds: its number and value, its number and glyph,
        // or the glyph alone.
        let full = cc > 2 + vw;
        let dayed = cc >= 3;
        let tick = self.tick();
        let fr = self.updating(i, tick);
        let before = self.month_before(i).filter(|b| b.first == mo.first && fr.is_some());
        // In: the weeks a row a frame, top down, the values growing.
        let reach = enter::arrived(shown, self.entrance(i));
        let grow = enter::grown(self.entrance(i));
        let x_of = |c: usize| r.x + (c * cw) as u16;
        let muted = self.st(pal.muted);
        let buf = f.buffer_mut();
        let mut y = r.y;
        if head {
            let n = if cc >= 3 { 3 } else { cc.min(2) };
            // Over the day numbers: at the cell's right in two lines.
            for (c, d) in WEEKDAYS.iter().enumerate() {
                let x = if two { x_of(c) + (cc - n) as u16 } else { x_of(c) };
                buf.set_stringn(x, y, &d[..n], n, muted);
            }
            if week_col {
                buf.set_string(week_end - 4, y, "week", muted);
            }
            y += 1;
        }
        for row in offset..offset + shown {
            if row - offset >= reach {
                break;
            }
            for k in mo.days_of(row) {
                let c = mo.at(k).1;
                let x = x_of(c);
                let end = x + cc as u16;
                let v = mo.values[k];
                let was = before.and_then(|b| b.values.get(k).copied().flatten());
                let now = v.map(|v| toward(was, v, grow, fr));
                let sel = self.picked(i) && ps.selected == k;
                let mut base = Style::default();
                if sel {
                    base = base.add_modifier(Modifier::REVERSED);
                    for line in 0..lines as u16 {
                        buf.set_string(x, y + line, " ".repeat(cc), self.st(pal.text).patch(base));
                    }
                } else if hovered == Some(k) {
                    base = base.add_modifier(Modifier::BOLD);
                }
                let tone = v.map(|v| self.month_tone(i, mo, v));
                let past = v.is_some_and(|v| self.tone(i, v).is_some_and(|t| t.1 == "bad"));
                let val_st = self.st(tone.unwrap_or(pal.muted)).patch(base).add_modifier(if past { Modifier::BOLD } else { Modifier::empty() });
                let glyph_st = if s || past { val_st } else { self.st(color).patch(base) };
                let mut day_st = self.st(if v.is_some() { pal.muted } else { pal.line }).patch(base);
                if today == Some(k) {
                    day_st = self.st(pal.text).add_modifier(Modifier::REVERSED);
                }
                let day = format!("{:>2}", k + 1);
                let glyph = v.map_or(" ", |v| Self::month_glyph(mo, v));
                let shown_text = now.map(text);
                let old_text = was.filter(|_| fr.is_some()).map(text);
                if two {
                    right(buf, end, y, &day, None, day_st);
                    match (&shown_text, vw <= cc) {
                        (Some(t), true) => right(buf, end, y + 1, t, old_text.as_deref(), val_st),
                        (Some(_), false) => right(buf, end, y + 1, glyph, None, glyph_st),
                        (None, _) => {}
                    }
                } else if full {
                    buf.set_string(x, y, &day, day_st);
                    if let Some(t) = &shown_text {
                        right(buf, end, y, t, old_text.as_deref(), val_st);
                    }
                } else if dayed {
                    buf.set_string(x, y, &day, day_st);
                    right(buf, end, y, glyph, None, glyph_st);
                } else {
                    let st = if today == Some(k) { glyph_st.add_modifier(Modifier::REVERSED) } else { glyph_st };
                    buf.set_string(x, y, if v.is_some() { glyph } else { "·" }, if v.is_some() { st } else { day_st });
                }
                self.hit(Rect::new(x, y, cc as u16, lines as u16), Hit::Item(i, k));
            }
            if week_col && let Some(wv) = mo.week(row) {
                let t = &text(toward(before.and_then(|b| b.week(row)), wv, grow, fr));
                let st = self.st(if s { if wv < 0.0 { pal.bad } else { pal.good } } else { pal.text }).add_modifier(Modifier::BOLD);
                let old = before.and_then(|b| b.week(row)).map(text);
                right(buf, week_end, y + lines as u16 - 1, t, old.as_deref(), st);
            }
            y += lines as u16;
        }
        if foot {
            let line = ratatui::text::Line::from(self.month_line(i, mo, w));
            buf.set_line(r.x, r.bottom() - 1, &line, r.width);
        }
    }

    /// ←→ move a day, ↑↓ a week, Home and End to the ends of the month.
    pub(in crate::dash::ui) fn month_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        let Ok(PanelData::Card(Card::Month(mo))) = &self.panels[i].data else { return None };
        if self.popup.is_some() || self.charts.typing.is_some() || mo.len() == 0 {
            return None;
        }
        let n = mo.len();
        let cur = self.panels[i].selected.min(n - 1);
        let next = match k.code {
            KeyCode::Left | KeyCode::Char('h') => cur.saturating_sub(1),
            KeyCode::Right | KeyCode::Char('l') => (cur + 1).min(n - 1),
            KeyCode::Up | KeyCode::Char('k') => cur.checked_sub(7).unwrap_or(cur),
            KeyCode::Down | KeyCode::Char('j') => Some(cur + 7).filter(|&x| x < n).unwrap_or(cur),
            KeyCode::Home => 0,
            KeyCode::End => n - 1,
            _ => return None,
        };
        self.select(i, next);
        Some(None)
    }

    /// One line: `Dec +$4.2k · 14 up · 6 down · best 9 Dec +$1.1k`, whole
    /// parts only.
    pub(in crate::dash::ui) fn month_line(&self, i: usize, mo: &Month, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let mut parts = mo.parts(&self.dash.panels[i].fmt);
        while parts.len() > 1 && width(&parts.join(" · ")) > w {
            parts.pop();
        }
        let bad = mo.invalid();
        let mut out = vec![];
        for (k, p) in parts.into_iter().enumerate() {
            if k > 0 {
                out.push(Span::styled(" · ", self.st(pal.line)));
            }
            let st = match k {
                _ if bad.as_ref() == Some(&p) => self.st(pal.warn),
                0 => self.st(pal.text).add_modifier(Modifier::BOLD),
                _ => self.st(pal.muted),
            };
            out.push(Span::styled(p, st));
        }
        out
    }

    /// The panel's one loop: the latest day past `bad` breathes in the title.
    pub(in crate::dash::ui) fn month_mark(&self, i: usize, mo: &Month) -> Option<String> {
        let k = mo.latest()?;
        let (_, word) = self.tone(i, mo.values[k]?)?;
        (word == "bad").then(|| format!("{} {} past bad", self.breathe(), mo.date(k)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, board, fed, feed, panel, style_at, styled};
    use crate::dash::cards::Card;
    use crate::dash::cards::month::Month;
    use crate::dash::model::PanelData;
    use crate::dash::ui::Dash;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::style::Modifier;
    use serde_json::{Value, json};

    const SPEC: &str = r#"[[panel]]
title = "Net"
source = "s"
kind = "calendar"
month = true
label = "d[].date"
value = "d[].net"
format = "money"
warn = -50
bad = -100
"#;

    /// Made-up days to Saturday 5 December, the pinned today.
    fn days(today: i64) -> Value {
        json!({"d": [
            {"date": "2026-11-30", "net": 100},
            {"date": "2026-12-01", "net": 600}, {"date": "2026-12-01", "net": 21},
            {"date": "2026-12-02", "net": -177},
            {"date": "2026-12-03", "net": -30},
            {"date": "2026-12-05", "net": today},
            {"date": "not a date", "net": 5},
        ]})
    }

    fn month(d: &Dash) -> Month {
        match &d.panels[0].data {
            Ok(PanelData::Card(Card::Month(m))) => m.clone(),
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

    /// Review finding 9: a day that is none, and readings around midnight
    /// written with different offsets.
    #[test]
    fn a_month_grid_takes_real_dates_and_instants_on_the_boards_day() {
        let int = SPEC.replace("money", "int");
        let d = fed(&int, json!({"d": [{"date": "2025-02-10", "net": 7}, {"date": "2025-02-31", "net": 5}]}), 100);
        let m = month(&d);
        assert_eq!((m.name(), m.total()), ("Feb", 7.0), "2025-02-31 is no day in March");
        let p = &d.dash.panels[0];
        assert_eq!(m.summary(&p.fmt), "Feb 7 · 2025-02-31 is no date, left out · 1 day · best 10 Feb 7");
        assert_eq!(d.panels[0].data.as_ref().unwrap().json(&p.fmt)["invalid_dates"], json!(["2025-02-31"]));
        assert!(panel(&d, 60, 14).contains("2025-02-31 is no date"), "{}", panel(&d, 60, 14));
        // The board's zone is UTC here: 5 and 9 fall on 1 Feb, 3 on 31 Jan.
        let d = fed(&int, json!({"d": [
            {"date": "2025-01-31T23:30:00-02:00", "net": 5},
            {"date": "2025-02-01T01:30:00Z", "net": 9},
            {"date": "2025-02-01T00:30:00+02:00", "net": 3},
        ]}), 100);
        let m = month(&d);
        assert_eq!((m.name(), m.total(), m.values[0]), ("Feb", 14.0, Some(14.0)));
    }

    #[test]
    fn a_month_grid_reads_the_latest_month_and_adds_up_its_days() {
        let d = fed(SPEC, days(400), 100);
        let m = month(&d);
        assert_eq!((m.len(), m.lead(), m.weeks()), (31, 1, 5));
        assert_eq!(m.values[..6], [Some(621.0), Some(-177.0), Some(-30.0), None, Some(400.0), None]);
        assert_eq!(m.events[..2], [2, 1]);
        assert_eq!((m.up(), m.down(), m.best(), m.week(0), m.week(1)), (2, 2, Some(0), Some(814.0), None));
        let p = &d.dash.panels[0];
        let data = d.panels[0].data.as_ref().unwrap();
        assert_eq!(data.caption(0, &p.fmt).unwrap(), "Tue 1 Dec · +$621.00 · 2 events");
        assert_eq!(data.caption(3, &p.fmt).unwrap(), "Fri 4 Dec · no data");
        assert_eq!(m.summary(&p.fmt), "Dec +$814 · 2 up · 2 down · best 1 Dec +$621");
        let j = data.json(&p.fmt);
        assert_eq!(j["month"], "2026-12");
        assert_eq!(j["days"][1], json!({"date": "2026-12-02", "value": -177.0, "events": 1}));
        assert_eq!(j["weeks"], json!([814.0, null, null, null, null]));
        // No losses: shades and plain amounts. A February from a Monday is
        // four weeks; an August from a Saturday, six.
        let d = fed(&SPEC.replace("money", "int"), json!({"d": [{"date": "2027-02-01", "net": 1200}, {"date": "2027-02-02", "net": 300}]}), 100);
        let m = month(&d);
        assert_eq!((m.len(), m.lead(), m.weeks(), m.signed()), (28, 0, 4, false));
        assert_eq!(m.summary(&d.dash.panels[0].fmt), "Feb 1.5k · 2 days · best 1 Feb 1.2k");
        assert_eq!(month(&fed(SPEC, json!({"d": [{"date": "2026-08-31", "net": 1}]}), 100)).weeks(), 6);
        // Spec errors and nothing at all.
        let parse = |p: &str| crate::dash::spec::Dashboard::parse(&format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{p}"));
        let e = parse(&SPEC.replace("calendar", "bar")).unwrap_err();
        assert!(format!("{e:#}").contains("month works on calendar panels"), "{e:#}");
        assert!(panel(&fed(SPEC, json!({"d": []}), 100), 40, 8).contains("nothing yet"));
    }

    #[test]
    fn a_month_grid_marks_today_moves_by_day_and_fits_every_size() {
        let mut d = fed(SPEC, days(400), 100);
        d.touch();
        d.hold_still();
        let r = rows(&d, 60, 16);
        assert_eq!(r[0], "   Mon    Tue    Wed    Thu    Fri    Sat    Sun  week");
        assert_eq!(r[1], "            1      2      3      4      5      6");
        assert_eq!(r[2], "        +$621  −$177   −$30         +$400        +$814");
        assert_eq!(r[13], "Dec +$814 · 2 up · 2 down · best 1 Dec +$621");
        // Today reversed; the selected day reversed whole; a day past bad
        // bold in the bad role; a loss in the bad role with its sign.
        let t = styled(&d, 60, 16);
        let pal = &d.palette;
        // The day's own cell: a bare "5" would first match the title's
        // freshness age ("stale 15h"), which reads the real clock.
        assert!(style_at(&t, "5      6").unwrap().add_modifier.contains(Modifier::REVERSED), "today");
        assert!(style_at(&t, "+$621").unwrap().add_modifier.contains(Modifier::REVERSED), "the selection");
        let past = style_at(&t, "−$177").unwrap();
        assert_eq!((past.fg, past.add_modifier.contains(Modifier::BOLD)), (d.st(pal.bad).fg, true));
        let loss = style_at(&t, "−$30").unwrap();
        assert_eq!((loss.fg, loss.add_modifier.contains(Modifier::BOLD)), (d.st(pal.bad).fg, false));
        assert_eq!(style_at(&t, "+$400").unwrap().fg, d.st(pal.good).fg);
        // Arrows move by day, ↑↓ by week, and stop at the month's ends.
        for (k, want) in [(KeyCode::Left, 0), (KeyCode::Right, 1), (KeyCode::Down, 8), (KeyCode::Up, 1), (KeyCode::Up, 1), (KeyCode::End, 30), (KeyCode::Down, 30), (KeyCode::Home, 0)] {
            key(&mut d, k);
            assert_eq!(d.panels[0].selected, want, "{k:?}");
        }
        // One line, whole parts.
        assert_eq!(d.compact_line(0, 80).to_string(), "Dec +$814 · 2 up · 2 down · best 1 Dec +$621");
        assert_eq!(d.compact_line(0, 24).to_string(), "Dec +$814 · 2 up");
        // Narrow: a day's number and glyph, then the glyph alone; short: the
        // rows around the selection.
        assert_eq!(rows(&d, 40, 8)[1], "     1▲  2▼  3▼  4   5▲  6  +$814");
        assert_eq!(rows(&d, 22, 6)[1], "  ▲ ▼ ▼ · ▲ ·");
        d.panels[0].selected = 27;
        assert_eq!(rows(&d, 30, 6)[3], "28  29  30  31");
        // Today past bad: the title breathes.
        feed(&mut d, days(-150));
        assert!(panel(&d, 60, 16).contains("Sat 5 Dec past bad"), "{}", panel(&d, 60, 16));
        for (w, h) in [(30, 6), (60, 20), (160, 40), (40, 12), (20, 3), (60, 3)] {
            panel(&d, w, h);
            board(&d, w, h);
        }
    }

    #[test]
    fn a_month_grid_reveals_its_weeks_top_down_and_settles_an_update() {
        let mut d = fed(SPEC, days(400), 100);
        at(&d, 100);
        let first = rows(&d, 60, 16);
        assert!(first[1].contains("1      2") && first[3].is_empty(), "a week a frame:\n{first:#?}");
        assert!(first[2].contains("+$224"), "values grow in: {first:#?}");
        at(&d, 101);
        assert!(rows(&d, 60, 16)[3].contains("7      8") && rows(&d, 60, 16)[5].is_empty());
        at(&d, 104);
        assert_eq!(rows(&d, 60, 16)[2], "        +$621  −$177   −$30         +$400        +$814");
        // Today's figure moves: it settles in steps, bold from the changed
        // digit, then rests.
        at(&d, 200);
        feed(&mut d, days(480));
        at(&d, 201);
        let t = styled(&d, 60, 16);
        let r = rows(&d, 60, 16);
        let mid = r[2].split_whitespace().nth(3).unwrap().to_string();
        assert!(mid != "+$400" && mid != "+$480", "settling: {mid}");
        let buf = t.backend().buffer();
        let x = (0..60).rev().find(|&x| buf[(x, 3)].symbol() == mid.chars().last().unwrap().to_string()).unwrap();
        assert!(buf[(x, 3)].modifier.contains(Modifier::BOLD), "the changed digits flash");
        at(&d, 210);
        let t = styled(&d, 60, 16);
        assert_eq!(rows(&d, 60, 16)[2], "        +$621  −$177   −$30         +$480        +$894");
        assert!(!style_at(&t, "+$480").unwrap().add_modifier.contains(Modifier::BOLD));
        d.hold_still();
        assert_eq!(rows(&d, 60, 16)[2], "        +$621  −$177   −$30         +$480        +$894");
    }
}
