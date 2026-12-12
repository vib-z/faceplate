//! Drawing for the charts2 kinds (`charts2_model`): column chart, diverging
//! bar, combo, waterfall, depth, sankey, radial, share area, radar, range
//! bar, bump, boxplot and icicle.
//!
//! The rules of the other charts hold: terminal colours through the palette,
//! every number in text, a hit per item, a compact form. Each kind also
//! moves (see `motion::grow`): it draws in once, settles in eighths on a
//! change, and rests still.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use super::charts::{axis, cells, fit_parts, put, trunc, width};

/// A line from `(x, y)` in at most `w` cells, drawn only when it starts on
/// the buffer: a line that would start off it is left out, not wrapped.
fn put_line(buf: &mut ratatui::buffer::Buffer, x: u16, y: u16, line: &Line, w: u16) {
    if w > 0 && buf.area.contains(ratatui::layout::Position { x, y }) {
        buf.set_line(x, y, line, w);
    }
}
use super::motion::grow::{self, Motion};
use super::{Dash, Hit};
use crate::dash::charts_model::{self as cm, Matrix};
use crate::dash::charts2_model::{self as c2, Data};
use crate::dash::mapping::{Format, NumFmt, fmt_num};
use crate::dash::model::{PanelData, Point};
use crate::dash::spec::Kind;
use crate::motion::EIGHTHS_V as VB;

mod boxplot;
mod bump;
mod icicle;
mod radar;
mod radial;
mod range_bar;
mod sankey;
mod share_area;

pub(super) use icicle::Zoom;

/// One texture per series, so columns read without colour.
const FILLS: [&str; 4] = ["█", "▓", "▒", "░"];
/// The top of a cell filled from above: half resolution, nearest.
fn hang(eighths: usize) -> &'static str {
    match eighths {
        0 => " ",
        1..=2 => "▔",
        3..=5 => "▀",
        _ => "█",
    }
}

/// Kinds whose rows the wheel scrolls.
pub fn scrolls(k: Kind) -> bool {
    matches!(k, Kind::DivergingBar | Kind::Waterfall | Kind::Sankey | Kind::Radial | Kind::Radar | Kind::RangeBar | Kind::Bump | Kind::Boxplot)
}

/// Marks for a combo's lines, so they read without colour.
const LINE_MARKS: [&str; 4] = ["●", "▲", "◆", "■"];

/// A value's place in the data shown before the change, by label and series.
fn prior(before: Option<&PanelData>, label: &str, series: &str) -> Option<f64> {
    let b = match before? {
        PanelData::Matrix(b) => b,
        PanelData::Charts2(Data::Combo(c)) => &c.m,
        PanelData::Charts2(Data::Bump(x)) => &x.m,
        PanelData::Series(pts) => return pts.iter().find(|p| p.label == label).map(|p| p.value),
        _ => return None,
    };
    let l = b.labels.iter().position(|x| x == label)?;
    let s = b.series.iter().position(|x| x == series)?;
    b.values[l][s]
}

/// Rows print adds under a chart for a list of `n`: none on screen, and at
/// most 20, the last then saying how many more.
fn print_rows(print: bool, n: usize) -> u16 {
    if print { n.min(20) as u16 } else { 0 }
}

/// Of `len` rows in `view`, how many a page shows and how many the last
/// row says it leaves out: a page cannot scroll, so a cut list says so.
fn print_cut(print: bool, len: usize, view: usize) -> (usize, usize) {
    match len.saturating_sub(view) {
        k if print && k > 0 && view > 1 => (view - 1, k + 1),
        _ => (view, 0),
    }
}

impl Dash {
    pub(super) fn charts2_height(&self, i: usize) -> u16 {
        let n = self.len(i) as u16;
        let extra = match &self.panels[i].data {
            Ok(PanelData::Charts2(Data::Sankey(s))) => print_rows(self.print, s.links.len()),
            Ok(PanelData::Charts2(Data::Bump(b))) => print_rows(self.print, b.m.series.len() + 1),
            _ => 0,
        };
        extra + match self.dash.panels[i].kind {
            Kind::ColumnChart => 14,
            Kind::DivergingBar => (n + 3).clamp(5, 16),
            Kind::Combo => 14,
            Kind::Waterfall => 14,
            Kind::Depth => 14,
            Kind::Sankey => 14,
            Kind::Radial => 12,
            Kind::ShareArea => 12,
            Kind::Radar => 16,
            Kind::Bump => 14,
            Kind::Boxplot => (n + 4).clamp(6, 16),
            Kind::Icicle => match &self.panels[i].data {
                Ok(PanelData::Charts2(Data::Icicle(t))) => (2 * t.depth() as u16 + 4).clamp(6, 16),
                _ => 10,
            },
            _ => (n + 3).clamp(6, 16),
        }
    }

    /// Every charts2 kind draws into a buffer of its own box, then only the
    /// box is copied in: a label or a mark that runs long is cut at the
    /// box's edge, never written over the border or a neighbour, and no hit
    /// reaches past it. Tests draw into a buffer as wide as the screen and
    /// fail on anything written outside the box, so a kind that runs past
    /// its room is caught rather than quietly cut.
    pub(super) fn draw_charts2(&self, f: &mut Frame, i: usize, r: Rect, d: &PanelData, hovered: Option<usize>) {
        let r = r.intersection(f.buffer_mut().area);
        let hits = self.hits.borrow().len();
        let links = super::markdown::link_mark();
        let room = if cfg!(test) { Rect::new(f.area().x, r.y.saturating_sub(1), f.area().width, r.height + 2).intersection(f.area()) } else { r };
        let mut own = ratatui::buffer::Buffer::empty(room);
        std::mem::swap(f.buffer_mut(), &mut own);
        self.draw_charts2_in(f, i, r, d, hovered);
        std::mem::swap(f.buffer_mut(), &mut own);
        let buf = f.buffer_mut();
        for y in r.top()..r.bottom() {
            for x in r.left()..r.right() {
                buf[(x, y)] = own[(x, y)].clone();
            }
        }
        super::markdown::copy_links(links, r, r.as_position());
        for h in &mut self.hits.borrow_mut()[hits..] {
            h.0 = h.0.intersection(r);
        }
        #[cfg(test)]
        {
            let blank = ratatui::buffer::Cell::EMPTY;
            let spilled: Vec<(u16, u16, String)> = (0..own.content.len())
                .map(|k| (own.pos_of(k), &own.content[k]))
                .filter(|((x, y), c)| !r.contains(ratatui::layout::Position { x: *x, y: *y }) && **c != blank)
                .map(|((x, y), c)| (x, y, c.symbol().to_string()))
                .collect();
            assert!(spilled.is_empty(), "{:?} drew outside its box {r:?}: {:?}", self.dash.panels[i].kind, spilled);
        }
    }

    fn draw_charts2_in(&self, f: &mut Frame, i: usize, r: Rect, d: &PanelData, hovered: Option<usize>) {
        if r.width < 4 || r.height == 0 {
            return;
        }
        if d.len() == 0 {
            return self.nothing(f, r);
        }
        let kind = self.dash.panels[i].kind;
        match d {
            PanelData::Matrix(m) if m.labels.is_empty() || m.series.is_empty() => self.nothing(f, r),
            PanelData::Matrix(m) if kind == Kind::ColumnChart => self.draw_columns(f, i, r, m, hovered),
            PanelData::Matrix(m) if kind == Kind::ShareArea => self.draw_share_area(f, i, r, m, hovered),
            PanelData::Matrix(m) if kind == Kind::Radar => self.draw_radar(f, i, r, m, hovered),
            PanelData::Series(pts) if kind == Kind::DivergingBar => self.draw_diverging(f, i, r, pts, hovered),
            PanelData::Charts2(Data::Combo(c)) => self.draw_combo(f, i, r, c, hovered),
            PanelData::Charts2(Data::Waterfall(w)) => self.draw_waterfall(f, i, r, w, hovered),
            PanelData::Charts2(Data::Depth(b)) => self.draw_depth(f, i, r, b, hovered),
            PanelData::Charts2(Data::Sankey(s)) => self.draw_sankey(f, i, r, s, hovered),
            PanelData::Charts2(Data::Rings(rings)) => self.draw_radial(f, i, r, rings, hovered),
            PanelData::Charts2(Data::Ranges(rows)) => self.draw_range_bars(f, i, r, rows, hovered),
            PanelData::Charts2(Data::Bump(b)) => self.draw_bump(f, i, r, b, hovered),
            PanelData::Charts2(Data::Boxes(b)) => self.draw_boxes(f, i, r, b, hovered),
            PanelData::Charts2(Data::Icicle(t)) => self.draw_icicle(f, i, r, t, hovered),
            _ => self.draw_captions(f, i, r, d, hovered),
        }
    }

