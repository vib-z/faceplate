//! Globe: an orthographic globe in braille from Ratatui's coastline, the far
//! side hidden, with markers `●` (`✕` when down) and names on the near side.
//! It turns only to bring the newest event, a place that just went down, or
//! the selection to the front, eased over six frames on 24 angles, then
//! rests. Routes between places draw as great circles. Beside it, when there
//! is room, the places are listed; under 30 columns it is the map's list.
//!
//! Motion: in, the outline traces from 12 o'clock, the land sweeps in and
//! markers ping in one by one. A new event turns the globe and pings its
//! marker; a new route traces; a place that goes down turns to the front,
//! shows `✕`, pulses and posts a toast.

use std::sync::OnceLock;

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier},
    symbols::Marker,
    text::{Line, Span},
    widgets::{
        Paragraph, Widget,
        canvas::{Canvas, Map, MapResolution},
    },
};

use super::super::charts::{put, trunc, width};
use super::super::motion::{ago, moves};
use super::super::{Dash, Hit};
use super::{Turn, ladder};
use crate::dash::mapping::fmt_num;
use crate::dash::motion2::{Data, Geo, Spot};
use crate::dash::plots::{Place, latlon};
use crate::motion as m;

/// Braille dot bits by column, then row, in a cell.
const BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];

/// Frames a turn takes.
const TURN: u64 = 6;

/// A point on the unit sphere from a longitude and latitude in degrees.
fn unit(lon: f64, lat: f64) -> [f64; 3] {
    let (l, p) = (lon.to_radians(), lat.to_radians());
    [p.cos() * l.cos(), p.cos() * l.sin(), p.sin()]
}

/// Ratatui's high-resolution coastline as points on the unit sphere, half a
/// degree apart: drawn once off screen and read back from the braille.
pub(super) fn coast() -> &'static [[f64; 3]] {
    static COAST: OnceLock<Vec<[f64; 3]>> = OnceLock::new();
    COAST.get_or_init(|| {
        let area = Rect::new(0, 0, 360, 90);
        let mut buf = Buffer::empty(area);
        Canvas::default()
            .x_bounds([-180.0, 180.0])
            .y_bounds([-90.0, 90.0])
            .marker(Marker::Braille)
            .paint(|ctx| ctx.draw(&Map { color: Color::Reset, resolution: MapResolution::High }))
            .render(area, &mut buf);
        let mut out = vec![];
        for y in 0..area.height {
            for x in 0..area.width {
                let Some(c) = buf.cell((x, y)).and_then(|c| c.symbol().chars().next()) else { continue };
                let bits = (c as u32).wrapping_sub(0x2800);
                if bits == 0 || bits > 0xff {
                    continue;
                }
                for (dx, col) in BITS.iter().enumerate() {
                    for (dy, b) in col.iter().enumerate() {
                        if bits as u8 & b != 0 {
                            let px = f64::from(x) * 2.0 + dx as f64 + 0.5;
                            let py = f64::from(y) * 4.0 + dy as f64 + 0.5;
                            out.push(unit(px / 2.0 - 180.0, 90.0 - py / 2.0));
                        }
                    }
                }
            }
        }
        out
    })
}

/// A point of the sphere on the near side of a globe facing `face`
/// (longitude, latitude), on the unit disc with y up; None behind.
pub(crate) fn project(v: [f64; 3], face: (f64, f64)) -> Option<(f64, f64)> {
    let (l0, p0) = (face.0.to_radians(), face.1.to_radians());
    let along = v[0] * l0.cos() + v[1] * l0.sin();
    let cosc = p0.sin() * v[2] + p0.cos() * along;
    (cosc >= 0.0).then(|| (-v[0] * l0.sin() + v[1] * l0.cos(), p0.cos() * v[2] - p0.sin() * along))
}

