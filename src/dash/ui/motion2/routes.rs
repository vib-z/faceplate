//! Routes: arcs between places on a flat map, raised above the coastline in
//! braille, each with its rate at its midpoint and a marker at each end.
//! `dots = true` draws the land as a lattice of dots. Under 30 columns or 8
//! rows it lists the routes: `London → New York 1.2k/s`.
//!
//! Motion: in, the arcs trace from origin to destination one after another,
//! each endpoint pinging as its arc lands. When a route's count rises, one
//! pulse `•` with a two-cell trail steps along it and its rate flashes. A
//! route that fails goes dashed with `✕`, pulses and posts a toast.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::super::charts::{put, trunc, width};
use super::super::motion::moves;
use super::super::{Dash, Hit};
use super::globe::{ARC, Dots, LAND, coast_deg};
use super::ladder;
use crate::dash::motion2::{Data, Geo, Route, short_rate};
use crate::motion as m;

/// The latitudes drawn, as the map draws them.
const LAT: (f64, f64) = (-58.0, 84.0);

/// Steps a pulse takes along a route.
const PULSE: u64 = 5;

#[cfg(test)]
thread_local! {
    /// Arcs made on this thread, to prove a redraw makes none.
    static ARCS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Points along a route's arc in dots: a curve lifted above the straight
/// line by a quarter of its length, `n` + 1 points from origin to end.
pub(crate) fn arc(a: (f64, f64), b: (f64, f64), n: usize) -> Vec<(f64, f64)> {
    #[cfg(test)]
    ARCS.with(|c| c.set(c.get() + 1));
    let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let c = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0 - len / 4.0);
    (0..=n)
        .map(|k| {
            let t = k as f64 / n.max(1) as f64;
            let u = 1.0 - t;
            (u * u * a.0 + 2.0 * u * t * c.0 + t * t * b.0, u * u * a.1 + 2.0 * u * t * c.1 + t * t * b.1)
        })
        .collect()
}

/// What a routes map makes once per data and box.
struct Map {
    land: Dots,
    /// Each route's arc, in dots, wrapped at the seam.
    paths: Vec<Vec<(f64, f64)>>,
    /// Where each route stood in the data before the last change.
    was: Vec<Option<usize>>,
}

impl Dash {
    fn old_routes(&self, i: usize) -> Option<&Geo> {
        match self.before2(i) {
            Some(Data::Routes(b)) => Some(b),
            _ => None,
        }
    }