    /// Every item's caption, a line each: the form a kind takes before it
    /// has a drawing, and the list form of the tight ones.
    fn draw_captions(&self, f: &mut Frame, i: usize, r: Rect, d: &PanelData, hovered: Option<usize>) {
        let (sel, hov) = self.picks(i, hovered);
        let n = d.len();
        let view = r.height as usize;
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(n.saturating_sub(view));
        for (row, k) in (offset..n).take(view).enumerate() {
            let y = r.y + row as u16;
            let text = self.data_caption(i, d, k).unwrap_or_default();
            put(f.buffer_mut(), r.x, y, &fit_parts(&text, r.width), r.width, self.label_style(k, sel, hov));
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
    }

    /// Too short for the drawing: the one-line form, then the summary's
    /// parts on the rows left, whole parts only.
    fn draw_short(&self, f: &mut Frame, i: usize, r: Rect, d: &PanelData, summary: &str) {
        let pal = &self.palette;
        let mut shown = String::new();
        if let Some(line) = self.charts2_line(i, d, r.width as usize) {
            shown = line.iter().map(|s| s.content.as_ref()).collect();
            put_line(f.buffer_mut(), r.x, r.y, &Line::from(line), r.width);
        }
        // The summary's parts the first line does not already say.
        let said = |p: &str| {
            let bare = p.split_once(' ').map_or(p, |(_, rest)| rest);
            shown.contains(p) || (p.starts_with("last ") || p.starts_with("start ") || p.starts_with("end ")) && shown.contains(bare)
        };
        let rest: Vec<&str> = summary.split(" · ").filter(|p| !said(p)).collect();
        let rows = super::charts::part_rows(&rest.join(" · "), r.width as usize, r.height.saturating_sub(1) as usize);
        for (k, row) in rows.iter().enumerate() {
            put(f.buffer_mut(), r.x, r.y + 1 + k as u16, row, r.width, self.st(pal.muted));
        }
        self.hit(r, Hit::Item(i, self.panels[i].selected.min(d.len().saturating_sub(1))));
    }

    /// The compact-form hook: the panel as one line. None for other kinds.
    pub(super) fn charts2_line(&self, i: usize, d: &PanelData, w: usize) -> Option<Vec<Span<'static>>> {
        let p = &self.dash.panels[i];
        if !p.kind.is_charts2() {
            return None;
        }
        let pal = &self.palette;
        let fmt = &p.fmt;
        let n = |v: f64| fmt_num(v, fmt);
        let strong = Style::default().fg(self.panel_color(i)).add_modifier(Modifier::BOLD);
        let (text, muted) = (self.st(pal.text), self.st(pal.muted));
        // The first form that fits, longest first, so words drop whole.
        let ladder = |forms: Vec<Vec<Span<'static>>>| {
            let last = forms.len().saturating_sub(1);
            forms
                .into_iter()
                .enumerate()
                .find(|(k, f)| *k == last || f.iter().map(Span::width).sum::<usize>() <= w)
                .map(|(_, f)| f)
                .unwrap_or_default()
        };
        if d.len() == 0 {
            return Some(vec![Span::styled("nothing to show", muted)]);
        }
        Some(match d {
            PanelData::Matrix(m) if p.kind == Kind::ColumnChart => {
                let shown = self.shown(i, m);
                let totals: Vec<f64> = (0..m.labels.len()).map(|l| m.total_of(l, &shown)).collect();
                let last = m.labels.len() - 1;
                let (hi, _) = extremes(&totals);
                let room = (w / 4).clamp(3, 12).min(totals.len());
                let spark = Span::styled(super::compact::spark(&totals, room), self.st(self.panel_color(i)));
                let now = vec![Span::styled(format!("{} ", m.labels[last]), text), Span::styled(n(totals[last]), strong)];
                let max = vec![Span::styled(format!(" · max {} ", m.labels[hi]), muted), Span::styled(n(totals[hi]), text)];
                ladder(vec![
                    [vec![spark.clone(), Span::raw(" ")], now.clone(), max.clone()].concat(),
                    [now.clone(), max].concat(),
                    now,
                ])
            }
            PanelData::Series(pts) if p.kind == Kind::DivergingBar => {
                let short = |x: &Point| {
                    format!("{} {} {}", updown(x.value).0, x.label, c2::signed(x.value, &one_decimal(fmt)))
                };
                let (up, down) = (pts.iter().filter(|x| x.value > 0.0).count(), pts.iter().filter(|x| x.value < 0.0).count());
                let best = pts.iter().max_by(|a, b| a.value.total_cmp(&b.value))?;
                let worst = pts.iter().min_by(|a, b| a.value.total_cmp(&b.value))?;
                let tone = |x: &Point| self.st(updown(x.value).1.pick(pal));
                let mut first = vec![Span::styled(short(best), tone(best))];
                let both = worst.value < 0.0 && !std::ptr::eq(best, worst);
                if both {
                    first.push(Span::styled(" · ", self.st(pal.line)));
                    first.push(Span::styled(short(worst), tone(worst)));
                }
                let count = Span::styled(format!(" · {up} up {down} down"), muted);
                ladder(vec![
                    [first.clone(), vec![count]].concat(),
                    first,
                    vec![Span::styled(short(best), tone(best))],
                ])
            }
            PanelData::Charts2(Data::Depth(b)) => {
                let plain = |v: f64| fmt_num(v, &NumFmt::default());
                let (bids, asks) = b.within();
                let mid = b.mid().map_or("—".into(), n);
                let core = vec![
                    Span::styled(format!("bid {} ", plain(bids)), self.st(pal.good)),
                    Span::styled("◀ ", muted),
                    Span::styled(mid, strong),
                    Span::styled(" ▶", muted),
                    Span::styled(format!(" {} ask", plain(asks)), self.st(pal.bad)),
                ];
                let spread = match b.spread() {
                    Some(s) if s < 0.0 => Span::styled(" · ✕ crossed", self.st(pal.bad)),
                    Some(s) => Span::styled(format!(" · spread {}", n(s)), muted),
                    None => Span::raw(""),
                };
                ladder(vec![[core.clone(), vec![spread]].concat(), core, vec![Span::styled(format!("mid {}", b.mid().map_or("—".into(), n)), strong)]])
            }
            PanelData::Charts2(Data::Waterfall(wf)) => {
                let (first, last) = (wf.steps.first()?, wf.steps.last()?);
                let start = if first.total { first.to } else { first.from };
                let ends = vec![Span::styled(format!("{} → ", n(start)), text), Span::styled(n(last.to), strong)];
                let steps: Vec<&c2::Step> = wf.steps.iter().filter(|s| !s.total).collect();
                let rise = steps.iter().filter(|s| s.delta() > 0.0).max_by(|a, b| a.delta().total_cmp(&b.delta()));
                let fall = steps.iter().filter(|s| s.delta() < 0.0).min_by(|a, b| a.delta().total_cmp(&b.delta()));
                let mut movers = ends.clone();
                for s in [rise, fall].into_iter().flatten() {
                    movers.push(Span::styled(" · ", self.st(pal.line)));
                    movers.push(Span::styled(format!("{} {}", c2::signed(s.delta(), fmt), s.label), self.st(updown(s.delta()).1.pick(pal))));
                }
                let net = [ends.clone(), vec![Span::styled(format!(" · net {}", c2::signed(last.to - start, fmt)), muted)]].concat();
                let mut forms = vec![movers, net, ends];
                if let Some((k, sum, stated)) = wf.mismatch {
                    let (a, b) = c2::apart(sum, stated, fmt);
                    let warn = Span::styled(format!(" · ✕ steps sum {a} not {b}"), self.st(pal.bad));
                    let _ = k;
                    forms = forms.into_iter().map(|f| [f, vec![warn.clone()]].concat()).collect();
                }
                ladder(forms)
            }
            PanelData::Matrix(m) if p.kind == Kind::Radar => self.radar_line(i, m, w),
            PanelData::Charts2(Data::Ranges(rows)) => self.range_bar_line(i, rows, w),
            PanelData::Charts2(Data::Bump(b)) => self.bump_line(b, w),
            PanelData::Charts2(Data::Boxes(b)) => self.box_line(i, b, w),
            PanelData::Charts2(Data::Icicle(t)) => self.icicle_line(i, t, w),
            PanelData::Matrix(m) if p.kind == Kind::ShareArea => {
                let first = self.share_legend(i, m, false, true).into_iter().take(4).collect();
                ladder(vec![self.share_legend(i, m, false, true), self.share_legend(i, m, false, false), first])
            }
            PanelData::Charts2(Data::Rings(rings)) => {
                let colour = |k: usize| if rings.len() == 1 { self.panel_color(i) } else { pal.series(k) };
                let full = |x: &c2::Ring| if x.max > 0.0 && x.value >= x.max { " ✓" } else { "" };
                let mut long = vec![];
                let mut short = vec![];
                for (k, x) in rings.iter().enumerate() {
                    if k > 0 {
                        long.push(Span::styled(" · ", self.st(pal.line)));
                        short.push(Span::styled(" · ", self.st(pal.line)));
                    }
                    long.push(Span::styled(format!("{} ", x.label), text));
                    long.push(Span::styled(format!("{} / {} {}{}", n(x.value), n(x.max), x.pct(), full(x)), self.st(colour(k))));
                    short.push(Span::styled(format!("{} ", x.label), text));
                    short.push(Span::styled(format!("{}{}", x.pct(), full(x)), self.st(colour(k))));
                }
                let x = &rings[0];
                let name = if x.label.is_empty() { String::new() } else { format!("{} ", x.label) };
                let pips = vec![
                    Span::styled(name.clone(), text),
                    Span::styled(radial::pips(x.frac(), 10), self.st(colour(0))),
                    Span::styled(format!(" {}{}", x.pct(), full(x)), strong),
                ];
                let last = vec![Span::styled(format!("{name}{}{}", x.pct(), full(x)), strong)];
                ladder(if rings.len() == 1 {
                    vec![[pips.clone(), vec![Span::styled(format!(" · {} / {}", n(x.value), n(x.max)), muted)]].concat(), pips, last]
                } else {
                    vec![long, short, last]
                })
            }
            PanelData::Charts2(Data::Sankey(s)) => {
                let head = vec![Span::styled(n(s.inflow()), strong), Span::styled(" in", text)];
                let stages = Span::styled(format!(" · {} stages", s.stages()), muted);
                let top = s.links.iter().max_by(|a, b| a.value.total_cmp(&b.value)).map(|l| {
                    let (a, b) = (&s.nodes[l.from], &s.nodes[l.to]);
                    Span::styled(format!(" · top {} → {} {}", a.name, b.name, cm::share_text(l.value, a.outflow)), text)
                });
                let mut full = [head.clone(), vec![stages.clone()]].concat();
                full.extend(top);
                ladder(vec![full, [head.clone(), vec![stages]].concat(), head])
            }
            PanelData::Charts2(Data::Combo(c)) => {
                let m = &c.m;
                let last = m.labels.len() - 1;
                let mut full = vec![];
                let mut bare = vec![];
                for s in 0..m.series.len() {
                    if s > 0 {
                        full.push(Span::styled(" · ", self.st(pal.line)));
                        bare.push(Span::styled(" · ", self.st(pal.line)));
                    }
                    let now = m.values[last][s].map_or("—".into(), |v| fmt_num(v, c.fmt(s)));
                    let head = [Span::styled(format!("{} ", m.series[s]), text), Span::styled(now, if s == 0 { strong } else { text })];
                    full.extend(head.clone());
                    bare.extend(head);
                    if let Some((glyph, role, words)) = combo_change(c, s) {
                        full.push(Span::styled(format!(" {glyph} {words}"), self.st(role.pick(pal))));
                    }
                }
                let first = vec![
                    Span::styled(format!("{} ", m.series[0]), text),
                    Span::styled(m.values[last][0].map_or("—".into(), |v| fmt_num(v, c.fmt(0))), strong),
                ];
                ladder(vec![full, bare, first])
            }
            _ => {
                let c = self.data_caption(i, d, 0).unwrap_or_default();
                vec![Span::styled(fit_parts(&c, w as u16), text)]
            }
        })
    }

    /// An item's caption where a charts2 kind says more than its data's own.
    pub(super) fn charts2_caption(&self, i: usize, d: &PanelData, item: usize) -> Option<String> {
        let p = &self.dash.panels[i];
        match d {
            PanelData::Series(pts) if p.kind == Kind::DivergingBar => {
                let x = pts.get(item)?;
                let rank = pts.iter().filter(|o| o.value > x.value).count() + 1;
                Some(format!("{} {} {} · {} of {} by change", x.label, updown(x.value).0, c2::signed(x.value, &p.fmt), ordinal(rank), pts.len()))
            }
            PanelData::Charts2(Data::Ranges(rows)) => {
                let x = rows.get(item)?;
                let n = |v: f64| fmt_num(v, &p.fmt);
                let mark = x.mark.map_or(String::new(), |m| format!(" · {} from {}", updown(x.value - m).0, n(m)));
                Some(format!("{} {} · range {}–{} · {}{mark}", x.label, n(x.value), n(x.low), n(x.high), x.place()))
            }
            PanelData::Matrix(m) if p.kind == Kind::Radar => {
                let label = m.labels.get(item)?;
                let parts: Vec<String> = self.shown(i, m).iter().map(|s| format!("{} {}", m.series[*s], m.values[item][*s].map_or("—".into(), |v| fmt_num(v, &p.fmt)))).collect();
                Some(format!("{label} · {}", parts.join(" · ")))
            }
            PanelData::Matrix(m) if p.kind == Kind::ShareArea => {
                let label = m.labels.get(item)?;
                let shown = self.shown(i, m);
                let total: f64 = shown.iter().filter_map(|s| m.values[item][*s]).sum();
                // Nothing at all: the values, and no shares of them.
                if total == 0.0 {
                    let parts: Vec<String> = shown.iter().map(|s| format!("{} {}", m.series[*s], m.values[item][*s].map_or("—".into(), |v| fmt_num(v, &p.fmt)))).collect();
                    return Some(format!("{label} · {} · a total of 0 has no shares", parts.join(" · ")));
                }
                let sh = share_area::shares(m, &shown, |l, s| m.values[l][s].unwrap_or(0.0));
                let parts: Vec<String> = shown.iter().map(|s| format!("{} {}", m.series[*s], share_area::pct(sh[item][*s]))).collect();
                let of = if total.is_finite() { fmt_num(total, &p.fmt) } else { "a total too large to add up".into() };
                Some(format!("{label} · {} · of {of}", parts.join(" · ")))
            }
            _ => None,
        }
    }

    /// Keys a charts2 kind answers, for help.
    pub(super) fn charts2_keys(&self, i: usize) -> Vec<(&'static str, &'static str)> {
        match self.dash.panels.get(i).map(|p| p.kind) {
            Some(Kind::ColumnChart) => vec![("← →", "walk the columns; the edge shows every series at the one picked")],
            Some(Kind::DivergingBar) => vec![("↑ ↓", "walk the rows; the edge gives the exact signed value")],
            Some(Kind::Combo) => vec![("← →", "walk the columns; the edge gives both series at the one picked")],
            Some(Kind::Waterfall) => vec![("← → / ↑ ↓", "walk the steps; the edge gives each one's change and running total")],
            Some(Kind::Depth) => vec![("← → / ↑ ↓", "walk the levels, bids then asks; the edge gives each one's price and depth")],
            Some(Kind::ShareArea) => vec![("← →", "walk the points; the edge gives every series' share there and the whole")],
            Some(Kind::Icicle) => vec![
                ("← →", "the tiles along a row"),
                ("↑ ↓", "up to the parent, down to the biggest part"),
                ("Enter", "zoom into the tile; Esc goes back up"),
            ],
            Some(Kind::Boxplot) => vec![("↑ ↓", "walk the groups; the edge gives each one's count, median, quartiles, whiskers and mean")],
            Some(Kind::Bump) => vec![("↑ ↓", "walk the items; the picked one draws in the accent and the rest go quiet")],
            Some(Kind::RangeBar) => vec![("↑ ↓", "walk the rows; the edge gives each one's range, where it sits and its move from the mark")],
            Some(Kind::Radar) => vec![("← → / ↑ ↓", "walk the axes, clockwise from the top; the edge gives every series there")],
            Some(Kind::Radial) => vec![("↑ ↓", "walk the rings, outer first; the edge gives each one's value, max and percent")],
            Some(Kind::Sankey) => vec![("↑ ↓", "walk the flows, then the nodes; the picked one draws in the accent")],
            _ => vec![],
        }
    }

    // -----------------------------------------------------------------------
    // Column chart
    // -----------------------------------------------------------------------

    fn draw_columns(&self, f: &mut Frame, i: usize, r: Rect, m: &Matrix, hovered: Option<usize>) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let fmt = &p.fmt;
        let stack = p.chart.c2.as_ref().is_some_and(|c| c.stack);
        let shown = self.shown(i, m);
        let n = m.labels.len();
        let summary = self.column_summary(i, m, &shown);
        if r.height < 7 || r.width < 12 {
            return self.draw_short(f, i, r, &PanelData::Matrix(m.clone()), &summary);
        }
        let lh = if m.series.len() > 1 && r.height >= 8 { self.legend(f, i, r, m, false, 1) } else { 0 };
        let sh = 1;
        let body = Rect::new(r.x, r.y + lh, r.width, r.height.saturating_sub(lh + sh));
        let motion = self.chart_motion(i);
        let before = match motion {
            Motion::Settle(b, _) => Some(b),
            _ => None,
        };
        // Values as drawn this frame: settling from where they were.
        let now = |l: usize, s: usize| -> f64 {
            let v = m.get(l, s);
            motion.settle(prior(before, &m.labels[l], &m.series[s]), v)
        };
        let k = if stack { 1 } else { shown.len().max(1) };
        let tops: Vec<(f64, f64)> = (0..n)
            .map(|l| {
                let vals = shown.iter().map(|s| m.get(l, *s));
                if stack {
                    (0.0, vals.map(|v| v.max(0.0)).sum())
                } else {
                    vals.fold((0.0f64, 0.0f64), |(a, b), v| (a.min(v), b.max(v)))
                }
            })
            .collect();
        let hi = cm::nice_ceil(tops.iter().map(|t| t.1).fold(0.0, f64::max));
        let lo = {
            let low = tops.iter().map(|t| t.0).fold(0.0, f64::min);
            if low < 0.0 { -cm::nice_ceil(-low) } else { 0.0 }
        };
        let ticks = if lo < 0.0 { [hi, 0.0, lo] } else { [hi, hi / 2.0, 0.0] };
        let labels: Vec<String> = ticks.iter().map(|t| axis(*t, fmt)).collect();
        let yw = labels.iter().map(|l| width(l)).max().unwrap_or(1);
        // Ticks too wide to leave a plot: the short form says it in words.
        if body.width < yw + 1 + 8 {
            return self.draw_short(f, i, r, &PanelData::Matrix(m.clone()), &summary);
        }
        // Plot rows, then a row of x labels.
        let g = Rect::new(body.x + yw + 1, body.y, body.width.saturating_sub(yw + 1), body.height - 1);
        let ph = usize::from(g.height);
        // Cells below zero: zero sits on a cell edge so both sides stay crisp.
        let below = if lo < 0.0 { ((-lo / (hi - lo)) * ph as f64).round().clamp(1.0, ph as f64 - 1.0) as usize } else { 0 };
        let above = ph - below;
        let (sel, hov) = self.picks(i, hovered);
        let Slots { cw, gap, gw, view, start, g } = slots(n, k as u16, g, sel);
        self.visible.borrow_mut()[i] = view;
        let buf = f.buffer_mut();
        for (t, l) in labels.iter().enumerate() {
            let y = match t {
                0 => g.y,
                1 if lo < 0.0 => g.y + above as u16,
                1 => g.y + g.height / 2,
                _ => g.bottom() - 1,
            };
            let y = if t == 1 && lo < 0.0 { y.saturating_sub(1).max(g.y) } else { y };
            put(buf, g.x - yw - 1, y, &format!("{l:>w$}", w = yw as usize), yw, self.st(pal.muted));
            put(buf, g.x - 1, y, "┤", 1, self.st(pal.line));
        }
        // The zero rule: the top edge of the first row under zero.
        if below > 0 {
            let y = g.y + above as u16;
            put(buf, g.x, y, &"▔".repeat(g.width as usize), g.width, self.st(pal.line));
        }
        let colors: Vec<Color> = shown.iter().map(|s| self.series_color(i, m, *s)).collect();
        let entering = motion.entering();
        // Changed values flash only when few changed at once.
        let changed = before.map_or(0, |_| {
            (0..n)
                .flat_map(|l| shown.iter().map(move |s| (l, *s)))
                .filter(|(l, s)| prior(before, &m.labels[*l], &m.series[*s]) != m.values[*l][*s])
                .count()
        });
        let few = grow::few_changed(changed, n * shown.len());
        let tone_last = known_total(m, n - 1, &shown).and_then(|t| self.tone(i, t));
        for (slot, l) in (start..start + view).enumerate() {
            let x0 = g.x + slot as u16 * gw;
            let grow_k = grow::wave(entering, slot, view);
            let buf = f.buffer_mut();
            let mut base = 0.0;
            for (j, s) in shown.iter().enumerate() {
                let v = now(l, *s) * grow_k;
                let (from, to) = if stack { (base, base + v.max(0.0)) } else { (0.0, v) };
                base = to;
                let x = x0 + if stack { 0 } else { j as u16 * cw };
                let fill = FILLS[if m.series.len() > 1 { j % FILLS.len() } else { 0 }];
                let style = self.st(colors[j]);
                if to > 0.0 {
                    let e0 = (from / hi * (above * 8) as f64).round() as usize;
                    let e1 = ((to / hi * (above * 8) as f64).round() as usize).max(usize::from(m.get(l, *s) > 0.0 && grow_k >= 1.0));
                    let bottom = g.y + above as u16 - 1;
                    for row in (e0 / 8)..e1.div_ceil(8).min(above) {
                        let top = (e1 - row * 8).min(8);
                        let glyph = if top >= 8 { fill } else { VB[top] };
                        // A stacked part that starts inside this cell keeps the part below.
                        if row == e0 / 8 && e0 % 8 != 0 && top < 8 {
                            continue;
                        }
                        for dx in 0..cw {
                            put(buf, x + dx, bottom - row as u16, glyph, 1, style);
                        }
                    }
                } else if v < 0.0 && below > 0 {
                    let e = ((-v / -lo) * (below * 8) as f64).round().max(1.0) as usize;
                    for row in 0..e.div_ceil(8).min(below) {
                        let left = (e - row * 8).min(8);
                        let glyph = if left >= 8 { fill } else { hang(left) };
                        for dx in 0..cw {
                            put(buf, x + dx, g.y + above as u16 + row as u16, glyph, 1, style);
                        }
                    }
                }
            }
            // The value over its column, once the column has landed.
            let total = if stack { m.total_of(l, &shown) } else { f64::NAN };
            let group_w = usize::from(gw - gap);
            // A cell with no value says so: `—`, never a 0 it was not given.
            let said = |v: Option<f64>| v.map_or((0.0, "—".to_string()), |v| (v, axis(v, fmt)));
            let tops_here: Vec<(f64, String)> = if stack {
                vec![said(known_total(m, l, &shown).map(|_| total))]
            } else {
                shown.iter().map(|s| said(m.values[l][*s])).collect()
            };
            let text_w: usize = if stack || tops_here.len() == 1 { cells(&tops_here[0].1) } else { usize::MAX };
            if grow_k >= 1.0 && text_w <= group_w {
                let v = tops_here[0].0;
                let rows = if v >= 0.0 { ((v / hi) * above as f64).ceil() as usize } else { 0 };
                if rows < above {
                    let y = g.y + (above - rows - 1) as u16;
                    let was = if stack {
                        before.map(|b| match b {
                            PanelData::Matrix(bm) => bm
                                .labels
                                .iter()
                                .position(|x| *x == m.labels[l])
                                .map(|bl| axis(bm.total_of(bl, &shown.iter().filter_map(|s| bm.series.iter().position(|x| *x == m.series[*s])).collect::<Vec<_>>()), fmt)),
                            _ => None,
                        })
                    } else {
                        Some(prior(before, &m.labels[l], &m.series[shown[0]]).map(|b| axis(b, fmt)))
                    }
                    .flatten();
                    let mut style = self.st(pal.text);
                    if l == n - 1 && tone_last.is_some() {
                        let (c, _) = tone_last.unwrap_or((pal.text, ""));
                        style = self.st(c).add_modifier(self.alarm(i, Some(m.total_of(l, &shown)), None, self.tick()));
                    }
                    let spans = self.flash(i, was.as_deref().filter(|_| few), &tops_here[0].1, style);
                    let tw = text_w as u16;
                    let tx = x0 + (gw - 1).saturating_sub(tw) / 2;
                    let line = Line::from(spans);
                    put_line(f.buffer_mut(), tx, y, &line, tw.min(g.right().saturating_sub(tx)));
                }
            }
            self.hit(Rect::new(x0, g.y, gw.min(g.right().saturating_sub(x0)), g.height + 1), Hit::Item(i, l));
        }
        self.x_labels(f, g, &m.labels, start, view, gw, sel, hov, r.right());
        if sh > 0 {
            let y = r.bottom() - 1;
            let line = self.summary_line(i, &summary, r.width, tone_last.map(|t| t.0), m.total_of(n - 1, &shown));
            put_line(f.buffer_mut(), r.x, y, &line, r.width);
        }
    }

    /// X labels under a row of columns, thinned so none is cut: every nth
    /// counted from the newest, and the picked one always.
    #[allow(clippy::too_many_arguments)]
    fn x_labels(&self, f: &mut Frame, g: Rect, labels: &[String], start: usize, view: usize, gw: u16, sel: Option<usize>, hov: Option<usize>, limit: u16) {
        self.x_labels_by(f, g, labels, start, view, gw, sel, hov, limit, true)
    }

    /// X labels, thinned, or with `thin` false each cut to its column.
    #[allow(clippy::too_many_arguments)]
    fn x_labels_by(&self, f: &mut Frame, g: Rect, labels: &[String], start: usize, view: usize, gw: u16, sel: Option<usize>, hov: Option<usize>, limit: u16, thin: bool) {
        let pal = &self.palette;
        let buf = f.buffer_mut();
        let lw = (start..start + view).map(|l| width(&labels[l])).max().unwrap_or(1);
        let lw = if thin { lw } else { lw.min(gw.saturating_sub(1).max(1)) };
        let stride = usize::from((lw + 1).div_ceil(gw)).max(1);
        let ly = g.bottom();
        let picked = hov.or(sel).filter(|p| (start..start + view).contains(p));
        for (slot, l) in (start..start + view).enumerate() {
            let from_end = start + view - 1 - l;
            if from_end % stride != 0 || picked.is_some_and(|p| p != l && p.abs_diff(l) < stride) {
                continue;
            }
            let x = g.x + slot as u16 * gw;
            let room = (stride as u16 * gw - 1).min(limit.saturating_sub(x));
            put(buf, x, ly, &trunc(&labels[l], room as usize), room, self.st(pal.muted));
        }
        if let Some(l) = picked {
            let x = g.x + (l - start) as u16 * gw;
            let room = (lw + 1).min(limit.saturating_sub(x));
            let label = trunc(&labels[l], room as usize);
            put(buf, x, ly, &format!("{label:<w$}", w = room as usize), room, self.label_style(l, sel, hov));
        }
    }

    /// `12 columns · last Dec $48.2k · total $506.1k · max Nov $52.1k · min Feb $31.0k`.
    fn column_summary(&self, i: usize, m: &Matrix, shown: &[usize]) -> String {
        let fmt = &self.dash.panels[i].fmt;
        let n = |v: f64| fmt_num(v, fmt);
        // Columns with no value are left out of every figure, and the last
        // one, missing, reads `—`.
        let totals: Vec<Option<f64>> = (0..m.labels.len()).map(|l| known_total(m, l, shown)).collect();
        let last = totals.len() - 1;
        let word = totals[last].and_then(|t| self.tone(i, t)).map_or(String::new(), |t| format!(" {}", t.1));
        let mut parts = vec![format!("last {} {}{word}", m.labels[last], totals[last].map_or("—".into(), n))];
        let known: Vec<(usize, f64)> = totals.iter().enumerate().filter_map(|(l, t)| t.map(|t| (l, t))).collect();
        if !known.is_empty() {
            let vals: Vec<f64> = known.iter().map(|k| k.1).collect();
            let (hi, lo) = extremes(&vals);
            parts.push(format!("total {}", n(vals.iter().sum())));
            parts.push(format!("max {} {}", m.labels[known[hi].0], n(known[hi].1)));
            parts.push(format!("min {} {}", m.labels[known[lo].0], n(known[lo].1)));
        }
        parts.push(format!("{} columns", totals.len()));
        parts.join(" · ")
    }

    /// A summary of " · " parts on one row, muted, whole parts only; the part
    /// with the latest value takes the alarm when it is past a line.
    fn summary_line(&self, i: usize, s: &str, w: u16, tone: Option<Color>, latest: f64) -> Line<'static> {
        let pal = &self.palette;
        let text = fit_parts(s, w);
        let mut spans = vec![];
        for (k, part) in text.split(" · ").enumerate() {
            if k > 0 {
                spans.push(Span::styled(" · ", self.st(pal.line)));
            }
            let style = match tone {
                Some(c) if part.starts_with("last ") => self.st(c).add_modifier(self.alarm(i, Some(latest), self.was_latest(i), self.tick())),
                _ if k == 0 => self.st(pal.text),
                _ => self.st(pal.muted),
            };
            spans.push(Span::styled(part.to_string(), style));
        }
        Line::from(spans)
    }

    /// The newest label's total before the last change, for the alarm.
    fn was_latest(&self, i: usize) -> Option<f64> {
        let (Some(PanelData::Matrix(b)), Ok(PanelData::Matrix(m))) = (&self.panels[i].before, &self.panels[i].data) else {
            return None;
        };
        let shown: Vec<usize> = self.shown(i, m).iter().filter_map(|s| b.series.iter().position(|x| *x == m.series[*s])).collect();
        b.labels.len().checked_sub(1).map(|l| b.total_of(l, &shown))
    }

    // -----------------------------------------------------------------------
    // Diverging bar
    // -----------------------------------------------------------------------

    fn draw_diverging(&self, f: &mut Frame, i: usize, r: Rect, pts: &[Point], hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let n = pts.len();
        let summary = diverging_summary(pts, fmt);
        if r.height < 3 || r.width < 24 {
            return self.draw_short(f, i, r, &PanelData::Series(pts.to_vec()), &summary);
        }
        let sh = u16::from(r.height >= 4);
        let view = usize::from(r.height - sh).min(n);
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(n - view);
        let (sel, hov) = self.picks(i, hovered);
        let motion = self.chart_motion(i);
        let before = match motion {
            Motion::Settle(b, _) => Some(b),
            _ => None,
        };
        let entering = motion.entering();
        let texts: Vec<String> = pts.iter().map(|p| format!("{} {}", updown(p.value).0, c2::signed(p.value, fmt))).collect();
        let vw = texts.iter().map(|t| width(t)).max().unwrap_or(1);
        let lw = pts.iter().map(|p| width(&p.label)).max().unwrap_or(3).clamp(3, (r.width / 4).max(3));
        // A column for `warn` or `bad` when any row is past a line, so values stay aligned.
        let ww = pts.iter().filter_map(|p| self.tone(i, p.value)).map(|t| width(t.1) + 1).max().unwrap_or(0);
        let bw = r.width.saturating_sub(lw + vw + ww + 2);
        // Values too wide to leave bars both ways of a zero: the short form.
        if bw < 6 {
            return self.draw_short(f, i, r, &PanelData::Series(pts.to_vec()), &summary);
        }
        let lo = pts.iter().map(|p| p.value).fold(0.0, f64::min);
        let hi = pts.iter().map(|p| p.value).fold(0.0, f64::max);
        let span = (hi - lo).max(f64::EPSILON);
        // The zero rule at the true zero; each side gets the cells left of or right of it.
        let z = if lo < 0.0 { ((-lo / span) * f64::from(bw)).round().clamp(1.0, f64::from(bw.saturating_sub(2))) as u16 } else { 0 };
        let (left, right) = (z, bw.saturating_sub(z + 1));
        let changed = before.map_or(0, |_| pts.iter().filter(|p| prior(before, &p.label, "") != Some(p.value)).count());
        let few = grow::few_changed(changed, n);
        let x0 = r.x + lw + 1;
        for (slot, k) in (offset..offset + view).enumerate() {
            let p = &pts[k];
            let y = r.y + slot as u16;
            let was = prior(before, &p.label, "");
            let v = motion.settle(was, p.value) * grow::wave(entering, slot, view);
            let buf = f.buffer_mut();
            put(buf, r.x, y, &format!("{:<w$}", trunc(&p.label, lw as usize), w = lw as usize), lw, self.label_style(k, sel, hov));
            put(buf, x0 + z, y, "│", 1, self.st(pal.line));
            let (glyph, role) = updown(v);
            let style = self.st(role.pick(pal));
            if v > 0.0 && hi > 0.0 {
                put(buf, x0 + z + 1, y, &super::charts::hbar(v / hi * f64::from(right)), right, style);
            } else if v < 0.0 && lo < 0.0 {
                let cells_f = (v / lo * f64::from(left)).min(f64::from(left));
                let full = cells_f.floor() as u16;
                let rem = ((cells_f - f64::from(full)) * 8.0).round() as usize;
                put(buf, x0 + z - full, y, &"█".repeat(full as usize), full, style);
                if rem > 0 && full < left {
                    put(buf, x0 + z - full - 1, y, lean(rem), 1, style);
                }
            }
            // The value on its own side of the panel, its glyph from the bar as drawn.
            let tone = self.tone(i, p.value);
            let mut vstyle = self.st(pal.text);
            if let Some((c, _)) = tone {
                vstyle = self.st(c).add_modifier(self.alarm(i, Some(p.value), was, self.tick()));
            }
            let num = c2::signed(p.value, fmt);
            let old = was.map(|w| c2::signed(w, fmt));
            let mut spans = vec![Span::styled(format!("{glyph} "), self.st(role.pick(pal)))];
            spans.extend(self.flash(i, old.as_deref().filter(|_| few), &num, vstyle));
            let line = Line::from(spans);
            let tw = line.width() as u16;
            let tx = r.right().saturating_sub(ww + tw);
            put_line(f.buffer_mut(), tx, y, &line, tw);
            if let Some((c, word)) = tone {
                put(f.buffer_mut(), r.right() - ww + 1, y, word, ww, self.st(c).add_modifier(self.alarm(i, Some(p.value), was, self.tick())));
            }
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
        if sh > 0 && r.height as usize > view {
            let line = Line::from(Span::styled(fit_parts(&summary, r.width), self.st(pal.muted)));
            put_line(f.buffer_mut(), r.x, r.bottom() - 1, &line, r.width);
        }
    }

    // -----------------------------------------------------------------------
    // Combo
    // -----------------------------------------------------------------------

    fn draw_combo(&self, f: &mut Frame, i: usize, r: Rect, c: &c2::Combo, hovered: Option<usize>) {
        let pal = &self.palette;
        let m = &c.m;
        let n = m.labels.len();
        let summary = combo_summary(c);
        if r.height < 7 || r.width < 24 || m.series.len() < 2 {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Combo(c.clone())), &summary);
        }
        let motion = self.chart_motion(i);
        let before = match motion {
            Motion::Settle(b, _) => Some(b),
            _ => None,
        };
        let entering = motion.entering();
        let now = |l: usize, s: usize| m.values[l][s].map(|v| motion.settle(prior(before, &m.labels[l], &m.series[s]), v));
        let few = {
            let changed = before.map_or(0, |_| {
                (0..n).flat_map(|l| (0..m.series.len()).map(move |s| (l, s))).filter(|(l, s)| prior(before, &m.labels[*l], &m.series[*s]) != m.values[*l][*s]).count()
            });
            grow::few_changed(changed, n * m.series.len())
        };
        // The legend, each series' last value in its own format.
        let colors: Vec<Color> = (0..m.series.len()).map(|s| pal.series(s)).collect();
        let mut legend = vec![];
        for (s, name) in m.series.iter().enumerate() {
            if s > 0 {
                legend.push(Span::raw("  "));
            }
            let mark = if s == 0 { "▓" } else { LINE_MARKS[(s - 1) % LINE_MARKS.len()] };
            legend.push(Span::styled(format!("{mark} "), self.st(colors[s])));
            legend.push(Span::styled(format!("{name} "), self.st(pal.text)));
            if let Some(v) = m.values[n - 1][s] {
                let old = prior(before, &m.labels[n - 1], name).map(|b| fmt_num(b, c.fmt(s)));
                let mut style = self.st(pal.muted);
                if s > 0
                    && let Some((col, _)) = self.tone(i, v)
                {
                    style = self.st(col).add_modifier(self.alarm(i, Some(v), prior(before, &m.labels[n - 1], name), self.tick()));
                }
                legend.extend(self.flash(i, old.as_deref().filter(|_| few), &fmt_num(v, c.fmt(s)), style));
                if s > 0
                    && let Some((_, word)) = self.tone(i, v)
                {
                    legend.push(Span::styled(format!(" {word}"), style));
                }
            }
        }
        put_line(f.buffer_mut(), r.x, r.y, &Line::from(legend), r.width);
        // Two axes, each in its own unit.
        let cols: Vec<f64> = (0..n).filter_map(|l| m.values[l][0]).collect();
        let hi0 = cm::nice_ceil(cols.iter().copied().fold(0.0, f64::max));
        let lo0 = {
            let low = cols.iter().copied().fold(0.0, f64::min);
            if low < 0.0 { -cm::nice_ceil(-low) } else { 0.0 }
        };
        let (lo1, hi1) = super::nice_bounds((0..n).flat_map(|l| (1..m.series.len()).filter_map(move |s| m.values[l][s])).chain(c.target));
        let left = [axis(hi0, c.fmt(0)), axis((hi0 + lo0) / 2.0, c.fmt(0)), axis(lo0, c.fmt(0))];
        let right = [axis(hi1, c.fmt(1)), axis((hi1 + lo1) / 2.0, c.fmt(1)), axis(lo1, c.fmt(1))];
        let lw = left.iter().map(|l| width(l)).max().unwrap_or(1);
        let rw = right.iter().map(|l| width(l)).max().unwrap_or(1);
        // Both axes' ticks and a plot worth reading, or the short form.
        if r.width < lw + rw + 2 + 8 {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Combo(c.clone())), &summary);
        }
        let body = Rect::new(r.x, r.y + 1, r.width, r.height - 2);
        let room = Rect::new(body.x + lw + 1, body.y, body.width.saturating_sub(lw + rw + 2), body.height - 1);
        let (sel, hov) = self.picks(i, hovered);
        let Slots { cw, gw, view, start, g, .. } = slots(n, 1, room, sel);
        self.visible.borrow_mut()[i] = view;
        let ph = usize::from(g.height);
        let below = if lo0 < 0.0 { ((-lo0 / (hi0 - lo0)) * ph as f64).round().clamp(1.0, ph as f64 - 1.0) as usize } else { 0 };
        let above = ph - below;
        let buf = f.buffer_mut();
        for (t, (a, b)) in left.iter().zip(&right).enumerate() {
            let y = [g.y, g.y + g.height / 2, g.bottom() - 1][t];
            put(buf, g.x - lw - 1, y, &format!("{a:>w$}", w = lw as usize), lw, self.st(pal.muted));
            put(buf, g.x - 1, y, "┤", 1, self.st(pal.line));
            put(buf, g.right(), y, "├", 1, self.st(pal.line));
            put(buf, g.right() + 1, y, b, rw, self.st(pal.muted));
        }
        // Columns on the left axis, in a lighter texture than a column chart's.
        let grow_cols = grow::stage(entering, 0.0, 0.6);
        for (slot, l) in (start..start + view).enumerate() {
            let x = g.x + slot as u16 * gw;
            let Some(v) = now(l, 0) else { continue };
            let v = v * grow_cols;
            let style = self.st(colors[0]);
            if v > 0.0 {
                let e = ((v / hi0) * (above * 8) as f64).round() as usize;
                for row in 0..e.div_ceil(8).min(above) {
                    let top = (e - row * 8).min(8);
                    let glyph = if top >= 8 { "▓" } else { VB[top] };
                    for dx in 0..cw {
                        put(buf, x + dx, g.y + (above - 1 - row) as u16, glyph, 1, style);
                    }
                }
            } else if v < 0.0 && below > 0 {
                let e = ((-v / -lo0) * (below * 8) as f64).round().max(1.0) as usize;
                for row in 0..e.div_ceil(8).min(below) {
                    let glyph = if e - row * 8 >= 8 { "▓" } else { hang(e - row * 8) };
                    for dx in 0..cw {
                        put(buf, x + dx, g.y + (above + row) as u16, glyph, 1, style);
                    }
                }
            }
        }
        // The target on the line's axis, in the gaps.
        let yrow = |v: f64| -> u16 { g.y + (((hi1 - v) / (hi1 - lo1).max(f64::EPSILON)) * f64::from(g.height - 1)).round() as u16 };
        if let Some(t) = c.target.filter(|t| (lo1..=hi1).contains(t)) {
            let y = yrow(t);
            for x in g.x..g.right() {
                super::charts::mark(buf, x, y, "┄", self.st(pal.warn));
            }
            put(buf, g.right() + 1, y, &axis(t, c.fmt(1)), rw, self.st(pal.warn));
        }
        // Lines on the right axis, traced left to right after the columns;
        // where a line and a column share a cell, the line's dots win.
        let trace = grow::stage(entering, 0.4, 1.0);
        for s in 1..m.series.len() {
            let mut dots = Dots::new(g);
            let pts: Vec<(i64, i64)> = (start..start + view)
                .enumerate()
                .filter_map(|(slot, l)| {
                    let v = now(l, s)?;
                    let x = ((f64::from(slot as u16 * gw) + f64::from(cw) / 2.0) * 2.0 - 1.0).round() as i64;
                    let y = ((hi1 - v) / (hi1 - lo1).max(f64::EPSILON) * (dots.h() - 1) as f64).round() as i64;
                    Some((x, y))
                })
                .collect();
            for w in pts.windows(2) {
                dots.line(w[0], w[1]);
            }
            if let [one] = pts.as_slice() {
                dots.set(one.0, one.1);
            }
            dots.clip_x((trace * dots.w() as f64).round() as i64);
            dots.draw(buf, g, self.st(colors[s]));
        }
        // The picked label: its line points marked.
        if let Some(l) = hov.or(sel).filter(|l| (start..start + view).contains(l)) {
            let x = g.x + (l - start) as u16 * gw + (cw.saturating_sub(1)) / 2;
            for s in 1..m.series.len() {
                if let Some(v) = m.values[l][s] {
                    put(buf, x, yrow(v), LINE_MARKS[(s - 1) % LINE_MARKS.len()], 1, self.st(colors[s]));
                }
            }
        }
        for (slot, l) in (start..start + view).enumerate() {
            let x = g.x + slot as u16 * gw;
            self.hit(Rect::new(x, g.y, gw.min(g.right().saturating_sub(x)).max(1), g.height + 1), Hit::Item(i, l));
        }
        self.x_labels(f, g, &m.labels, start, view, gw, sel, hov, r.right());
        let line = Line::from(Span::styled(fit_parts(&summary, r.width), self.st(pal.muted)));
        put_line(f.buffer_mut(), r.x, r.bottom() - 1, &line, r.width);
    }

    // -----------------------------------------------------------------------
    // Waterfall
    // -----------------------------------------------------------------------

    /// A step's ends as drawn this frame: settling from where it was, or
    /// growing out of the running total before it.
    fn step_now(&self, motion: Motion, before: Option<&PanelData>, k: usize, n: usize, s: &c2::Step) -> (f64, f64) {
        let was = match before {
            Some(PanelData::Charts2(Data::Waterfall(b))) => b.steps.iter().find(|x| x.label == s.label && x.total == s.total),
            _ => None,
        };
        let from = motion.settle(was.map(|x| x.from), s.from);
        let to = motion.settle(was.map(|x| x.to), s.to);
        let u = grow::wave(motion.entering(), k, n);
        (from, from + (to - from) * u)
    }

    fn draw_waterfall(&self, f: &mut Frame, i: usize, r: Rect, w: &c2::Waterfall, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let steps = &w.steps;
        let n = steps.len();
        let summary = waterfall_summary(w, fmt);
        if r.height < 5 || r.width < 24 {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Waterfall(w.clone())), &summary);
        }
        let motion = self.chart_motion(i);
        let before = match motion {
            Motion::Settle(b, _) => Some(b),
            _ => None,
        };
        let (lo, hi) = bridge_scale(steps);
        let broken = lo > 0.0;
        let (sel, hov) = self.picks(i, hovered);
        let style_of = |s: &c2::Step| -> (Style, &'static str) {
            if s.total {
                (self.st(self.panel_color(i)), "▒")
            } else if s.delta() >= 0.0 {
                (self.st(pal.good), "█")
            } else {
                (self.st(pal.bad), "▓")
            }
        };
        let words = |s: &c2::Step| if s.total { fmt_num(s.to, fmt) } else { c2::signed(s.delta(), fmt) };
        let summary_row = |f: &mut Frame| {
            let style = if w.mismatch.is_some() { self.st(pal.bad) } else { self.st(pal.muted) };
            put_line(f.buffer_mut(), r.x, r.bottom() - 1, &Line::from(Span::styled(fit_parts(&summary, r.width), style)), r.width);
        };
        // Columns when the box is tall and the steps fit two cells wide; rows otherwise.
        let yw = [hi, lo].iter().map(|v| width(&axis(*v, fmt))).max().unwrap_or(1) + u16::from(broken);
        let room = Rect::new(r.x + yw + 1, r.y, r.width.saturating_sub(yw + 1), r.height.saturating_sub(2));
        let lay = slots(n, 1, room, sel);
        if r.height >= 9 && room.width >= 8 && lay.cw >= 2 && lay.view == n {
            let Slots { cw, gw, g, .. } = lay;
            self.visible.borrow_mut()[i] = n;
            let ph = usize::from(g.height);
            let span = (hi - lo).max(f64::EPSILON);
            // On the plot: a bar settling from a value off the new scale stops at its edge.
            let e = |v: f64| (((v - lo) / span) * (ph * 8) as f64).round().clamp(0.0, (ph * 8) as f64) as usize;
            let row_y = |eighths: usize| g.y + (ph - 1 - (eighths / 8).min(ph - 1)) as u16;
            let buf = f.buffer_mut();
            for (t, v) in [hi, (hi + lo) / 2.0, lo].iter().enumerate() {
                let y = [g.y, g.y + g.height / 2, g.bottom() - 1][t];
                let tick = if t == 2 && broken { format!("≈{}", axis(*v, fmt)) } else { axis(*v, fmt) };
                put(buf, g.x - yw - 1, y, &format!("{tick:>w$}", w = yw as usize), yw, self.st(pal.muted));
                put(buf, g.x - 1, y, "┤", 1, self.st(pal.line));
            }
            for (k, s) in steps.iter().enumerate() {
                let x = g.x + k as u16 * gw;
                let (a, b) = self.step_now(motion, before, k, n, s);
                let (style, fill) = style_of(s);
                let (e0, e1) = (e(a.min(b).max(lo)), e(a.max(b).max(lo)));
                let buf = f.buffer_mut();
                // A change of nothing draws nothing, not a sliver.
                let spans = if a == b { vec![] } else { vspan(e0, e1, ph, fill) };
                for (row, glyph) in spans {
                    // A total that starts below a broken axis says so at its foot.
                    let glyph = if broken && s.total && row == 0 { "≈" } else { glyph };
                    for dx in 0..cw {
                        put(buf, x + dx, g.y + (ph - 1 - row) as u16, glyph, 1, style);
                    }
                }
                // Landed: the connector to the next step at the running total, and the change over the column.
                let landed = grow::wave(motion.entering(), k, n) >= 1.0;
                if landed && k + 1 < n && !steps[k + 1].total {
                    let y = row_y(e(s.to).saturating_sub(usize::from(e(s.to) % 8 == 0 && e(s.to) > 0)));
                    for gx in x + cw..x + gw {
                        super::charts::mark(buf, gx, y, "┈", self.st(pal.line));
                    }
                }
                // The change over a rise and under a fall, else wherever there is room.
                let label = words(s);
                if landed && width(&label) <= gw - 1 {
                    let (top, foot) = (e1.div_ceil(8), (e0 / 8).checked_sub(1));
                    let row = match (s.total || s.delta() >= 0.0, top < ph, foot) {
                        (true, true, _) => Some(top),
                        (false, _, Some(f)) => Some(f),
                        (_, true, _) => Some(top),
                        (_, _, f) => f,
                    };
                    if let Some(row) = row {
                        let y = g.y + (ph - 1 - row) as u16;
                        let tx = (x + cw / 2).saturating_sub(width(&label) / 2).max(x.saturating_sub(1));
                        put(buf, tx, y, &label, width(&label), self.st(pal.text));
                    }
                }
                self.hit(Rect::new(x, g.y, gw.min(g.right().saturating_sub(x)).max(1), g.height + 1), Hit::Item(i, k));
            }
            let labels: Vec<String> = steps.iter().map(|s| s.label.clone()).collect();
            self.x_labels_by(f, g, &labels, 0, n, gw, sel, hov, r.right(), false);
            return summary_row(f);
        }
        // Rows: a label, the bridge on one shared axis, the change, the running total.
        // Every step before the summary line.
        let sh = u16::from(usize::from(r.height) > n);
        let view = usize::from(r.height - sh).min(n);
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = self.panels[i].offset.min(n - view);
        let lw = steps.iter().map(|s| width(&s.label)).max().unwrap_or(3).clamp(3, (r.width / 4).max(3));
        let vw = steps.iter().map(|s| width(&words(s))).max().unwrap_or(1);
        let tw = steps.iter().filter(|s| !s.total).map(|s| width(&fmt_num(s.to, fmt))).max().unwrap_or(0);
        let bw = r.width.saturating_sub(lw + vw + tw + 3);
        // Numbers too wide to leave a bridge: the short form.
        if bw < 4 {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Waterfall(w.clone())), &summary);
        }
        let x0 = r.x + lw + 1;
        let cell = |v: f64| ((v - lo) / (hi - lo).max(f64::EPSILON) * f64::from(bw)).clamp(0.0, f64::from(bw));
        for (slot, k) in (offset..offset + view).enumerate() {
            let s = &steps[k];
            let y = r.y + slot as u16;
            let (a, b) = self.step_now(motion, before, slot, view, s);
            let (style, fill) = style_of(s);
            let buf = f.buffer_mut();
            put(buf, r.x, y, &format!("{:<w$}", trunc(&s.label, lw as usize), w = lw as usize), lw, self.label_style(k, sel, hov));
            if (b - a).abs() > 0.0 {
                for (c, glyph) in hspan(cell(a.min(b).max(lo)), cell(a.max(b).max(lo)), fill) {
                    let glyph = if broken && s.total && c == 0 { "≈" } else { glyph };
                    put(buf, x0 + c.min(bw.saturating_sub(1)), y, glyph, 1, style);
                }
            }
            let v = words(s);
            put(buf, x0 + bw + 1 + vw - width(&v), y, &v, vw, if s.total { self.st(pal.text).add_modifier(Modifier::BOLD) } else { style });
            if !s.total && tw > 0 {
                let t = fmt_num(s.to, fmt);
                put(buf, r.right() - width(&t), y, &t, tw, self.st(pal.muted));
            }
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
        if sh > 0 && usize::from(r.height) > view {
            summary_row(f);
        }
    }

    // -----------------------------------------------------------------------
    // Depth
    // -----------------------------------------------------------------------

    fn draw_depth(&self, f: &mut Frame, i: usize, r: Rect, b: &c2::Book, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let plain = |v: f64| fmt_num(v, &NumFmt::default());
        let summary = depth_summary(b);
        let (Some(mid), Some(half)) = (b.mid(), b.half()) else {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Depth(b.clone())), &summary);
        };
        if r.height < 7 || r.width < 24 {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Depth(b.clone())), &summary);
        }
        let motion = self.chart_motion(i);
        let old = match motion {
            Motion::Settle(PanelData::Charts2(Data::Depth(o)), _) => Some(o),
            _ => None,
        };
        let few = old.is_some_and(|o| o.bids.len() + o.asks.len() > 0);
        // The header: mid, spread in price and basis points, and each side's size.
        let mut head = vec![Span::styled("mid ", self.st(pal.muted))];
        head.extend(self.flash(i, old.and_then(|o| o.mid()).map(|m| fmt_num(m, fmt)).as_deref().filter(|_| few), &fmt_num(mid, fmt), self.st(pal.text).add_modifier(Modifier::BOLD)));
        match b.spread() {
            Some(s) if s < 0.0 => head.push(Span::styled(" · ✕ crossed: the best bid is over the best ask", self.st(pal.bad))),
            Some(s) => {
                head.push(Span::styled(" · spread ", self.st(pal.muted)));
                head.extend(self.flash(i, old.and_then(|o| o.spread()).map(|x| fmt_num(x, fmt)).as_deref().filter(|_| few), &fmt_num(s, fmt), self.st(pal.text)));
                head.push(Span::styled(format!(" ({} bp)", fmt_num(s / mid.abs().max(f64::EPSILON) * 1e4, &NumFmt::default())), self.st(pal.muted)));
            }
            None => {}
        }
        let (bids, asks) = b.within();
        let imb = imbalance(b);
        // Either way: the lines apply to the imbalance's size.
        let alarm = imb
            .and_then(|v| self.tone(i, v.abs()))
            .map(|(c, w)| (c, w, self.alarm(i, imb.map(f64::abs), old.and_then(imbalance).map(f64::abs), self.tick())));
        head.push(Span::styled(" · bids ", self.st(pal.muted)));
        head.push(Span::styled(plain(bids), self.st(pal.good)));
        head.push(Span::styled(" · asks ", self.st(pal.muted)));
        head.push(Span::styled(plain(asks), self.st(pal.bad)));
        // The sizes are the window's: say so, and give the book's when it holds more.
        if let Some(w) = b.window {
            head.push(Span::styled(format!(" within {}%", plain(w)), self.st(pal.muted)));
        }
        if b.windowed() {
            head.push(Span::styled(format!(" · book {} / {}", plain(b.bid_total()), plain(b.ask_total())), self.st(pal.muted)));
        }
        if let Some((c, word, m)) = alarm {
            head.push(Span::styled(format!(" · imbalance {}% {word}", c2::signed(imb.unwrap_or(0.0).round(), &NumFmt::default())), self.st(c).add_modifier(m)));
        }
        let head = Line::from(head);
        put_line(f.buffer_mut(), r.x, r.y, &Line::from(fit_spans(head.spans, r.width)), r.width);
        // The plot: price across, the mid in the middle; cumulative size up.
        let left_size = depth_at(b, mid - half, true).0;
        let right_size = depth_at(b, mid + half, false).0;
        let ymax = cm::nice_ceil(left_size.max(right_size));
        let ticks = [plain(ymax), plain(ymax / 2.0), plain(0.0)];
        let yw = ticks.iter().map(|t| width(t)).max().unwrap_or(1);
        if r.width < yw + 1 + 8 {
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Depth(b.clone())), &summary);
        }
        let g = Rect::new(r.x + yw + 1, r.y + 1, r.width - yw - 1, r.height - 3);
        let ph = usize::from(g.height);
        // The mid takes a column of its own. Each side maps its own cells out
        // to its edge: the k-th cell from the mid holds the depth to
        // mid ∓ half·k/cells, so the outermost cell reaches mid ∓ half exactly.
        let midx = g.x + (g.width - 1) / 2;
        let cells = |bid: bool| if bid { midx - g.x } else { g.right() - midx - 1 };
        let edge = |k: u16, bid: bool| if bid { mid - half * f64::from(k) / f64::from(cells(true)) } else { mid + half * f64::from(k) / f64::from(cells(false)) };
        let buf = f.buffer_mut();
        for (t, l) in ticks.iter().enumerate() {
            let y = [g.y, g.y + g.height / 2, g.bottom() - 1][t];
            put(buf, r.x, y, &format!("{l:>w$}", w = yw as usize), yw, self.st(pal.muted));
            put(buf, g.x - 1, y, "┤", 1, self.st(pal.line));
        }
        // In: both sides trace outward from the mid.
        let reach = grow::sweep(motion.entering());
        let (sel, hov) = self.picks(i, hovered);
        for gx in g.x..g.right() {
            if gx == midx {
                continue;
            }
            let bid = gx < midx;
            let k = gx.abs_diff(midx);
            if f64::from(k) > reach * f64::from(cells(bid)) + 0.5 {
                continue;
            }
            let p = edge(k, bid);
            let (now, level) = depth_at(b, p, bid);
            let v = motion.settle(old.map(|o| depth_at(o, p, bid).0), now);
            let e = ((v / ymax) * (ph * 8) as f64).round() as usize;
            let (fill, style) = if bid { ("█", self.st(pal.good)) } else { ("▓", self.st(pal.bad)) };
            // No depth, no mark: an empty price stays empty.
            if v > 0.0 {
                for (row, glyph) in vspan(0, e, ph, fill) {
                    put(buf, gx, g.y + (ph - 1 - row) as u16, glyph, 1, style);
                }
            }
            if let Some(k) = level {
                self.hit(Rect::new(gx, g.y, 1, g.height + 1), Hit::Item(i, k));
            }
        }
        for y in g.y..g.bottom() {
            put(buf, midx, y, "┊", 1, self.st(pal.line));
        }
        // Prices under the plot: the window's ends and the mid; the picked level marked.
        let ly = g.bottom();
        // The picked level first; the window's ends and the mid where they leave it room.
        // Prices under the plot: the picked level's first, then the window's
        // edges and the mid, each whole and clear of the others, or left out.
        let mut taken: Vec<(u16, u16)> = vec![];
        if let Some((bid, l)) = hov.or(sel).and_then(|k| b.level(k)) {
            // The first cell from the mid whose depth takes the level in.
            let k = (1..=cells(bid)).find(|&k| if bid { l.price >= edge(k, true) } else { l.price <= edge(k, false) });
            let side = if bid { "bid" } else { "ask" };
            let t = format!("▲ {side} {}", fmt_num(l.price, fmt));
            if let Some(k) = k.filter(|_| width(&t) <= g.width) {
                let x = if bid { midx - k } else { midx + k };
                let tx = x.min(g.right() - width(&t)).max(g.x);
                put(buf, tx, ly, &t, width(&t), self.label_style(hov.or(sel).unwrap_or(0), sel, hov));
                taken.push((tx.saturating_sub(1), tx + width(&t) + 1));
            }
        }
        let (lo_t, mid_t, hi_t) = (fmt_num(mid - half, fmt), fmt_num(mid, fmt), fmt_num(mid + half, fmt));
        for (x, t) in [(g.x, lo_t), (midx.saturating_sub(width(&mid_t) / 2), mid_t.clone()), (g.right().saturating_sub(width(&hi_t)), hi_t)] {
            let fits = x >= g.x && x + width(&t) <= g.right();
            let free = taken.iter().all(|&(a, z)| x + width(&t) <= a || x >= z);
            if fits && free {
                put(buf, x, ly, &t, width(&t), self.st(pal.muted));
                taken.push((x.saturating_sub(1), x + width(&t) + 1));
            }
        }
        let line = Line::from(Span::styled(fit_parts(&summary, r.width), self.st(pal.muted)));
        put_line(f.buffer_mut(), r.x, r.bottom() - 1, &line, r.width);
    }

    /// What a charts2 panel watches for crossings: (label, now, before).
    pub(super) fn charts2_watch(&self, i: usize) -> Vec<(String, Option<f64>, Option<f64>)> {
        let before = self.panels[i].before.as_ref();
        match &self.panels[i].data {
            Ok(PanelData::Charts2(Data::Ranges(rows))) => rows
                .iter()
                .map(|x| {
                    let was = match before {
                        Some(PanelData::Charts2(Data::Ranges(o))) => o.iter().find(|y| y.label == x.label).map(|y| y.value),
                        _ => None,
                    };
                    (format!("{} ", x.label), Some(x.value), was)
                })
                .collect(),
            Ok(PanelData::Charts2(Data::Rings(rings))) => rings
                .iter()
                .map(|x| {
                    let was = match before {
                        Some(PanelData::Charts2(Data::Rings(o))) => o.iter().find(|y| y.label == x.label).map(|y| y.ratio() * 100.0),
                        _ => None,
                    };
                    (format!("{} ", x.label), Some(x.ratio() * 100.0), was)
                })
                .collect(),
            Ok(PanelData::Charts2(Data::Sankey(s))) => {
                let was = match before {
                    Some(PanelData::Charts2(Data::Sankey(o))) => Some(o.inflow()),
                    _ => None,
                };
                vec![("in ".into(), Some(s.inflow()), was)]
            }
            Ok(PanelData::Charts2(Data::Depth(b))) => {
                let was = match before {
                    Some(PanelData::Charts2(Data::Depth(o))) => imbalance(o),
                    _ => None,
                };
                vec![("imbalance ".into(), imbalance(b).map(f64::abs), was.map(f64::abs))]
            }
            Ok(PanelData::Charts2(Data::Waterfall(w))) if !w.steps.is_empty() => {
                let was = match before {
                    Some(PanelData::Charts2(Data::Waterfall(b))) => b.steps.last().map(|s| s.to),
                    _ => None,
                };
                vec![("end ".into(), w.steps.last().map(|s| s.to), was)]
            }
            Ok(PanelData::Charts2(Data::Combo(c))) if c.m.series.len() > 1 && !c.m.labels.is_empty() => {
                let l = c.m.labels.len() - 1;
                let s = &c.m.series[1];
                vec![(format!("{s} "), c.m.values[l][1], prior(before, &c.m.labels[l], s))]
            }
            Ok(PanelData::Series(pts)) if self.dash.panels[i].kind == Kind::DivergingBar => pts
                .iter()
                .map(|p| (format!("{} ", p.label), Some(p.value), prior(before, &p.label, "")))
                .collect(),
            Ok(PanelData::Matrix(m)) if self.dash.panels[i].kind == Kind::ColumnChart && !m.labels.is_empty() => {
                let shown = self.shown(i, m);
                let l = m.labels.len() - 1;
                vec![(format!("{} ", m.labels[l]), Some(m.total_of(l, &shown)), self.was_latest(i))]
            }
            _ => vec![],
        }
    }
}