/// Points along the great circle from `a` to `b`, `n` steps.
pub(crate) fn great_circle(a: [f64; 3], b: [f64; 3], n: usize) -> Vec<[f64; 3]> {
    let dot = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0);
    let w = dot.acos();
    (0..=n)
        .map(|k| {
            let t = k as f64 / n.max(1) as f64;
            let (sa, sb) = if w < 1e-9 { (1.0 - t, t) } else { (((1.0 - t) * w).sin() / w.sin(), (t * w).sin() / w.sin()) };
            [sa * a[0] + sb * b[0], sa * a[1] + sb * b[1], sa * a[2] + sb * b[2]]
        })
        .collect()
}

/// The facing that brings a place to the front: on one of 24 longitudes,
/// and a latitude in steps of 15 degrees no further than 45 from the equator.
pub(crate) fn facing(p: &Spot) -> (f64, f64) {
    ((p.lon / 15.0).round() * 15.0, ((p.lat / 15.0).round() * 15.0).clamp(-45.0, 45.0))
}

/// Braille dots, `w` × `h` cells; each dot is in a layer and the highest
/// layer in a cell gives it its colour.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::dash::ui) struct Dots {
    pub w: usize,
    pub h: usize,
    pub bits: Vec<u8>,
    pub layer: Vec<u8>,
}

impl Dots {
    pub fn new(w: usize, h: usize) -> Dots {
        Dots { w, h, bits: vec![0; w * h], layer: vec![0; w * h] }
    }

    pub fn set(&mut self, x: f64, y: f64, layer: u8) {
        if x < 0.0 || y < 0.0 {
            return;
        }
        let (xi, yi) = (x as usize, y as usize);
        if xi >= 2 * self.w || yi >= 4 * self.h {
            return;
        }
        let c = yi / 4 * self.w + xi / 2;
        self.bits[c] |= BITS[xi % 2][yi % 4];
        self.layer[c] = self.layer[c].max(layer);
    }
}

const LIMB: u8 = 1;
pub(super) const LAND: u8 = 2;
pub(super) const ARC: u8 = 3;

impl Dots {
    /// Each dot as a braille cell, in the colour its layer picks.
    pub fn paint(&self, buf: &mut Buffer, at: Rect, color: impl Fn(u8) -> ratatui::style::Style) {
        for cy in 0..self.h.min(at.height as usize) {
            for cx in 0..self.w.min(at.width as usize) {
                let k = cy * self.w + cx;
                if self.bits[k] == 0 {
                    continue;
                }
                let ch = char::from_u32(0x2800 + u32::from(self.bits[k])).unwrap_or(' ');
                put(buf, at.x + cx as u16, at.y + cy as u16, &ch.to_string(), 1, color(self.layer[k]));
            }
        }
    }
}

/// The coastline as (longitude, latitude) in degrees.
pub(super) fn coast_deg() -> &'static [(f64, f64)] {
    static DEG: OnceLock<Vec<(f64, f64)>> = OnceLock::new();
    DEG.get_or_init(|| coast().iter().map(|v| (v[1].atan2(v[0]).to_degrees(), v[2].clamp(-1.0, 1.0).asin().to_degrees())).collect())
}