    /// The same route before the last change.
    fn route_was<'a>(&'a self, i: usize, g: &Geo, r: &Route) -> Option<&'a Route> {
        let b = self.old_routes(i)?;
        let key = g.route_key(r);
        b.routes.iter().find(|x| b.route_key(x) == key)
    }

    pub(super) fn draw_routes(&self, f: &mut Frame, i: usize, r: Rect, g: &Geo, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        if g.routes.is_empty() {
            f.render_widget(Paragraph::new("no routes").style(self.st(pal.muted)), r);
            return;
        }
        if r.width < 30 || r.height < 8 {
            return self.draw_route_list(f, i, r, g, color, hovered);
        }
        let (sel, hov) = self.picks(i, hovered);
        let picked = sel.or(hov);
        let summary = r.height >= 10;
        // Under a tall map, the routes listed by rate.
        let listed = if r.height >= 16 { g.routes.len().min((r.height as usize - 10) / 2) } else { 0 };
        let mh = r.height - u16::from(summary) - listed as u16;
        let mr = Rect::new(r.x, r.y, r.width, mh);
        let fmt = &self.dash.panels[i].fmt;
        let cfg_dots = self.dash.panels[i].motion2.as_ref().is_some_and(|c| c.dots);
        let (dw, dh) = (2.0 * f64::from(mr.width), 4.0 * f64::from(mr.height));
        let to_dot = |lon: f64, lat: f64| ((lon + 180.0) / 360.0 * (dw - 1.0), (LAT.1 - lat.clamp(LAT.0, LAT.1)) / (LAT.1 - LAT.0) * (dh - 1.0));
        // The map wraps: one turn of the globe is this many dots across.
        let turn = dw - 1.0;
        let old = self.old_routes(i);
        // Made once per data and box: the land (thousands of coast points),
        // each route's arc, and where each route stood before the change.
        let map = self.memo(i, mr, || {
            let mut land = Dots::new(mr.width as usize, mr.height as usize);
            for &(lon, lat) in coast_deg().iter().filter(|p| (LAT.0..=LAT.1).contains(&p.1)) {
                let (x, y) = to_dot(lon, lat);
                // The lattice: one dot in every other column and row.
                if cfg_dots && ((x as usize) % 2 == 1 || (y as usize) % 2 == 1) {
                    continue;
                }
                land.set(x, y, LAND);
            }
            let paths = g
                .routes
                .iter()
                .map(|rt| {
                    // The shorter way round, wrapping at the seam.
                    let (a, b) = (&g.places[rt.from], &g.places[rt.to]);
                    let blon = a.lon + (b.lon - a.lon + 180.0).rem_euclid(360.0) - 180.0;
                    arc(to_dot(a.lon, a.lat), to_dot(blon, b.lat), 64).into_iter().map(|(x, y)| (x.rem_euclid(turn), y)).collect()
                })
                .collect();
            let was = match old {
                Some(o) => {
                    let mut at = std::collections::HashMap::new();
                    for (j, x) in o.routes.iter().enumerate() {
                        at.entry(o.route_key(x)).or_insert(j);
                    }
                    g.routes.iter().map(|rt| at.get(&g.route_key(rt)).copied()).collect()
                }
                None => vec![None; g.routes.len()],
            };
            Map { land, paths, was }
        });
        // The same route before the last change.
        let route_was = |k: usize| old.zip(map.was[k]).map(|(o, j)| &o.routes[j]);
        let mut dots = map.land.clone();
        let cell = |(x, y): (f64, f64)| (mr.x + (x / 2.0) as u16, mr.y + (y / 4.0) as u16);
        let entrance = self.entry(i);
        let since = self.since(i, self.tick());
        // The frame of the entrance each endpoint arrives on.
        let mut lands: Vec<Option<u64>> = vec![None; g.places.len()];
        let mut paths = vec![];
        for (k, rt) in g.routes.iter().enumerate() {
            let pts = &map.paths[k];
            // One after another on the way in; a new route traces on its own.
            let delay = k.min(2) as u64;
            let shown = match (entrance, route_was(k).is_some() || old.is_none()) {
                (Some(_), _) => moves::trace(pts.len(), 2, delay, entrance),
                (None, false) => moves::trace(pts.len(), 4, 0, since),
                (None, true) => pts.len(),
            };
            for (end, at) in [(rt.from, delay), (rt.to, delay + 1)] {
                lands[end] = Some(lands[end].map_or(at, |a| a.min(at)));
            }
            for (j, &(x, y)) in pts.iter().enumerate().take(shown) {
                // The arc's own cells take the pointer, whatever its label does.
                if j % 4 == 0 && j > 0 && j + 1 < pts.len() {
                    let (cx, cy) = cell((x, y));
                    self.hit(Rect::new(cx, cy, 1, 1), Hit::Item(i, k));
                }
                if rt.failed() && j % 6 >= 3 {
                    continue;
                }
                dots.set(x, y, ARC);
            }
            paths.push((pts, shown));
        }
        let buf = f.buffer_mut();
        dots.paint(buf, mr, |layer| match layer {
            ARC => self.st(color),
            _ => self.st(pal.muted),
        });

        // The routes whose count rose: each carries a pulse.
        let rose: Vec<bool> = g
            .routes
            .iter()
            .enumerate()
            .map(|(k, rt)| !rt.failed() && route_was(k).is_some_and(|w| rt.count.is_some() && w.count < rt.count))
            .collect();
        // Endpoints: a marker each, pinging as its arc lands, and again as
        // a pulse arrives.
        let mut taken: Vec<Rect> = vec![];
        let mut ends = vec![];
        for (k, p) in g.places.iter().enumerate() {
            if !g.routes.iter().any(|r| r.from == k || r.to == k) {
                continue;
            }
            // After the first data an endpoint pings from when its arc lands.
            let glyph = match (self.old_routes(i).is_none(), since, lands[k]) {
                (true, Some(s), Some(at)) => match s.checked_sub(at) {
                    None => continue,
                    // Two quick rings, `∘` then `○`, so the way in rests
                    // within 600 ms.
                    Some(d) => m::PING.get(d as usize + 1).filter(|_| d < 2).copied().unwrap_or("●"),
                },
                _ => "●",
            };
            let arrived = since.filter(|&s| s + 1 >= PULSE && g.routes.iter().zip(&rose).any(|(r, &up)| up && r.to == k));
            let glyph = arrived.and_then(|s| m::ping_glyph(s + 1 - PULSE + 4)).unwrap_or(glyph);
            // Wrapped as the arcs are, so a place on the seam sits where
            // its routes end.
            let (x, y) = to_dot(p.lon, p.lat);
            let (x, y) = cell((x.rem_euclid(turn), y));
            put(buf, x, y, glyph, 1, self.st(color).add_modifier(Modifier::BOLD));
            taken.push(Rect::new(x, y, 1, 1));
            ends.push((k, x, y));
        }

        // Pulses on the routes whose count rose, then the rates at the midpoints.
        let mut pulses: Vec<(u16, u16, &str)> = vec![];
        for (k, rt) in g.routes.iter().enumerate() {
            let (pts, shown) = &paths[k];
            let was = route_was(k);
            if rose[k] {
                // The arc's own cells, so the trail sits right behind the head.
                let mut path: Vec<(u16, u16)> = vec![];
                for &p in pts.iter() {
                    let c = cell(p);
                    if path.last() != Some(&c) {
                        path.push(c);
                    }
                }
                if let Some(h) = moves::travel(path.len(), PULSE, since) {
                    for t in moves::trail(h).into_iter().flatten() {
                        pulses.push((path[t].0, path[t].1, "·"));
                    }
                    pulses.push((path[h].0, path[h].1, "•"));
                }
            }
            if *shown < pts.len() {
                continue;
            }
            let mid = cell(pts[pts.len() / 2]);
            let rate = rt.rate.map(|v| short_rate(v, fmt));
            let mut text = rate.unwrap_or_default();
            if rt.failed() {
                text = if text.is_empty() { "✕".into() } else { format!("✕ {text}") };
            }
            if text.is_empty() {
                continue;
            }
            let w = width(&text);
            let x = mid.0.saturating_sub(w / 2).max(mr.x).min(mr.right().saturating_sub(w));
            let spot = Rect::new(x, mid.1, w, 1);
            if taken.iter().any(|t| t.intersects(spot)) && picked != Some(k) {
                continue;
            }
            let mut st = self.st(if rt.failed() { pal.bad } else { pal.text });
            if rt.failed() && was.is_some_and(|w| !w.failed()) && since.is_some_and(|s| s < 4 && s % 2 == 0) {
                st = st.add_modifier(Modifier::REVERSED);
            }
            if picked == Some(k) {
                st = st.add_modifier(Modifier::REVERSED);
            }
            // A changed rate flashes from its first changed character. The old
            // route's ends index the old places, so only its rate is read.
            let old = was.and_then(|w| w.rate).map(|v| short_rate(v, fmt));
            let mut cx = x;
            for sp in self.flash(i, old.as_deref(), &text, st) {
                let n = width(&sp.content);
                put(buf, cx, mid.1, &sp.content, n, sp.style);
                cx += n;
            }
            self.hit(spot, Hit::Item(i, k));
            taken.push(spot);
        }

        // Endpoint names where there is room.
        for (k, x, y) in ends {
            let label = &g.places[k].label;
            let w = width(label);
            let right = Rect::new(x + 2, y, w, 1);
            let left = Rect::new(x.saturating_sub(w + 1), y, w, 1);
            if let Some(spot) = [right, left].into_iter().find(|c| c.x >= mr.x && c.right() <= mr.right() && !taken.iter().any(|t| t.intersects(*c))) {
                put(buf, spot.x, y, label, w, self.st(pal.muted));
                taken.push(spot);
            }
        }

        // The pulses go over the land and arcs, under markers, rates and names.
        for (x, y, g) in pulses.into_iter().filter(|p| !taken.iter().any(|t| t.contains(ratatui::layout::Position { x: p.0, y: p.1 }))) {
            let st = if g == "•" { self.st(color).add_modifier(Modifier::BOLD) } else { self.st(color) };
            put(buf, x, y, g, 1, st);
        }
        if listed > 0 {
            let lr = Rect::new(r.x, mr.bottom(), r.width, listed as u16);
            self.route_rows(f, i, lr, g, color, sel, hov);
        }
        if summary {
            let spans = self.routes_line(i, g, r.width as usize);
            f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, r.bottom() - 1, r.width, 1));
        }
    }

    /// The routes as rows: `● London → New York 1.2k/s`, `✕` when failed.
    #[allow(clippy::too_many_arguments)]
    fn route_rows(&self, f: &mut Frame, i: usize, r: Rect, g: &Geo, color: Color, sel: Option<usize>, hov: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let n = g.routes.len();
        let rows = r.height as usize;
        let first = match sel {
            Some(k) if k < n && k >= rows => k + 1 - rows,
            _ => 0,
        };
        let buf = f.buffer_mut();
        for (row, k) in (first..n).take(rows).enumerate() {
            let rt = &g.routes[k];
            let y = r.y + row as u16;
            let (gl, gc) = if rt.failed() { ("✕", pal.bad) } else { ("●", color) };
            put(buf, r.x, y, gl, 1, self.st(gc));
            let mut st = self.st(pal.text);
            if sel == Some(k) {
                st = st.add_modifier(Modifier::REVERSED);
            } else if hov == Some(k) {
                st = st.add_modifier(Modifier::BOLD);
            }
            let text = trunc(&g.route_text(rt, fmt), r.width.saturating_sub(2) as usize);
            put(buf, r.x + 2, y, &text, r.width.saturating_sub(2), st);
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
    }

    fn draw_route_list(&self, f: &mut Frame, i: usize, r: Rect, g: &Geo, color: Color, hovered: Option<usize>) {
        let (sel, hov) = self.picks(i, hovered);
        self.visible.borrow_mut()[i] = (r.height as usize).max(1);
        self.route_rows(f, i, r, g, color, sel, hov);
    }

    /// "8 routes · top London → New York 1.2k/s · ✕ 1 failed".
    pub(super) fn routes_line(&self, i: usize, g: &Geo, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        if g.routes.is_empty() {
            return vec![Span::styled("no routes", self.st(pal.muted))];
        }
        let count = Span::styled(crate::dash::collab::count(g.routes.len(), "route", "routes"), self.st(pal.text));
        let sep = || Span::styled(" · ", self.st(pal.line));
        let top = vec![sep(), Span::styled("top ", self.st(pal.muted)), Span::styled(g.route_text(&g.routes[0], &self.dash.panels[i].fmt), self.st(pal.text))];
        let failed = g.routes.iter().filter(|r| r.failed()).count();
        let failed = if failed > 0 { vec![sep(), Span::styled(format!("✕ {failed} failed"), self.st(pal.bad))] } else { vec![] };
        ladder(
            vec![
                [vec![count.clone()], top, failed.clone()].concat(),
                [vec![count.clone()], failed].concat(),
                vec![count],
            ],
            w,
        )
    }

    /// Routes that failed with the last change, for a toast.
    pub(super) fn routes_news(&self, i: usize, g: &Geo) -> Vec<String> {
        g.routes
            .iter()
            .filter(|r| r.failed() && self.route_was(i, g, r).is_some_and(|w| !w.failed()))
            .map(|r| format!("{} → {} failed", g.places[r.from].label, g.places[r.to].label))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::dash::ui::motion2::kit::*;

    const ROUTES: &str = "kind = \"routes\"\nitems = \"routes\"\nsuffix = \"/s\"";

    fn net(count: u64, failed: bool) -> Value {
        json!({
            "places": [
                {"name": "London", "lat": 51.5, "lon": -0.1},
                {"name": "New York", "lat": 40.7, "lon": -74.0},
                {"name": "Tokyo", "lat": 35.7, "lon": 139.7},
            ],
            "routes": [
                {"from": "London", "to": "New York", "rate": 1200, "count": count},
                {"from": "Tokyo", "to": "London", "rate": 300, "count": 10, "status": if failed { "failed" } else { "ok" }},
            ],
        })
    }

    /// The columns where route `k` takes the pointer.
    fn arc_columns(d: &Dash, w: u16, h: u16, k: usize) -> Vec<u16> {
        draw(d, 100, w, h);
        let mut cols: Vec<u16> = (0..w).filter(|&x| (0..h).any(|y| d.hit_at(x, y) == Some(Hit::Item(0, k)))).collect();
        cols.dedup();
        cols
    }

    #[test]
    fn a_route_across_the_antimeridian_goes_the_short_way() {
        let mut d = board(ROUTES);
        let p = |n: &str, lon: f64| json!({"name": n, "lat": 0.0, "lon": lon});
        feed(&mut d, 0, json!({"places": [p("East", 170.0), p("West", -170.0)], "routes": [{"from": "East", "to": "West", "rate": 7}]}));
        let cols = arc_columns(&d, 100, 14, 0);
        assert!(!cols.is_empty() && cols.iter().all(|&x| !(15..85).contains(&x)), "near the seam only: {cols:?}\n{}", shot(&d, 100, 100, 14));
    }

    #[test]
    fn a_route_along_the_seam_draws_its_arc_by_its_ends() {
        let mut d = board(ROUTES);
        d.hold_still();
        let p = |n: &str, lat: f64| json!({"name": n, "lat": lat, "lon": 180.0});
        feed(&mut d, 0, json!({"places": [p("North", 45.0), p("South", -30.0)], "routes": [{"from": "North", "to": "South", "rate": 7}]}));
        let cols = arc_columns(&d, 100, 14, 0);
        let b = draw(&d, 100, 100, 14);
        let marks: Vec<u16> = (0..100).filter(|&x| (0..14).any(|y| b[(x, y)].symbol() == "●")).collect();
        assert!(marks.len() == 1 && cols.iter().all(|c| c.abs_diff(marks[0]) <= 5), "markers {marks:?}, arc {cols:?}\n{}", shot(&d, 100, 100, 14));
    }

    #[test]
    fn a_redraw_makes_no_arcs_until_the_data_or_the_box_changes() {
        let mut d = board(ROUTES);
        let three = |n: u64| {
            let mut v = net(n, false);
            v["places"].as_array_mut().unwrap().push(json!({"name": "Sydney", "lat": -33.9, "lon": 151.2}));
            v["routes"].as_array_mut().unwrap().push(json!({"from": "Tokyo", "to": "Sydney", "rate": 90, "count": 3}));
            v
        };
        feed(&mut d, 0, three(10));
        shot(&d, 40, 80, 24);
        feed(&mut d, 100, three(11));
        shot(&d, 100, 80, 24);
        let made = ARCS.with(|c| c.get());
        for f in [101, 102, 103, 110, 140] {
            shot(&d, f, 80, 24);
        }
        assert_eq!(ARCS.with(|c| c.get()), made, "redraws, moving or at rest, reuse the arcs");
        shot(&d, 140, 100, 24);
        assert!(ARCS.with(|c| c.get()) > made, "a new box makes them again");
    }

    #[test]
    fn null_ids_are_no_ids_and_a_route_is_known_by_its_ends() {
        let mut d = board(ROUTES);
        let spring = |lat: f64, lon: f64| json!({"name": "Springfield", "lat": lat, "lon": lon, "id": null});
        let (east, west) = (spring(42.0, -72.0), spring(44.0, -123.0));
        feed(&mut d, 0, json!({"routes": [{"from": east, "to": west, "rate": 39}, {"from": west, "to": east, "rate": 5}]}));
        let Ok(crate::dash::model::PanelData::Motion2(x)) = &d.panels[0].data else { panic!("{:?}", d.panels[0].data) };
        let j = x.json(&Default::default());
        assert_eq!(j["places"].as_array().unwrap().len(), 2, "{j}");
        let ends = |k: usize| (j["routes"][k]["from_place"].clone(), j["routes"][k]["to_place"].clone());
        assert_ne!(ends(0).0, ends(0).1, "{j}");
        assert_eq!(ends(0), (ends(1).1, ends(1).0), "{j}");
        // The selection stays on 39/s when the two routes swap places.
        d.panels[0].selected = 0;
        feed(&mut d, 100, json!({"routes": [{"from": west, "to": east, "rate": 5}, {"from": east, "to": west, "rate": 39}]}));
        let Ok(crate::dash::model::PanelData::Motion2(Data::Routes(g))) = &d.panels[0].data else { panic!() };
        assert_eq!(g.routes[d.panels[0].selected].rate, Some(39.0));
    }

    #[test]
    fn an_explicit_end_id_names_the_place_it_joins_for_later_routes() {
        let mut d = board(ROUTES);
        let a = json!({"name": "A", "lat": 10.0, "lon": 10.0, "id": null});
        let b = json!({"name": "B", "lat": 20.0, "lon": 40.0});
        let inline = json!({"name": "A", "lat": 10.0, "lon": 10.0, "id": "a-explicit"});
        feed(&mut d, 0, json!({"places": [a, b], "routes": [{"from": inline, "to": "B", "rate": 3}, {"from": "a-explicit", "to": "B", "rate": 4}]}));
        let Ok(crate::dash::model::PanelData::Motion2(Data::Routes(g))) = &d.panels[0].data else { panic!("{:?}", d.panels[0].data) };
        assert_eq!((g.places.len(), g.routes[0].from), (2, g.routes[1].from));
    }

    #[test]
    fn a_refresh_that_drops_unused_places_keeps_each_route_on_its_own() {
        let mut d = board(ROUTES);
        let p = |n: &str, lon: f64| json!({"name": n, "lat": 10.0, "lon": lon});
        let unused: Vec<Value> = (0..4).map(|k| p(&format!("U{k}"), -150.0 + 20.0 * k as f64)).collect();
        let mut places = unused.clone();
        places.extend([p("A", 0.0), p("B", 40.0)]);
        feed(&mut d, 0, json!({"places": places, "routes": [{"from": "A", "to": "B", "rate": 10}]}));
        shot(&d, 40, 80, 24);
        feed(&mut d, 100, json!({"places": [p("A", 0.0), p("B", 40.0)], "routes": [{"from": "A", "to": "B", "rate": 11}]}));
        for f in [100, 101, 102, 140] {
            let s = shot(&d, f, 80, 24);
            assert!(s.contains("11/s"), "{s}");
        }
    }

    #[test]
    fn an_impossible_rate_or_count_says_so() {
        let mut d = board(ROUTES);
        let p = |n: &str, lon: f64| json!({"name": n, "lat": 10.0, "lon": lon});
        for (rt, says) in [
            (json!({"from": "A", "to": "B", "rate": -3}), "routes row 1: rate -3 is below zero"),
            (json!({"from": "A", "to": "B", "count": "NaN"}), "routes row 1: count NaN is not a finite number"),
        ] {
            feed(&mut d, 0, json!({"places": [p("A", 0.0), p("B", 40.0)], "routes": [rt]}));
            let err = d.panels[0].data.as_ref().err().cloned().unwrap_or_default();
            assert_eq!(err, says);
        }
    }

    #[test]
    fn an_arc_takes_the_pointer_without_a_rate() {
        let mut d = board(ROUTES);
        let p = |n: &str, lat: f64, lon: f64| json!({"name": n, "lat": lat, "lon": lon});
        feed(&mut d, 0, json!({"places": [p("London", 51.5, -0.1), p("New York", 40.7, -74.0)], "routes": [{"from": "London", "to": "New York", "count": 4}]}));
        let cols = arc_columns(&d, 80, 12, 0);
        assert!(cols.len() >= 5, "the arc's cells: {cols:?}\n{}", shot(&d, 100, 80, 12));
    }

    #[test]
    fn places_that_share_a_name_stay_apart_and_a_bare_name_must_be_one() {
        let mut d = board(ROUTES);
        let spring = |lat: f64, lon: f64| json!({"name": "Springfield", "lat": lat, "lon": lon});
        feed(&mut d, 0, json!({"routes": [{"from": spring(42.0, -72.0), "to": spring(44.0, -123.0), "rate": 39}]}));
        let Ok(crate::dash::model::PanelData::Motion2(Data::Routes(g))) = &d.panels[0].data else { panic!("{:?}", d.panels[0].data) };
        assert_eq!(g.places.len(), 2, "{:?}", g.places);
        assert_ne!(g.routes[0].from, g.routes[0].to, "no self-route");
        // A bare name that two places share is an error, not the first match.
        feed(&mut d, 100, json!({"places": [spring(42.0, -72.0), spring(44.0, -123.0), {"name": "Boston", "lat": 42.4, "lon": -71.1}],
            "routes": [{"from": "Boston", "to": "Springfield", "rate": 3}]}));
        let err = d.panels[0].data.as_ref().err().cloned().unwrap_or_default();
        assert!(err.contains("Springfield") && err.contains("2 places"), "{err}");
    }

    #[test]
    fn an_arc_rises_between_its_ends() {
        let pts = arc((0.0, 10.0), (20.0, 10.0), 4);
        assert_eq!(pts[0], (0.0, 10.0));
        assert_eq!(pts[4], (20.0, 10.0));
        assert!(pts[2].1 < 10.0, "the middle is raised (up is smaller y): {pts:?}");
    }

    #[test]
    fn routes_draw_with_rates_and_list_at_three_sizes() {
        let mut d = board(ROUTES);
        d.hold_still();
        feed(&mut d, 0, net(5000, false));
        let big = shot(&d, 0, 100, 30);
        assert!(big.contains("1.2k/s") && big.contains("London") && big.contains("New York"), "{big}");
        assert!(big.contains("2 routes · top London → New York 1.2k/s"), "{big}");
        let small = shot(&d, 0, 30, 6);
        assert!(small.contains("London → New York"), "a short box lists:\n{small}");
        assert_eq!(shot(&d, 0, 60, 20).lines().count(), 20);
        let huge = shot(&d, 0, 160, 40);
        assert!(huge.contains("● London → New York 1.2k/s") && huge.contains("● Tokyo → London 300/s"), "listed under the map:\n{huge}");
    }

    #[test]
    fn a_pulse_steps_along_a_route_whose_count_rose_then_rests() {
        let mut d = board(ROUTES);
        feed(&mut d, 0, net(5000, false));
        let rest = shot(&d, 60, 100, 30);
        feed(&mut d, 100, net(5001, false));
        let frames: Vec<String> = (100..112).map(|f| shot(&d, f, 100, 30)).collect();
        assert!(frames[..PULSE as usize].iter().filter(|s| s.contains('•')).count() >= 2, "a pulse on the steps:\n{}", frames[0]);
        assert!(!frames[5].contains('•') && frames[10] == frames[11], "then the map rests");
        let body = |s: &str| s.lines().skip(2).take(18).collect::<Vec<_>>().join("\n");
        assert_eq!(body(&frames[11]), body(&rest), "as it was before");
    }

    #[test]
    fn the_pulse_keeps_off_names_rates_and_markers_and_the_end_pings() {
        let mut d = board(ROUTES);
        feed(&mut d, 0, net(5000, false));
        let rest = shot(&d, 60, 100, 30);
        feed(&mut d, 100, net(5001, false));
        for f in 100..105 {
            let s = shot(&d, f, 100, 30);
            for word in ["London", "New York", "Tokyo", "1.2k/s", "300/s"] {
                assert_eq!(s.matches(word).count(), rest.matches(word).count(), "{word} reads whole at frame {f}:\n{s}");
            }
            assert!(s.matches('●').count() + s.matches(['∘', '○', '◌']).count() >= rest.matches('●').count(), "markers stay:\n{s}");
            if let Some(l) = s.lines().find(|l| l.contains('•') && l.contains('·')) {
                let (a, b) = (l.find('•').unwrap(), l.find('·').unwrap());
                assert!(l[a.min(b)..a.max(b)].chars().count() <= 3, "a close trail:\n{l}");
            }
        }
        let landed = shot(&d, 104, 100, 30);
        assert!(landed.contains('○') || landed.contains('∘'), "New York pings as the pulse lands:\n{landed}");
    }

    #[test]
    fn a_failed_route_goes_dashed_with_a_cross_and_toasts() {
        let mut d = board(ROUTES);
        feed(&mut d, 0, net(5000, false));
        feed(&mut d, 100, net(5000, true));
        let s = shot(&d, 140, 100, 30);
        assert!(s.contains("✕ 300/s") && s.contains("✕ 1 failed"), "{s}");
        assert!(d.toasts.iter().any(|t| t.text.contains("Tokyo → London failed")));
    }

    #[test]
    fn the_entrance_rests_within_600_ms() {
        let mut d = board(ROUTES);
        feed(&mut d, 0, net(5000, false));
        let rest = shot(&d, 40, 100, 30);
        let settled = (0..14).find(|&f| shot(&d, f, 100, 30) == rest).unwrap();
        assert!(settled <= 6, "at rest by frame {settled}, over 600 ms");
    }

    #[test]
    fn the_entrance_traces_arcs_one_after_another() {
        let mut d = board(ROUTES);
        feed(&mut d, 0, net(5000, false));
        let dots = |s: &str| s.chars().filter(|c| ('\u{2801}'..='\u{28ff}').contains(c)).count();
        let f0 = shot(&d, 0, 100, 30);
        let f9 = shot(&d, 9, 100, 30);
        assert!(dots(&f0) < dots(&f9) && f0.matches("1.2k/s").count() < f9.matches("1.2k/s").count(), "the rate waits for its arc:\n{f0}");
        let mut still = board(ROUTES);
        still.hold_still();
        feed(&mut still, 0, net(5000, false));
        assert_eq!(shot(&still, 0, 100, 30), shot(&d, 40, 100, 30));
    }

    #[test]
    fn dots_draw_the_land_as_a_lattice_and_odd_data_says_so() {
        let mut plain = board(ROUTES);
        plain.hold_still();
        feed(&mut plain, 0, net(1, false));
        let mut dotted = board(&format!("{ROUTES}\ndots = true"));
        dotted.hold_still();
        feed(&mut dotted, 0, net(1, false));
        assert_ne!(shot(&plain, 0, 100, 30), shot(&dotted, 0, 100, 30));
        for (k, v) in [json!(null), json!({"routes": [{"from": "x", "to": "y"}]}), json!({"routes": "no"})].into_iter().enumerate() {
            feed(&mut plain, k as u64, v);
            for (w, h) in [(30, 6), (60, 20), (160, 40)] {
                assert_eq!(shot(&plain, k as u64, w, h).lines().count(), h as usize);
            }
            if k == 1 {
                assert!(shot(&plain, 1, 60, 20).contains("no place called x"));
            }
        }
    }
}