/// The change of a combo's series `s` from its last label but one: its
/// glyph, role and words, `+8.4%` for the columns, `2 pt` for a line in
/// percent, else the change in the series' own format.
fn combo_change(c: &c2::Combo, s: usize) -> Option<(&'static str, Role, String)> {
    let m = &c.m;
    let n = m.labels.len();
    let (prev, now) = (m.values.get(n.checked_sub(2)?)?[s]?, m.values[n - 1][s]?);
    let d = now - prev;
    let (glyph, role) = updown(d);
    let fmt = c.fmt(s);
    let words = if s == 0 {
        if prev.abs() < f64::EPSILON {
            return None;
        }
        format!("{:.1}%", (d / prev.abs() * 100.0).abs())
    } else if fmt.suffix.as_deref() == Some("%") {
        format!("{} pt", fmt_num(d.abs(), &NumFmt { suffix: None, ..fmt.clone() }))
    } else {
        fmt_num(d.abs(), fmt)
    };
    Some((glyph, role, words))
}

/// `12 columns · revenue total $506.1k · margin avg 31% · last Dec $48.2k · 31%`.
fn combo_summary(c: &c2::Combo) -> String {
    let m = &c.m;
    let n = m.labels.len();
    let mut parts = vec![];
    for s in 0..m.series.len() {
        let vals: Vec<f64> = m.values.iter().filter_map(|r| r[s]).collect();
        if vals.is_empty() {
            continue;
        }
        let sum: f64 = vals.iter().sum();
        parts.push(if s == 0 {
            format!("{} total {}", m.series[s], fmt_num(sum, c.fmt(s)))
        } else {
            format!("{} avg {}", m.series[s], fmt_num(sum / vals.len() as f64, c.fmt(s)))
        });
    }
    let last: Vec<String> = (0..m.series.len()).map(|s| m.values[n - 1][s].map_or("—".into(), |v| fmt_num(v, c.fmt(s)))).collect();
    parts.push(format!("last {} {}", m.labels[n - 1], last.join(" · ")));
    parts.push(format!("{n} columns"));
    parts.join(" · ")
}