impl Dash {
    /// The place the globe faces: a place that just went down, a selection
    /// the user moved, the newest event, else the biggest place.
    fn globe_aim(&self, i: usize, g: &Geo, sel: Option<usize>) -> Option<usize> {
        let rev = self.panels[i].rev;
        let before = match self.before2(i) {
            Some(Data::Globe(b)) => Some(b),
            _ => None,
        };
        let went_down = g.places.iter().position(|p| p.down() && before.is_some_and(|b| b.find(&p.label).is_some_and(|k| !b.places[k].down())));
        let newer = g.newest().filter(|&k| {
            let was = before.and_then(|b| b.newest().map(|k| (&b.places[k].label, b.places[k].at)));
            was != Some((&g.places[k].label, g.places[k].at))
        });
        let name = self.memory(i, |m| {
            if m.rev != Some(rev) {
                let first = m.rev.is_none();
                if let Some(k) = went_down.or(newer) {
                    m.aim = Some(g.places[k].label.clone());
                } else if first {
                    m.aim = g.newest().or((!g.places.is_empty()).then_some(0)).map(|k| g.places[k].label.clone());
                }
                if first {
                    m.sel = sel;
                }
                m.rev = Some(rev);
            }
            if m.sel != sel {
                m.sel = sel;
                if let Some(k) = sel.filter(|&k| k < g.places.len()) {
                    m.aim = Some(g.places[k].label.clone());
                }
            }
            m.aim.clone()
        });
        name.and_then(|l| g.find(&l)).or(g.newest()).or((!g.places.is_empty()).then_some(0))
    }

    /// Where the globe faces this frame: on its way to `target`, eased.
    fn globe_face(&self, i: usize, target: (f64, f64)) -> (f64, f64) {
        let tick = self.tick();
        let at = |t: Turn, s: u64| {
            let u = m::ease(moves::along(Some(s), TURN));
            (moves::turn(t.from.0, t.to.0, TURN, Some(s)), t.from.1 + (t.to.1 - t.from.1) * u)
        };
        let (face, turning) = self.memory(i, |mem| {
            let still = Turn { from: target, to: target, at: tick.frame };
            match mem.turn {
                _ if tick.still => {
                    mem.turn = Some(still);
                    (target, false)
                }
                Some(t) if t.to == target => {
                    let s = tick.frame.saturating_sub(t.at);
                    (at(t, s), s + 1 < TURN)
                }
                Some(t) => {
                    let now = at(t, tick.frame.saturating_sub(t.at));
                    let next = Turn { from: now, to: target, at: tick.frame };
                    mem.turn = Some(next);
                    (at(next, 0), true)
                }
                None => {
                    mem.turn = Some(still);
                    (target, false)
                }
            }
        });
        if turning {
            self.moving();
        }
        face
    }

    fn spot_text(&self, i: usize, p: &Spot) -> String {
        match p.value {
            Some(v) => format!("{} {}", p.label, fmt_num(v, &self.dash.panels[i].fmt)),
            None => p.label.clone(),
        }
    }

