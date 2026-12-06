//! Trades: a time-and-sales tape, newest on top. A row is the time to the
//! millisecond, `▲ BUY` or `▼ SELL`, the size, `@` and the price, then a
//! bar of the size against the largest print shown. A print at least
//! `large` is marked `★`. The title says `buy 61% · 20/s · vwap 62,871.2`.
//!
//! Motion: on the first data the rows cascade top down on the entrance
//! clock. New prints come in at the top one a frame (a few a frame when
//! more than eight came) and push the others down; a large one is bold for
//! three frames and keeps its `★`. The title's numbers settle. A print at
//! least `alert` posts a toast.

use std::collections::HashSet;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::super::motion::enter;
use super::super::{Dash, Hit};
use super::ladder;
use crate::dash::motion2::{Data, Print, Tape, stamp};
use crate::motion as m;

/// How a row is laid out at a width: the time's characters (0: none), the
/// side's word, the size, and the least bar worth drawing.
#[derive(Clone, Copy)]
struct Form {
    time: usize,
    word: bool,
    size: bool,
    bar: usize,
}

const FORMS: [Form; 6] = [
    Form { time: 12, word: true, size: true, bar: 4 },
    Form { time: 12, word: true, size: true, bar: 0 },
    Form { time: 8, word: true, size: true, bar: 0 },
    Form { time: 0, word: true, size: true, bar: 0 },
    Form { time: 0, word: false, size: true, bar: 0 },
    Form { time: 0, word: false, size: false, bar: 0 },
];

impl Tape {
    fn is_large(&self, p: &Print) -> bool {
        self.large.is_some_and(|l| p.size >= l)
    }
}

impl Dash {
    /// How many prints at the top are new since the last refresh.
    fn fresh_prints(&self, i: usize, t: &Tape) -> usize {
        let Some(Data::Tape(old)) = self.before2(i) else { return 0 };
        let known: HashSet<String> = old.prints.iter().map(Print::key).collect();
        t.prints.iter().take_while(|p| !known.contains(&p.key())).count()
    }