/// `start $40k · end $48.2k · net +8.2k · 4 steps`, and a mismatch in words.
fn waterfall_summary(w: &c2::Waterfall, fmt: &NumFmt) -> String {
    let (Some(first), Some(last)) = (w.steps.first(), w.steps.last()) else { return String::new() };
    let start = if first.total { first.to } else { first.from };
    let steps = w.steps.iter().filter(|s| !s.total).count();
    let mut parts = vec![
        format!("start {}", fmt_num(start, fmt)),
        format!("end {}", fmt_num(last.to, fmt)),
        format!("net {}", c2::signed(last.to - start, fmt)),
        format!("{steps} steps"),
    ];
    if let Some((k, sum, stated)) = w.mismatch {
        let (a, b) = c2::apart(sum, stated, fmt);
        parts.insert(0, format!("✕ the steps add up to {a}, {} says {b}", w.steps[k].label));
    }
    parts.join(" · ")
}

/// The price range a depth chart shows either side of the mid: `window`
/// percent of it, else the farthest level.
/// Bids against asks in the window, in percent: + when bids lead.
fn imbalance(b: &c2::Book) -> Option<f64> {
    let (bids, asks) = b.within();
    (bids + asks > 0.0).then(|| (bids - asks) / (bids + asks) * 100.0)
}

/// Cumulative size at price `p`: bids at or above it, or asks at or below
/// it, and the deepest level counted.
fn depth_at(b: &c2::Book, p: f64, bid: bool) -> (f64, Option<usize>) {
    let side = if bid { &b.bids } else { &b.asks };
    // Each side is sorted from the best price out: a binary search.
    let k = side.partition_point(|l| if bid { l.price >= p } else { l.price <= p });
    match k {
        0 => (0.0, None),
        k => (side[k - 1].cum, Some(if bid { k - 1 } else { b.bids.len() + k - 1 })),
    }
}

/// `bids 312.4 within 0.08% · asks 287.1 · imbalance +4%`.
fn depth_summary(b: &c2::Book) -> String {
    let plain = |v: f64| fmt_num(v, &NumFmt::default());
    let (bids, asks) = b.within();
    let within = b.window.map_or(String::new(), |w| format!(" within {}%", plain(w)));
    let mut parts = vec![format!("bids {}{within}", plain(bids)), format!("asks {}", plain(asks))];
    if let Some(imb) = imbalance(b) {
        parts.push(format!("imbalance {}%", c2::signed(imb.round(), &NumFmt::default())));
    }
    if b.windowed() {
        parts.push(format!("book {} bid / {} ask", plain(b.bid_total()), plain(b.ask_total())));
    }
    parts.push(format!("{} levels", b.bids.len() + b.asks.len()));
    parts.join(" · ")
}

/// A bridge's scale: from zero, or, when every running total sits well
/// above zero, from a round number under the lowest so the steps read; the
/// totals then start at a break (`≈`).
fn bridge_scale(steps: &[c2::Step]) -> (f64, f64) {
    let lo = steps.iter().flat_map(|s| [s.from, s.to]).fold(0.0, f64::min);
    let hi = steps.iter().flat_map(|s| [s.from, s.to]).fold(0.0, f64::max);
    let floor = steps.iter().flat_map(|s| if s.total { vec![s.to] } else { vec![s.from, s.to] }).fold(f64::INFINITY, f64::min);
    if lo < 0.0 || !floor.is_finite() || floor <= 0.4 * hi || hi <= 0.0 {
        return (lo, hi);
    }
    let step = cm::nice_step((hi - floor) / 2.0);
    let base = ((floor - step) / step).floor() * step;
    (base.max(0.0), hi)
}

/// A float from cell `a` to cell `b` (fractions of cells) in a row: the
/// cells it covers and the glyph each takes, its ends in eighths.
fn hspan(a: f64, b: f64, fill: &'static str) -> Vec<(u16, &'static str)> {
    let (a, b) = (a.max(0.0), b.max(a.max(0.0)));
    let (c0, c1) = (a.floor() as u16, b.ceil() as u16);
    (c0..c1.max(c0 + 1))
        .map(|c| {
            let (l, r) = (f64::from(c).max(a), f64::from(c + 1).min(b));
            // Three quarters of a cell or more takes the fill, so a texture keeps its look.
            let glyph = if r - l >= 0.75 {
                fill
            } else if l <= f64::from(c) + 1e-9 {
                crate::motion::EIGHTHS_H[((r - l) * 8.0).round().clamp(1.0, 8.0) as usize]
            } else {
                lean(((r - l) * 8.0).round().max(1.0) as usize)
            };
            (c, glyph)
        })
        .collect()
}

/// A float from `lo` to `hi` eighths up a column `rows` tall: the rows it
/// covers (from the bottom) and the glyph each takes, half rows at a
/// hanging end.
fn vspan(lo: usize, hi: usize, rows: usize, fill: &'static str) -> Vec<(usize, &'static str)> {
    let hi = hi.max(lo + 1).min(rows * 8);
    (lo / 8..hi.div_ceil(8).min(rows))
        .map(|row| {
            let (b, t) = ((row * 8).max(lo) - row * 8, (row * 8 + 8).min(hi) - row * 8);
            let glyph = match (b, t) {
                (b, t) if t - b >= 6 => fill,
                (0, t) => VB[t],
                (b, 8) => hang(8 - b),
                (b, t) => VB[(t - b).max(1)],
            };
            (row, glyph)
        })
        .collect()
}

/// The shown series' total at a label, or None when none of them has a value.
fn known_total(m: &Matrix, l: usize, shown: &[usize]) -> Option<f64> {
    shown.iter().any(|s| m.values[l][*s].is_some()).then(|| m.total_of(l, shown))
}

/// Spans cut to `w` cells, whole spans first, the last one cut with `…`.
fn fit_spans(spans: Vec<Span<'static>>, w: u16) -> Vec<Span<'static>> {
    let mut out = vec![];
    let mut used = 0usize;
    for s in spans {
        let sw = s.width();
        if used + sw > usize::from(w) {
            let room = usize::from(w).saturating_sub(used);
            if room > 1 {
                out.push(Span::styled(trunc(&s.content, room), s.style));
            }
            break;
        }
        used += sw;
        out.push(s);
    }
    out
}

/// `4 up · 2 down · best INITC +15.34% · worst HOOLI −4.3%`.
fn diverging_summary(pts: &[Point], fmt: &NumFmt) -> String {
    let up = pts.iter().filter(|x| x.value > 0.0).count();
    let down = pts.iter().filter(|x| x.value < 0.0).count();
    let flat = pts.len() - up - down;
    let mut parts = vec![format!("{up} up"), format!("{down} down")];
    if flat > 0 {
        parts.push(format!("{flat} flat"));
    }
    if let Some(b) = pts.iter().max_by(|a, b| a.value.total_cmp(&b.value)).filter(|b| b.value > 0.0) {
        parts.push(format!("best {} {}", b.label, c2::signed(b.value, fmt)));
    }
    if let Some(w) = pts.iter().min_by(|a, b| a.value.total_cmp(&b.value)).filter(|w| w.value < 0.0) {
        parts.push(format!("worst {} {}", w.label, c2::signed(w.value, fmt)));
    }
    parts.join(" · ")
}

/// Where a row of columns goes in a plot `g` wide.
struct Slots {
    /// Cells per series in a column, and the gap after a column.
    cw: u16,
    gap: u16,
    /// Cells from one column to the next.
    gw: u16,
    /// Columns shown, from `start`.
    view: usize,
    start: usize,
    /// The plot narrowed to the columns, in the middle of the room.
    g: Rect,
}

/// The widest columns (one to six cells a series) that let `n` labels of `k`
/// series fit; the newest when none do, or the window holding the picked one.
fn slots(n: usize, k: u16, g: Rect, sel: Option<usize>) -> Slots {
    let gap = |cw: u16| if cw > 3 { 2 } else { 1 };
    let cw = (1..=6u16)
        .rev()
        .find(|cw| (n as u16).saturating_mul(k * cw + gap(*cw)) <= g.width + gap(*cw))
        .unwrap_or(1);
    let gw = k * cw + gap(cw);
    let view = usize::from((g.width + gap(cw)) / gw).clamp(1, n.max(1));
    let used = (view as u16 * gw).saturating_sub(gap(cw)).min(g.width);
    let pad = (g.width - used) / 2;
    let mut start = n.saturating_sub(view);
    if let Some(s) = sel.filter(|s| *s < n) {
        start = start.min(s).max((s + 1).saturating_sub(view));
    }
    Slots { cw, gap: gap(cw), gw, view, start, g: Rect::new(g.x + pad, g.y, used, g.height) }
}

/// The part of segment `a`–`b` inside the box `lo`..=`hi`, or None.
/// Cohen–Sutherland: an end outside moves onto the edge it is past, the
/// crossing worked out in whole numbers (`cross`), never as a float sum of
/// two huge values that cancel.
fn clip(mut a: [i64; 2], mut b: [i64; 2], lo: [i64; 2], hi: [i64; 2]) -> Option<([i64; 2], [i64; 2])> {
    let code = |p: [i64; 2]| (0..2).fold(0u8, |c, k| c | u8::from(p[k] < lo[k]) << (2 * k) | u8::from(p[k] > hi[k]) << (2 * k + 1));
    // Each move puts one coordinate on an edge; four settle any segment.
    for _ in 0..8 {
        let (ca, cb) = (code(a), code(b));
        if ca | cb == 0 {
            return Some((a, b));
        }
        if ca & cb != 0 {
            return None;
        }
        let (out, other, c) = if ca != 0 { (&mut a, b, ca) } else { (&mut b, a, cb) };
        let k = usize::from(c & 0b11 == 0);
        let edge = if c >> (2 * k) & 1 == 1 { lo[k] } else { hi[k] };
        *out = cross(*out, other, k, edge);
    }
    None
}

/// The point where segment `p`–`q` has coordinate `k` equal to `at`, which
/// lies between theirs: the other coordinate rounded, exact for any i64
/// ends, since |dy| x |a| stays under 2^128.
fn cross(p: [i64; 2], q: [i64; 2], k: usize, at: i64) -> [i64; 2] {
    let j = 1 - k;
    let d = i128::from(q[k]) - i128::from(p[k]);
    let e = i128::from(q[j]) - i128::from(p[j]);
    let a = i128::from(at) - i128::from(p[k]);
    let den = d.unsigned_abs();
    let mag = (e.unsigned_abs() * a.unsigned_abs() + den / 2) / den;
    let off = if (e < 0) ^ (a < 0) ^ (d < 0) { -(mag as i128) } else { mag as i128 };
    let mut out = [0; 2];
    out[k] = at;
    out[j] = (i128::from(p[j]) + off) as i64;
    out
}

/// A braille dot grid over a box, two dots across and four down a cell.
struct Dots {
    cols: usize,
    rows: usize,
    bits: Vec<u8>,
}

impl Dots {
    const BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

    fn new(r: Rect) -> Dots {
        let (cols, rows) = (usize::from(r.width), usize::from(r.height));
        Dots { cols, rows, bits: vec![0; cols * rows] }
    }

    fn w(&self) -> i64 {
        self.cols as i64 * 2
    }

    fn h(&self) -> i64 {
        self.rows as i64 * 4
    }

    fn set(&mut self, x: i64, y: i64) {
        self.dot(x, y);
    }

    /// Sets a dot, and gives its cell when the cell held none before.
    fn dot(&mut self, x: i64, y: i64) -> Option<usize> {
        if x < 0 || y < 0 || x >= self.w() || y >= self.h() {
            return None;
        }
        let (x, y) = (x as usize, y as usize);
        let c = (y / 4) * self.cols + x / 2;
        let was = self.bits[c];
        self.bits[c] |= Self::BITS[y % 4][x % 2];
        (was == 0).then_some(c)
    }

    /// Dots from one point to another, every step one dot. The segment is
    /// clipped to the grid first, in whole numbers, so a point far off it,
    /// as an old value settling on a new axis, costs no more than one on
    /// it, and loses nothing even at the ends of i64.
    fn line(&mut self, a: (i64, i64), b: (i64, i64)) {
        let Some(([sx, sy], [ex, ey])) = clip([a.0, a.1], [b.0, b.1], [-1, -1], [self.w(), self.h()]) else { return };
        let (sx, sy, ex, ey) = (sx as f64, sy as f64, ex as f64, ey as f64);
        let n = ((ex - sx).abs().max((ey - sy).abs()) as i64).max(1);
        for k in 0..=n {
            let x = sx + ((ex - sx) * k as f64 / n as f64).round();
            let y = sy + ((ey - sy) * k as f64 / n as f64).round();
            self.set(x as i64, y as i64);
        }
    }

    /// Clear every dot right of dot column `x`.
    fn clip_x(&mut self, x: i64) {
        for (k, b) in self.bits.iter_mut().enumerate() {
            let left = (k % self.cols) as i64 * 2;
            if left > x {
                *b = 0;
            } else if left + 1 > x {
                *b &= 0x47;
            }
        }
    }

    /// The cells with dots, over what is there.
    fn draw(&self, buf: &mut ratatui::buffer::Buffer, r: Rect, style: Style) {
        for (k, b) in self.bits.iter().enumerate().filter(|(_, b)| **b != 0) {
            let (x, y) = ((k % self.cols) as u16, (k / self.cols) as u16);
            let c = char::from_u32(0x2800 + u32::from(*b)).unwrap_or(' ');
            put(buf, r.x + x, r.y + y, &c.to_string(), 1, style);
        }
    }
}

/// Which way a change goes: its glyph and role.
#[derive(Clone, Copy)]
enum Role {
    Good,
    Bad,
    Muted,
}

impl Role {
    fn pick(self, pal: &crate::theme::Palette) -> Color {
        match self {
            Role::Good => pal.good,
            Role::Bad => pal.bad,
            Role::Muted => pal.muted,
        }
    }
}

fn updown(v: f64) -> (&'static str, Role) {
    if v > 0.0 {
        ("▲", Role::Good)
    } else if v < 0.0 {
        ("▼", Role::Bad)
    } else {
        ("=", Role::Muted)
    }
}

/// The panel's format with one decimal at most, for the one-line forms.
fn one_decimal(fmt: &NumFmt) -> NumFmt {
    match fmt.format {
        Format::Number | Format::Percent => NumFmt { format: Format::Compact, ..fmt.clone() },
        _ => fmt.clone(),
    }
}

/// The left part of a cell filled from the right: half resolution.
fn lean(eighths: usize) -> &'static str {
    match eighths {
        0 => " ",
        1..=2 => "▕",
        3..=5 => "▐",
        _ => "█",
    }
}