    /// The marker of place `k` this frame: a ping when it arrives or has a
    /// new event, `✕` when down, else `●`; None before it has arrived.
    fn spot_glyph(&self, i: usize, g: &Geo, k: usize) -> Option<&'static str> {
        let p = &g.places[k];
        let rest = if p.down() { "✕" } else { "●" };
        // On the way in, markers come after the outline and the land and
        // ping on its last two frames (`∘`, `○`), at rest when it ends.
        if let Some(e) = self.entry(i) {
            return (e >= 2).then(|| m::PING.get(e as usize - 1).copied().unwrap_or(rest));
        }
        // The first data has had its entrance: no ping after it.
        let Some(Data::Globe(b)) = self.before2(i) else { return Some(rest) };
        let s = self.since(i, self.tick());
        let was = b.find(&p.label).map(|j| &b.places[j]);
        let fresh = was.is_none_or(|w| p.at.is_some() && w.at < p.at);
        match s.and_then(m::ping_glyph) {
            Some(g) if fresh && !p.down() => Some(g),
            _ => Some(rest),
        }
    }

    pub(super) fn draw_globe(&self, f: &mut Frame, i: usize, r: Rect, g: &Geo, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        if g.places.is_empty() {
            f.render_widget(Paragraph::new("no places").style(self.st(pal.muted)), r);
            return;
        }
        if r.width < 30 || r.height < 8 {
            return self.draw_place_list(f, i, r, &places(g), color, hovered);
        }
        let (sel, hov) = self.picks(i, hovered);
        let summary = r.height >= 10;
        let gh = r.height - u16::from(summary);
        let d = gh.min(r.width / 2);
        let gw = 2 * d;
        let side = r.width - gw >= 20;
        let gx = if side { r.x } else { r.x + (r.width - gw) / 2 };
        let gr = Rect::new(gx, r.y + (gh - d) / 2, gw, d);
        let aim = self.globe_aim(i, g, sel);
        let target = aim.map_or((0.0, 15.0), |k| facing(&g.places[k]));
        let face = self.globe_face(i, target);
        let entrance = self.entry(i);

        // The outline from 12 o'clock and the land together, then the routes
        // and the markers: at rest by the fifth frame.
        let c = 2.0 * f64::from(d);
        let rad = c - 1.0;
        let to_dot = |(x, y): (f64, f64)| (c + x * rad, c - y * rad);
        // The land: thousands of coast points projected, so kept until the
        // size, the facing or the entrance's sweep changes.
        let mut dots = {
            let sweep = moves::along(entrance, 2);
            let key = (gw, d, face, sweep);
            self.memory(i, |mem| match &mem.land {
                Some((k, land)) if *k == key => land.clone(),
                _ => {
                    let mut land = Dots::new(gw as usize, d as usize);
                    for &v in coast() {
                        if let Some(p) = project(v, face).filter(|p| (p.0 + 1.0) / 2.0 <= sweep) {
                            let (x, y) = to_dot(p);
                            land.set(x, y, LAND);
                        }
                    }
                    mem.land = Some((key, land.clone()));
                    land
                }
            })
        };
        let limb = 4 * d as usize * 3;
        let traced = moves::trace(limb, 2, 0, entrance);
        for k in 0..traced {
            let a = k as f64 / limb as f64 * std::f64::consts::TAU;
            let (x, y) = to_dot((a.sin(), a.cos()));
            dots.set(x, y, LIMB);
        }
        let since = self.since(i, self.tick());
        let old_routes: Vec<(String, String)> = match self.before2(i) {
            Some(Data::Globe(b)) => b.routes.iter().map(|r| (b.places[r.from].label.clone(), b.places[r.to].label.clone())).collect(),
            _ => vec![],
        };
        for route in &g.routes {
            let pts = great_circle(unit(g.places[route.from].lon, g.places[route.from].lat), unit(g.places[route.to].lon, g.places[route.to].lat), 96);
            let key = (g.places[route.from].label.clone(), g.places[route.to].label.clone());
            let shown = match (entrance, old_routes.contains(&key)) {
                (Some(_), _) => moves::trace(pts.len(), 2, 2, entrance),
                (None, false) => moves::trace(pts.len(), 4, 0, since),
                (None, true) => pts.len(),
            };
            let dashed = route.state == Some(crate::dash::collab::State::Error);
            for (j, &v) in pts.iter().enumerate().take(shown) {
                if dashed && j % 6 >= 3 {
                    continue;
                }
                if let Some(p) = project(v, face) {
                    let (x, y) = to_dot(p);
                    dots.set(x, y, ARC);
                }
            }
        }
        let buf = f.buffer_mut();
        dots.paint(buf, gr, |layer| {
            self.st(match layer {
                ARC => pal.accent,
                LAND => pal.muted,
                _ => pal.line,
            })
        });

        // Markers on the near side, then their names where there is room.
        let picked = sel.or(hov);
        let went_down = |p: &Spot| matches!(self.before2(i), Some(Data::Globe(b)) if b.find(&p.label).is_some_and(|k| !b.places[k].down()));
        let mut at: Vec<(usize, u16, u16)> = vec![];
        for (k, p) in g.places.iter().enumerate() {
            let Some(q) = project(unit(p.lon, p.lat), face) else { continue };
            let (x, y) = to_dot(q);
            let (x, y) = (gr.x + (x / 2.0) as u16, gr.y + (y / 4.0) as u16);
            if at.iter().any(|a| (a.1, a.2) == (x, y)) {
                continue;
            }
            let Some(glyph) = self.spot_glyph(i, g, k) else { continue };
            let mut st = self.st(if p.down() { pal.bad } else { color }).add_modifier(Modifier::BOLD);
            if p.down() && went_down(p) && since.is_some_and(|s| s < 4 && s % 2 == 0) {
                st = st.add_modifier(Modifier::REVERSED);
            }
            if picked == Some(k) {
                st = st.add_modifier(Modifier::REVERSED);
            }
            put(buf, x, y, glyph, 1, st);
            self.hit(Rect::new(x, y, 1, 1), Hit::Item(i, k));
            at.push((k, x, y));
        }
        let right_edge = if side { gr.right() } else { r.right() };
        let mut taken: Vec<Rect> = at.iter().map(|a| Rect::new(a.1, a.2, 1, 1)).collect();
        // The picked place and the aim name themselves first.
        at.sort_by_key(|a| (picked != Some(a.0), aim != Some(a.0), a.0));
        for (k, x, y) in at {
            let text = self.spot_text(i, &g.places[k]);
            let w = width(&text);
            let right = Rect::new(x + 1, y, w + 1, 1);
            let left = Rect::new(x.saturating_sub(w + 1), y, w + 1, 1);
            // The faced place may also sit on the row above or below, centred.
            let cx = x.saturating_sub(w / 2).max(r.x).min(right_edge.saturating_sub(w));
            let mut spots = vec![right, left];
            if aim == Some(k) || picked == Some(k) {
                spots.extend([Rect::new(cx, y.saturating_sub(1), w, 1), Rect::new(cx, y + 1, w, 1)]);
            }
            let fits = |c: &Rect| {
                c.x >= r.x && c.right() <= right_edge && c.y >= gr.y && c.bottom() <= gr.bottom() && !taken.iter().any(|t| t.intersects(*c))
            };
            let Some(spot) = spots.into_iter().find(fits) else { continue };
            let tx = if spot == right { spot.x + 1 } else { spot.x };
            let y = spot.y;
            let mut st = self.st(pal.text);
            if picked == Some(k) || aim == Some(k) {
                st = st.add_modifier(Modifier::BOLD);
            }
            put(buf, tx, y, &text, w, st);
            self.hit(spot, Hit::Item(i, k));
            taken.push(spot);
        }

        // Beside it, every place: `○` for one on the far side.
        if side {
            let lx = gr.right() + 2;
            let lw = r.right().saturating_sub(lx);
            let n = g.places.len();
            let room = gh as usize;
            let rows = if n > room { room - 1 } else { n };
            let first = match sel {
                Some(k) if k < n && k >= rows => k + 1 - rows,
                _ => 0,
            };
            let now = self.wall();
            let age = |p: &Spot| p.at.map(|a| format!("  {}", ago((now as f64 - a).max(0.0)))).unwrap_or_default();
            // Ages show for every row or none, so the column reads clean.
            let ages = (first..n).take(rows).all(|k| {
                let p = &g.places[k];
                width(&self.spot_text(i, p)) as usize + width(&age(p)) as usize + 2 <= lw as usize
            });
            for (row, k) in (first..n).take(rows).enumerate() {
                let p = &g.places[k];
                let y = r.y + row as u16;
                let near = project(unit(p.lon, p.lat), face).is_some();
                let (g_, gc) = match (p.down(), near) {
                    (true, _) => ("✕", pal.bad),
                    (false, true) => ("●", color),
                    (false, false) => ("○", pal.muted),
                };
                put(buf, lx, y, g_, 1, self.st(gc));
                let mut st = self.st(pal.text);
                if sel == Some(k) {
                    st = st.add_modifier(Modifier::REVERSED);
                } else if hov == Some(k) {
                    st = st.add_modifier(Modifier::BOLD);
                }
                let name = self.spot_text(i, p);
                let text = if ages { format!("{name}{}", age(p)) } else { trunc(&name, lw.saturating_sub(2) as usize) };
                put(buf, lx + 2, y, &text, lw.saturating_sub(2), st);
                self.hit(Rect::new(lx, y, lw, 1), Hit::Item(i, k));
            }
            if n > rows {
                let more = n - rows - first;
                if more > 0 {
                    put(buf, lx, r.y + rows as u16, &format!("+{more} more"), lw, self.st(pal.muted));
                }
            }
        }
        if summary {
            let spans = self.globe_line(i, g, r.width as usize);
            f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, r.bottom() - 1, r.width, 1));
        }
    }

    /// "12 places · newest Tokyo 2s ago · ✕ 1 down".
    pub(super) fn globe_line(&self, _i: usize, g: &Geo, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        if g.places.is_empty() {
            return vec![Span::styled("no places", self.st(pal.muted))];
        }
        let count = Span::styled(crate::dash::collab::count(g.places.len(), "place", "places"), self.st(pal.text));
        let sep = || Span::styled(" · ", self.st(pal.line));
        let newest = g.newest().map(|k| {
            let p = &g.places[k];
            let age = p.at.map(|a| format!(" {}", ago((self.wall() as f64 - a).max(0.0)))).unwrap_or_default();
            vec![sep(), Span::styled("newest ", self.st(pal.muted)), Span::styled(format!("{}{age}", p.label), self.st(pal.text))]
        });
        let down = g.places.iter().filter(|p| p.down()).count();
        let down = if down > 0 { vec![sep(), Span::styled(format!("✕ {down} down"), self.st(pal.bad))] } else { vec![] };
        let newest = newest.unwrap_or_default();
        ladder(
            vec![
                [vec![count.clone()], newest.clone(), down.clone()].concat(),
                [vec![count.clone()], down.clone()].concat(),
                vec![count],
            ],
            w,
        )
    }

    /// Hovering a marker: "Tokyo · 120 · 2s ago · 35.7°N 139.7°E".
    pub(super) fn globe_caption(&self, i: usize, g: &Geo, k: usize) -> Option<String> {
        let p = g.places.get(k)?;
        let v = p.value.map(|v| format!(" · {}", fmt_num(v, &self.dash.panels[i].fmt))).unwrap_or_default();
        let age = p.at.map(|a| format!(" · {}", ago((self.wall() as f64 - a).max(0.0)))).unwrap_or_default();
        let down = if p.down() { " · down" } else { "" };
        Some(format!("{}{v}{age} · {}{down}", p.label, latlon(p.lat, p.lon)))
    }

    /// Places that went down with the last change, for a toast.
    pub(super) fn globe_news(&self, i: usize, g: &Geo) -> Vec<String> {
        let Some(Data::Globe(b)) = self.before2(i) else { return vec![] };
        g.places
            .iter()
            .filter(|p| p.down() && b.find(&p.label).is_some_and(|k| !b.places[k].down()))
            .map(|p| format!("{} down", p.label))
            .collect()
    }
}

