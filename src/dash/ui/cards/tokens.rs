//! The token meter: a context window as one bar of input, output, reasoning
//! and cache-read tokens, each in its own fill as well as its colour, with
//! the share used and the cost under it. A row per agent, fullest first.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use super::super::motion::State;
use super::super::motion::enter::grown;
use super::super::{Dash, Hit};
use super::{cells as width, first_fit};
use crate::dash::cards::{Card, PARTS, SHORT, Tokens, money};
use crate::dash::collab::amount;
use crate::motion as m;

/// The parts' fills, so the bar reads without colour.
pub const FILLS: [&str; 4] = ["█", "▓", "▒", "░"];

/// Cells per part in a bar `w` wide: the used share of `scale`, split by
/// largest remainder, and a part above nothing keeps at least one cell.
pub fn split(parts: [f64; 4], scale: f64, w: usize) -> [usize; 4] {
    let used: f64 = parts.iter().sum();
    if !(scale > 0.0) || !(used > 0.0) || w == 0 {
        return [0; 4];
    }
    let total = (((used / scale).min(1.0) * w as f64).round() as usize).clamp(1, w);
    let exact: Vec<f64> = parts.iter().map(|p| p / used * total as f64).collect();
    let mut out = [0usize; 4];
    for k in 0..4 {
        out[k] = exact[k].floor() as usize;
    }
    let mut order: Vec<usize> = (0..4).filter(|&k| parts[k] > 0.0).collect();
    order.sort_by(|&a, &b| (exact[b] - exact[b].floor()).total_cmp(&(exact[a] - exact[a].floor())));
    let mut left = total - out.iter().sum::<usize>();
    for k in order {
        if left == 0 {
            break;
        }
        out[k] += 1;
        left -= 1;
    }
    for k in 0..4 {
        if parts[k] > 0.0 && out[k] == 0 {
            let big = (0..4).max_by_key(|&j| out[j]).unwrap_or(0);
            if out[big] > 1 {
                out[big] -= 1;
                out[k] = 1;
            }
        }
    }
    out
}

impl Dash {
    fn tokens(&self, i: usize) -> &[Tokens] {
        match &self.panels[i].data {
            Ok(crate::dash::model::PanelData::Card(Card::Tokens(t))) => t,
            _ => &[],
        }
    }

    /// The context with this label (or the only one) before the last change.
    fn tokens_before(&self, i: usize, t: &Tokens) -> Option<&Tokens> {
        match &self.panels[i].before {
            Some(crate::dash::model::PanelData::Card(Card::Tokens(b))) => {
                b.iter().find(|b| b.label == t.label).or(if b.len() == 1 { b.first() } else { None })
            }
            _ => None,
        }
    }

    /// One row per context, two with a cost line, and a legend to close.
    pub(super) fn tokens_height(&self, i: usize) -> u16 {
        let t = self.tokens(i);
        let per = 1 + u16::from(t.iter().any(|t| t.cost.is_some()));
        2 + (t.len().max(1) as u16) * per + 1
    }

    fn part_color(&self, k: usize) -> Color {
        self.palette.series[k % self.palette.series.len()]
    }