/// 1st, 2nd, 3rd, 4th, 11th, 21st.
fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// The places of the largest and smallest values (the first of equals).
fn extremes(v: &[f64]) -> (usize, usize) {
    let mut hi = 0;
    let mut lo = 0;
    for (k, x) in v.iter().enumerate() {
        if *x > v[hi] {
            hi = k;
        }
        if *x < v[lo] {
            lo = k;
        }
    }
    (hi, lo)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::dash::spec::Dashboard;
    use crate::dash::ui::Fetched;
    use crate::dash::ui::motion::Clock;
    use crate::theme::{Palette, Preset};
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::{Value, json};

    /// One panel on a source holding `data`, its first data at frame 100.
    pub(crate) fn one(panel: &str, data: Value) -> Dash {
        crate::views::FROZEN_NOW.with(|c| c.set(Some(1_796_500_000)));
        let spec = format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\n{panel}");
        let mut d = Dash::new(Dashboard::parse(&spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        d.clock.set(Clock { pinned: Some(100), ..Clock::default() });
        feed(&mut d, data);
        d
    }

    pub(crate) fn feed(d: &mut Dash, data: Value) {
        let result = json!({"content": [{"type": "text", "text": data.to_string()}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
    }

    pub(crate) fn at(d: &Dash, frame: u64) {
        d.clock.set(Clock { pinned: Some(frame), ..d.clock.get() });
    }

    /// The panel alone in a w×h box, as text; every background stays the
    /// terminal's own.
    pub(crate) fn draw(d: &Dash, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw_panel(f, 0, f.area())).unwrap();
        let buf = t.backend().buffer();
        assert!(buf.content().iter().all(|c| c.bg == Color::Reset), "a background was set");
        crate::dash::print_buffer(buf)
    }

    /// Braille dots drawn in anything but the track's colour: what is filled.
    pub(crate) fn filled_dots(d: &Dash, w: u16, h: u16) -> usize {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw_panel(f, 0, f.area())).unwrap();
        let track = d.palette.line;
        t.backend()
            .buffer()
            .content()
            .iter()
            .filter(|c| c.fg != track)
            .filter_map(|c| c.symbol().chars().next())
            .filter(|c| ('\u{2801}'..='\u{28ff}').contains(c))
            .map(|c| (c as u32 - 0x2800).count_ones() as usize)
            .sum()
    }

    /// The gallery panel titled `title`, at rest on its data.
    pub(crate) fn gallery(title: &str) -> Dash {
        let mut d = crate::dash::ui::motion::tests::load("gallery/gallery.toml", 100, &[title]);
        // These read the selection's caption.
        d.touch();
        d
    }

    /// The drawing without its title row, where the ping shows.
    pub(crate) fn body(s: &str) -> String {
        s.lines().skip(1).collect::<Vec<_>>().join("\n")
    }

    /// Cells drawn with any of `glyphs`.
    pub(crate) fn count(s: &str, glyphs: &str) -> usize {
        s.chars().filter(|c| glyphs.contains(*c)).count()
    }

    const BLOCKS: &str = "▁▂▃▄▅▆▇█▓▒░▀▔";

    #[test]
    fn columns_draw_at_three_sizes_with_their_numbers_in_text() {
        let d = gallery("column_chart · revenue by month");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("$48.2k"), "{w}x{h}:\n{s}");
        }
        let big = draw(&d, 160, 20);
        for needle in ["$52.1k", "$31k", "Jan", "Dec", "max Nov $52.1k", "total $506.1k"] {
            assert!(big.contains(needle), "{needle}:\n{big}");
        }
        let mid = draw(&d, 60, 20);
        assert!(mid.contains("Jan") && mid.contains("$60k┤") && count(&mid, BLOCKS) > 40, "{mid}");
        // A stack: three textures, a legend, the total over each column when it fits.
        let st = draw(&gallery("column_chart · signups by plan, stacked"), 100, 16);
        assert!(st.contains("▓ pro") && st.contains("▒ team") && st.contains('▓') && st.contains('▒'), "{st}");
        // Short and one-row boxes: the one-line form, whole words.
        let one_row = draw(&d, 40, 3);
        assert!(one_row.contains("Dec $48.2k"), "{one_row}");
    }

    #[test]
    fn negative_columns_hang_from_a_zero_rule_and_odd_data_never_lies() {
        let spec = "kind = \"column_chart\"\nlabel = \"m[].k\"\nvalue = \"m[].v\"";
        let d = one(spec, json!({"m": [{"k": "a", "v": 5}, {"k": "b", "v": -3}, {"k": "c", "v": 2}]}));
        d.hold_still();
        let s = draw(&d, 40, 12);
        assert!(s.contains('▔') && s.contains("0┤") && s.contains("-3"), "{s}");
        // Empty, not numbers, huge and wide letters.
        let empty = one(spec, json!({"m": []}));
        assert!(draw(&empty, 40, 10).contains("nothing to show"));
        let bad = one(spec, json!({"m": [{"k": "a", "v": "inf"}]}));
        let s = draw(&bad, 40, 10);
        assert!(s.contains("✕") || s.contains('—'), "{s}");
        let huge = one(spec, json!({"m": [{"k": "東京", "v": 1e300}, {"k": "大阪", "v": 1}]}));
        huge.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            let s = draw(&huge, w, h);
            assert!(!s.contains("NaN") && !s.contains("inf"), "{s}");
        }
    }

    #[test]
    fn diverging_bars_grow_both_ways_from_a_true_zero_with_signed_values() {
        let d = gallery("diverging_bar · movers, change %");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("INITC") && s.contains("+15.34%"), "{w}x{h}:\n{s}");
        }
        let s = draw(&d, 60, 12);
        assert!(s.contains("▼ −4.3% warn") && s.contains("▲ +0.95%") && s.contains("4 up · 2 down"), "{s}");
        let rule: Vec<usize> = s.lines().filter(|l| l.contains('│') && (l.contains('▲') || l.contains('▼'))).map(|l| l.chars().skip(1).position(|c| c == '│').unwrap()).collect();
        assert!(rule.windows(2).all(|w| w[0] == w[1]), "one zero rule: {s}");
        // The one-line form keeps glyph, name and sign.
        assert!(draw(&d, 60, 3).contains("▲ INITC +15.3% · ▼ HOOLI −4.3%"), "{}", draw(&d, 60, 3));
        // Odd data: empty, zero, not a number, all negative, wide letters.
        let spec = "kind = \"diverging_bar\"\nlabel = \"m[].k\"\nvalue = \"m[].v\"";
        assert!(draw(&one(spec, json!({"m": []})), 40, 8).contains("nothing to show"));
        let s = draw(&one(spec, json!({"m": [{"k": "a", "v": 0}]})), 40, 8);
        assert!(s.contains("= 0") && s.contains("1 flat"), "{s}");
        let s = draw(&one(spec, json!({"m": [{"k": "a", "v": "x"}, {"k": "b", "v": 1}]})), 40, 8);
        assert!(!s.contains("NaN"), "{s}");
        let all_down = one(spec, json!({"m": [{"k": "東京", "v": -3}, {"k": "b", "v": -1e300}]}));
        all_down.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            let s = draw(&all_down, w, h);
            assert!(!s.contains("inf") && !s.contains('▲'), "{s}");
        }
    }

    #[test]
    fn a_bar_crossing_zero_shrinks_to_the_rule_and_flips_its_glyph_there() {
        let spec = "kind = \"diverging_bar\"\nlabel = \"m[].k\"\nvalue = \"m[].v\"\nsort = \"label\"";
        let rows = |a: f64| json!({"m": [{"k": "a", "v": a}, {"k": "b", "v": 6}, {"k": "c", "v": -6}, {"k": "d", "v": 3}, {"k": "e", "v": 2}]});
        let mut d = one(spec, rows(-4.0));
        at(&d, 1000);
        let rest = draw(&d, 40, 8);
        // In: bars grow out of the rule, lands on the rest frame.
        let filled: Vec<usize> = (100..=106).map(|f| { at(&d, f); count(&draw(&d, 40, 8), "█▏▎▍▌▋▊▉▕▐") }).collect();
        assert!(filled[0] < filled[6] && filled.windows(2).all(|w| w[0] <= w[1]), "{filled:?}");
        at(&d, 106);
        assert_eq!(draw(&d, 40, 8), rest);
        // Update across zero: the glyph follows the bar, the number is the new one.
        at(&d, 200);
        feed(&mut d, rows(4.0));
        let row_a = |d: &Dash| draw(d, 40, 8).lines().nth(1).unwrap().to_string();
        assert!(row_a(&d).contains("▼ +4"), "{}", row_a(&d));
        at(&d, 203);
        assert!(row_a(&d).contains("▲ +4"), "{}", row_a(&d));
        // Reduced motion: the rest frame at once.
        let still = one(spec, rows(-4.0));
        still.hold_still();
        assert_eq!(body(&draw(&still, 40, 8)), body(&rest));
    }

    /// Braille cells with any dot.
    pub(crate) fn braille(s: &str) -> usize {
        s.chars().filter(|c| ('\u{2801}'..='\u{28ff}').contains(c)).count()
    }


    #[test]
    fn a_combo_puts_columns_on_one_axis_and_a_line_on_the_other() {
        let d = gallery("combo · revenue and margin");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("$48.2k"), "{w}x{h}:\n{s}");
        }
        let s = draw(&d, 60, 16);
        for needle in ["▓ revenue $48.2k", "● margin 31%", "$60k┤", "├34%", "30%", "Dec", "margin avg 31%"] {
            assert!(s.contains(needle), "{needle}:\n{s}");
        }
        assert!(braille(&s) > 10 && count(&s, "▓") > 30, "{s}");
        assert!(draw(&d, 60, 3).contains("revenue $48.2k ▼ 7.5% · margin 31% ▼ 2 pt"), "{}", draw(&d, 60, 3));
        // Odd data: one series is a spec error; gaps, empty and huge never panic or lie.
        assert!(Dashboard::parse("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[panel]]\ntitle = \"p\"\nsource = \"s\"\nkind = \"combo\"\nlabel = \"m[].k\"\nseries = [\"m[].a\"]").is_err());
        let spec = "kind = \"combo\"\nlabel = \"m[].k\"\nseries = [\"m[].a\", \"m[].b\"]";
        assert!(draw(&one(spec, json!({"m": []})), 40, 10).contains("nothing to show"));
        let gaps = one(spec, json!({"m": [{"k": "x", "a": 1}, {"k": "東京", "b": 2}, {"k": "z", "a": 1e300, "b": -1}]}));
        gaps.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            let s = draw(&gaps, w, h);
            assert!(!s.contains("NaN") && !s.contains("inf"), "{s}");
        }
    }

    #[test]
    fn a_line_point_far_off_its_new_axis_settles_without_stalling() {
        // Review 1: line values [1e15, 1] become [2, 1] on a refresh; the
        // old point maps far outside the new axis while it settles.
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let spec = "kind = \"combo\"\nlabel = \"m[].k\"\nseries = [\"m[].a\", \"m[].b\"]";
            let rows = |first: f64| json!({"m": [{"k": "W1", "a": 5, "b": first}, {"k": "W2", "a": 6, "b": 1}]});
            let mut d = one(spec, rows(1e15));
            at(&d, 1000);
            draw(&d, 80, 20);
            feed(&mut d, rows(2.0));
            for f in 1000..1005 {
                at(&d, f);
                draw(&d, 80, 20);
            }
            // A segment far across the grid draws what crosses it and
            // nothing else; the ends of the number line neither stall nor
            // overflow.
            let mut g = Dots::new(Rect::new(0, 0, 4, 2));
            g.line((-1_000_000_000_000_000, 3), (1_000_000_000_000_000, 3));
            let mut h = Dots::new(Rect::new(0, 0, 4, 2));
            h.line((-i64::MAX, 3), (i64::MAX, 5));
            let _ = tx.send(g.bits);
        });
        let bits = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the settle stalled");
        assert!(bits[..4].iter().all(|b| *b == 0xC0) && bits[4..].iter().all(|b| *b == 0), "{bits:?}");
        // Verify 3: from -i64::MAX to i64::MAX the clipped ends cancelled in
        // floats, and the row collapsed to one dot: [40, 00, 00, 00].
        let mut g = Dots::new(Rect::new(0, 0, 4, 2));
        g.line((-i64::MAX, 3), (i64::MAX, 3));
        assert_eq!(g.bits, [0xC0, 0xC0, 0xC0, 0xC0, 0, 0, 0, 0]);
        // A diagonal across the whole number line crosses the grid on its diagonal.
        let (mut far, mut near) = (Dots::new(Rect::new(0, 0, 4, 2)), Dots::new(Rect::new(0, 0, 4, 2)));
        far.line((-i64::MAX, -i64::MAX), (i64::MAX, i64::MAX));
        near.line((0, 0), (7, 7));
        assert_eq!(far.bits, near.bits);
    }

    /// Every kind with long and wide labels, long titles and long
    /// prefixes (the review's inputs among them), at every width from 1 to
    /// 80: nothing panics and nothing is written over the right border.
    #[test]
    fn every_kind_survives_any_width_with_long_and_wide_labels() {
        let wide = "漢".repeat(40);
        let long = "label-".repeat(13);
        let p26 = "p".repeat(26);
        let p52 = "p".repeat(52);
        let p78 = "p".repeat(78);
        let t50 = "t".repeat(50);
        let cases: Vec<(&str, String, Value)> = vec![
            ("column_chart", format!("kind = \"column_chart\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nprefix = \"{p26}\""), json!({"r": [{"k": wide, "v": 1}, {"k": long, "v": -3}, {"k": "c", "v": 1e6}]})),
            ("column_chart stacked", format!("kind = \"column_chart\"\nlabel = \"r[].k\"\nstack = true\nseries = [{{ path = \"r[].a\", title = \"{t50}\" }}, {{ path = \"r[].b\", title = \"{wide}\" }}]"), json!({"r": [{"k": wide, "a": 1, "b": 2}, {"k": long, "a": 3, "b": 4}]})),
            ("diverging_bar", format!("kind = \"diverging_bar\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nprefix = \"{p26}\""), json!({"r": [{"k": wide, "v": -10}, {"k": long, "v": 10}]})),
            ("combo", format!("kind = \"combo\"\nlabel = \"r[].k\"\nseries = [{{ path = \"r[].a\", title = \"{t50}\", prefix = \"{p26}\" }}, {{ path = \"r[].b\", title = \"{wide}\", prefix = \"{p26}\" }}]\ntarget = 3"), json!({"r": [{"k": wide, "a": 1, "b": 2}, {"k": long, "a": 3, "b": 4}]})),
            ("waterfall", format!("kind = \"waterfall\"\nitems = \"r\"\nprefix = \"{p78}\""), json!({"r": [{"step": wide, "amount": 1, "type": "start"}, {"step": long, "amount": 2}]})),
            ("depth", format!("kind = \"depth\"\nitems = \"b\"\nprefix = \"{p52}\""), json!({"b": {"symbol": wide, "bids": [[90, 5], [89, 1]], "asks": [[110, 8], [111, 2]]}})),
            ("sankey", "kind = \"sankey\"\nitems = \"r\"".into(), json!({"r": [{"source": wide, "target": long, "value": 10}, {"source": long, "target": "z", "value": 4}]})),
            ("radial", format!("kind = \"radial\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nmax = \"r[].m\"\nprefix = \"{p52}\""), json!({"r": [{"k": wide, "v": 1, "m": 2}, {"k": long, "v": 3, "m": 3}, {"k": "c", "v": 0, "m": 5}]})),
            ("radial one", format!("kind = \"radial\"\nvalue = \"v\"\nmax = 100\nprefix = \"{p52}\""), json!({"v": 40})),
            ("share_area", "kind = \"share_area\"\nlabel = \"r[].k\"\nseries = [\"r[].a\", \"r[].b\"]".into(), json!({"r": [{"k": "漢".repeat(80), "a": 2, "b": 3}]})),
            ("share_area two", format!("kind = \"share_area\"\nlabel = \"r[].k\"\nseries = [{{ path = \"r[].a\", title = \"{t50}\" }}, {{ path = \"r[].b\", title = \"{wide}\" }}]"), json!({"r": [{"k": wide, "a": 2, "b": 3}, {"k": long, "a": 1, "b": 1}]})),
            ("radar", format!("kind = \"radar\"\nlabel = \"r[].k\"\nseries = [{{ path = \"r[].a\", title = \"{t50}\" }}, {{ path = \"r[].b\", title = \"{wide}\" }}]"), json!({"r": [{"k": wide, "a": 1, "b": 2}, {"k": long, "a": 3, "b": 1}, {"k": "c", "a": 2, "b": 2}]})),
            ("range_bar", format!("kind = \"range_bar\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nlow = \"r[].lo\"\nhigh = \"r[].hi\"\nprefix = \"{p52}\""), json!({"r": [{"k": wide, "lo": 1, "v": 2, "hi": 3}, {"k": long, "lo": 0, "v": 9, "hi": 10}]})),
            ("bump", format!("kind = \"bump\"\nlabel = \"r[].k\"\nseries = [{{ path = \"r[].a\", title = \"{t50}\" }}, {{ path = \"r[].b\", title = \"{wide}\" }}]"), json!({"r": [{"k": wide, "a": 1, "b": 2}, {"k": long, "a": 3, "b": 1}]})),
            ("boxplot", format!("kind = \"boxplot\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nprefix = \"{p52}\""), json!({"r": [{"k": wide, "v": [1, 2, 3, 40]}, {"k": long, "v": [5, 6]}]})),
            ("icicle", format!("kind = \"icicle\"\nprefix = \"{p52}\""), json!([{"path": format!("{wide}/{long}"), "value": 3}, {"path": long, "value": 1}])),
        ];
        let mut broken = vec![];
        for (name, spec, data) in &cases {
            let d = one(spec, data.clone());
            d.hold_still();
            'sizes: for h in [1u16, 2, 3, 4, 5, 6, 8, 12, 20] {
                for w in 1u16..=80 {
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw(&d, w, h))) {
                        Err(e) => {
                            let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                            broken.push(format!("{name} at {w}x{h}: panics: {why}"));
                            break 'sizes;
                        }
                        Ok(s) if s.lines().next().is_some_and(|top| top.starts_with('╭') && top.ends_with('╮')) => {
                            if let Some(row) = s.lines().skip(1).take(usize::from(h) - 2).find(|l| !l.ends_with('│')) {
                                broken.push(format!("{name} at {w}x{h}: over the border: {row}\n{s}"));
                                break 'sizes;
                            }
                        }
                        Ok(_) => {}
                    }
                }
            }
        }
        assert!(broken.is_empty(), "{}", broken.join("\n"));
    }

    #[test]
    fn a_combo_grows_its_columns_then_traces_its_line() {
        let spec = "kind = \"combo\"\nlabel = \"m[].k\"\nseries = [\"m[].a\", \"m[].b\"]";
        let rows = |last: f64| {
            let m: Vec<Value> = (0..6).map(|k| json!({"k": format!("p{k}"), "a": 10 + k, "b": if k == 5 { last } else { 3.0 + k as f64 }})).collect();
            json!({ "m": m })
        };
        let mut d = one(spec, rows(9.0));
        at(&d, 1000);
        let rest = draw(&d, 50, 14);
        let frames: Vec<(usize, usize)> = (100..=106)
            .map(|f| {
                at(&d, f);
                let s = draw(&d, 50, 14);
                (count(&s, "▓▁▂▃▄▅▆▇"), braille(&s))
            })
            .collect();
        assert_eq!(frames[0].1, 0, "the line waits for the columns: {frames:?}");
        assert!(frames[0].0 > 0 && frames[2].1 < frames[6].1, "{frames:?}");
        assert!(frames.windows(2).all(|w| w[0].1 <= w[1].1), "the line only grows: {frames:?}");
        at(&d, 106);
        assert_eq!(draw(&d, 50, 14), rest);
        // An update settles and lands; reduced motion draws the rest at once.
        at(&d, 200);
        feed(&mut d, rows(1.0));
        at(&d, 1200);
        let after = draw(&d, 50, 14);
        at(&d, 200);
        assert_ne!(body(&draw(&d, 50, 14)), body(&after));
        at(&d, 203);
        assert_eq!(body(&draw(&d, 50, 14)), body(&after));
        let still = one(spec, rows(9.0));
        still.hold_still();
        assert_eq!(body(&draw(&still, 50, 14)), body(&rest));
    }

    #[test]
    fn a_waterfall_bridges_in_columns_or_rows_and_names_a_mismatch() {
        let d = gallery("waterfall · MRR movement this month");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("$48.2k"), "{w}x{h}:\n{s}");
        }
        let cols = draw(&d, 70, 14);
        for needle in ["+$12.1k", "−$3.9k", "start", "churn", "≈$30k┤", "net +$8.2k"] {
            assert!(cols.contains(needle), "{needle}:\n{cols}");
        }
        assert!(cols.contains('┈') && cols.contains('▓') && cols.contains('█'), "{cols}");
        let rows = draw(&d, 60, 8);
        for needle in ["contraction", "−$2.4k $52.1k", "end", "≈▒"] {
            assert!(rows.contains(needle), "{needle}:\n{rows}");
        }
        assert!(draw(&d, 70, 3).contains("$40k → $48.2k · +$12.1k new · −$3.9k churn"), "{}", draw(&d, 70, 3));
        // The data disagrees with itself: said in words, in the bad role.
        let spec = "kind = \"waterfall\"";
        let bad = one(spec, json!([{"name": "start", "value": 10, "total": true}, {"name": "a", "value": 5}, {"name": "end", "value": 14, "total": true}]));
        assert!(draw(&bad, 80, 12).contains("✕ the steps add up to 15, end says 14"), "{}", draw(&bad, 80, 12));
        assert!(draw(&bad, 80, 3).contains("✕ steps sum 15 not 14"), "{}", draw(&bad, 80, 3));
        // Odd data: empty, a word for a value, below zero, huge, wide letters.
        assert!(draw(&one(spec, json!([])), 40, 10).contains("nothing to show"));
        assert!(draw(&one(spec, json!([{"name": "a", "value": "x"}])), 40, 10).contains("✕"));
        let odd = one(spec, json!([{"name": "東京", "value": -5}, {"name": "b", "value": 1e300}, {"name": "c", "value": 2}]));
        odd.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20), (40, 6)] {
            let s = draw(&odd, w, h);
            assert!(!s.contains("NaN") && !s.contains("inf"), "{s}");
        }
    }

    #[test]
    fn a_bridge_builds_step_by_step_and_settles_what_changed() {
        let spec = "kind = \"waterfall\"";
        let data = |churn: f64| json!([{"name": "start", "value": 40, "total": true}, {"name": "new", "value": 12}, {"name": "churn", "value": churn}]);
        let mut d = one(spec, data(-4.0));
        at(&d, 1000);
        let rest = draw(&d, 60, 14);
        let filled: Vec<usize> = (100..=106).map(|f| { at(&d, f); count(&draw(&d, 60, 14), "█▓▒▁▂▃▄▅▆▇▀▔≈") }).collect();
        assert!(filled[0] < filled[6] && filled.windows(2).all(|w| w[0] <= w[1]), "{filled:?}");
        at(&d, 100);
        assert!(!draw(&d, 60, 14).contains('┈'), "connectors wait for their step to land");
        at(&d, 106);
        assert_eq!(draw(&d, 60, 14), rest);
        at(&d, 200);
        feed(&mut d, data(-9.0));
        at(&d, 1200);
        let after = draw(&d, 60, 14);
        at(&d, 201);
        assert_ne!(body(&draw(&d, 60, 14)), body(&after), "settling");
        at(&d, 203);
        assert_eq!(body(&draw(&d, 60, 14)), body(&after));
        let still = one(spec, data(-4.0));
        still.hold_still();
        assert_eq!(body(&draw(&still, 60, 14)), body(&rest));
    }

    #[test]
    fn depth_draws_both_sides_around_a_marked_mid_with_its_numbers() {
        let d = gallery("depth · BTC-USD order book");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("62,874.5"), "{w}x{h}:\n{s}");
        }
        let s = draw(&d, 70, 14);
        for needle in ["mid 62,874.5", "spread 0.5", "bids 230.4", "asks 208.81", "imbalance +5%", "62,824.2", "62,924.8"] {
            assert!(s.contains(needle), "{needle}:\n{s}");
        }
        assert!(s.contains('┊') && count(&s, "█") > 30 && count(&s, "▓") > 30, "{s}");
        assert!(draw(&d, 60, 3).contains("bid 230.4 ◀ 62,874.5 ▶ 208.81 ask · spread 0.5"), "{}", draw(&d, 60, 3));
        // A crossed book says so; one side, empty and odd books never panic.
        let spec = "kind = \"depth\"";
        let crossed = one(spec, json!({"bids": [[101, 1]], "asks": [[100, 2]]}));
        assert!(draw(&crossed, 70, 12).contains("✕ crossed"), "{}", draw(&crossed, 70, 12));
        assert!(draw(&one(spec, json!({"bids": [], "asks": []})), 40, 10).contains("nothing to show"));
        assert!(draw(&one(spec, json!({"bids": [[1, -2]], "asks": []})), 40, 10).contains("✕"));
        let odd = one(spec, json!({"bids": [["100", "1e300"], [99, 1]], "asks": []}));
        odd.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            let s = draw(&odd, w, h);
            assert!(!s.contains("NaN"), "{s}");
        }
    }

    #[test]
    fn a_waterfall_of_nothing_draws_without_panicking() {
        // Polish's sweep (waterfall_zero, _neg_zero, _tiny): every number 0,
        // -0.0 or 1e-308 overflowed an add while drawing.
        let spec = "kind = \"waterfall\"\nitems = \"mrr\"\nformat = \"compact\"\nprefix = \"$\"";
        let rows = |x: f64| json!({"mrr": [
            {"step": "start", "amount": 40000.0f64.min(1.0) * x, "type": "start"}, {"step": "new", "amount": x},
            {"step": "churn", "amount": x}, {"step": "end", "amount": x, "type": "end"},
        ]});
        for x in [0.0, -0.0, 1e-308] {
            let mut d = one(spec, rows(1.0));
            at(&d, 200);
            feed(&mut d, rows(x));
            for frame in [200, 202, 400] {
                at(&d, frame);
                for (w, h) in [(40, 12), (80, 50), (200, 12), (200, 50)] {
                    let s = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw(&d, w, h)));
                    assert!(s.is_ok(), "{x} at {w}x{h}@{frame} panicked");
                    let s = s.unwrap();
                    assert!(!s.contains("NaN"), "{x} at {w}x{h}@{frame}");
                    // At rest, steps of nothing draw no sliver of a bar.
                    assert!(frame < 400 || count(&s, BLOCKS) == 0 || x != 0.0, "{x} at {w}x{h}@{frame}:\n{s}");
                }
            }
        }
    }

    #[test]
    fn depth_says_its_sizes_are_the_windows_and_gives_the_books() {
        // Review 16: the header gave the window's 5 and 8 with nothing to say so.
        let d = one("kind = \"depth\"\nwindow = 2", json!({"bids": [[99, 5], [50, 500]], "asks": [[101, 8], [150, 800]]}));
        d.hold_still();
        let s = draw(&d, 100, 14);
        assert!(s.contains("bids 5 · asks 8 within 2% · book 505 / 808"), "{s}");
        assert!(s.contains("book 505 bid / 808 ask"), "{s}");
    }

    #[test]
    fn depth_reaches_both_edges_and_draws_nothing_where_there_is_no_depth() {
        // Review 6: at 60 wide the ask at the window's edge was never drawn,
        // and every empty price showed a sliver of depth.
        let d = one("kind = \"depth\"", json!({"bids": [[90, 5]], "asks": [[110, 8]]}));
        d.hold_still();
        for w in [40, 59, 60, 61, 80, 121] {
            let s = draw(&d, w, 14);
            assert!(count(&s, "█") >= 4 && count(&s, "▓") >= 8, "a side is missing at {w}:\n{s}");
            assert!(!s.contains('▁'), "depth drawn where there is none at {w}:\n{s}");
            let cols: Vec<usize> = s.lines().filter_map(|l| l.chars().position(|c| c == '┊')).collect();
            assert!(cols.len() >= 8 && cols.iter().all(|c| *c == cols[0]), "the mid keeps its own column at {w}:\n{s}");
        }
    }

    #[test]
    fn depth_traces_out_from_the_mid_and_settles() {
        let spec = "kind = \"depth\"";
        let book = |top: f64| json!({"bids": [[99.5, top], [99, 2], [98, 3]], "asks": [[100.5, 1], [101, 2], [102, 3]]});
        let mut d = one(spec, book(1.0));
        at(&d, 1000);
        let rest = draw(&d, 60, 14);
        let edge = |s: &str| s.lines().nth(9).map(|l| l.chars().nth(5).unwrap_or(' ')).unwrap_or(' ');
        at(&d, 100);
        let first = draw(&d, 60, 14);
        assert_eq!(edge(&first), ' ', "the far bids wait: {first}");
        assert_ne!(edge(&rest), ' ', "{rest}");
        let filled: Vec<usize> = (100..=106).map(|f| { at(&d, f); count(&draw(&d, 60, 14), "█▓▁▂▃▄▅▆▇") }).collect();
        assert!(filled.windows(2).all(|w| w[0] <= w[1]) && filled[0] < filled[6], "{filled:?}");
        at(&d, 106);
        assert_eq!(draw(&d, 60, 14), rest);
        at(&d, 200);
        feed(&mut d, book(4.0));
        at(&d, 1200);
        let after = draw(&d, 60, 14);
        at(&d, 201);
        assert_ne!(body(&draw(&d, 60, 14)), body(&after));
        at(&d, 203);
        assert_eq!(body(&draw(&d, 60, 14)), body(&after));
        let still = one(spec, book(1.0));
        still.hold_still();
        assert_eq!(body(&draw(&still, 60, 14)), body(&rest));
    }

    #[test]
    fn a_sankey_draws_bands_between_stages_or_lists_its_flows() {
        let d = gallery("sankey · visits to plans this week");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("Signup"), "{w}x{h}:\n{s}");
        }
        let wide = draw(&d, 100, 16);
        for needle in ["Google 6k", "Signup 7.9k", "Pro 1.7k", "12.1k in · 4 stages · top Signup → Free 63%"] {
            assert!(wide.contains(needle), "{needle}:\n{wide}");
        }
        assert!(braille(&wide) > 200 && wide.contains('█'), "{wide}");
        let list = draw(&d, 40, 8);
        assert!(list.contains("Signup → Free 4.9k · 63%"), "{list}");
        assert!(draw(&d, 70, 3).contains("12.1k in · 4 stages · top Signup → Free 63%"), "{}", draw(&d, 70, 3));
        // Odd data: a loop is left out and said, a negative flow is refused,
        // a missing end, empty, wide letters and huge values never panic.
        let spec = "kind = \"sankey\"";
        let flow = |a: &str, b: &str, v: f64| json!({"source": a, "target": b, "value": v});
        let looped = one(spec, json!([flow("a", "b", 5.0), flow("b", "c", 3.0), flow("c", "a", 1.0)]));
        assert!(draw(&looped, 90, 12).contains("1 looping flow left out"), "{}", draw(&looped, 90, 12));
        assert!(draw(&one(spec, json!([flow("a", "b", -1.0)])), 60, 8).contains("✕"));
        assert!(draw(&one(spec, json!([{"source": "a", "value": 1}])), 60, 8).contains("✕"));
        assert!(draw(&one(spec, json!([])), 40, 8).contains("nothing to show"));
        let odd = one(spec, json!([flow("東京", "大阪", 1e300), flow("大阪", "x", 0.0), flow("a", "a", 2.0)]));
        odd.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20), (90, 12)] {
            let s = draw(&odd, w, h);
            assert!(!s.contains("NaN") && !s.contains("inf"), "{s}");
        }
    }

    #[test]
    fn a_sankey_says_when_a_node_sends_out_other_than_it_takes_in() {
        let braille = |s: &str| s.chars().filter(|c| ('\u{2801}'..='\u{28ff}').contains(c)).count();
        // Review 9: Y took in 10 and sent out 100, and read only `Y 100`.
        let d = one("kind = \"sankey\"", json!([{"from": "X", "to": "Y", "value": 10}, {"from": "Y", "to": "Z", "value": 100}]));
        d.hold_still();
        let s = draw(&d, 60, 14);
        assert!(s.contains("Y 10 in · 100 out") && s.contains("Y in 10 ≠ out 100"), "{s}");
        // A balanced middle node keeps one number.
        let d = one("kind = \"sankey\"", json!([{"from": "X", "to": "Y", "value": 0.1}, {"from": "W", "to": "Y", "value": 0.2}, {"from": "Y", "to": "Z", "value": 0.3}]));
        d.hold_still();
        let s = draw(&d, 60, 14);
        assert!(!s.contains('≠') && !s.contains(" out"), "{s}");
        // Review 9: a flow of 0 drew a band between two nodes, with hits along it.
        let d = one("kind = \"sankey\"", json!([{"from": "X", "to": "Y", "value": 0}]));
        d.hold_still();
        let s = draw(&d, 60, 14);
        assert_eq!(braille(&s), 0, "{s}");
        assert!(!s.contains("top X"), "{s}");
        let hits = d.hits.borrow();
        assert!(hits.iter().all(|(r, _)| !(20..40).contains(&r.x)), "no hits along a band of nothing: {hits:?}");
    }

    #[test]
    fn a_bump_leads_with_the_latest_period_and_dates_an_old_rank() {
        // Review 10: the footer said `leader a` though only B ranked in W2.
        let spec = "kind = \"bump\"\nlabel = \"m[].t\"\nseries = [\"m[].a\", \"m[].b\"]";
        let d = one(spec, json!({"m": [{"t": "W1", "a": 100, "b": 20}, {"t": "W2", "b": 30}]}));
        d.hold_still();
        for (w, h) in [(60, 10), (60, 3), (30, 8)] {
            let s = draw(&d, w, h);
            assert!(!s.contains("leader a"), "{w}x{h}:\n{s}");
            assert!(s.contains("a #1 in W1"), "{w}x{h}:\n{s}");
        }
        assert!(draw(&d, 60, 10).contains("leader b"), "{}", draw(&d, 60, 10));
    }

    #[test]
    fn a_crowded_sankey_lists_its_flows_and_hits_follow_the_ink() {
        use crate::dash::ui::Hit;
        // Review 15: 24 sources into one sink overran the box at 60 wide, ten never shown.
        let rows: Vec<Value> = (1..=24).map(|k| json!({"from": format!("Source{k:02}"), "to": "Sink", "value": 1})).collect();
        let d = one("kind = \"sankey\"", Value::Array(rows));
        d.hold_still();
        let s = draw(&d, 60, 20);
        assert!(s.contains("Source01 → Sink") && !s.contains('█'), "a stage that cannot fit lists the flows:\n{s}");
        // Review 15: hits covered only each band's middle line, and a node picked its first link.
        let d = one("kind = \"sankey\"", json!([{"from": "A", "to": "B", "value": 30}, {"from": "A", "to": "C", "value": 10}]));
        d.hold_still();
        let s = draw(&d, 60, 14);
        let hits = d.hits.borrow();
        let cells = |k: usize| hits.iter().filter(|(r, h)| *h == Hit::Item(0, k) && r.width == 1 && r.height == 1).count();
        let ink = s.chars().filter(|c| ('\u{2801}'..='\u{28ff}').contains(c)).count();
        assert!(cells(0) + cells(1) >= ink, "every painted band cell is a hit: {} + {} of {ink}\n{s}", cells(0), cells(1));
        assert!(cells(0) > cells(1) && cells(1) > 0, "each band's own cells");
        // Nodes are items of their own, after the flows: A, B and C.
        let nodes: Vec<usize> = hits.iter().filter_map(|(_, h)| match h { Hit::Item(0, k) if *k >= 2 => Some(*k), _ => None }).collect();
        assert!([2, 3, 4].iter().all(|k| nodes.contains(k)), "{nodes:?}");
        drop(hits);
        let data = d.panels[0].data.clone().unwrap();
        assert_eq!(d.data_caption(0, &data, 2).unwrap(), "A · out 40 to 2 flows");
        assert_eq!(d.data_caption(0, &data, 3).unwrap(), "B · in 30 from A");
    }

    #[test]
    fn a_ring_whose_percent_overflows_says_out_of_range() {
        // Verify 6: 1e308 of 1e-308 drew inf% beside a full ring.
        let d = one("kind = \"radial\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nmax = \"r[].max\"", json!({"r": [{"k": "Move", "v": 1e308, "max": 1e-308}]}));
        d.hold_still();
        for (w, h) in [(60, 12), (60, 3), (30, 1)] {
            let s = draw(&d, w, h);
            assert!(!s.contains("inf") && s.contains("out of range"), "{w}x{h}\n{s}");
        }
    }

    #[test]
    fn a_ring_past_its_max_can_cross_a_line_past_full() {
        // Review 17: the alarm read the fill, capped at 100%, so 150 of 100 never crossed warn = 120.
        let d = one("kind = \"radial\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nmax = \"r[].max\"\nwarn = 120", json!({"r": [{"k": "Move", "v": 150, "max": 100}]}));
        let watch = d.charts2_watch(0);
        assert_eq!(watch[0].1, Some(150.0), "{watch:?}");
    }

    #[test]
    fn a_printed_sankey_shorter_than_its_flow_list_still_draws() {
        // QA: the gallery printed at 160 wide panicked: print asks for a row per flow, and a short panel has fewer.
        let flows: Vec<_> = (0..12).map(|k| json!({"from": format!("S{k}"), "to": "Signup", "value": 10 + k})).collect();
        let mut d = one("kind = \"sankey\"", json!(flows));
        d.print = true;
        for h in [4, 6, 9, 12, 19] {
            let s = draw(&d, 160, h);
            assert!(s.contains("S11"), "height {h}\n{s}");
        }
    }

    #[test]
    fn print_lists_a_sankeys_flows_and_a_bumps_ranks_by_period() {
        // Review 20: at 90 wide, print gave node totals and one flow, not the 46% and 54% shares.
        let flows = json!([
            {"from": "Search", "to": "Signup", "value": 60}, {"from": "Referral", "to": "Signup", "value": 40},
            {"from": "Signup", "to": "Basic", "value": 46}, {"from": "Signup", "to": "Pro", "value": 54},
        ]);
        let mut d = one("kind = \"sankey\"", flows);
        d.print = true;
        let s = draw(&d, 90, d.natural_height(0) + 2);
        for flow in ["Search → Signup 60 · 100%", "Signup → Pro 54 · 54%", "Signup → Basic 46 · 46%", "Referral → Signup 40 · 100%"] {
            assert!(s.contains(flow), "{flow}\n{s}");
        }
        assert!(s.contains('⣿') || s.contains('█'), "the plot stays above the list\n{s}");
        // Review 20: A [7,2,4] and B [1,5,3] over W1 to W3 printed no ranks by period.
        let spec = "kind = \"bump\"\nlabel = \"m[].t\"\nseries = [\"m[].A\", \"m[].B\"]";
        let mut d = one(spec, json!({"m": [{"t": "W1", "A": 7, "B": 1}, {"t": "W2", "A": 2, "B": 5}, {"t": "W3", "A": 4, "B": 3}]}));
        d.print = true;
        let s = draw(&d, 90, d.natural_height(0) + 2);
        let row = |name: &str| s.lines().find(|l| l.starts_with(&format!("│{name} ")) && l.contains('#')).unwrap_or_else(|| panic!("{name}\n{s}")).to_string();
        assert!(s.lines().any(|l| l.contains("W1  W2  W3")), "{s}");
        assert!(row("A").contains("#1  #2  #1") && row("B").contains("#2  #1  #2"), "{s}");
        // Not printing: the plot alone.
        d.print = false;
        assert!(!draw(&d, 90, 16).contains("W1  W2  W3"));
    }

    #[test]
    fn a_range_past_its_line_says_warn_or_bad_beside_its_value_at_rest() {
        // Review 21: Sensor = 70 on 0 to 100 with warn = 50 and bad = 90 printed no word.
        let spec = "kind = \"range_bar\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nlow = \"r[].lo\"\nhigh = \"r[].hi\"\nwarn = 50\nbad = 90";
        let d = one(spec, json!({"r": [{"k": "Sensor", "lo": 0, "v": 70, "hi": 100}, {"k": "Probe", "lo": 0, "v": 95, "hi": 100}, {"k": "Fan", "lo": 0, "v": 20, "hi": 100}]}));
        d.hold_still();
        let mut t = Terminal::new(TestBackend::new(90, 8)).unwrap();
        t.draw(|f| d.draw_panel(f, 0, f.area())).unwrap();
        let buf = t.backend().buffer().clone();
        let s = crate::dash::print_buffer(&buf);
        let row = |name: &str| s.lines().position(|l| l.contains(name)).unwrap_or_else(|| panic!("{name}\n{s}"));
        assert!(s.lines().nth(row("Sensor")).unwrap().contains("70 warn"), "{s}");
        assert!(s.lines().nth(row("Probe")).unwrap().contains("95 bad"), "{s}");
        let fan = s.lines().nth(row("Fan")).unwrap();
        assert!(!fan.contains("warn") && !fan.contains("bad"), "{s}");
        // The value takes the line's colour, as on every kind.
        let line = s.lines().nth(row("Sensor")).unwrap();
        let x = line.chars().take_while(|c| *c != '7').count() as u16;
        assert_eq!(buf[(x, row("Sensor") as u16)].fg, d.palette.warn, "{s}");
        // The one-line form says it too.
        assert!(draw(&d, 30, 1).contains("70 warn"), "{}", draw(&d, 30, 1));
    }

    #[test]
    fn a_sankey_of_600_flows_lays_out_once_at_rest_and_repaints_a_pick() {
        use crossterm::event::{KeyCode, KeyEvent};
        // Review 22: 600 flows laid out and drew every band again each frame,
        // at rest and on every hover. Counted, not timed.
        let links: Vec<Value> = (0..20).flat_map(|a| (0..30).map(move |b| json!({"from": format!("S{a}"), "to": format!("T{b}"), "value": 1 + (a * 7 + b * 3) % 11}))).collect();
        let mut d = one("kind = \"sankey\"", Value::Array(links));
        d.hold_still();
        let accent = |d: &Dash, w: u16| {
            let mut t = Terminal::new(TestBackend::new(w, 40)).unwrap();
            t.draw(|f| d.draw_panel(f, 0, f.area())).unwrap();
            t.backend().buffer().content().iter().filter(|c| c.fg == d.palette.accent && c.symbol().chars().all(|c| ('\u{2801}'..='\u{28ff}').contains(&c))).count()
        };
        assert!(draw(&d, 160, 40).contains('⣿'), "bands, not the list");
        let made = d.charts.made.get();
        assert!(made >= 1, "the first draw at rest makes the layout");
        let mut picked = vec![];
        for t in 0..6 {
            d.key(KeyEvent::from(KeyCode::Down));
            at(&d, 200 + t);
            picked.push(accent(&d, 160));
        }
        assert_eq!(d.charts.made.get(), made, "picks and ticks reuse it");
        assert!(picked.iter().all(|n| *n > 0), "and the picked band still draws in the accent: {picked:?}");
        draw(&d, 150, 40);
        assert_eq!(d.charts.made.get(), made + 1, "a new size lays out again");
    }

    #[test]
    fn a_share_area_leaves_a_point_with_no_total_empty_at_any_width() {
        use crate::dash::ui::Hit;
        // Review 23: 50/50, zero, 50/50 showed a gap at 60 wide and lost it at 59.
        let spec = "kind = \"share_area\"\nlabel = \"m[].t\"\nseries = [\"m[].a\", \"m[].b\"]";
        let d = one(spec, json!({"m": [{"t": "W1", "a": 50, "b": 50}, {"t": "W2", "a": 0, "b": 0}, {"t": "W3", "a": 50, "b": 50}]}));
        d.hold_still();
        for w in 40..=80u16 {
            let s = draw(&d, w, 12);
            let plot: Vec<Vec<char>> = s.lines().skip(2).take(7).map(|l| l.chars().collect()).collect();
            let (x0, x1) = (6, usize::from(w) - 2);
            let blank = |x: usize| plot.iter().all(|row| row[x] == ' ');
            let mid = x0 + (x1 - x0) / 2;
            assert!(blank(mid) && !blank(x0) && !blank(x1 - 1), "{w}: W2 empty, W1 and W3 full\n{s}");
            // The gap is W2's: hovering it names W2.
            let hits = d.hits.borrow();
            assert!(hits.iter().any(|(r, h)| *h == Hit::Item(0, 1) && r.x == mid as u16), "{w}: the gap's hit\n{s}");
        }
        let data = d.panels[0].data.clone().unwrap();
        assert_eq!(d.data_caption(0, &data, 1).unwrap(), "W2 · a 0 · b 0 · a total of 0 has no shares");
        // Verify 4: among 100 points, every column sampled past W2 and filled.
        let pts: Vec<Value> = (1..=100).map(|k| if k == 2 { json!({"t": "W2", "a": 0, "b": 0}) } else { json!({"t": format!("W{k}"), "a": 50, "b": 50}) }).collect();
        let dense = one(spec, json!({ "m": pts }));
        dense.hold_still();
        for w in [59u16, 60] {
            let s = draw(&dense, w, 12);
            let plot: Vec<Vec<char>> = s.lines().skip(2).take(7).map(|l| l.chars().collect()).collect();
            let gaps: Vec<usize> = (6..usize::from(w) - 2).filter(|&x| plot.iter().all(|row| row[x] == ' ')).collect();
            assert_eq!(gaps.len(), 1, "{w}: one column for W2\n{s}");
            let hits = dense.hits.borrow();
            assert!(hits.iter().any(|(r, h)| *h == Hit::Item(0, 1) && usize::from(r.x) == gaps[0]), "{w}: the gap names W2\n{s}");
        }
        assert_eq!(d.data_caption(0, &data, 0).unwrap(), "W1 · a 50% · b 50% · of 100");
    }

    #[test]
    fn a_picked_sankey_band_is_hit_only_where_its_reveal_has_drawn() {
        use crate::dash::ui::Hit;
        // Verify 5: during the entrance, the picked band claimed its whole
        // path and left 649 blank braille cells that answered the pointer.
        let d = one("kind = \"sankey\"", json!([{"from": "Left", "to": "Right", "value": 5}]));
        let mut seen = 0;
        for frame in 100..=106 {
            at(&d, frame);
            let mut t = Terminal::new(TestBackend::new(80, 20)).unwrap();
            t.draw(|f| d.draw_panel(f, 0, f.area())).unwrap();
            let buf = t.backend().buffer().clone();
            for (r, _) in d.hits.borrow().iter().filter(|(r, h)| *h == Hit::Item(0, 0) && r.width == 1 && r.height == 1) {
                let c = buf[(r.x, r.y)].symbol().chars().next().unwrap_or(' ');
                assert!(('\u{2801}'..='\u{28ff}').contains(&c), "frame {frame}: a hit on {c:?} at {},{}", r.x, r.y);
                seen += 1;
            }
        }
        assert!(seen > 0, "the band is hit where it is drawn");
    }

    #[test]
    fn a_sankey_grows_its_nodes_then_traces_its_bands() {
        let spec = "kind = \"sankey\"";
        let data = |v: f64| json!([{"source": "a", "target": "b", "value": v}, {"source": "a", "target": "c", "value": 4}, {"source": "b", "target": "d", "value": 2}]);
        let mut d = one(spec, data(6.0));
        at(&d, 1000);
        let rest = draw(&d, 80, 14);
        let dots: Vec<usize> = (100..=106).map(|f| { at(&d, f); braille(&draw(&d, 80, 14)) }).collect();
        let nodes: Vec<usize> = (100..=106).map(|f| { at(&d, f); count(&draw(&d, 80, 14), "█") }).collect();
        assert_eq!(dots[0], 0, "bands wait for the nodes: {dots:?}");
        assert!(nodes[0] > 0 && nodes[0] < nodes[6], "{nodes:?}");
        assert!(dots.windows(2).all(|w| w[0] <= w[1]) && dots[3] < dots[6], "{dots:?}");
        at(&d, 106);
        assert_eq!(draw(&d, 80, 14), rest);
        at(&d, 200);
        feed(&mut d, data(9.0));
        at(&d, 1200);
        let after = draw(&d, 80, 14);
        at(&d, 201);
        assert_ne!(body(&draw(&d, 80, 14)), body(&after), "settling");
        at(&d, 203);
        assert_eq!(body(&draw(&d, 80, 14)), body(&after));
        let still = one(spec, data(6.0));
        still.hold_still();
        assert_eq!(body(&draw(&still, 80, 14)), body(&rest));
    }

    #[test]
    fn radial_rings_fill_clockwise_with_their_numbers_beside() {
        let d = gallery("radial · activity rings today");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("70%"), "{w}x{h}:\n{s}");
        }
        let wide = draw(&d, 80, 14);
        for needle in ["● Move 420 / 600 70%", "● Exercise 27 / 60 45%", "● Stand 12 / 12 100% ✓", "3 rings · 1 full · lowest Exercise 45%"] {
            assert!(wide.contains(needle), "{needle}:\n{wide}");
        }
        assert!(braille(&wide) > 60, "{wide}");
        let rows = draw(&d, 26, 8);
        assert!(rows.contains("Exercise ▰") && rows.contains("45%"), "{rows}");
        assert!(draw(&d, 80, 3).contains("Move 420 / 600 70% · Exercise 27 / 60 45% · Stand 12 / 12 100% ✓"), "{}", draw(&d, 80, 3));
        // One ring: its percent in the middle, pips in one row.
        let spec = "kind = \"radial\"\nvalue = \"v\"\nmax = 600";
        let one_ring = one(spec, json!({"v": 599.6}));
        let s = draw(&one_ring, 50, 12);
        assert!(s.contains("99%") && !s.contains("100%"), "never rounds up to full: {s}");
        assert!(draw(&one_ring, 50, 3).contains("▰▰▰▰▰▰▰▰▰▱ 99%"), "{}", draw(&one_ring, 50, 3));
        // Odd data: over the max fills it, no max, a negative, empty, huge.
        let over = one(spec, json!({"v": 900}));
        assert!(draw(&over, 50, 12).contains("150%"), "{}", draw(&over, 50, 12));
        assert!(draw(&one("kind = \"radial\"\nvalue = \"v\"\nmax = 0", json!({"v": 1})), 50, 12).contains("—"));
        assert!(draw(&one(spec, json!({"v": -1})), 50, 8).contains("✕"));
        let odd = one("kind = \"radial\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"", json!({"r": [{"k": "東京", "v": 1e300}, {"k": "b", "v": 0}]}));
        odd.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            let s = draw(&odd, w, h);
            assert!(!s.contains("NaN") && !s.contains("inf"), "{s}");
        }
    }

    /// The text of every bold cell, a line per row.
    fn bold(d: &Dash, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw_panel(f, 0, f.area())).unwrap();
        let buf = t.backend().buffer();
        (0..h)
            .map(|y| (0..w).map(|x| &buf[(x, y)]).filter(|c| c.modifier.contains(Modifier::BOLD)).map(|c| c.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_ring_that_changes_alone_flashes_its_numbers_for_300_ms() {
        let spec = "kind = \"radial\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nmax = \"r[].m\"";
        let data = |stand: u32| json!({"r": [{"k": "Move", "v": 420, "m": 600}, {"k": "Exercise", "v": 27, "m": 60}, {"k": "Stand", "v": stand, "m": stand}]});
        for (w, h) in [(60, 12), (60, 6)] {
            let mut d = one(spec, data(12));
            assert!(draw(&d, w, h).contains(if h == 6 { '▰' } else { '●' }), "{}", draw(&d, w, h));
            at(&d, 200);
            feed(&mut d, data(16));
            // Disk and legend, or a row per ring: the new digits go bold, from the first that changed.
            assert!(bold(&d, w, h).contains("6 / 16 100%"), "{w}x{h} at once:\n{}", bold(&d, w, h));
            at(&d, 202);
            assert!(bold(&d, w, h).contains("6 / 16 100%"), "{w}x{h} still at 200 ms");
            at(&d, 203);
            assert!(!bold(&d, w, h).contains("16"), "{w}x{h} plain after 300 ms:\n{}", bold(&d, w, h));
            // Every ring changing at once is a new picture: nothing flashes.
            at(&d, 300);
            feed(&mut d, json!({"r": [{"k": "Move", "v": 430, "m": 600}, {"k": "Exercise", "v": 30, "m": 60}, {"k": "Stand", "v": 17, "m": 17}]}));
            assert!(!bold(&d, w, h).contains("/ 1"), "{w}x{h} no flash when all change:\n{}", bold(&d, w, h));
        }
    }

    #[test]
    fn rings_sweep_from_twelve_and_settle_to_a_change() {
        let spec = "kind = \"radial\"\nvalue = \"v\"\nmax = 100";
        let mut d = one(spec, json!({"v": 75}));
        at(&d, 1000);
        let rest = draw(&d, 50, 14);
        let dots: Vec<usize> = (100..=105).map(|f| { at(&d, f); filled_dots(&d, 50, 14) }).collect();
        assert!(dots.windows(2).all(|w| w[0] <= w[1]) && dots[0] < dots[4], "{dots:?}");
        at(&d, 104);
        assert_eq!(draw(&d, 50, 14), rest);
        at(&d, 200);
        feed(&mut d, json!({"v": 40}));
        at(&d, 1200);
        let after = draw(&d, 50, 14);
        at(&d, 201);
        assert_ne!(body(&draw(&d, 50, 14)), body(&after), "settling");
        at(&d, 203);
        assert_eq!(body(&draw(&d, 50, 14)), body(&after));
        let still = one(spec, json!({"v": 75}));
        still.hold_still();
        assert_eq!(body(&draw(&still, 50, 14)), body(&rest));
    }

    #[test]
    fn a_share_area_fills_every_column_to_the_whole_with_shares_in_text() {
        let d = gallery("share_area · visits by channel, share");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("36%"), "{w}x{h}:\n{s}");
        }
        let s = draw(&d, 80, 14);
        for needle in ["█ organic 36% ▼", "▓ paid 30% ▲", "░ referral 7% ▼", "100%┤", "W1", "W12", "organic ▼ −15 pts since W1"] {
            assert!(s.contains(needle), "{needle}:\n{s}");
        }
        // Every column is full: no blank cell inside the plot.
        let plot: Vec<&str> = s.lines().skip(3).take(8).collect();
        assert!(plot.iter().all(|l| !l.chars().skip(6).take(70).any(|c| c == ' ')), "{s}");
        assert!(draw(&d, 80, 3).contains("organic 36% ▼ · paid 30% ▲ · social 24% ▲ · referral 7% ▼"), "{}", draw(&d, 80, 3));
        // Odd data: a negative part, a point with nothing, one point, empty.
        let spec = "kind = \"share_area\"\nlabel = \"r[].k\"\nseries = [\"r[].a\", \"r[].b\"]";
        assert!(draw(&one(spec, json!({"r": [{"k": "x", "a": -1, "b": 2}]})), 60, 10).contains("✕"));
        let gap = one(spec, json!({"r": [{"k": "x", "a": 1, "b": 3}, {"k": "y", "a": 0, "b": 0}, {"k": "z", "a": 1, "b": 0}]}));
        gap.hold_still();
        let s = draw(&gap, 60, 12);
        assert!(s.contains("a 100%") && s.contains("b 0%"), "{s}");
        assert!(draw(&one(spec, json!({"r": [{"k": "x", "a": 1, "b": 199}]})), 60, 12).contains("a <1%"));
        assert!(draw(&one(spec, json!({"r": []})), 40, 8).contains("nothing to show"));
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            let s = draw(&gap, w, h);
            assert!(!s.contains("NaN"), "{s}");
        }
    }

    #[test]
    fn a_share_area_splits_a_huge_whole_and_cuts_its_shares() {
        let spec = "kind = \"share_area\"\nlabel = \"r[].k\"\nseries = [\"r[].a\", \"r[].b\"]";
        // Review 7: two parts of 1e308 overflowed the whole to ∞ and drew as 0% and 0%.
        let d = one(spec, json!({"r": [{"k": "W1", "a": 1e308, "b": 1e308}]}));
        d.hold_still();
        let s = draw(&d, 60, 12);
        assert!(s.contains("a 50%") && s.contains("b 50%") && count(&s, "█") > 20 && count(&s, "▓") > 20, "{s}");
        let data = d.panels[0].data.clone().unwrap();
        let cap = d.data_caption(0, &data, 0).unwrap();
        assert_eq!(cap, "W1 · a 50% · b 50% · of a total too large to add up");
        let json = crate::dash::charts_model::json(&data, &NumFmt::default());
        assert!(!json.to_string().contains('∞'), "{json}");
        // Review 7: 29.9 and 70.1 read 30% and 70%; shares are cut, never rounded up.
        let d = one(spec, json!({"r": [{"k": "W1", "a": 29.9, "b": 70.1}]}));
        d.hold_still();
        let s = draw(&d, 60, 12);
        assert!(s.contains("a 29%") && s.contains("b 70%") && s.contains("largest b 70%"), "{s}");
        let data = d.panels[0].data.clone().unwrap();
        assert_eq!(d.data_caption(0, &data, 0).unwrap(), "W1 · a 29% · b 70% · of 100");
        // Verify 4: [1e308, 1] read 100% beside <1%: 1e308 + 1 is 1e308, so a looked like the whole.
        let d = one(spec, json!({"r": [{"k": "W1", "a": 1e308, "b": 1}]}));
        d.hold_still();
        let s = draw(&d, 60, 12);
        let legend = s.lines().nth(1).unwrap();
        assert!(legend.contains("a 99%") && legend.contains("b <1%") && !legend.contains("100%"), "{s}");
    }

    #[test]
    fn share_bands_trace_in_together_and_settle_to_a_change() {
        let spec = "kind = \"share_area\"\nlabel = \"r[].k\"\nseries = [\"r[].a\", \"r[].b\"]";
        let data = |a: f64| json!({"r": [{"k": "x", "a": 1, "b": 1}, {"k": "y", "a": a, "b": 1}]});
        let mut d = one(spec, data(1.0));
        at(&d, 1000);
        let rest = draw(&d, 60, 14);
        let ink: Vec<usize> = (100..=104).map(|f| { at(&d, f); count(&draw(&d, 60, 14), "█▓") }).collect();
        assert!(ink.windows(2).all(|w| w[0] < w[1]), "left to right, every frame: {ink:?}");
        at(&d, 104);
        assert_eq!(draw(&d, 60, 14), rest);
        at(&d, 200);
        feed(&mut d, data(3.0));
        at(&d, 1200);
        let after = draw(&d, 60, 14);
        at(&d, 201);
        assert_ne!(body(&draw(&d, 60, 14)), body(&after), "settling");
        at(&d, 203);
        assert_eq!(body(&draw(&d, 60, 14)), body(&after));
        let still = one(spec, data(1.0));
        still.hold_still();
        assert_eq!(body(&draw(&still, 60, 14)), body(&rest));
    }

    #[test]
    fn a_radar_draws_a_shape_per_series_over_a_muted_web_with_every_value() {
        let d = gallery("radar · product scores, out of 10");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("quality") && s.contains(" 9"), "{w}x{h}:\n{s}");
        }
        let wide = draw(&d, 90, 18);
        for needle in ["quality", "support", "● ours", "▲ rival", "cost          3        6", "ours best quality 9 · worst cost 3"] {
            assert!(wide.contains(needle), "{needle}:\n{wide}");
        }
        assert!(braille(&wide) > 80 && wide.contains('●') && wide.contains('▲'), "{wide}");
        let narrow = draw(&d, 44, 18);
        assert!(narrow.contains("● ours  ▲ rival") && narrow.contains("speed") && !narrow.contains("cost          3"), "{narrow}");
        assert!(draw(&d, 60, 3).contains("best quality 9 · worst cost 3"), "{}", draw(&d, 60, 3));
        // One series names each axis with its value; grids of every kind draw.
        let spec = "kind = \"radar\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"";
        let rows = json!({"r": [{"k": "a", "v": 4}, {"k": "b", "v": 2}, {"k": "c", "v": 3}, {"k": "d", "v": 5}]});
        let s = draw(&one(spec, rows.clone()), 50, 16);
        assert!(s.contains("a 4") && s.contains("d 5"), "{s}");
        for grid in ["circle", "none"] {
            let g = one(&format!("{spec}\ngrid = \"{grid}\""), rows.clone());
            assert!(braille(&draw(&g, 50, 16)) > 10, "{grid}");
        }
        // Odd data: two axes are a list, a negative is refused, empty, wide letters.
        let two = one(spec, json!({"r": [{"k": "a", "v": 1}, {"k": "b", "v": 2}]}));
        assert!(draw(&two, 50, 12).contains("a · v 1"), "{}", draw(&two, 50, 12));
        assert!(draw(&one(spec, json!({"r": [{"k": "a", "v": -1}]})), 50, 8).contains("✕"));
        assert!(draw(&one(spec, json!({"r": []})), 40, 8).contains("nothing to show"));
        let odd = one(spec, json!({"r": [{"k": "東京", "v": 1e300}, {"k": "b", "v": 0}, {"k": "c", "v": 0}]}));
        odd.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            assert!(!draw(&odd, w, h).contains("NaN"));
        }
    }

    #[test]
    fn a_radar_shows_its_web_first_then_grows_its_shapes_from_the_centre() {
        let spec = "kind = \"radar\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nmax = 10";
        let data = |a: f64| json!({"r": [{"k": "a", "v": a}, {"k": "b", "v": 8}, {"k": "c", "v": 6}, {"k": "d", "v": 9}, {"k": "e", "v": 7}]});
        let mut d = one(spec, data(8.0));
        at(&d, 1000);
        let rest = draw(&d, 60, 16);
        at(&d, 100);
        let first = draw(&d, 60, 16);
        assert!(braille(&first) > 10 && !first.contains('●'), "the web stands, the shape waits: {first}");
        // Growing: more of the shape a frame (the rest frame trades dots for vertex marks).
        let ink: Vec<usize> = (100..=103).map(|f| { at(&d, f); filled_dots(&d, 60, 16) }).collect();
        assert!(ink.windows(2).all(|w| w[0] < w[1]), "{ink:?}");
        at(&d, 104);
        assert_eq!(draw(&d, 60, 16), rest);
        at(&d, 200);
        feed(&mut d, data(2.0));
        at(&d, 1200);
        let after = draw(&d, 60, 16);
        at(&d, 201);
        assert_ne!(body(&draw(&d, 60, 16)), body(&after), "settling");
        at(&d, 203);
        assert_eq!(body(&draw(&d, 60, 16)), body(&after));
        let still = one(spec, data(8.0));
        still.hold_still();
        assert_eq!(body(&draw(&still, 60, 16)), body(&rest));
    }

    #[test]
    fn range_bars_place_each_value_between_its_low_and_high_in_words() {
        let d = gallery("range_bar · 52-week range, last price");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("176.8"), "{w}x{h}:\n{s}");
        }
        let wide = draw(&d, 90, 10);
        for needle in ["ACME  176.8 124.2 ├", "┤ 198.2 71% of range  ▲ +1.2%", "▼ −2.1%", "100% of range", "INITC at its high 88.4"] {
            assert!(wide.contains(needle), "{needle}:\n{wide}");
        }
        assert!(wide.contains('┊') && wide.contains('●'), "{wide}");
        assert!(draw(&d, 60, 3).contains("ACME 176.8 ├─────●──┤ 71% of range ▲ +1.2%"), "{}", draw(&d, 60, 3));
        // Shared: one axis over every row; bands shade the track.
        let spec = "kind = \"range_bar\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nlow = \"r[].lo\"\nhigh = \"r[].hi\"";
        let rows = json!({"r": [{"k": "a", "v": 5, "lo": 0, "hi": 10}, {"k": "b", "v": 25, "lo": 20, "hi": 40}]});
        let shared = one(&format!("{spec}\nshared = true\nbands = [10, 30]"), rows.clone());
        at(&shared, 1000);
        let s = draw(&shared, 70, 6);
        assert!(s.lines().nth(1).is_some_and(|l| l.contains(" 0 ") && l.contains("40")), "{s}");
        assert!(s.contains('┄') || s.contains('═'), "{s}");
        // Odd data: low over high, past the high, a flat range, empty, wide letters.
        assert!(draw(&one(spec, json!({"r": [{"k": "a", "v": 1, "lo": 5, "hi": 2}]})), 60, 6).contains("✕"));
        let odd = one(spec, json!({"r": [{"k": "東京", "v": 12, "lo": 0, "hi": 10}, {"k": "b", "v": 3, "lo": 3, "hi": 3}, {"k": "c", "lo": 0, "hi": 1}]}));
        assert!(draw(&one(spec, json!({"r": [{"k": "c", "v": "x", "lo": 0, "hi": 1}]})), 60, 6).contains("value x is not a number"));
        let s = draw(&odd, 70, 6);
        assert!(s.contains("above range") && s.contains("flat range"), "{s}");
        assert!(draw(&one(spec, json!({"r": []})), 40, 6).contains("nothing to show"));
        odd.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            assert!(!draw(&odd, w, h).contains("NaN"));
        }
    }

    #[test]
    fn range_tracks_trace_then_markers_slide_and_a_new_high_pulses_and_toasts() {
        let spec = "kind = \"range_bar\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nlow = \"r[].lo\"\nhigh = \"r[].hi\"";
        let data = |v: f64| json!({"r": [{"k": "a", "v": v, "lo": 0, "hi": 10}, {"k": "b", "v": 4, "lo": 0, "hi": 10}]});
        let mut d = one(spec, data(6.0));
        at(&d, 1000);
        let rest = draw(&d, 60, 6);
        at(&d, 100);
        assert!(!draw(&d, 60, 6).contains('●'), "markers wait for their tracks");
        let track: Vec<usize> = (100..=104).map(|f| { at(&d, f); count(&draw(&d, 60, 6), "─├┤●") }).collect();
        assert!(track.windows(2).all(|w| w[0] <= w[1]) && track[0] < track[2], "{track:?}");
        at(&d, 104);
        assert_eq!(draw(&d, 60, 6), rest);
        // Past its high: the marker settles there, the words say it, a toast says it.
        at(&d, 200);
        feed(&mut d, data(11.0));
        assert!(d.toasts.iter().any(|t| t.text == "p: a 11 new high"), "{:?}", d.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
        at(&d, 1200);
        let after = draw(&d, 60, 6);
        assert!(after.contains("new high"), "{after}");
        at(&d, 201);
        assert_ne!(body(&draw(&d, 60, 6)), body(&after), "settling");
        at(&d, 203);
        assert_eq!(body(&draw(&d, 60, 6)), body(&after));
        let still = one(spec, data(6.0));
        still.hold_still();
        assert_eq!(body(&draw(&still, 60, 6)), body(&rest));
    }

    #[test]
    fn a_bump_chart_draws_ranks_over_periods_with_names_and_moves_at_the_right() {
        let d = gallery("bump · top pages by visits, rank by week");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("signup ▲1"), "{w}x{h}:\n{s}");
        }
        let wide = draw(&d, 80, 15);
        for needle in ["#1 ●", "#5 ○", "■ signup ▲1", "○ changelog ▲2", "◆ blog ▼1", "W1", "W8", "leader signup since W6 · biggest climb changelog ▲2 in W8"] {
            assert!(wide.contains(needle), "{needle}:\n{wide}");
        }
        assert!(braille(&wide) > 60, "{wide}");
        let list = draw(&d, 30, 9);
        assert!(list.contains("#1 signup ▲1 · was #4 in W1"), "{list}");
        assert!(draw(&d, 80, 3).contains("#1 signup ▲1 · #2 changelog ▲2 · #3 pricing ▼1"), "{}", draw(&d, 80, 3));
        // Odd data: one period, ties (by name), gaps, empty, negatives.
        let spec = "kind = \"bump\"\nlabel = \"m[].t\"\nseries = [\"m[].a\", \"m[].b\", \"m[].c\"]";
        let one_period = one(spec, json!({"m": [{"t": "x", "a": 1, "b": 2, "c": 3}]}));
        assert!(draw(&one_period, 60, 10).contains("#1 c ="), "{}", draw(&one_period, 60, 10));
        let odd = one(spec, json!({"m": [{"t": "x", "a": 5, "b": 5, "c": -1}, {"t": "y", "a": 2, "c": 9}, {"t": "z", "a": 1e300, "b": 0, "c": 0}]}));
        odd.hold_still();
        let s = draw(&odd, 70, 12);
        assert!(s.contains("a ") && s.contains("#3"), "{s}");
        assert!(draw(&one(spec, json!({"m": []})), 40, 8).contains("nothing to show"));
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            assert!(!draw(&odd, w, h).contains("NaN"));
        }
    }

    #[test]
    fn bump_lines_trace_period_by_period_and_a_swap_settles() {
        let spec = "kind = \"bump\"\nlabel = \"m[].t\"\nseries = [\"m[].a\", \"m[].b\"]";
        let data = |b: f64| json!({"m": [{"t": "x", "a": 2, "b": 1}, {"t": "y", "a": 2, "b": 1}, {"t": "z", "a": 2, "b": b}]});
        let mut d = one(spec, data(1.0));
        at(&d, 1000);
        let rest = draw(&d, 60, 10);
        let ink: Vec<usize> = (100..=104).map(|f| { at(&d, f); braille(&draw(&d, 60, 10)) }).collect();
        assert!(ink.windows(2).all(|w| w[0] <= w[1]) && ink[0] < ink[3], "{ink:?}");
        at(&d, 104);
        assert_eq!(draw(&d, 60, 10), rest);
        at(&d, 200);
        feed(&mut d, data(3.0));
        at(&d, 1200);
        let after = draw(&d, 60, 10);
        assert!(after.contains("b ▲1") && after.contains("a ▼1"), "{after}");
        at(&d, 201);
        assert_ne!(body(&draw(&d, 60, 10)), body(&after), "settling");
        at(&d, 203);
        assert_eq!(body(&draw(&d, 60, 10)), body(&after));
        let still = one(spec, data(1.0));
        still.hold_still();
        assert_eq!(body(&draw(&still, 60, 10)), body(&rest));
    }

    #[test]
    fn boxplots_share_one_axis_with_medians_quartiles_and_outliers_in_text() {
        let d = gallery("boxplot · request latency by service, ms");
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("188"), "{w}x{h}:\n{s}");
        }
        let s = draw(&d, 80, 8);
        for needle in ["api ", "p50 188 · IQR 157–203", "p50 66 · IQR 52–76", "0 ", "600", "widest search IQR 196–306"] {
            assert!(s.contains(needle), "{needle}:\n{s}");
        }
        assert!(s.contains('├') && s.contains('▒') && s.contains('│') && s.contains('·'), "{s}");
        assert!(draw(&d, 60, 3).contains("api p50 188 · IQR 157–203 · 2 outliers"), "{}", draw(&d, 60, 3));
        // Odd data: one sample, all the same, a word among numbers, empty, huge.
        let spec = "kind = \"boxplot\"\nlabel = \"r[].g\"\nvalue = \"r[].v\"";
        let one_sample = one(spec, json!({"r": [{"g": "a", "v": [5]}]}));
        assert!(draw(&one_sample, 60, 8).contains("p50 5 · IQR 5–5"), "{}", draw(&one_sample, 60, 8));
        let words = one(spec, json!({"r": [{"g": "a", "v": [1, "x", 3]}]}));
        assert!(draw(&words, 60, 8).contains("p50 1"), "{}", draw(&words, 60, 8));
        assert!(draw(&one(spec, json!({"r": []})), 40, 8).contains("nothing to show"));
        assert!(draw(&one(spec, json!({"r": [{"g": "a", "v": [1e308, -1e308]}]})), 60, 8).contains("✕"));
        let odd = one(spec, json!({"r": [{"g": "東京", "v": [1, 2, 3, 100]}, {"g": "b", "v": [0, 0, 0]}]}));
        odd.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 20)] {
            assert!(!draw(&odd, w, h).contains("NaN"));
        }
    }

    #[test]
    fn ranges_and_boxes_place_values_on_spans_too_wide_to_subtract() {
        // Review 13: a range of -1e308 to 1e308 put 0 at the left edge, `0% of range`.
        let d = one("kind = \"range_bar\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\nlow = \"r[].lo\"\nhigh = \"r[].hi\"", json!({"r": [{"k": "x", "v": 0, "lo": -1e308, "hi": 1e308}]}));
        d.hold_still();
        let s = draw(&d, 60, 6);
        assert!(s.contains("50% of range") && !s.contains(" 0% of range"), "{s}");
        let row = s.lines().nth(1).unwrap();
        let (dot, left, right) = (row.chars().position(|c| c == '●').unwrap(), row.find("e308").unwrap(), row.rfind("1.0e308").unwrap());
        let (dot, left, right) = (dot, row[..left].chars().count(), row[..right].chars().count());
        assert!(dot > left + 8 && dot + 8 < right, "the dot sits mid-track: {row}");
        // Review 13: -1e308 in A and 1e308 in B gave `—` ticks and both medians at the left.
        let d = one("kind = \"boxplot\"\nlabel = \"b[].g\"\nvalue = \"b[].v\"", json!({"b": [{"g": "A", "v": -1e308}, {"g": "B", "v": 1e308}]}));
        d.hold_still();
        let s = draw(&d, 60, 6);
        assert!(!s.contains('—'), "{s}");
        let at = |l: usize| s.lines().nth(l).unwrap().chars().skip(1).position(|c| c == '│' || c == '┃').unwrap();
        assert!(at(2) > at(1) + 10, "B's median sits right of A's:\n{s}");
    }

    #[test]
    fn boxes_open_from_the_median_then_whiskers_reach_out_and_settle() {
        let spec = "kind = \"boxplot\"\nlabel = \"r[].g\"\nvalue = \"r[].v\"";
        let data = |top: f64| json!({"r": [{"g": "a", "v": [10, 20, 30, 40, 50, 60, top]}]});
        let mut d = one(spec, data(70.0));
        at(&d, 1000);
        let rest = draw(&d, 60, 6);
        at(&d, 100);
        let first = draw(&d, 60, 6);
        assert!(first.contains('│') && !first.contains('├'), "the median first, whiskers later: {first}");
        let ink: Vec<usize> = (100..=104).map(|f| { at(&d, f); count(&draw(&d, 60, 6), "▒─├┤") }).collect();
        assert!(ink.windows(2).all(|w| w[0] <= w[1]) && ink[0] < ink[3], "{ink:?}");
        at(&d, 104);
        assert_eq!(draw(&d, 60, 6), rest);
        at(&d, 200);
        feed(&mut d, data(400.0));
        at(&d, 1200);
        let after = draw(&d, 60, 6);
        at(&d, 201);
        assert_ne!(body(&draw(&d, 60, 6)), body(&after), "settling");
        at(&d, 203);
        assert_eq!(body(&draw(&d, 60, 6)), body(&after));
        let still = one(spec, data(70.0));
        still.hold_still();
        assert_eq!(body(&draw(&still, 60, 6)), body(&rest));
    }

    #[test]
    fn icicles_stack_levels_by_share_and_zoom_in_and_out() {
        use crossterm::event::{KeyCode, KeyEvent};
        let mut d = gallery("icicle · cloud spend by team, $ a month");
        for (w, h) in [(20, 3), (30, 6), (60, 12), (160, 40)] {
            let s = draw(&d, w, h);
            assert!(s.contains("eng") && !s.contains("NaN"), "{w}x{h}:\n{s}");
        }
        let s = draw(&d, 100, 11);
        for needle in ["all", "12,380", "eng 75%", "sales 14%", "infra 42%", "compute 25%", "12,380 in all · 3 levels · 20 parts · biggest eng 75%"] {
            assert!(s.contains(needle), "{needle}:\n{s}");
        }
        assert!(s.contains('█'), "{s}");
        // Short of a bar row per level: one row each, `▏` between tiles.
        let one_row = draw(&d, 100, 7);
        assert!(one_row.contains('▏') && !one_row.contains('█') && one_row.contains("compute"), "{one_row}");
        assert!(draw(&d, 60, 3).contains("eng 75% › infra 55% · +3 more"), "{}", draw(&d, 60, 3));
        // ↓ to eng, Enter zooms, Esc goes up; arrows walk a row.
        let key = |d: &mut Dash, c: KeyCode| d.key(KeyEvent::from(c));
        key(&mut d, KeyCode::Down);
        key(&mut d, KeyCode::Right);
        assert!(draw(&d, 100, 11).lines().last().unwrap().contains("sales"), "the caption names the pick");
        key(&mut d, KeyCode::Left);
        key(&mut d, KeyCode::Enter);
        at(&d, 1000);
        let zoomed = draw(&d, 100, 11);
        assert!(zoomed.contains("all › eng") && zoomed.contains("9,330 · 75% of all") && zoomed.contains("infra 55%"), "{zoomed}");
        assert!(!zoomed.contains("sales") || zoomed.lines().last().unwrap().contains("sales"), "{zoomed}");
        assert!(zoomed.contains("Esc goes up"), "{zoomed}");
        key(&mut d, KeyCode::Esc);
        at(&d, 1100);
        let back = draw(&d, 100, 11);
        assert!(back.contains("sales 14%") && back.lines().nth(1).unwrap().starts_with("│all "), "{back}");
        // The zoom slides: the tile widens to the full width in four steps.
        at(&d, 2000);
        key(&mut d, KeyCode::Enter);
        let ink: Vec<usize> = (2000..2005).map(|f| { at(&d, f); count(&draw(&d, 100, 11), "█") }).collect();
        assert!(ink.windows(2).all(|w| w[0] <= w[1]) && ink[0] < ink[4], "{ink:?}");
        at(&d, 3000);
        assert_eq!(count(&draw(&d, 100, 11), "█"), ink[4]);
    }

    #[test]
    fn an_icicle_zooms_into_the_tile_picked_when_siblings_share_a_name() {
        use crossterm::event::{KeyCode, KeyEvent};
        // Review 19: the second of two tiles named Team (3) was picked, and Enter opened the first (9).
        let spec = "kind = \"icicle\"\nitems = \"r\"\nfields = { id = \"id\", parent = \"parent\", label = \"name\", value = \"v\" }";
        let data = json!({"r": [
            {"id": "a", "name": "Team", "v": 9}, {"id": "b", "name": "Team", "v": 3},
            {"id": "a1", "parent": "a", "name": "Alice", "v": 9}, {"id": "b1", "parent": "b", "name": "Bob", "v": 3},
        ]});
        let mut d = one(spec, data);
        d.hold_still();
        let key = |d: &mut Dash, c: KeyCode| d.key(KeyEvent::from(c));
        key(&mut d, KeyCode::Down);
        key(&mut d, KeyCode::Right);
        assert!(draw(&d, 80, 10).lines().last().unwrap().contains("Team · 3 · 25%"), "{}", draw(&d, 80, 10));
        key(&mut d, KeyCode::Enter);
        at(&d, 1000);
        let s = draw(&d, 80, 10);
        assert!(s.contains("Bob") && !s.contains("Alice"), "{s}");
    }

    #[test]
    fn icicles_draw_in_level_by_level_and_settle_on_a_change() {
        let spec = "kind = \"icicle\"";
        let data = |web: u32| json!([{"path": "eng/infra", "value": 50}, {"path": "eng/web", "value": web}, {"path": "sales/crm", "value": 30}, {"path": "sales/ads", "value": 10}]);
        let mut d = one(spec, data(20));
        at(&d, 1000);
        let rest = draw(&d, 60, 8);
        assert!(rest.contains("eng 64%") && rest.contains("infra 45%"), "{rest}");
        at(&d, 100);
        let first = draw(&d, 60, 8);
        let rows = |s: &str| s.lines().map(|l| count(l, "█▏▎▍▌▋▊▉")).collect::<Vec<_>>();
        let (r0, r1) = (rows(&first), rows(&rest));
        assert!(r0[2] < r1[2] && r0[4] == 0, "the top level first, the next after: {r0:?} {r1:?}");
        let ink: Vec<usize> = (100..=104).map(|f| { at(&d, f); count(&draw(&d, 60, 8), "█") }).collect();
        assert!(ink.windows(2).all(|w| w[0] <= w[1]), "{ink:?}");
        at(&d, 104);
        assert_eq!(draw(&d, 60, 8), rest);
        at(&d, 200);
        feed(&mut d, data(60));
        at(&d, 1200);
        let after = draw(&d, 60, 8);
        at(&d, 201);
        assert_ne!(body(&draw(&d, 60, 8)), body(&after), "settling");
        at(&d, 203);
        assert_eq!(body(&draw(&d, 60, 8)), body(&after));
        let still = one(spec, data(20));
        still.hold_still();
        assert_eq!(body(&draw(&still, 60, 8)), body(&rest));
        // Odd data: nothing, a negative part, too big to add, all zero, very deep, wide names.
        assert!(draw(&one(spec, json!([])), 40, 8).contains("nothing to show"));
        assert!(draw(&one(spec, json!([{"path": "a", "value": -1}])), 40, 8).contains("✕"));
        assert!(draw(&one(spec, json!([{"path": "a", "value": 1e308}, {"path": "b", "value": 1e308}])), 40, 8).contains("✕"));
        assert!(draw(&one(spec, json!([{"path": "a/b", "value": 0}])), 40, 8).contains("0 in all"));
        let deep = one(spec, json!([{"path": (0..20).map(|k| format!("n{k}")).collect::<Vec<_>>().join("/"), "value": 1}]));
        deep.hold_still();
        assert!(draw(&deep, 60, 12).contains("levels below"), "{}", draw(&deep, 60, 12));
        let wide = one(spec, json!([{"path": "東京/大阪", "value": 3}, {"path": "b", "value": 1}]));
        wide.hold_still();
        for (w, h) in [(20, 3), (30, 6), (60, 12)] {
            assert!(!draw(&wide, w, h).contains("NaN"));
        }
    }

    #[test]
    fn a_column_with_no_value_reads_as_missing_not_zero() {
        // Review 12: a missing cell was labelled 0, and the last line said `last Mar 0`.
        let d = one("kind = \"column_chart\"\nlabel = \"r[].m\"\nvalue = \"r[].v\"", json!({"r": [{"m": "Jan", "v": 4}, {"m": "Feb", "v": 3}, {"m": "Mar"}]}));
        d.hold_still();
        let s = draw(&d, 60, 14);
        assert!(s.contains("last Mar —") && s.contains("total 7") && s.contains("min Feb 3"), "{s}");
        assert!(!s.contains(" 0 ") && !s.contains("Mar 0"), "{s}");
        let data = d.panels[0].data.clone().unwrap();
        let cap = d.data_caption(0, &data, 2).unwrap();
        assert!(!cap.contains('0'), "{cap}");
    }

    #[test]
    fn columns_grow_in_from_the_baseline_and_settle_in_steps() {
        let spec = "kind = \"column_chart\"\nlabel = \"m[].k\"\nvalue = \"m[].v\"";
        let rows = |v: [f64; 4]| {
            let m: Vec<Value> = ["a", "b", "c", "d"].iter().zip(v).map(|(k, v)| json!({"k": k, "v": v})).collect();
            json!({ "m": m })
        };
        let mut d = one(spec, rows([4.0, 8.0, 6.0, 2.0]));
        let rest = {
            at(&d, 1000);
            draw(&d, 40, 14)
        };
        // Entrance: a little at first, more each frame, never back, then the rest frame.
        let filled: Vec<usize> = (100..=106)
            .map(|f| {
                at(&d, f);
                count(&draw(&d, 40, 14), BLOCKS)
            })
            .collect();
        assert!(filled[0] > 0 && filled[0] < filled[6], "{filled:?}");
        assert!(filled.windows(2).all(|w| w[0] <= w[1]), "one direction: {filled:?}");
        at(&d, 106);
        assert_eq!(draw(&d, 40, 14), rest, "the entrance lands on the rest frame");
        // An update: only the changed column moves, in steps, and lands.
        at(&d, 200);
        feed(&mut d, rows([4.0, 8.0, 6.0, 8.0]));
        at(&d, 1200);
        let after = draw(&d, 40, 14);
        let tall: Vec<usize> = (200..=203)
            .map(|f| {
                at(&d, f);
                count(&draw(&d, 40, 14), BLOCKS)
            })
            .collect();
        assert!(tall.windows(2).all(|w| w[0] <= w[1]) && tall[0] < tall[3], "{tall:?}");
        at(&d, 203);
        assert_eq!(body(&draw(&d, 40, 14)), body(&after));
        // Reduced motion: the rest frame at once.
        let mut still = one(spec, rows([4.0, 8.0, 6.0, 2.0]));
        still.hold_still();
        assert_eq!(draw(&still, 40, 14), rest);
        feed(&mut still, rows([4.0, 8.0, 6.0, 8.0]));
        assert_eq!(draw(&still, 40, 14), after);
    }
}