/// The places as the map's list draws them.
fn places(g: &Geo) -> Vec<Place> {
    g.places
        .iter()
        .map(|p| Place { label: p.label.clone(), lat: p.lat, lon: p.lon, value: p.value, state: p.state, row: p.row.clone() })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::dash::ui::motion2::kit::*;

    const GLOBE: &str = "kind = \"globe\"\nitems = \"places\"";

    #[test]
    fn the_newest_event_wins_within_one_second() {
        let mut d = board(GLOBE);
        let p = |n: &str, lon: f64, at: &str| json!({"name": n, "lat": 0.0, "lon": lon, "value": 1, "at": at});
        feed(&mut d, 0, json!({"places": [p("Early", 0.0, "2026-12-05T12:00:00.900Z"), p("Late", 90.0, "2026-12-05T12:00:00.095Z")]}));
        let Ok(crate::dash::model::PanelData::Motion2(Data::Globe(g))) = &d.panels[0].data else { panic!() };
        assert_eq!(g.places[g.newest().unwrap()].label, "Early", "0.900 is after 0.095");
    }

    fn world(newest: &str, down: Option<&str>) -> Value {
        let at = |n: &str| if n == newest { NOW - 30 } else { NOW - 600 };
        let st = |n: &str| if Some(n) == down { "down" } else { "up" };
        let p = |n: &str, lat: f64, lon: f64, v: f64| json!({"name": n, "lat": lat, "lon": lon, "value": v, "at": at(n), "state": st(n)});
        json!({
            "places": [p("London", 51.5, -0.1, 300.0), p("Tokyo", 35.7, 139.7, 120.0), p("New York", 40.7, -74.0, 90.0), p("Sydney", -33.9, 151.2, 40.0)],
            "routes": [{"from": "London", "to": "New York"}],
        })
    }

    #[test]
    fn the_coastline_comes_out_of_the_map_once() {
        let c = coast();
        assert!(c.len() > 3_000, "{}", c.len());
        assert!(c.iter().all(|v| ((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) - 1.0).abs() < 1e-9));
        assert!(std::ptr::eq(c, coast()));
    }

    #[test]
    fn projection_hides_the_far_side_and_arcs_follow_great_circles() {
        assert_eq!(project(unit(0.0, 0.0), (0.0, 0.0)), Some((0.0, 0.0)));
        assert!(project(unit(180.0, 0.0), (0.0, 0.0)).is_none());
        let (x, y) = project(unit(90.0, 0.0), (0.0, 0.0)).unwrap();
        assert!((x - 1.0).abs() < 1e-9 && y.abs() < 1e-9, "the east limb is on the right");
        let arc = great_circle(unit(0.0, 0.0), unit(90.0, 0.0), 2);
        assert!((arc[1][0] - 45f64.to_radians().cos()).abs() < 1e-9, "the middle of the arc is half way round");
        assert_eq!(facing(&Spot { label: String::new(), lat: 35.7, lon: 139.7, value: None, state: None, at: None, row: Value::Null }), (135.0, 30.0));
    }

    #[test]
    fn the_land_is_kept_between_frames_and_redrawn_for_a_new_box() {
        let mut d = board(GLOBE);
        d.hold_still();
        feed(&mut d, 0, world("Tokyo", None));
        let key = |d: &crate::dash::ui::Dash| d.memory(0, |m| m.land.as_ref().map(|l| l.0));
        let a = shot(&d, 0, 100, 30);
        let first = key(&d).expect("the land is kept");
        assert_eq!(shot(&d, 1, 100, 30), a, "a redraw from the kept land is the same");
        assert_eq!(key(&d), Some(first));
        shot(&d, 2, 60, 16);
        assert_ne!(key(&d), Some(first), "a new box draws the land again");
    }

    #[test]
    fn the_globe_faces_the_newest_event_and_lists_places_at_three_sizes() {
        let mut d = board(GLOBE);
        d.hold_still();
        feed(&mut d, 0, world("Tokyo", None));
        let big = shot(&d, 0, 100, 30);
        assert!(big.contains("Tokyo 120"), "{big}");
        assert!(big.contains("○ New York 90"), "New York is on the far side when Tokyo faces us:\n{big}");
        assert!(big.contains("4 places · newest Tokyo 30s ago"), "{big}");
        assert!(big.chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)), "{big}");
        let small = shot(&d, 0, 30, 6);
        assert!(small.contains("London"), "a short box lists:\n{small}");
        let mid = shot(&d, 0, 60, 20);
        assert!(mid.lines().count() == 20 && mid.contains("Tokyo"), "{mid}");
        let huge = shot(&d, 0, 160, 40);
        assert!(huge.contains("Sydney"), "{huge}");
    }

    #[test]
    fn a_new_event_turns_the_globe_in_six_steps_then_rests() {
        let mut d = board(GLOBE);
        feed(&mut d, 0, world("Tokyo", None));
        let _ = shot(&d, 60, 100, 30);
        feed(&mut d, 100, world("New York", None));
        let frames: Vec<String> = (100..108).map(|f| shot(&d, f, 100, 30)).collect();
        let distinct = frames.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(distinct >= 5, "it turns a step a frame: {distinct}");
        assert_eq!(frames[6], frames[7], "then rests");
        assert!(frames[7].contains("● New York 90") || frames[7].contains("New York 90"), "{}", frames[7]);
        assert!(frames[7].contains("○ Tokyo"), "Tokyo has gone round the back:\n{}", frames[7]);
    }

    #[test]
    fn the_entrance_draws_outline_and_land_together_and_rests_within_600_ms() {
        let mut d = board(GLOBE);
        feed(&mut d, 0, world("Tokyo", None));
        let rest = shot(&d, 40, 100, 30);
        let f0 = shot(&d, 0, 100, 30);
        // Land dots (not on the outline) already on the first frame.
        let inside = |s: &str| s.lines().skip(3).take(20).map(|l| l.chars().skip(8).take(30).filter(|c| ('\u{2801}'..='\u{28ff}').contains(c)).count()).sum::<usize>();
        assert!(inside(&f0) > 0, "the land comes with the outline:\n{f0}");
        let settled = (0..12).find(|&f| shot(&d, f, 100, 30) == rest).unwrap();
        assert!(settled <= 6, "at rest by frame {settled}, over 600 ms");
    }

    #[test]
    fn the_entrance_traces_the_outline_then_pings_the_markers() {
        let mut d = board(GLOBE);
        feed(&mut d, 0, world("Tokyo", None));
        let dots = |s: &str| s.chars().filter(|c| ('\u{2801}'..='\u{28ff}').contains(c)).count();
        let counts: Vec<usize> = (0..8).map(|f| dots(&shot(&d, f, 100, 30))).collect();
        assert!(counts[0] < counts[1], "the outline and land fill over two frames: {counts:?}");
        let (early, rest) = (shot(&d, 1, 100, 30), shot(&d, 40, 100, 30));
        assert!(early.matches('●').count() < rest.matches('●').count(), "markers come after the outline:\n{early}");
        let mut still = board(GLOBE);
        still.hold_still();
        feed(&mut still, 0, world("Tokyo", None));
        assert_eq!(shot(&still, 0, 100, 30), shot(&d, 40, 100, 30), "reduced motion is the rest frame");
    }

    #[test]
    fn a_place_that_goes_down_turns_to_the_front_and_toasts() {
        let mut d = board(GLOBE);
        feed(&mut d, 0, world("Tokyo", None));
        feed(&mut d, 100, world("Tokyo", Some("London")));
        let rest = shot(&d, 140, 100, 30);
        assert!(rest.contains("✕ London") || rest.contains("✕London") || rest.contains("✕ 1 down"), "{rest}");
        assert!(rest.contains("○ Tokyo"), "London came to the front:\n{rest}");
        assert!(d.toasts.iter().any(|t| t.text.contains("London down")), "{:?}", d.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
    }

    #[test]
    fn odd_places_list_or_say_so() {
        let mut d = board(GLOBE);
        d.hold_still();
        for (k, v) in [json!(null), json!({"places": [{"name": "x"}]}), json!({"places": [], "routes": [{"from": "a", "to": "b"}]})].into_iter().enumerate() {
            feed(&mut d, k as u64, v);
            for (w, h) in [(30, 6), (60, 20), (160, 40)] {
                assert_eq!(shot(&d, k as u64, w, h).lines().count(), h as usize);
            }
        }
        assert!(shot(&d, 2, 60, 20).contains("no place called a"));
    }
}