    /// Every print not in the last refresh, counted by identity so a repeat
    /// of a known print is still new: what alerts look at, wherever a print
    /// sorts. Only the leading run slides in (`fresh_prints`).
    fn unseen_prints<'a>(&self, i: usize, t: &'a Tape) -> Vec<&'a Print> {
        let Some(Data::Tape(old)) = self.before2(i) else { return vec![] };
        let mut known: std::collections::HashMap<String, usize> = Default::default();
        for p in &old.prints {
            *known.entry(p.key()).or_default() += 1;
        }
        t.prints
            .iter()
            .filter(|p| match known.get_mut(&p.key()) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            })
            .collect()
    }

    /// New prints still to come in at the top this frame, and how many come
    /// in a frame: one, or a few when more than eight came.
    fn pending_prints(&self, i: usize, t: &Tape) -> (usize, usize) {
        let fresh = self.fresh_prints(i, t);
        let per = fresh.div_ceil(8).max(1);
        let Some(s) = self.since(i, self.tick()) else { return (0, per) };
        (fresh.saturating_sub((s as usize + 1) * per), per)
    }

    /// The side's glyph, word and colour: never colour alone.
    fn side(&self, p: &Print) -> (&'static str, Color) {
        match p.buy {
            Some(true) => ("▲", self.palette.good),
            Some(false) => ("▼", self.palette.bad),
            None => ("·", self.palette.muted),
        }
    }

    fn print_time(p: &Print, len: usize) -> String {
        let t = match (p.at, len) {
            (Some(a), 12) => stamp(a, "%H:%M:%S%.3f"),
            (Some(a), _) => stamp(a, "%H:%M:%S"),
            (None, _) => p.when.clone(),
        };
        let t: String = t.chars().take(len).collect();
        format!("{t:<len$}")
    }

    pub(super) fn draw_trades(&self, f: &mut Frame, i: usize, r: Rect, t: &Tape, hovered: Option<usize>) {
        let pal = &self.palette;
        if t.prints.is_empty() {
            f.render_widget(Paragraph::new("no prints").style(self.st(pal.muted)), r);
            return;
        }
        if r.height < 2 {
            f.render_widget(Paragraph::new(Line::from(self.trades_line(i, t, r.width as usize))), r);
            return;
        }
        let (sel, hov) = self.picks(i, hovered);
        let (h, w, n) = (r.height as usize, r.width as usize, t.prints.len());
        let first = match sel {
            Some(k) if k < n && k >= h => k + 1 - h,
            _ => 0,
        };
        let (skip, per) = if first == 0 { self.pending_prints(i, t) } else { (0, 1) };
        // The rows this frame: new prints still to come are not drawn yet,
        // so the others sit higher and step down as they arrive.
        let shown: Vec<usize> = (first + skip..n).take(h).collect();
        let fmt = &self.dash.panels[i].fmt;
        let sizes: Vec<String> = shown.iter().map(|&k| t.size(t.prints[k].size)).collect();
        let prices: Vec<String> = shown.iter().map(|&k| t.price(t.prints[k].price, fmt)).collect();
        let sw = sizes.iter().map(|s| s.chars().count()).max().unwrap_or(0);
        let pw = prices.iter().map(|s| s.chars().count()).max().unwrap_or(0);
        let top = shown.iter().map(|&k| t.prints[k].size).fold(0.0, f64::max);
        let fixed = |fm: Form| {
            (if fm.time > 0 { fm.time + 2 } else { 0 })
                + if fm.word { 7 } else { 2 }
                + if fm.size { sw + 3 } else { 0 }
                + pw
                + 2
                + if fm.bar > 0 { fm.bar + 1 } else { 0 }
        };
        let fm = FORMS.into_iter().find(|&fm| fixed(fm) <= w).unwrap_or(FORMS[5]);
        let bar_w = if fm.bar > 0 { (w - fixed(fm) + fm.bar).min(16) } else { 0 };
        let arrived = enter::arrived(shown.len(), self.entrance(i));
        let fresh = self.fresh_prints(i, t);
        let since = self.since(i, self.tick());

        for (y, (&k, (size, price))) in shown.iter().zip(sizes.iter().zip(&prices)).enumerate() {
            if y >= arrived {
                break;
            }
            let p = &t.prints[k];
            let (glyph, sc) = self.side(p);
            let large = t.is_large(p);
            // A large print that just came in is bold for three frames.
            let landed = (k < fresh).then(|| (fresh - k).div_ceil(per) as u64 - 1);
            let loud = large && since.zip(landed).is_some_and(|(s, a)| s >= a && s < a + m::SETTLE);
            let mut base = self.st(pal.text);
            if loud {
                base = base.add_modifier(Modifier::BOLD);
            }
            if sel == Some(k) {
                base = base.add_modifier(Modifier::REVERSED);
            }
            if hov == Some(k) {
                base = base.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
            }
            let mut spans = vec![];
            if fm.time > 0 {
                spans.push(Span::styled(format!("{}  ", Self::print_time(p, fm.time)), base.fg(pal.muted)));
            }
            let side = if fm.word { format!("{glyph} {:<4} ", p.word()) } else { format!("{glyph} ") };
            spans.push(Span::styled(side, base.fg(sc)));
            if fm.size {
                let ss = if large { base.add_modifier(Modifier::BOLD) } else { base };
                spans.push(Span::styled(format!("{size:>sw$}"), ss));
                spans.push(Span::styled(" @ ", base.fg(pal.muted)));
            }
            spans.push(Span::styled(format!("{price:>pw$}"), base));
            spans.push(Span::styled(if large { " ★" } else { "  " }, base.fg(pal.warn)));
            if bar_w > 0 {
                let frac = if top > 0.0 { p.size / top } else { 0.0 };
                spans.push(Span::raw(" "));
                spans.push(Span::styled(m::bar_text(frac, bar_w), Style::default().fg(sc)));
            }
            let at = Rect::new(r.x, r.y + y as u16, r.width, 1);
            f.render_widget(Paragraph::new(Line::from(spans)), at);
            self.hit(at, Hit::Item(i, k));
        }
    }

    /// The stats as the title shows them, settling from the last refresh's.
    fn trades_stats(&self, i: usize, t: &Tape) -> String {
        let fmt = &self.dash.panels[i].fmt;
        let now = (t.buy_share(), t.per_sec(), t.vwap());
        let (Some(s), Some(Data::Tape(old))) = (self.since(i, self.tick()), self.before2(i)) else {
            return t.stats(now.0, now.1, now.2, fmt);
        };
        let step = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) => Some(m::settle(a, b, s)),
            (_, b) => b,
        };
        t.stats(step(old.buy_share(), now.0), step(old.per_sec(), now.1), step(old.vwap(), now.2), fmt)
    }

    /// The title's stats: "buy 61% · 20/s · vwap 62,871.2".
    pub(super) fn trades_mark(&self, i: usize, t: &Tape) -> Option<(String, Color)> {
        let s = self.trades_stats(i, t);
        (!s.is_empty()).then(|| (s, self.palette.muted))
    }

    /// "▲ 62,874.5 ×0.512 · buy 61% · 20/s", dropping words to fit.
    pub(super) fn trades_line(&self, i: usize, t: &Tape, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let Some(p) = t.prints.first() else {
            return vec![Span::styled("no prints", self.st(pal.muted))];
        };
        let fmt = &self.dash.panels[i].fmt;
        let (glyph, sc) = self.side(p);
        let head = vec![
            Span::styled(format!("{glyph} "), self.st(sc)),
            Span::styled(t.price(p.price, fmt), self.st(pal.text).add_modifier(Modifier::BOLD)),
        ];
        let size = Span::styled(format!(" ×{}", t.size(p.size)), self.st(pal.text));
        let muted = |s: String| Span::styled(s, self.st(pal.muted));
        let stats: Vec<String> = self.trades_stats(i, t).split(" · ").map(str::to_string).collect();
        let mut forms = vec![];
        for keep in (0..=stats.len()).rev() {
            let mut f = head.clone();
            f.push(size.clone());
            if keep > 0 {
                f.push(muted(format!(" · {}", stats[..keep].join(" · "))));
            }
            forms.push(f);
        }
        forms.push(head);
        ladder(forms, w)
    }

    /// Toasts for new prints at least `alert`: "BUY 12.5 @ 62,874.5".
    pub(super) fn trades_news(&self, i: usize, t: &Tape) -> Vec<String> {
        let Some(alert) = t.alert else { return vec![] };
        let fmt = &self.dash.panels[i].fmt;
        self.unseen_prints(i, t)
            .into_iter()
            .filter(|p| p.size >= alert)
            .map(|p| format!("{} {} @ {}", p.word(), t.size(p.size), t.price(p.price, fmt)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::kit::*;
    use crate::dash::mapping::NumFmt;

    const TRADES: &str = "kind = \"trades\"\nitems = \"trades\"\nlarge = 5\nalert = 10";

    /// A print `k` tenths of a second before NOW.
    fn print(k: i64, buy: bool, size: f64) -> Value {
        json!({"ts": NOW * 1000 - 100 * k, "side": if buy { "buy" } else { "sell" }, "price": format!("{:.1}", 62870.0 + k as f64 / 2.0), "qty": size})
    }

    fn tape(ps: Vec<Value>) -> Value {
        json!({"trades": ps})
    }

    fn ten(from: i64) -> Vec<Value> {
        (from..from + 10).map(|k| print(k, k % 3 != 0, 0.25 + (k % 4) as f64 / 4.0)).collect()
    }

    #[test]
    fn tiny_prices_and_sizes_never_print_as_zero() {
        let mut d = board(TRADES);
        d.hold_still();
        feed(&mut d, 0, tape(vec![json!({"ts": NOW, "side": "buy", "price": "0.00001234", "qty": "0.00000023"})]));
        let s = shot(&d, 0, 80, 14);
        assert!(s.contains("0.00000023 @ 0.00001234"), "{s}");
        let Ok(crate::dash::model::PanelData::Motion2(t)) = &d.panels[0].data else { panic!() };
        let cap = t.caption(0, &NumFmt::default()).unwrap_or_default();
        assert!(cap.contains("BUY 0.00000023 @ 0.00001234"), "{cap}");
        // Past what fits in decimals, a value still reads as itself.
        feed(&mut d, 100, tape(vec![json!({"ts": NOW, "side": "sell", "price": 3e-15, "qty": 1})]));
        let s = shot(&d, 140, 80, 14);
        assert!(s.contains("3e-15") || s.contains("3.0e-15"), "{s}");
    }

    #[test]
    fn a_sell_keeps_the_buy_share_short_of_the_whole() {
        let mut d = board(TRADES);
        d.hold_still();
        feed(&mut d, 0, tape(vec![print(1, true, 999.0), print(2, false, 1.0)]));
        let s = shot(&d, 0, 100, 14);
        assert!(s.contains("buy 99%") && !s.contains("buy 100%"), "{s}");
        let Ok(crate::dash::model::PanelData::Motion2(t)) = &d.panels[0].data else { panic!() };
        let j = t.json(&NumFmt::default());
        assert_eq!(j["buy_share"], json!(0.999), "{j}");
        assert!(j["text"].as_str().unwrap().contains("buy 99%"), "{j}");
    }

    #[test]
    fn vwap_holds_prices_and_sizes_near_the_largest_number() {
        let mut d = board(TRADES);
        d.hold_still();
        feed(&mut d, 0, tape(vec![json!({"ts": NOW, "side": "buy", "price": 1e200, "qty": 1e200}), json!({"ts": NOW - 1, "side": "sell", "price": 2e200, "qty": 1e200})]));
        let Ok(crate::dash::model::PanelData::Motion2(t)) = &d.panels[0].data else { panic!() };
        let j = t.json(&NumFmt::default());
        assert_eq!(j["vwap"], json!(1.5e200), "{j}");
        let s = shot(&d, 0, 80, 14);
        assert!(!s.contains('∞') && s.contains("vwap 1.5e200"), "{s}");
    }

    #[test]
    fn shares_and_vwap_hold_at_the_extremes_of_size_and_price() {
        let mut d = board(TRADES);
        d.hold_still();
        let tr = |t: i64, side: &str, price: f64, qty: f64| json!({"ts": NOW - t, "side": side, "price": price, "qty": qty});
        let read = |d: &crate::dash::ui::Dash| {
            let Ok(crate::dash::model::PanelData::Motion2(t)) = &d.panels[0].data else { panic!("{:?}", d.panels[0].data) };
            t.json(&NumFmt::default())
        };
        // Equal sides at the largest sizes: half each.
        feed(&mut d, 0, tape(vec![tr(0, "buy", 1.0, 1e308), tr(1, "sell", 1.0, 1e308)]));
        let j = read(&d);
        assert_eq!(j["buy_share"], json!(0.5), "{j}");
        assert!(j["text"].as_str().unwrap().contains("buy 50%"), "{j}");
        // A sell too small to move the ratio still keeps it short of 100%.
        feed(&mut d, 100, tape(vec![tr(0, "buy", 1.0, 1e18), tr(1, "sell", 1.0, 1.0)]));
        let j = read(&d);
        assert!(j["text"].as_str().unwrap().contains("buy 99%"), "{j}");
        assert!(shot(&d, 100, 80, 14).contains("buy 99%"), "{}", shot(&d, 100, 80, 14));
        // Unit sizes at the largest price: the mean is that price.
        feed(&mut d, 200, tape(vec![tr(0, "buy", 1e308, 1.0), tr(1, "sell", 1e308, 1.0)]));
        assert_eq!(read(&d)["vwap"], json!(1e308));
    }

    #[test]
    fn a_late_large_print_toasts_even_below_a_known_one() {
        let at = |t: i64, side: &str, qty: f64| json!({"ts": t, "side": side, "price": "105", "qty": qty});
        let mut d = board(TRADES);
        feed(&mut d, 0, tape(vec![at(1_700_000_002, "buy", 1.0), at(1_700_000_000, "buy", 1.0)]));
        feed(&mut d, 100, tape(vec![at(1_700_000_002, "buy", 1.0), at(1_700_000_001, "sell", 25.0), at(1_700_000_000, "buy", 1.0)]));
        assert!(shot(&d, 140, 80, 14).contains("SELL 25"), "the tape draws it");
        assert!(d.toasts.iter().any(|t| t.text.contains("SELL 25")), "and it toasts: {:?}", d.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
        // A print already seen does not toast again, even twice over.
        let n = d.toasts.len();
        feed(&mut d, 200, tape(vec![at(1_700_000_002, "buy", 1.0), at(1_700_000_001, "sell", 25.0), at(1_700_000_000, "buy", 1.0)]));
        assert_eq!(d.toasts.len(), n);
    }

    #[test]
    fn a_print_with_a_new_id_toasts_though_its_fields_repeat() {
        let sell = |id: &str| json!({"id": id, "ts": 1_700_000_001, "side": "sell", "price": "105", "qty": 25.0});
        let mut d = board(TRADES);
        feed(&mut d, 0, tape(vec![sell("t1")]));
        let n = d.toasts.len();
        feed(&mut d, 100, tape(vec![sell("t2")]));
        assert_eq!(d.toasts.len(), n + 1, "{:?}", d.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
        // The same id again is the same print.
        feed(&mut d, 200, tape(vec![sell("t2")]));
        assert_eq!(d.toasts.len(), n + 1);
    }

    #[test]
    fn prints_draw_newest_on_top_with_sides_bars_and_stars_at_three_sizes() {
        let mut d = board(TRADES);
        d.hold_still();
        let mut ps = ten(1);
        ps.insert(0, print(0, true, 6.0));
        feed(&mut d, 0, tape(ps));
        let big = shot(&d, 0, 60, 20);
        let y0 = row_of(&big, "62,870.0");
        assert!(y0 < row_of(&big, "62,870.5"), "newest on top:\n{big}");
        let first = big.lines().nth(y0 as usize).unwrap();
        assert!(first.contains("▲ BUY") && first.contains("6.00 @ 62,870.0 ★") && first.contains('█'), "{first}");
        assert!(big.contains("▼ SELL"), "{big}");
        assert!(big.contains("buy ") && big.contains("/s") && big.contains("vwap "), "the title's stats:\n{big}");
        let small = shot(&d, 0, 30, 6);
        let inside = |s: &str| s.lines().filter(|l| l.starts_with('│')).collect::<Vec<_>>().join("\n");
        assert!(inside(&small).contains("62,870.0") && !inside(&small).contains(':'), "narrow: the time goes first:\n{small}");
        let huge = shot(&d, 0, 160, 40);
        assert!(huge.contains(".000  ▲ BUY"), "the time to the millisecond:\n{huge}");
    }

    #[test]
    fn new_prints_come_in_at_the_top_one_a_frame_then_rest() {
        let mut d = board(TRADES);
        feed(&mut d, 0, tape(ten(3)));
        let rest = shot(&d, 50, 60, 16);
        let was = row_of(&rest, "62,871.5");
        let mut ps = ten(3);
        ps.insert(0, print(2, true, 7.0));
        ps.insert(0, print(1, false, 0.5));
        feed(&mut d, 100, tape(ps));
        let ys: Vec<u16> = (100..104).map(|f| row_of(&shot(&d, f, 60, 16), "62,871.5")).collect();
        assert_eq!(ys, [was + 1, was + 2, was + 2, was + 2], "one row a frame, then two lower");
        let bold_at = |f: u64| bold(&draw(&d, f, 60, 16), was).contains("62,871.0");
        assert!(bold_at(100) && !bold_at(104), "a large print is bold as it lands, then not");
        assert!(shot(&d, 140, 60, 16).contains("7.00 @ 62,871.0 ★"), "it keeps its star");
    }

    #[test]
    fn the_entrance_cascades_and_reduced_motion_draws_every_row() {
        let mut d = board(TRADES);
        feed(&mut d, 0, tape(ten(0)));
        let rows = |f: u64| shot(&d, f, 60, 16).lines().filter(|l| l.starts_with('│') && l.contains(" @ ")).count();
        let counts: Vec<usize> = (0..6).map(rows).collect();
        assert!(counts.windows(2).take(4).all(|w| w[0] <= w[1]) && counts[0] < counts[4], "{counts:?}");
        assert_eq!(counts[4], 10, "at rest on the fifth frame");
        let mut still = board(TRADES);
        still.hold_still();
        feed(&mut still, 0, tape(ten(0)));
        assert_eq!(shot(&still, 0, 60, 16).lines().filter(|l| l.starts_with('│') && l.contains(" @ ")).count(), 10);
    }

    #[test]
    fn the_title_stats_settle_and_a_big_print_toasts() {
        let mut d = board(TRADES);
        feed(&mut d, 0, tape((0..4).map(|k| print(k, false, 1.0)).collect()));
        let mut ps: Vec<Value> = (0..4).map(|k| print(k, false, 1.0)).collect();
        ps.insert(0, print(-1, true, 12.0));
        feed(&mut d, 100, tape(ps));
        let share = |f: u64| {
            let s = shot(&d, f, 60, 12);
            let at = s.find("buy ").unwrap() + 4;
            s[at..].split('%').next().unwrap().parse::<u32>().unwrap()
        };
        let steps: Vec<u32> = (100..104).map(share).collect();
        assert!(steps.windows(2).all(|w| w[0] <= w[1]) && steps[0] < 75 && steps[3] == 75, "{steps:?}");
        assert!(d.toasts.iter().any(|t| t.text.contains("BUY 12.0 @ 62,869.5")), "{:?}", d.toasts);
    }

    #[test]
    fn odd_prints_say_so_and_the_one_line_form_drops_words() {
        let mut d = board(TRADES);
        d.hold_still();
        for (k, v) in [
            json!(null),
            json!({"trades": "text"}),
            json!({"trades": [{"price": 1, "size": "lots"}]}),
            json!({"trades": [[1796499998.5, 62870.0, 1.5, "sell"], {"price": 2, "size": 0, "time": "soon"}]}),
        ]
        .into_iter()
        .enumerate()
        {
            feed(&mut d, k as u64, v);
            for (w, h) in [(30, 6), (60, 20), (160, 40), (12, 3)] {
                assert_eq!(shot(&d, k as u64, w, h).lines().count(), h as usize);
            }
            if k == 2 {
                assert!(shot(&d, 2, 60, 20).contains("row 1: size lots is not a number"), "{}", shot(&d, 2, 60, 20));
            }
        }
        assert!(!shot(&d, 3, 60, 20).contains("-0%"), "no negative zero");
        assert!(shot(&d, 3, 60, 20).contains("soon"), "a time it cannot read shows as written");
        feed(&mut d, 9, tape(ten(0)));
        let Ok(crate::dash::model::PanelData::Motion2(crate::dash::motion2::Data::Tape(t))) = &d.panels[0].data else {
            panic!()
        };
        let line = |w: usize| d.trades_line(0, t, w).iter().map(|s| s.content.to_string()).collect::<String>();
        assert!(line(80).starts_with("▼ 62,870.0 ×0.25 · buy "), "{}", line(80));
        assert!(line(80).contains("vwap") && !line(34).contains("vwap") && line(12) == "▼ 62,870.0", "{}", line(34));
    }
}
