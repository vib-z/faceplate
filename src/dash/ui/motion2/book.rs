//! Order book: asks over bids with the spread between them. Each level shows
//! its price, size and running total, and a depth bar that grows from the
//! right edge toward the numbers: asks in the bad role with `▓`, bids in the
//! good role with `█`, so the sides read apart without colour.
//!
//! Motion: the spread row draws first, then levels cascade out from it (asks
//! up, bids down) with their bars growing; a changed size goes bold from its
//! first changed digit for 300 ms (none when over a quarter change); bars
//! settle on new totals in eighths; a spread that crosses `warn` or `bad`
//! (in basis points) pulses twice, then holds bold beside its word.

use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::Paragraph,
};

use super::super::charts::{put, width};
use super::super::{Dash, Hit};
use super::ladder;
use crate::dash::motion2::{Book, Data, Level, Side};
use crate::dash::ui::motion::moves;
use crate::motion as m;

/// A level's depth bar, `cells` wide, growing from the right edge in half
/// cells: the fill glyph for whole cells and `▐` for a half.
fn depth_bar(frac: f64, cells: usize, fill: &str) -> String {
    let halves = (m::clamp01(frac) * cells as f64 * 2.0).round() as usize;
    let (whole, half) = (halves / 2, halves % 2);
    let pad = cells.saturating_sub(whole + half);
    format!(
        "{}{}{}",
        " ".repeat(pad),
        if half == 1 { "▐" } else { "" },
        fill.repeat(whole)
    )
}

/// A row of one side: a level shown now (its distance from the spread), or
/// one that left with the last change and is fading out.
enum Entry<'a> {
    Live(usize, &'a Level),
    Gone(&'a Level),
}

impl Entry<'_> {
    fn level(&self) -> &Level {
        match self {
            Entry::Live(_, l) | Entry::Gone(l) => l,
        }
    }
}

/// The levels of `was` that `now` no longer has.
fn left<'a>(now: &[Level], was: &'a [Level]) -> Vec<&'a Level> {
    was.iter().filter(|l| !now.iter().any(|x| x.price == l.price)).collect()
}