    /// The bar, `w` wide: parts in order, input first, then the empty track.
    fn token_bar(&self, i: usize, t: &Tokens, scale: f64, w: usize, reversed: bool) -> Vec<Span<'static>> {
        let tick = self.tick();
        // An update settles each part in eighths from what it was.
        let parts = match (self.updating(i, tick), self.tokens_before(i, t)) {
            (Some(fr), Some(b)) => std::array::from_fn(|k| m::settle(b.parts[k], t.parts[k], fr)),
            _ => t.parts,
        };
        let mut n = split(parts, scale, w);
        // The first data fills left to right, input first.
        if let Some(u) = self.entrance(i) {
            let mut room = (n.iter().sum::<usize>() as f64 * grown(Some(u))).ceil() as usize;
            for c in n.iter_mut() {
                let take = (*c).min(room);
                room -= take;
                *c = take;
            }
        }
        let mut out: Vec<Span<'static>> = (0..4)
            .filter(|&k| n[k] > 0)
            .map(|k| {
                let st = if reversed { Style::default().add_modifier(Modifier::REVERSED) } else { self.st(self.part_color(k)) };
                Span::styled(FILLS[k].repeat(n[k]), st)
            })
            .collect();
        let rest = w - n.iter().sum::<usize>();
        out.push(Span::styled("·".repeat(rest), self.st(self.palette.line)));
        out
    }

    /// "62% used high", in the warn or bad role past 80% and 100%, pulsing
    /// reversed twice when it just crossed.
    fn token_share(&self, i: usize, t: &Tokens, color: Color) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let tone = match t.level() {
            2 => pal.bad,
            1 => pal.warn,
            _ => color,
        };
        let was = self.tokens_before(i, t).map_or(0, Tokens::level);
        let pulse = self.crossing(i, t.level(), was, self.tick());
        let mut out = vec![Span::styled(t.share(), self.st(tone).add_modifier(Modifier::BOLD | pulse))];
        if !t.word().is_empty() {
            out.push(Span::styled(format!(" {}", t.word()), self.st(tone).add_modifier(pulse)));
        }
        out
    }

    /// "$0.42 · in $0.12 · out $0.27 · reasoning $0.03" in `w` cells: whole
    /// parts drop from the end. The total goes bold from its first changed
    /// digit after an update.
    fn token_costs(&self, i: usize, t: &Tokens, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let Some(total) = t.cost else { return vec![] };
        let was = self.tokens_before(i, t).and_then(|b| b.cost).map(money);
        let mut out = self.flash(i, was.as_deref(), &money(total), self.st(pal.text).add_modifier(Modifier::BOLD));
        let mut used = width(&money(total));
        for k in 0..4 {
            if let Some(c) = t.costs[k] {
                let part = format!(" · {} {}", SHORT[k], money(c));
                if used + width(&part) > w {
                    break;
                }
                used += width(&part);
                out.push(Span::styled(part, self.st(pal.muted)));
            }
        }
        out
    }

    /// The fills named, the first form that fits: "█ in 80k  ▓ out 41k …",
    /// "█ input  ▓ output …", "█ in  ▓ out …".
    fn token_legends(&self, t: Option<&Tokens>, w: usize) -> Vec<Span<'static>> {
        let mut forms = vec![];
        if t.is_some() {
            forms.push(self.token_legend(t, &SHORT));
        }
        forms.extend([self.token_legend(None, &PARTS), self.token_legend(None, &SHORT)]);
        first_fit(forms, w)
    }

    /// "█ in 80k  ▓ out 41k  ▒ reasoning 3.0k  ░ cache 12k": the fills named.
    fn token_legend(&self, t: Option<&Tokens>, names: &[&str; 4]) -> Vec<Span<'static>> {
        let mut out = vec![];
        for k in 0..4 {
            let n = t.map(|t| t.parts[k]);
            if n == Some(0.0) {
                continue;
            }
            if !out.is_empty() {
                out.push(Span::raw("  "));
            }
            out.push(Span::styled(FILLS[k], self.st(self.part_color(k))));
            let words = match n {
                Some(n) => format!(" {} {}", names[k], amount(n, "")),
                None => format!(" {}", names[k]),
            };
            out.push(Span::styled(words, self.st(self.palette.muted)));
        }
        out
    }

    pub(super) fn draw_tokens(&self, f: &mut Frame, i: usize, r: Rect, ts: &[Tokens], color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let buf = f.buffer_mut();
        let (w, h) = (r.width as usize, r.height as usize);
        if ts.is_empty() {
            buf.set_stringn(r.x, r.y, "no token counts", w, self.st(pal.muted));
            return;
        }
        let ps = &self.panels[i];
        let labelled = ts.iter().any(|t| t.label.is_some()) || ts.len() > 1;
        let name_w = if labelled { ts.iter().map(|t| width(t.label.as_deref().unwrap_or("—"))).max().unwrap_or(0).min(16) + 1 } else { 0 };
        let costs = ts.iter().any(|t| t.cost.is_some());
        // Rows: a bar line per context, a cost line under each when there is
        // room, and the legend last.
        let per = if costs && h >= ts.len() * 2 + usize::from(labelled) { 2 } else { 1 };
        let legend = h > ts.len() * per && (labelled || per == 2 || h >= 3);
        let single = !labelled && ts.len() == 1;
        let view = ((h - usize::from(legend && !single)) / per).max(1);
        self.visible.borrow_mut()[i] = view;
        let offset = ps.offset.min(ts.len().saturating_sub(view));
        // Without a window, bars share the largest context's scale.
        let top = ts.iter().map(Tokens::used).fold(0.0, f64::max);
        // Columns every row shares: the bar, the share and the amounts line
        // up; the amounts go before the bar gets short.
        let span_w = |v: &[Span]| v.iter().map(Span::width).sum::<usize>();
        let share_w = ts.iter().map(|t| span_w(&self.token_share(i, t, color))).max().unwrap_or(0);
        let amounts_w = ts.iter().map(|t| width(&t.amounts())).max().unwrap_or(0);
        let room = w.saturating_sub(name_w + 2 + share_w);
        let show_amounts = room >= 10 + 2 + amounts_w;
        let bar_w = room.saturating_sub(if show_amounts { 2 + amounts_w } else { 0 }).min(48);
        let mut y = r.y;
        for (k, t) in ts.iter().enumerate().skip(offset).take(view) {
            if y >= r.bottom() {
                break;
            }
            let selected = self.picked(i) && ps.selected == k && labelled;
            let mut spans: Vec<Span<'static>> = vec![];
            if labelled {
                // Padded by cells, so a wide letter keeps the columns straight.
                let name = super::super::charts::trunc(t.label.as_deref().unwrap_or("—"), name_w - 1);
                let name = format!("{name}{}", " ".repeat(name_w - width(&name)));
                let st = self.st(pal.text).add_modifier(Modifier::BOLD);
                let st = if selected { st.add_modifier(Modifier::REVERSED) } else if hovered == Some(k) { st.add_modifier(Modifier::UNDERLINED) } else { st };
                spans.push(Span::styled(name, st));
            }
            let share = self.token_share(i, t, color);
            let pad = share_w - span_w(&share);
            if bar_w >= 4 {
                // A window of 0 that holds anything is full: the bar too.
                let scale = match t.max {
                    Some(m) if m > 0.0 => m,
                    Some(_) => t.used(),
                    None => top,
                };
                spans.extend(self.token_bar(i, t, scale, bar_w, false));
                spans.push(Span::raw("  "));
            }
            spans.extend(share);
            if show_amounts {
                // Right-aligned in their column, just after the shares.
                let amounts = t.amounts();
                let lead = pad + 2 + amounts_w - width(&amounts);
                spans.push(Span::styled(format!("{}{amounts}", " ".repeat(lead)), self.st(pal.muted)));
            }
            buf.set_line(r.x, y, &Line::from(spans), r.width);
            self.hit(Rect::new(r.x, y, r.width, per as u16), Hit::Item(i, k));
            y += 1;
            if per == 2 && y < r.bottom() {
                let mut line = vec![Span::raw(" ".repeat(name_w))];
                line.extend(self.token_costs(i, t, w - name_w));
                buf.set_line(r.x, y, &Line::from(line), r.width);
                y += 1;
            }
            // One context: its parts named under its bar, then the cost.
            if single && legend && y < r.bottom() {
                buf.set_line(r.x, y, &Line::from(self.token_legends(Some(t), w)), r.width);
                y += 1;
                if per == 1 && costs && y < r.bottom() {
                    buf.set_line(r.x, y, &Line::from(self.token_costs(i, t, w)), r.width);
                }
            }
        }
        if legend && !single {
            let more = ts.len().saturating_sub(offset + view);
            let lead = if more > 0 { format!("+{more} more  ") } else { String::new() };
            let mut leg = self.token_legends(None, w.saturating_sub(width(&lead)));
            leg.insert(0, Span::styled(lead, self.st(pal.muted)));
            buf.set_line(r.x, r.bottom() - 1, &Line::from(leg), r.width);
        }
    }

    /// One line, richest first: "124k/200k 62% used high · $0.42 · in $0.12".
    pub(super) fn tokens_line(&self, i: usize, ts: &[Tokens], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let color = self.panel_color(i);
        match ts {
            [] => vec![Span::styled("no token counts", self.st(pal.muted))],
            [t] if t.label.is_none() => {
                let share = self.token_share(i, t, color);
                let amounts = Span::styled(format!("{} ", t.amounts()), self.st(pal.text));
                let cost: Vec<Span<'static>> = t.cost.map_or(vec![], |c| vec![Span::styled(format!(" · {}", money(c)), self.st(pal.text))]);
                let costs: Vec<Span<'static>> = self.token_costs(i, t, usize::MAX).into_iter().skip(1).collect();
                let pct = Span::styled(t.pct(), share[0].style);
                let cat = |parts: Vec<Vec<Span<'static>>>| parts.concat();
                first_fit(
                    vec![
                        cat(vec![vec![amounts.clone()], share.clone(), cost.clone(), costs]),
                        cat(vec![vec![amounts.clone()], share.clone(), cost.clone()]),
                        cat(vec![vec![amounts], vec![pct.clone()], cost.clone()]),
                        cat(vec![vec![pct.clone()], cost]),
                        vec![pct],
                    ],
                    w,
                )
            }
            many => {
                let mut out: Vec<Span<'static>> = vec![];
                for (k, t) in many.iter().enumerate() {
                    // "opus 85% high": the share and its word, without "used".
                    let share = self.token_share(i, t, color);
                    let pct = t.pct();
                    let mut item = vec![
                        Span::styled(format!("{} ", t.label.as_deref().unwrap_or("—")), self.st(pal.text)),
                        Span::styled(pct, share[0].style),
                    ];
                    item.extend(share.into_iter().skip(1));
                    let used: usize = out.iter().map(Span::width).sum();
                    let more = format!(" · +{}", many.len() - k);
                    let add: usize = item.iter().map(Span::width).sum::<usize>() + if k > 0 { 3 } else { 0 };
                    if k > 0 && used + add + if k + 1 < many.len() { more.len() } else { 0 } > w {
                        out.push(Span::styled(more, self.st(pal.muted)));
                        break;
                    }
                    if k > 0 {
                        out.push(Span::styled(" · ", self.st(pal.line)));
                    }
                    out.extend(item);
                }
                out
            }
        }
    }

    /// A toast for each context that crossed 80% or 100% with the last fetch.
    pub(super) fn tokens_toasts(&mut self, i: usize) {
        let title = self.dash.panels[i].title.clone();
        let news: Vec<(State, String)> = self
            .tokens(i)
            .iter()
            .filter_map(|t| {
                let was = self.tokens_before(i, t)?.level();
                (t.level() > was).then(|| {
                    let who = t.label.as_ref().map_or(String::new(), |l| format!("{l} "));
                    let st = if t.level() == 2 { State::Error } else { State::Blocked };
                    (st, format!("{title}: {who}{} {}", t.share(), t.word()))
                })
            })
            .collect();
        for (st, text) in news.into_iter().take(3) {
            self.toast(st, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, board, feed, fed, panel, style_at, styled};
    use super::*;
    use crate::dash::cards::Card;
    use crate::dash::model::PanelData;
    use serde_json::{Value, json};

    const ONE: &str = "[[panel]]\ntitle = \"Context\"\nsource = \"s\"\nkind = \"token_meter\"\nitems = \"ctx\"\n";
    const MANY: &str = "[[panel]]\ntitle = \"Agents\"\nsource = \"s\"\nkind = \"token_meter\"\nmax = 200000\n";

    fn ctx(input: f64, output: f64) -> Value {
        json!({"ctx": {"input_tokens": input, "output_tokens": output, "reasoning_tokens": 3000, "cache_read_input_tokens": 12000,
            "context_window": 200000, "costs": {"input": 0.12, "output": 0.27, "reasoning": 0.03, "cache_read": 0.001}}})
    }

    fn agents() -> Value {
        json!({"agents": [
            {"name": "small", "input": 20000, "output": 1000},
            {"name": "全角エージェント", "input": 150000, "output": 20000, "cost_usd": 0.5},
            {"name": "mid", "input": 60000, "output": 40000, "cost": 0.004},
        ]})
    }

    fn tokens(d: &crate::dash::ui::Dash) -> Vec<Tokens> {
        match &d.panels[0].data {
            Ok(PanelData::Card(Card::Tokens(t))) => t.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// Review finding 12: past the window, a window of 0, "n/a", a cost
    /// under a cent and counts too large to add.
    #[test]
    fn a_token_meter_says_over_and_zero_limits_and_keeps_its_numbers_honest() {
        let d = fed(ONE, json!({"ctx": {"input_tokens": 120, "context_window": 100}}), 100);
        d.hold_still();
        let t = &tokens(&d)[0];
        assert_eq!((t.share(), t.word(), t.level()), ("120% used".to_string(), "over limit", 2));
        let j = d.panels[0].data.as_ref().unwrap().json(&Default::default());
        assert_eq!((j["share"].clone(), j["over"].clone()), (json!(1.2), json!(true)));
        let p = panel(&d, 60, 8);
        assert!(p.contains("120% used over limit") && !p.contains("100%"), "{p}");
        let mut d = fed(ONE, json!({"ctx": {"input_tokens": 5, "context_window": 0}}), 100);
        d.touch();
        d.hold_still();
        let p = panel(&d, 60, 8);
        assert!(p.contains("█  over a 0 limit  5/0") && p.contains("(over a 0 limit)"), "the bar is full:\n{p}");
        assert_eq!(tokens(&d)[0].level(), 2);
        let err = |v: Value| match fed(ONE, v, 100).panels[0].data.clone() {
            Err(e) => e,
            Ok(d) => panic!("{d:?}"),
        };
        assert!(err(json!({"ctx": {"input_tokens": "n/a", "output_tokens": 50}})).contains("input is not a number"));
        assert!(err(json!({"ctx": {"input_tokens": 1e308, "output_tokens": 1e308}})).contains("add up past"));
        assert!(err(json!({"ctx": {"input_tokens": 10, "costs": {"input": 1e308, "output": 1e308}}})).contains("costs add up past"));
        let d = fed(ONE, json!({"ctx": {"input_tokens": 10, "costs": {"input": 0.00000004}}}), 100);
        d.hold_still();
        assert_eq!(tokens(&d)[0].cost, Some(0.00000004));
        let p = panel(&d, 60, 8);
        assert!(p.contains("<$0.01") && !p.contains("$0.00"), "{p}");
    }

    #[test]
    fn a_token_meter_reads_common_key_names_and_adds_the_cost() {
        let d = fed(ONE, ctx(80000.0, 41000.0), 100);
        let t = &tokens(&d)[0];
        assert_eq!(t.parts, [80000.0, 41000.0, 3000.0, 12000.0]);
        assert_eq!(t.max, Some(200000.0));
        assert!((t.cost.unwrap() - 0.421).abs() < 1e-9, "the parts' costs added");
        assert_eq!(t.share(), "68% used");
        let j = d.panels[0].data.as_ref().unwrap().json(&Default::default());
        assert_eq!(j["used"], 136000.0);
        assert_eq!(j["parts"]["cache_read"], 12000.0);
        assert_eq!(j["cost"], 0.421);
        // Rows per agent, the fullest first, against the panel's max.
        let d = fed(MANY, agents(), 100);
        let names: Vec<String> = tokens(&d).iter().map(|t| t.label.clone().unwrap()).collect();
        assert_eq!(names, ["全角エージェント", "mid", "small"]);
        assert_eq!(tokens(&d)[0].word(), "high");
        // Odd data: a negative count is the panel's error; no counts, no rows.
        let bad = fed(ONE, json!({"ctx": {"input": -5}}), 100);
        assert!(bad.panels[0].data.as_ref().unwrap_err().contains("not negative"));
        let none = fed(ONE, json!({"ctx": {"note": "nothing"}}), 100);
        none.hold_still();
        assert!(panel(&none, 40, 5).contains("no token counts"));
        assert_eq!(money(0.004), "<$0.01");
        assert_eq!(money(0.0), "$0.00");
    }

    #[test]
    fn a_token_meter_draws_its_bar_share_costs_and_legend_at_every_size() {
        let d = fed(ONE, ctx(80000.0, 41000.0), 100);
        d.hold_still();
        let s = panel(&d, 70, 6);
        assert!(s.contains("68% used") && s.contains("136k/200k"), "{s}");
        assert!(s.contains("$0.42 · in $0.12 · out $0.27 · reasoning $0.03 · cache <$0.01"), "{s}");
        assert!(s.contains("█ in 80k  ▓ out 41k  ▒ reasoning 3.0k  ░ cache 12k"), "{s}");
        assert!(s.contains('█') && s.contains('▓') && s.contains('▒') && s.contains('░') && s.contains('·'), "{s}");
        for (w, h) in [(30, 6), (60, 20), (160, 40), (40, 12), (20, 3)] {
            panel(&d, w, h);
            board(&d, w, h);
        }
        assert_eq!(d.compact_line(0, 90).to_string(), "136k/200k 68% used · $0.42 · in $0.12 · out $0.27 · reasoning $0.03 · cache <$0.01");
        assert_eq!(d.compact_line(0, 30).to_string(), "136k/200k 68% used · $0.42");
        assert_eq!(d.compact_line(0, 12).to_string(), "68% · $0.42");
        // Agents: names, aligned bars, the word at 80%, wide letters kept whole.
        let d = fed(MANY, agents(), 100);
        d.hold_still();
        let s = panel(&d, 60, 9);
        // (A print gives a wide letter's second cell as a space.)
        assert!(s.contains("85% used high") && s.contains("全 角 エ"), "{s}");
        let bars: Vec<usize> = s.lines().filter(|l| l.contains("% used")).map(|l| l[..l.find("% used").unwrap()].chars().count()).collect();
        assert!(bars.windows(2).all(|w| w[0] == w[1]), "shares line up:\n{s}");
        assert_eq!(d.compact_line(0, 60).to_string(), "全角エージェント 85% high · mid 50% · small 10%");
    }

    #[test]
    fn a_token_meter_fills_input_first_settles_and_pulses_past_eighty() {
        let mut d = fed(ONE, ctx(80000.0, 41000.0), 100);
        let fill = |d: &crate::dash::ui::Dash| panel(d, 60, 6).lines().nth(1).unwrap().chars().filter(|c| "█▓▒░".contains(*c)).count();
        let seen: Vec<usize> = (100..106).map(|f| { at(&d, f); fill(&d) }).collect();
        assert!(seen.windows(2).all(|w| w[0] <= w[1]) && seen[0] < seen[5], "fills one way: {seen:?}");
        at(&d, 100);
        let first = panel(&d, 60, 6);
        let bar = first.lines().nth(1).unwrap();
        assert!(bar.contains('█') && !bar.contains('░'), "input first, cache last:\n{first}");
        // Reduced motion: the rest frame at once.
        let still = fed(ONE, ctx(80000.0, 41000.0), 100);
        still.hold_still();
        at(&d, 106);
        assert_eq!(panel(&still, 60, 6), panel(&d, 60, 6));
        // An update past 80%: the bar settles in steps, the share pulses
        // reversed, then holds bold beside its word, and a toast says so.
        at(&d, 200);
        feed(&mut d, ctx(130000.0, 30000.0));
        let steps: Vec<usize> = (200..204).map(|f| { at(&d, f); fill(&d) }).collect();
        assert!(steps.windows(2).all(|w| w[0] <= w[1]) && steps[0] < steps[3], "settles in steps: {steps:?}");
        at(&d, 201);
        let t = styled(&d, 60, 6);
        assert!(style_at(&t, "88% used").unwrap().add_modifier.contains(ratatui::style::Modifier::REVERSED));
        at(&d, 220);
        let t = styled(&d, 60, 6);
        let st = style_at(&t, "88% used").unwrap();
        assert!(st.add_modifier.contains(ratatui::style::Modifier::BOLD) && !st.add_modifier.contains(ratatui::style::Modifier::REVERSED));
        assert_eq!(st.fg, Some(d.palette.warn));
        assert!(panel(&d, 60, 6).contains("88% used high"));
        assert!(d.toasts.iter().any(|t| t.text == "Context: 88% used high"), "{:?}", d.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
    }

    #[test]
    fn a_bar_splits_by_part_and_keeps_every_part_seen() {
        assert_eq!(split([80.0, 40.0, 0.0, 0.0], 200.0, 20), [8, 4, 0, 0]);
        // A part above nothing keeps a cell, taken from the largest.
        assert_eq!(split([1000.0, 1.0, 0.0, 0.0], 1001.0, 10), [9, 1, 0, 0]);
        // Over the window: the bar is full, never wider.
        assert_eq!(split([300.0, 0.0, 0.0, 0.0], 200.0, 10).iter().sum::<usize>(), 10);
        assert_eq!(split([0.0; 4], 200.0, 10), [0; 4]);
        assert_eq!(split([5.0, 0.0, 0.0, 0.0], 0.0, 10), [0; 4], "no scale, no bar");
        assert_eq!(split([1.0, 0.0, 0.0, 0.0], 1e9, 10), [1, 0, 0, 0], "a little shows as one cell");
    }
}
