//! Map: places on a world map (Ratatui's coastline, drawn in braille), each a
//! marker with its name and value beside it where there is room. Too small
//! for a map, it lists the places instead.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier},
    symbols::Marker,
    text::{Line, Span},
    widgets::{
        Paragraph,
        canvas::{Canvas, Map, MapResolution},
    },
};

use super::super::charts::{put, trunc, width};
use super::super::{Dash, Hit};
use super::ladder;
use crate::dash::collab::State;
use crate::dash::mapping::fmt_num;
use crate::dash::plots::{Place, latlon};

/// The latitudes drawn: Antarctica and the far north take rows and hold few places.
const LAT: (f64, f64) = (-58.0, 84.0);

impl Dash {
    fn place_text(&self, i: usize, p: &Place) -> String {
        match p.value {
            Some(v) => format!("{} {}", p.label, fmt_num(v, &self.dash.panels[i].fmt)),
            None => p.label.clone(),
        }
    }

    pub(super) fn draw_map(&self, f: &mut Frame, i: usize, r: Rect, ps: &[Place], color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let (sel, hov) = self.picks(i, hovered);
        let focused = i == self.focus;
        if r.width < 30 || r.height < 8 {
            return self.draw_place_list(f, i, r, ps, color, hovered);
        }
        let summary = r.height >= 10;
        let mr = Rect { height: r.height - u16::from(summary), ..r };
        let resolution = if mr.width >= 100 { MapResolution::High } else { MapResolution::Low };
        let line = pal.line;
        f.render_widget(
            Canvas::default()
                .x_bounds([-180.0, 180.0])
                .y_bounds([LAT.0, LAT.1])
                .marker(Marker::Braille)
                .paint(move |ctx| ctx.draw(&Map { color: line, resolution })),
            mr,
        );
        let cell = |p: &Place| {
            let x = (p.lon + 180.0) / 360.0 * f64::from(mr.width - 1);
            let y = (LAT.1 - p.lat.clamp(LAT.0, LAT.1)) / (LAT.1 - LAT.0) * f64::from(mr.height - 1);
            (mr.x + x.round() as u16, mr.y + y.round() as u16)
        };
        let picked = sel.filter(|_| focused).or(hov);
        // Labels go to the picked place first, then by value, so the
        // biggest names win a crowded coast.
        let mut order: Vec<usize> = (0..ps.len()).collect();
        order.sort_by(|&a, &b| {
            (picked != Some(a)).cmp(&(picked != Some(b))).then(ps[b].value.unwrap_or(f64::MIN).total_cmp(&ps[a].value.unwrap_or(f64::MIN)))
        });
        // One place a cell: the first in label order owns its marker and hit,
        // so the marker, its name and a click agree.
        let mut owner: std::collections::HashMap<(u16, u16), usize> = std::collections::HashMap::new();
        for &k in &order {
            owner.entry(cell(&ps[k])).or_insert(k);
        }
        let shown: Vec<usize> = order.iter().copied().filter(|&k| owner.get(&cell(&ps[k])) == Some(&k)).collect();
        let mut taken: Vec<Rect> = shown.iter().map(|&k| { let (x, y) = cell(&ps[k]); Rect::new(x, y, 1, 1) }).collect();
        // First data: places land one a step in label order, highest first.
        // Labels still make room for every marker, so each lands at rest.
        let landed = super::super::motion::enter::arrived(shown.len(), self.entrance(i));
        let buf = f.buffer_mut();
        for &k in shown.iter().take(landed) {
            let p = &ps[k];
            let (x, y) = cell(p);
            let failed = p.state == Some(State::Error);
            let mut st = self.st(if failed { pal.bad } else { color }).add_modifier(Modifier::BOLD);
            if picked == Some(k) {
                st = st.add_modifier(Modifier::REVERSED);
            }
            put(buf, x, y, if failed { "✕" } else { "●" }, 1, st);
            self.hit(Rect::new(x, y, 1, 1), Hit::Item(i, k));
        }
        for &k in shown.iter().take(landed) {
            let p = &ps[k];
            let (x, y) = cell(p);
            let text = self.place_text(i, p);
            let w = width(&text);
            let right = Rect::new(x + 1, y, w + 1, 1);
            let left = Rect::new(x.saturating_sub(w + 1), y, w + 1, 1);
            let fits = |c: &Rect| {
                c.x >= mr.x && c.right() <= mr.right() && !taken.iter().any(|t| t.intersects(*c) && *t != Rect::new(x, y, 1, 1))
            };
            let Some(spot) = [right, left].into_iter().find(fits) else { continue };
            let tx = if spot == right { spot.x + 1 } else { spot.x };
            let mut st = self.st(pal.text);
            if picked == Some(k) {
                st = st.add_modifier(Modifier::BOLD);
            }
            put(buf, tx, y, &text, w, st);
            if spot == right {
                put(buf, spot.x, y, " ", 1, st);
            } else {
                put(buf, tx + w, y, " ", 1, st);
            }
            self.hit(spot, Hit::Item(i, k));
            taken.push(spot);
        }
        if summary {
            let spans = self.map_line(i, ps, r.width as usize);
            f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, r.bottom() - 1, r.width, 1));
        }
    }

    /// The map's short form: a place a row, biggest first, with where it is.
    pub(in crate::dash::ui) fn draw_place_list(&self, f: &mut Frame, i: usize, r: Rect, ps: &[Place], color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        if ps.is_empty() {
            return self.nothing(f, r);
        }
        let (sel, hov) = self.picks(i, hovered);
        let focused = i == self.focus;
        let order: Vec<usize> = (0..ps.len()).collect();
        let view = r.height as usize;
        self.visible.borrow_mut()[i] = view.max(1);
        let at = sel.and_then(|s| order.iter().position(|&k| k == s)).unwrap_or(0);
        let offset = at.saturating_sub(view.saturating_sub(1));
        let lw = ps.iter().map(|p| width(&self.place_text(i, p))).max().unwrap_or(4);
        let buf = f.buffer_mut();
        for (row, &k) in order.iter().enumerate().skip(offset).take(view) {
            let y = r.y + (row - offset) as u16;
            let p = &ps[k];
            let failed = p.state == Some(State::Error);
            let mut st = self.st(pal.text);
            if focused && sel == Some(k) {
                st = st.add_modifier(Modifier::REVERSED);
                put(buf, r.x, y, &" ".repeat(r.width as usize), r.width, st);
            } else if hov == Some(k) {
                st = st.add_modifier(Modifier::BOLD);
            }
            put(buf, r.x, y, if failed { "✕" } else { "●" }, 1, self.st(if failed { pal.bad } else { color }));
            put(buf, r.x + 2, y, &trunc(&self.place_text(i, p), r.width.saturating_sub(2) as usize), r.width.saturating_sub(2), st);
            let where_ = latlon(p.lat, p.lon);
            if 2 + lw + 2 + width(&where_) <= r.width {
                put(buf, r.x + 2 + lw + 2, y, &where_, width(&where_), self.st(pal.muted));
            }
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
    }

    /// "6 places · top Frankfurt 120 · ✕ 1 down".
    pub(super) fn map_line(&self, i: usize, ps: &[Place], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        if ps.is_empty() {
            return vec![Span::styled("no places", self.st(pal.muted))];
        }
        let count = Span::styled(format!("{} places", ps.len()), self.st(pal.text));
        let sep = || Span::styled(" · ", self.st(pal.line));
        let top = ps.iter().filter(|p| p.value.is_some()).max_by(|a, b| a.value.unwrap().total_cmp(&b.value.unwrap()));
        let top = match top {
            Some(p) => vec![sep(), Span::styled("highest ", self.st(pal.muted)), Span::styled(self.place_text(i, p), self.strong(i))],
            None => vec![sep(), Span::styled(ps.iter().map(|p| p.label.as_str()).take(3).collect::<Vec<_>>().join(", "), self.st(pal.text))],
        };
        let down = ps.iter().filter(|p| p.state == Some(State::Error)).count();
        let down = if down > 0 { vec![sep(), Span::styled(format!("✕ {down} down"), self.st(pal.bad))] } else { vec![] };
        ladder(
            vec![[vec![count.clone()], top.clone(), down.clone()].concat(), [vec![count.clone()], down].concat(), vec![count]],
            w,
        )
    }
}