/// The `n` rows of one side nearest the spread from live level `from` out,
/// with the levels that left among them.
fn entries<'a>(side: Side, now: &'a [Level], from: usize, n: usize, gone: &[&'a Level]) -> Vec<Entry<'a>> {
    let away = |p: f64| if side == Side::Ask { p } else { -p };
    let mut v: Vec<Entry> = (from..now.len()).map(|d| Entry::Live(d, &now[d])).collect();
    let near = v.first().map_or(f64::MIN, |e| away(e.level().price));
    v.extend(gone.iter().filter(|l| from == 0 || away(l.price) >= near).map(|l| Entry::Gone(l)));
    v.sort_by(|a, c| away(a.level().price).total_cmp(&away(c.level().price)));
    v.truncate(n);
    v
}

impl Dash {
    pub(super) fn draw_book(&self, f: &mut Frame, i: usize, r: Rect, b: &Book, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        if b.len() == 0 {
            f.render_widget(Paragraph::new("no levels").style(self.st(pal.muted)), r);
            return;
        }
        if r.height < 3 {
            let line = Line::from(self.book_line(i, b, r.width as usize));
            f.render_widget(Paragraph::new(line), r);
            return;
        }
        let tick = self.tick();
        let (sel, hov) = self.picks(i, hovered);
        let header = r.height >= 7;
        let rows = r.height as usize - 1 - usize::from(header);
        // What each level was before the change; the levels that left keep
        // their row while they fade, so the rows come from old and new.
        let old: Option<&Book> = match self.before2(i) {
            Some(Data::Book(o)) => Some(o),
            _ => None,
        };
        let s = self.since(i, tick).filter(|_| old.is_some());
        let fading = moves::fade(s);
        let (gone_asks, gone_bids) = match (old, fading) {
            (Some(o), Some(_)) => (left(&b.asks, &o.asks), left(&b.bids, &o.bids)),
            _ => (vec![], vec![]),
        };
        // Rows per side: half each, and a side with fewer levels lends the rest.
        let (asks, bids) = (b.asks.len(), b.bids.len());
        let (ua, ub) = (asks + gone_asks.len(), bids + gone_bids.len());
        let na0 = (rows / 2).min(ua);
        let nb = (rows - na0).min(ub);
        let na = (rows - nb).min(ua);
        // The window on each side follows the selection out from the spread.
        let (mut a0, mut b0) = (0, 0);
        if let Some(k) = sel.filter(|&k| k < b.len()) {
            if k < asks && asks - 1 - k >= na {
                a0 = asks - k - na;
            } else if k >= asks && k - asks >= nb {
                b0 = k - asks + 1 - nb;
            }
        }

        let ask_rows = entries(Side::Ask, &b.asks, a0, na, &gone_asks);
        let bid_rows = entries(Side::Bid, &b.bids, b0, nb, &gone_bids);
        let was = |side: Side, l: &Level| -> Option<&Level> {
            let o = old?;
            let list = if side == Side::Ask { &o.asks } else { &o.bids };
            list.iter().find(|x| x.price == l.price)
        };
        let live = || {
            ask_rows
                .iter()
                .map(|e| (Side::Ask, e))
                .chain(bid_rows.iter().map(|e| (Side::Bid, e)))
        };
        let changed = live()
            .filter(|(side, e)| {
                matches!(e, Entry::Live(..)) && was(*side, e.level()).is_none_or(|w| w.size != e.level().size)
            })
            .count();
        let calm = changed * 4 > ask_rows.len() + bid_rows.len();
        let entrance = self.entry(i);
        let deepest = na.max(nb).max(1) as u64;

        // Columns: price, size, total, then the bar out to the right edge.
        let texts: Vec<(String, String, String)> = live()
            .map(|(_, e)| {
                (
                    b.price(e.level().price, fmt),
                    b.size(e.level().size),
                    b.size(e.level().total),
                )
            })
            .collect();
        let col = |pick: fn(&(String, String, String)) -> &String, head: &str| {
            texts
                .iter()
                .map(|t| width(pick(t)))
                .max()
                .unwrap_or(0)
                .max(if header { width(head) } else { 0 })
        };
        let (pw, sw, mut tw) = (col(|t| &t.0, "price"), col(|t| &t.1, "size"), col(|t| &t.2, "total"));
        let w = r.width;
        let used = |tw: u16| pw + 2 + sw + if tw > 0 { 2 + tw } else { 0 };
        if used(tw) + 4 > w {
            tw = 0;
        }
        let bar_x = r.x + used(tw) + 2;
        let bar_w = r.right().saturating_sub(bar_x) as usize;
        let bars = bar_w >= 2;
        // The bars' scale is the live book's: a fading row never moves it.
        let top_total = live()
            .filter(|(_, e)| matches!(e, Entry::Live(..)))
            .map(|(_, e)| e.level().total)
            .fold(0.0, f64::max)
            .max(f64::MIN_POSITIVE);

        let buf = f.buffer_mut();
        let mut y = r.y;
        if header {
            let muted = self.st(pal.muted);
            put(buf, r.x + pw.saturating_sub(5), y, "price", 5, muted);
            put(buf, r.x + pw + 2 + sw.saturating_sub(4), y, "size", 4, muted);
            if tw > 0 {
                put(buf, r.x + pw + 2 + sw + 2 + tw.saturating_sub(5), y, "total", 5, muted);
            }
            if bars && bar_w >= 5 {
                put(buf, r.right() - 5, y, "depth", 5, muted);
            }
            y += 1;
        }
        // Levels sit against the spread, the spare rows split above and below.
        let pad = rows - ask_rows.len() - bid_rows.len();
        y += (pad / 2) as u16;
        let spread_y = y + ask_rows.len() as u16;
        let placed = ask_rows
            .iter()
            .rev()
            .enumerate()
            .map(|(k, e)| (Side::Ask, e, spread_y - 1 - (ask_rows.len() - 1 - k) as u16))
            .chain(
                bid_rows
                    .iter()
                    .enumerate()
                    .map(|(k, e)| (Side::Bid, e, spread_y + 1 + k as u16)),
            );
        for (side, e, ly) in placed {
            let role = if side == Side::Ask { pal.bad } else { pal.good };
            let fill = if side == Side::Ask { "▓" } else { "█" };
            let l = e.level();
            let price = b.price(l.price, fmt);
            let (size, total) = (b.size(l.size), b.size(l.total));
            let Entry::Live(d, _) = *e else {
                // A level that left: muted, its bar dimming through ▓ ▒ ░.
                let gone = self.st(pal.muted).add_modifier(Modifier::DIM);
                put(buf, r.x + pw.saturating_sub(width(&price)), ly, &price, pw, gone);
                put(buf, r.x + pw + 2 + sw.saturating_sub(width(&size)), ly, &size, sw, gone);
                if bars {
                    let bar = depth_bar(l.total / top_total, bar_w, fading.unwrap_or("░"));
                    put(
                        buf,
                        bar_x,
                        ly,
                        &bar,
                        bar_w as u16,
                        self.st(role).add_modifier(Modifier::DIM),
                    );
                }
                continue;
            };
            // The entrance: a level appears a frame after the one nearer the spread.
            // The spread row alone on frame 0, then the levels out from it.
            let delay = 1 + d as u64 * 3 / deepest;
            if entrance.is_some_and(|e| e < delay) {
                continue;
            }
            let idx = if side == Side::Ask { asks - 1 - d } else { asks + d };
            let mut ps = self.st(role);
            if d == 0 {
                ps = ps.add_modifier(Modifier::BOLD);
            }
            if sel == Some(idx) {
                ps = ps.add_modifier(Modifier::REVERSED);
            }
            if hov == Some(idx) {
                ps = ps.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
            }
            put(buf, r.x + pw - width(&price), ly, &price, pw, ps);
            let prior = was(side, l);
            let old_size = prior.filter(|_| !calm).map(|p| b.size(p.size));
            let mut x = r.x + pw + 2 + sw - width(&size);
            for sp in self.flash(i, old_size.as_deref(), &size, self.st(pal.text)) {
                let n = width(&sp.content);
                put(buf, x, ly, &sp.content, n, sp.style);
                x += n;
            }
            if tw > 0 {
                put(
                    buf,
                    r.x + pw + 2 + sw + 2 + tw - width(&total),
                    ly,
                    &total,
                    tw,
                    self.st(pal.muted),
                );
            }
            if bars {
                // Bars settle on a new total, grow in on entrance and for a new level.
                let mut v = match (s, prior) {
                    (Some(s), Some(p)) if s < m::SETTLE => m::settle(p.total, l.total, s),
                    (Some(s), None) if s < m::SETTLE => m::settle(0.0, l.total, s),
                    _ => l.total,
                };
                if let Some(e) = entrance {
                    v *= moves::along(Some(e - delay), 2);
                }
                let bar = depth_bar(v / top_total, bar_w, fill);
                put(buf, bar_x, ly, &bar, bar_w as u16, self.st(role));
            }
            self.hit(Rect::new(r.x, ly, w, 1), Hit::Item(i, idx));
        }
        if fading.is_some() {
            self.moving();
        }
        // The spread row, between the best ask and the best bid.
        let now_bp = b.bp().map(f64::abs);
        let was_bp = old.and_then(Book::bp).map(f64::abs);
        let tone = now_bp.and_then(|v| self.tone(i, v));
        let mut text = b.spread_text(fmt).unwrap_or_else(|| "one side only".into());
        let (color, modifier) = match (tone, b.spread()) {
            (_, Some(sp)) if sp < 0.0 => (pal.bad, Modifier::BOLD),
            (Some((c, word)), _) => {
                text = format!("{text} · {word}");
                (c, self.alarm(i, now_bp, was_bp, tick))
            }
            _ => (pal.muted, Modifier::empty()),
        };
        let label = format!(" {text} ");
        let lw = width(&label).min(w);
        let side_w = (w - lw) / 2;
        put(
            buf,
            r.x,
            spread_y,
            &"─".repeat(side_w as usize),
            side_w,
            self.st(pal.line),
        );
        put(
            buf,
            r.x + side_w,
            spread_y,
            &label,
            lw,
            self.st(color).add_modifier(modifier),
        );
        let rest = w - side_w - lw;
        put(
            buf,
            r.x + side_w + lw,
            spread_y,
            &"─".repeat(rest as usize),
            rest,
            self.st(pal.line),
        );
    }

    /// Two rows: the best bid and ask, then the spread.
    pub(super) fn book_rows(&self, i: usize, b: &Book, w: usize) -> Vec<Vec<Span<'static>>> {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let spread = b.spread_text(fmt).unwrap_or_else(|| "one side only".into());
        let parts: Vec<&str> = spread.split(" · ").collect();
        let low = ladder(
            (1..=parts.len())
                .rev()
                .map(|n| vec![Span::styled(parts[..n].join(" · "), self.st(pal.muted))])
                .collect(),
            w,
        );
        vec![self.book_prices(i, b, w), low]
    }

    /// The best bid and ask without the spread.
    fn book_prices(&self, i: usize, b: &Book, w: usize) -> Vec<Span<'static>> {
        ladder(self.book_forms(i, b, false), w)
    }

    /// "bid 62,874.0 × 1.200 │ ask 62,874.5 × 0.812 · spread 0.5 · 0.1 bp",
    /// shorter as the room narrows.
    pub(super) fn book_line(&self, i: usize, b: &Book, w: usize) -> Vec<Span<'static>> {
        ladder(self.book_forms(i, b, true), w)
    }

    /// Every form of the one line, longest first.
    fn book_forms(&self, i: usize, b: &Book, with_spread: bool) -> Vec<Vec<Span<'static>>> {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let side = |name: &'static str, l: Option<&Level>, sizes: bool, words: bool| -> Vec<Span<'static>> {
            let color = if name == "bid" { pal.good } else { pal.bad };
            let mut v = vec![];
            if words {
                v.push(Span::styled(format!("{name} "), self.st(pal.muted)));
            }
            match l {
                Some(l) => {
                    v.push(Span::styled(
                        b.price(l.price, fmt),
                        self.st(color).add_modifier(Modifier::BOLD),
                    ));
                    if sizes {
                        v.push(Span::styled(format!(" × {}", b.size(l.size)), self.st(pal.text)));
                    }
                }
                None => v.push(Span::styled("—", self.st(pal.muted))),
            }
            v
        };
        let spread = b.spread_text(fmt);
        let form = |sizes: bool, words: bool, spread_parts: usize| {
            let mut v = side("bid", b.bids.first(), sizes, words);
            v.push(Span::styled(" │ ", self.st(pal.line)));
            v.extend(side("ask", b.asks.first(), sizes, words));
            if let Some(sp) = spread.as_ref().filter(|_| spread_parts > 0) {
                let parts: Vec<&str> = sp.split(" · ").take(spread_parts).collect();
                v.push(Span::styled(format!(" · {}", parts.join(" · ")), self.st(pal.muted)));
            }
            v
        };
        if !with_spread {
            return vec![form(true, true, 0), form(false, true, 0), form(false, false, 0)];
        }
        vec![
            form(true, true, 2),
            form(true, true, 1),
            form(false, true, 1),
            form(false, true, 0),
            form(false, false, 0),
            // Too narrow for both prices: the spread alone.
            vec![Span::styled(
                spread
                    .as_deref()
                    .and_then(|t| t.split(" · ").next())
                    .unwrap_or("—")
                    .to_string(),
                self.st(pal.muted),
            )],
        ]
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::kit::*;

    const BOOK: &str = "kind = \"orderbook\"\nitems = \"book\"\nwarn = 5";

    #[test]
    fn a_huge_group_and_tiny_sizes_keep_their_values() {
        let mut d = board("kind = \"orderbook\"\nitems = \"book\"\ngroup = 1e20");
        feed(&mut d, 0, json!({"book": {"bids": [[0.1, 1]], "asks": [[0.2, 1]]}}));
        let b = book_of(&d);
        assert_eq!((b.bids[0].price, b.asks[0].price), (0.0, 1e20));
        let mut d = board(BOOK);
        feed(&mut d, 0, json!({"book": {"bids": [[100, 1e-13], [99, 2e-13]], "asks": [[101, 1]]}}));
        let b = book_of(&d);
        assert_eq!((b.bids[0].total, b.bids[1].total), (1e-13, 3e-13));
    }

    #[test]
    fn an_extreme_exponent_reads_without_a_panic() {
        let mut d = board(BOOK);
        feed(&mut d, 0, json!({"book": {"bids": [[100, "0e-9223372036854775808"], [99, 2]], "asks": [[101, 1]]}}));
        let b = book_of(&d);
        assert_eq!((b.bids.len(), b.bids[0].total), (1, 2.0));
        // The other end of the exponents reads too.
        feed(&mut d, 100, json!({"book": {"bids": [[100, 1], [99, "2e-9223372036854775807"]], "asks": [[101, "1.5E-7"]]}}));
        assert_eq!(book_of(&d).asks[0].size, 1.5e-7);
    }

    #[test]
    fn an_outer_level_that_leaves_fades_where_it_stood() {
        let mut d = board(BOOK);
        let book = |asks: Vec<[&str; 2]>| json!({"book": {"asks": asks, "bids": [["100", "1"], ["99", "1"]]}});
        feed(&mut d, 0, book(vec![["101", "1"], ["102", "1"]]));
        shot(&d, 40, 80, 14);
        feed(&mut d, 100, book(vec![["101", "1"]]));
        let first = shot(&d, 100, 80, 14);
        let (y102, y101, y100) = (row_of(&first, "102"), row_of(&first, "101"), row_of(&first, "100"));
        assert!(y102 < y101 && y101 < y100, "102 fades above 101:\n{first}");
        assert!(first.contains("▓"), "{first}");
        // The spread is the live one, and the fading row has gone at rest.
        assert!(first.contains("spread 1"), "{first}");
        let rest = shot(&d, 110, 80, 14);
        assert!(!rest.contains("102"), "{rest}");
    }

    fn feed_of(sizes: [&str; 3]) -> serde_json::Value {
        json!({"book": {
            "asks": [["100.5", sizes[0]], ["101.0", "2.000"], ["102.0", "1.000"]],
            "bids": [["100.0", sizes[1]], ["99.5", sizes[2]], ["99.0", "0.500"]],
        }})
    }

    #[test]
    fn the_book_draws_asks_over_bids_at_three_sizes() {
        let mut d = board(BOOK);
        d.hold_still();
        feed(&mut d, 0, feed_of(["1.200", "0.800", "3.000"]));
        let big = shot(&d, 0, 60, 14);
        let rows: Vec<&str> = big.lines().collect();
        let (ask, spread, bid) = (row_of(&big, "100.5"), row_of(&big, "spread 0.5"), row_of(&big, "100.0"));
        assert!(
            row_of(&big, "102.0") < ask && ask < spread && spread < bid && bid < row_of(&big, "99.0"),
            "{big}"
        );
        assert!(
            rows[ask as usize].contains("1.200  1.200") && rows[bid as usize].contains("0.800  0.800"),
            "{big}"
        );
        assert!(
            rows[row_of(&big, "99.0") as usize].contains("4.300"),
            "bids run their totals out: {big}"
        );
        assert!(
            big.contains("spread 0.5 · 49.9 bp · warn"),
            "a spread past warn says so: {big}"
        );
        assert!(
            big.contains("▓") && big.contains("█"),
            "asks and bids keep their textures: {big}"
        );
        for (w, h) in [(60, 20), (160, 40)] {
            let s = shot(&d, 0, w, h);
            assert!(s.contains("spread 0.5") && s.contains("102.0") && s.contains("99.0") && s.contains("4.300"), "{w}x{h}:\n{s}");
        }
        let mid = shot(&d, 0, 30, 6);
        assert!(
            mid.contains("bid 100.0") && mid.contains("ask 100.5"),
            "a short box is one line:\n{mid}"
        );
        let tiny = shot(&d, 0, 20, 3);
        assert!(
            tiny.contains("spread 0.5") && !tiny.contains("100…"),
            "a number is never cut:\n{tiny}"
        );
    }

    #[test]
    fn the_entrance_cascades_out_from_the_spread_and_rests() {
        let mut d = board(BOOK);
        feed(&mut d, 0, feed_of(["1.200", "0.800", "3.000"]));
        let first = shot(&d, 0, 60, 14);
        assert!(first.contains("spread 0.5"), "the spread row draws first:\n{first}");
        let inside = |s: &str, k: &str| s.lines().any(|l| l.starts_with('│') && l.contains(k));
        assert!(
            !inside(&first, "102.0") && !inside(&first, "100.5"),
            "no level yet:\n{first}"
        );
        let early = shot(&d, 2, 60, 14);
        assert!(
            inside(&early, "100.5") && !inside(&early, "102.0"),
            "the best level before the far one:\n{early}"
        );
        let rest = shot(&d, 30, 60, 14);
        let mut still = board(BOOK);
        still.hold_still();
        feed(&mut still, 0, feed_of(["1.200", "0.800", "3.000"]));
        assert_eq!(rest, shot(&still, 0, 60, 14), "the entrance ends on the still frame");
    }

    #[test]
    fn a_changed_size_flashes_and_bars_settle_in_steps() {
        let mut d = board(BOOK);
        feed(&mut d, 0, feed_of(["1.200", "0.800", "3.000"]));
        feed(&mut d, 100, feed_of(["1.200", "0.900", "3.000"]));
        let b = draw(&d, 100, 60, 14);
        let s = text(&b);
        let y = row_of(&s, "100.0 ");
        assert!(
            bold(&b, y).contains("900"),
            "the size goes bold from its first changed digit: {:?}",
            bold(&b, y)
        );
        assert!(
            !bold(&b, y).contains("0.9"),
            "digits before the change stay plain: {:?}",
            bold(&b, y)
        );
        let later = draw(&d, 104, 60, 14);
        assert!(!bold(&later, y).contains("900"), "300 ms later it is plain");
        // The deeper bid's bar grows with its total over a few frames.
        let bar = |f: u64| {
            shot(&d, f, 60, 14)
                .lines()
                .nth(row_of(&s, "99.0") as usize)
                .unwrap()
                .matches('█')
                .count()
        };
        assert!(
            bar(100) <= bar(101) && bar(101) <= bar(103),
            "{} {} {}",
            bar(100),
            bar(101),
            bar(103)
        );
        // Most levels changing at once: none flash.
        feed(&mut d, 200, feed_of(["2.000", "2.000", "2.000"]));
        let calm = draw(&d, 200, 60, 14);
        assert!(!bold(&calm, y).contains("2.000"), "{}", text(&calm));
    }

    #[test]
    fn a_removed_level_fades_in_its_row_then_closes() {
        let mut d = board(BOOK);
        feed(&mut d, 0, feed_of(["1.200", "0.800", "3.000"]));
        let gone = json!({"book": {"asks": [["100.5", "1.200"], ["102.0", "1.000"]], "bids": [["100.0", "0.800"], ["99.5", "3.000"], ["99.0", "0.500"]]}});
        feed(&mut d, 100, gone);
        let rows = |f: u64| shot(&d, f, 60, 14);
        let row = |f: u64| rows(f).lines().find(|l| l.contains("101.0")).map(str::to_string);
        assert!(row(100).is_some_and(|l| l.contains('▓')), "{}", rows(100));
        assert!(row(101).is_some_and(|l| l.contains('▒')), "{}", rows(101));
        assert!(row(102).is_some_and(|l| l.contains('░')), "{}", rows(102));
        assert!(row(103).is_none(), "then the row closes:\n{}", rows(103));
    }

    fn book_of(d: &crate::dash::ui::Dash) -> crate::dash::motion2::Book {
        let Ok(crate::dash::model::PanelData::Motion2(crate::dash::motion2::Data::Book(b))) = &d.panels[0].data else { panic!("{:?}", d.panels[0].data) };
        b.clone()
    }

    #[test]
    fn distinct_prices_stay_distinct_and_groups_never_lock_the_spread() {
        let mut d = board(BOOK);
        feed(&mut d, 0, json!({"book": {"asks": [["1.0000000005", "1"]], "bids": [["1.0000000001", "2"], ["1.0000000002", "3"]]}}));
        let b = book_of(&d);
        assert_eq!(b.bids.iter().map(|l| (l.price, l.size)).collect::<Vec<_>>(), vec![(1.0000000002, 3.0), (1.0000000001, 2.0)]);
        // And they read apart: no two levels, nor the spread, print the same.
        d.hold_still();
        let s = shot(&d, 0, 80, 14);
        assert!(s.contains("1.0000000001") && s.contains("1.0000000002") && s.contains("spread 0.0000000003"), "{s}");
        let mut d = board(&format!("{BOOK}\ngroup = 0.5"));
        feed(&mut d, 0, json!({"book": {"asks": [["1.5000000001", "1"]], "bids": [["1.4999999999", "1"]]}}));
        let b = book_of(&d);
        assert_eq!((b.bids[0].price, b.asks[0].price), (1.0, 2.0), "bids group down, asks up");
        assert!(b.spread().is_some_and(|s| s > 0.0));
        // On a bucket's edge a price stays in its own bucket.
        feed(&mut d, 100, json!({"book": {"asks": [["1.5", "1"], ["0.3", "1"]], "bids": [["1.5", "1"], ["0.3", "1"]]}}));
        let b = book_of(&d);
        assert_eq!(b.asks.iter().map(|l| l.price).collect::<Vec<_>>(), vec![0.5, 1.5]);
        assert_eq!(b.bids.iter().map(|l| l.price).collect::<Vec<_>>(), vec![1.5, 0.0]);
    }

    #[test]
    fn running_depth_holds_sizes_near_the_largest_number() {
        let mut d = board(BOOK);
        d.hold_still();
        feed(&mut d, 0, json!({"book": {"asks": [["101", "1"]], "bids": [["100", 1e300], ["99", 1e300]]}}));
        let b = book_of(&d);
        assert_eq!(b.bids.iter().map(|l| l.total).collect::<Vec<_>>(), vec![1e300, 2e300]);
        let j = crate::dash::motion2::Data::Book(b).json(&Default::default());
        assert_eq!(j["bids"][1]["total"], json!(2e300), "{j}");
        assert!(!shot(&d, 0, 80, 14).contains('∞'));
    }

    #[test]
    fn odd_books_say_so() {
        let mut d = board(BOOK);
        d.hold_still();
        feed(&mut d, 0, json!({"book": {"asks": [], "bids": []}}));
        assert!(shot(&d, 0, 40, 8).contains("no levels"));
        feed(&mut d, 1, json!({"book": {"asks": [["1", "x"]]}}));
        assert!(shot(&d, 1, 60, 8).contains("asks row 1: size x is not a number"));
        feed(&mut d, 2, json!({"book": {"bids": [["10", "1"]]}}));
        let one = shot(&d, 2, 60, 8);
        assert!(one.contains("one side only") && one.contains("10"), "{one}");
    }
}
