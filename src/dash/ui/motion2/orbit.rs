//! Orbit: a centre (a lead, a service) with satellites on braille rings,
//! one ring per state: working inside, blocked (and failed) next, idle (and
//! done) outside. Each satellite is a glyph and a short name, its name on
//! the outer side so it clears the centre. Hovering one gives its name,
//! state and message on the bottom edge; a click selects it and Enter opens
//! its row. `--print` lists the satellites ring by ring.
//!
//! Motion: on the way in the rings sweep clockwise from twelve o'clock and
//! each satellite pings in as the sweep reaches it. A satellite whose state
//! changes travels to its place on its new ring in four steps, a dot
//! marking where it was a step before; one that finishes draws its check.
//! Blocked satellites breathe and the title counts them. Nothing moves
//! otherwise: there is no idle orbit.

use std::f64::consts::TAU;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Span,
    widgets::Paragraph,
};

use super::super::charts::{put, trunc, width};
use super::super::motion::{enter, moves};
use super::super::{Dash, Hit};
use super::globe::Dots;
use super::ladder;
use crate::dash::collab::State;
use crate::dash::motion2::{Data, Orbit, Ring, Sat};
use crate::motion as m;

/// Steps a satellite takes to its new place.
const MOVE: u64 = 4;
/// Each ring's radius, as a share of the outer ring's.
const RADII: [f64; 3] = [0.4, 0.7, 1.0];
/// Where each ring's first satellite sits, as a share of a slot, so the
/// rings' satellites do not line up.
const STAGGER: [f64; 3] = [0.0, 0.5, 0.25];
/// Cells a satellite's name may take.
const NAME: usize = 10;

/// An orbit in a box, in braille dots: its centre and the outer ring's radii.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sky {
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
}

/// The orbit for a `w` × `h` box whose longest name is `longest` cells: as
/// wide as the names allow, a little wider than tall.
fn sky(w: u16, h: u16, longest: usize) -> Sky {
    let room_x = 2.0 * (f64::from(w) / 2.0 - 2.0 - longest as f64).max(3.0);
    let room_y = 2.0 * f64::from(h) - 3.0;
    let rx = room_x.min(1.6 * room_y);
    Sky { cx: f64::from(w), cy: 2.0 * f64::from(h), rx, ry: room_y.min(1.2 * rx) }
}

/// The dot `turn` of the way round (clockwise from twelve) on a ring of
/// radius share `rad`.
fn at(s: Sky, rad: f64, turn: f64) -> (f64, f64) {
    let a = turn * TAU;
    (s.cx + s.rx * rad * a.sin(), s.cy - s.ry * rad * a.cos())
}

fn ring_index(r: Ring) -> usize {
    Ring::ALL.iter().position(|&x| x == r).unwrap_or(2)
}

/// The centre's words: `◉ lead`, or `◉` alone.
fn centre_text(o: &Orbit) -> String {
    if o.centre.is_empty() { "◉".to_string() } else { format!("◉ {}", trunc(&o.centre, 16)) }
}

/// The cells a glyph and its name take at dot (`x`, `y`), as (row, first
/// column, last column + 1): the name on the outer side.
fn span(s: Sky, (x, y): (f64, f64), name: usize) -> (i32, i32, i32) {
    let (gx, gy) = ((x / 2.0) as i32, (y / 4.0) as i32);
    if x >= s.cx { (gy, gx, gx + 2 + name as i32) } else { (gy, gx - 1 - name as i32, gx + 1) }
}

/// Each satellite's place: its ring and how far round it sits. They spread
/// evenly over their ring in the data's order, the rings staggered; then,
/// inside out, each moves along its ring by up to half a slot until its
/// glyph and name clear the centre, the box's edges and the satellites
/// placed before it. Also whether every one found such a place.
fn places(o: &Orbit, s: Sky) -> (Vec<(Ring, f64)>, bool) {
    let cw = width(&centre_text(o)) as i32;
    let (cx, cy) = ((s.cx / 2.0) as i32, (s.cy / 4.0) as i32);
    let mut taken = vec![(cy, cx - cw / 2 - 1, cx - cw / 2 + cw + 1)];
    let mut out = vec![(Ring::Idle, 0.0); o.sats.len()];
    let mut clear = true;
    let (cols, rows) = (s.cx as i32, (s.cy / 2.0) as i32);
    for (ri, &g) in Ring::ALL.iter().enumerate() {
        let on = o.on(g);
        let slot = 1.0 / on.len().max(1) as f64;
        for (j, &k) in on.iter().enumerate() {
            let want = (j as f64 + STAGGER[ri]) * slot;
            let name = width(&trunc(&o.sats[k].name, NAME)) as usize;
            let spot = |t: f64| span(s, at(s, RADII[ri], t), name);
            let free = |p: (i32, i32, i32)| {
                (0..rows).contains(&p.0) && p.1 >= 0 && p.2 <= cols && taken.iter().all(|q| q.0 != p.0 || p.2 < q.1 || q.2 < p.1)
            };
            // 0, then ±1, ±2, … steps of a 72nd of a turn.
            let best = (0..48)
                .map(|n| want + f64::from((n + 1) / 2) * if n % 2 == 0 { 1.0 } else { -1.0 } / 72.0)
                .take_while(|t| (t - want).abs() <= slot * 0.45)
                .find(|&t| free(spot(t)));
            clear &= best.is_some();
            let best = best.unwrap_or(want);
            taken.push(spot(best));
            out[k] = (g, best.rem_euclid(1.0));
        }
    }
    (out, clear)
}

/// Each ring's satellites, `working: core, charts`, wrapped to `w` cells
/// at the names, with how many names each row holds.
pub(super) fn roster(o: &Orbit, w: usize) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = vec![];
    for (ring, names) in o.roster() {
        let mut line = format!("{}:", ring.word());
        let mut n = 0;
        for (j, name) in names.iter().enumerate() {
            let sep = if j + 1 < names.len() { "," } else { "" };
            let word = format!(" {name}{sep}");
            if n > 0 && width(&line) as usize + width(&word) as usize > w {
                out.push((std::mem::replace(&mut line, " ".to_string()), n));
                n = 0;
            }
            line.push_str(&word);
            n += 1;
        }
        out.push((line, n));
    }
    out
}

/// An orbit laid out in a box: the rings as dots with how far round each
/// is, each satellite's place, and where it was before this refresh.
struct Layout {
    rings: Vec<(f64, f64, f64)>,
    now: Vec<(Ring, f64)>,
    was: Vec<Option<(Ring, f64)>>,
    /// Every name has a place of its own.
    clear: bool,
}

fn layout(o: &Orbit, old: Option<&Orbit>, s: Sky) -> Layout {
    let mut rings = vec![];
    for rad in RADII {
        let n = ((s.rx.max(s.ry) * rad * TAU) as usize).max(24);
        // Every other dot: a light ring.
        for k in (0..n).step_by(2) {
            let t = k as f64 / n as f64;
            let (x, y) = at(s, rad, t);
            rings.push((t, x, y));
        }
    }
    let before = old.map(|b| (b, places(b, s).0));
    let was = o
        .sats
        .iter()
        .map(|sat| before.as_ref().and_then(|(b, bp)| b.sats.iter().position(|x| x.name == sat.name).map(|j| bp[j])))
        .collect();
    let (now, clear) = places(o, s);
    Layout { rings, now, was, clear }
}

/// A satellite `u` of the way from one place to another: its radius
/// straight across, its turn the short way round.
fn between(s: Sky, from: (Ring, f64), to: (Ring, f64), u: f64) -> (f64, f64) {
    let (r0, r1) = (RADII[ring_index(from.0)], RADII[ring_index(to.0)]);
    let mut d = to.1 - from.1;
    d -= d.round();
    at(s, r0 + (r1 - r0) * u, from.1 + d * u)
}

impl Dash {
    /// A satellite's glyph and colour: `◐` working, `▲` blocked (breathing
    /// while the board moves), `✕` failed, `✓` done (drawn on the refresh
    /// that finished it), `○` idle or to do.
    fn sat_glyph(&self, i: usize, s: &Sat, was: Option<&Sat>, color: Color) -> (&'static str, Color) {
        let pal = &self.palette;
        match s.state {
            State::Working => ("◐", color),
            State::Blocked if self.tick().still => ("▲", pal.warn),
            State::Blocked => (self.breathe(), pal.warn),
            State::Error => ("✕", pal.bad),
            State::Done => match self.since(i, self.tick()) {
                Some(f) if was.is_some_and(|w| w.state != State::Done) => (m::check(f), pal.good),
                _ => (m::CHECK, pal.good),
            },
            State::Idle | State::Todo => ("○", pal.muted),
            State::Unknown => ("·", pal.muted),
        }
    }

    pub(in crate::dash::ui) fn draw_orbit(&self, f: &mut Frame, i: usize, r: Rect, o: &Orbit, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        if self.print {
            return self.print_orbit(f, r, o);
        }
        if o.sats.is_empty() {
            f.render_widget(Paragraph::new("no satellites").style(self.st(pal.muted)), r);
            return;
        }
        if r.width < 30 || r.height < 9 {
            return self.draw_orbit_list(f, i, r, o, color, hovered);
        }
        let longest = o.sats.iter().map(|s| width(&trunc(&s.name, NAME)) as usize).max().unwrap_or(0);
        let sky = sky(r.width, r.height, longest);
        let entrance = self.entrance(i);
        let sweep = enter::swept(entrance);
        // Made once per data and box; the rings drawn as far as the sweep.
        let old = match self.before2(i) {
            Some(Data::Orbit(b)) => Some(b),
            _ => None,
        };
        let lay = self.memo(i, r, || layout(o, old, sky));
        // Too many names for the rings: a row each, so none hides another.
        if !lay.clear {
            return self.draw_orbit_list(f, i, r, o, color, hovered);
        }
        let mut dots = Dots::new(r.width as usize, r.height as usize);
        for &(_, x, y) in lay.rings.iter().filter(|p| p.0 <= sweep) {
            dots.set(x, y, 1);
        }
        let buf = f.buffer_mut();
        dots.paint(buf, r, |_| self.st(pal.line));
        let cell = |(x, y): (f64, f64)| (r.x + (x / 2.0) as u16, r.y + ((y / 4.0) as u16).min(r.height - 1));
        // The centre.
        let centre = centre_text(o);
        let (cx, cy) = cell((sky.cx, sky.cy));
        let cw = width(&centre);
        put(buf, cx.saturating_sub(cw / 2).max(r.x), cy, &centre, r.width, Style::default().fg(color).add_modifier(Modifier::BOLD));
        let now = &lay.now;
        let step = self.since(i, self.tick()).filter(|s| s + 1 < MOVE && !self.tick().still);
        let (sel, hov) = self.picks(i, hovered);
        for (k, s) in o.sats.iter().enumerate() {
            let from = lay.was[k].filter(|p| *p != now[k]);
            let (x, y) = match (from, step) {
                (Some(p), Some(st)) => {
                    // A dot where it stood a step before.
                    let back = if st == 0 { 0.0 } else { moves::along(Some(st - 1), MOVE) };
                    let (tx, ty) = cell(between(sky, p, now[k], back));
                    put(buf, tx, ty, "·", 1, self.st(pal.muted));
                    between(sky, p, now[k], moves::along(Some(st), MOVE))
                }
                _ => at(sky, RADII[ring_index(now[k].0)], now[k].1),
            };
            let (gx, gy) = cell((x, y));
            // On the way in: shown once the sweep has passed it, pinging
            // on the step that reaches it.
            if entrance.is_some() && now[k].1 > sweep {
                continue;
            }
            if entrance.is_some() && now[k].1 > sweep - 0.2 {
                put(buf, gx, gy, m::PING[1], 1, self.st(pal.muted));
                continue;
            }
            let (g, c) = self.sat_glyph(i, s, old.and_then(|b| b.sats.iter().find(|x| x.name == s.name)), color);
            let name = trunc(&s.name, NAME);
            let nw = width(&name);
            let mut st = self.st(pal.text);
            if sel == Some(k) || hov == Some(k) {
                st = st.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
            }
            // The name on the outer side: right of the glyph on the right
            // half, left of it on the left.
            let right = x >= sky.cx;
            let nx = if right { gx + 2 } else { gx.saturating_sub(nw + 1).max(r.x) };
            put(buf, gx, gy, g, 1, self.st(c));
            // A clear cell between the glyph and its name.
            let gap = if right { gx + 1 } else { gx.saturating_sub(1) };
            if gap >= r.x && gap < r.right() {
                put(buf, gap, gy, " ", 1, Style::default());
            }
            put(buf, nx, gy, &name, r.right().saturating_sub(nx), st);
            let (x0, x1) = if right { (gx, nx + nw) } else { (nx, gx + 1) };
            self.hit(Rect::new(x0, gy, x1.saturating_sub(x0).min(r.right() - x0), 1), Hit::Item(i, k));
        }
    }

    /// A box too small for rings: a satellite a row, by ring, with its
    /// message.
    fn draw_orbit_list(&self, f: &mut Frame, i: usize, r: Rect, o: &Orbit, color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let (sel, hov) = self.picks(i, hovered);
        let order: Vec<usize> = Ring::ALL.iter().flat_map(|&g| o.on(g)).collect();
        let rows = r.height as usize;
        let shown = if order.len() > rows { rows.saturating_sub(1) } else { rows };
        // Scrolled so the selection is in view.
        let top = sel.and_then(|k| order.iter().position(|&x| x == k)).map_or(0, |p| (p + 1).saturating_sub(shown));
        let hidden = order.len().saturating_sub(shown);
        let buf = f.buffer_mut();
        for (y, &k) in order.iter().skip(top).take(shown).enumerate() {
            let s = &o.sats[k];
            let (g, c) = self.sat_glyph(i, s, None, color);
            let y = r.y + y as u16;
            let mut st = self.st(pal.text);
            if sel == Some(k) || hov == Some(k) {
                st = st.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
            }
            put(buf, r.x, y, g, 1, self.st(c));
            let name = trunc(&s.name, NAME);
            put(buf, r.x + 2, y, &name, r.width.saturating_sub(2), st);
            if !s.message.is_empty() {
                let x = r.x + 2 + width(&name);
                put(buf, x, y, &format!(" · {}", s.message), r.right().saturating_sub(x), self.st(pal.muted));
            }
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
        if hidden > 0 {
            put(buf, r.x, r.bottom() - 1, &format!("+{hidden} more"), r.width, self.st(pal.muted));
        }
    }

    /// `--print`: the centre and its counts, then each ring's satellites.
    fn print_orbit(&self, f: &mut Frame, r: Rect, o: &Orbit) {
        let pal = &self.palette;
        let counts: Vec<String> = o.counts().iter().map(|(g, n)| format!("{} {n} {}", g.glyph(), g.word())).collect();
        let head = match (o.centre.as_str(), counts.is_empty()) {
            (_, true) => "no satellites".to_string(),
            ("", false) => counts.join(" · "),
            (c, false) => format!("{c} · {}", counts.join(" · ")),
        };
        let mut lines = vec![(head, 0)];
        lines.extend(roster(o, r.width as usize));
        let rows = r.height as usize;
        let shown = if lines.len() > rows { rows.saturating_sub(1) } else { rows };
        let buf = f.buffer_mut();
        for (y, (l, _)) in lines.iter().take(shown).enumerate() {
            put(buf, r.x, r.y + y as u16, l, r.width, self.st(pal.text));
        }
        let hidden: usize = lines.iter().skip(shown).map(|l| l.1).sum();
        if hidden > 0 {
            put(buf, r.x, r.y + shown as u16, &format!("+{hidden} more"), r.width, self.st(pal.muted));
        }
    }

    /// `◐ 4 working · ▲ 2 blocked · ○ 1 idle`, then the numbers alone,
    /// then the ring that matters most.
    pub(in crate::dash::ui) fn orbit_line(&self, _i: usize, o: &Orbit, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let counts = o.counts();
        if counts.is_empty() {
            return vec![Span::styled("no satellites", self.st(pal.muted))];
        }
        let tint = |g: Ring| match g {
            Ring::Working => self.st(pal.accent),
            Ring::Blocked => self.st(pal.warn),
            Ring::Idle => self.st(pal.muted),
        };
        let form = |words: bool, only: Option<Ring>| {
            let mut out: Vec<Span<'static>> = vec![];
            for &(g, n) in counts.iter().filter(|(g, _)| only.is_none_or(|o| o == *g)) {
                if !out.is_empty() {
                    out.push(Span::styled(" · ", self.st(pal.line)));
                }
                out.push(Span::styled(format!("{} ", g.glyph()), tint(g)));
                out.push(Span::styled(if words { format!("{n} {}", g.word()) } else { n.to_string() }, self.st(pal.text)));
            }
            out
        };
        let top = counts.iter().find(|(g, _)| *g == Ring::Blocked).unwrap_or(&counts[0]).0;
        ladder(vec![form(true, None), form(false, None), form(true, Some(top)), form(false, Some(top))], w)
    }

    /// The title's count of blocked satellites, breathing.
    pub(in crate::dash::ui) fn orbit_mark(&self, o: &Orbit) -> Option<(String, Color)> {
        let n = o.sats.iter().filter(|s| s.state == State::Blocked).count();
        (n > 0).then(|| (format!("{} {n} blocked", self.breathe()), self.palette.warn))
    }

    /// Satellites this refresh blocked or failed: "motion blocked: waiting on review".
    pub(in crate::dash::ui) fn orbit_news(&self, i: usize, o: &Orbit) -> Vec<String> {
        let Some(Data::Orbit(b)) = self.before2(i) else { return vec![] };
        o.sats
            .iter()
            .filter(|s| matches!(s.state, State::Blocked | State::Error))
            .filter(|s| b.sats.iter().find(|x| x.name == s.name).is_none_or(|x| x.state != s.state))
            .map(|s| {
                let msg = if s.message.is_empty() { String::new() } else { format!(": {}", s.message) };
                format!("{} {}{msg}", s.name, s.state.word())
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::kit::*;
    use super::*;
    use crate::dash::model::PanelData;

    const ORBIT: &str = "kind = \"orbit\"\nitems = \"agents\"";

    fn fleet(motion: &str, docs: &str) -> Value {
        json!({"lead": "lead", "agents": [
            {"name": "core", "state": "working", "message": "rebuilding the index"},
            {"name": "charts", "state": "working"},
            {"name": "motion", "state": motion, "message": "waiting on review"},
            {"name": "docs", "state": docs},
            {"name": "blocks", "state": "idle"},
        ]})
    }

    /// The cell where satellite `name` starts, as (column, row); not a toast.
    fn spot(s: &str, name: &str) -> Option<(usize, usize)> {
        s.lines()
            .enumerate()
            .filter(|(_, l)| !l.contains(&format!(": {name}")))
            .find_map(|(y, l)| l.find(name).map(|x| (l[..x].chars().count(), y)))
    }

    /// A glyph and its name side by side, either way round.
    fn beside(s: &str, g: &str, name: &str) -> bool {
        s.contains(&format!("{g} {name}")) || s.contains(&format!("{name} {g}"))
    }

    #[test]
    fn satellites_sit_on_their_state_rings_at_three_sizes_and_in_print() {
        let mut d = board(ORBIT);
        d.hold_still();
        feed(&mut d, 0, fleet("blocked", "working"));
        let mid = shot(&d, 0, 60, 20);
        for (g, name) in [("◉", "lead"), ("◐", "core"), ("◐", "docs"), ("▲", "motion"), ("○", "blocks")] {
            assert!(beside(&mid, g, name), "{g} {name}:\n{mid}");
        }
        assert!(mid.chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)), "braille rings:\n{mid}");
        assert!(mid.contains("▓ 1 blocked"), "the title counts the blocked:\n{mid}");
        // The working are nearer the centre than the idle.
        let (c, b) = (spot(&mid, "lead").unwrap(), spot(&mid, "blocks").unwrap());
        let w = spot(&mid, "core").unwrap();
        let dist = |p: (usize, usize)| (p.0 as f64 - c.0 as f64).abs() / 2.0 + (p.1 as f64 - c.1 as f64).abs();
        assert!(dist(w) < dist(b), "{w:?} {b:?} from {c:?}:\n{mid}");
        let small = shot(&d, 0, 30, 6);
        assert!(small.contains("core") && small.contains("rebuilding"), "a small box lists:\n{small}");
        let huge = shot(&d, 0, 160, 40);
        assert!(huge.contains("lead") && huge.contains("blocks"), "{huge}");
        let mut p = board(ORBIT);
        p.print = true;
        feed(&mut p, 0, fleet("blocked", "done"));
        let printed = shot(&p, 0, 80, 20);
        for want in ["lead · ◐ 2 working · ▲ 1 blocked · ○ 2 idle", "working: core, charts", "blocked: motion", "idle: docs (done), blocks"] {
            assert!(printed.contains(want), "{want}:\n{printed}");
        }
    }

    #[test]
    fn a_crowded_ring_lists_whole_names_and_print_wraps_every_one() {
        let names: Vec<String> = (1..=24).map(|k| format!("Agent-{k:02}")).collect();
        let crowd = json!({"lead": "lead", "agents": names.iter().map(|n| json!({"name": n, "state": "working"})).collect::<Vec<_>>()});
        let mut d = board(ORBIT);
        d.hold_still();
        feed(&mut d, 0, crowd.clone());
        for sel in [0, 23] {
            d.panels[0].selected = sel;
            let s = text(&draw(&d, 0, 60, 20));
            // Every name drawn is whole and points at its own satellite.
            for l in s.lines() {
                for (x, _) in l.match_indices("Agent-") {
                    let tail: Vec<char> = l[x + 6..].chars().take(3).collect();
                    assert!(tail[0].is_ascii_digit() && tail[1].is_ascii_digit() && !tail.get(2).is_some_and(char::is_ascii_digit), "{l}\n{s}");
                }
            }
            let shown: Vec<usize> = (0..24).filter(|&k| s.contains(&names[k])).collect();
            for &k in &shown {
                let (x, y) = spot(&s, &names[k]).unwrap();
                assert_eq!(d.hit_at(x as u16, y as u16), Some(Hit::Item(0, k)), "{}\n{s}", names[k]);
            }
            assert!(shown.len() == 24 || s.contains(&format!("+{} more", 24 - shown.len())), "{s}");
            assert!(shown.contains(&sel), "the selection is in view:\n{s}");
        }
        let mut p = board(ORBIT);
        p.print = true;
        feed(&mut p, 0, crowd);
        let printed = crate::dash::print(&p, 60);
        for n in &names {
            assert!(printed.contains(n.as_str()), "{n}:\n{printed}");
        }
    }

    #[test]
    fn a_state_change_travels_to_the_new_ring_in_four_steps_then_rests() {
        let mut d = board(ORBIT);
        feed(&mut d, 0, fleet("working", "working"));
        shot(&d, 20, 80, 22);
        feed(&mut d, 100, fleet("blocked", "working"));
        let seen: Vec<Option<(usize, usize)>> = (100..105).map(|f| spot(&shot(&d, f, 80, 22), "motion")).collect();
        assert!(seen[0] != seen[3] && seen[3] == seen[4], "it moves, then rests on its new place: {seen:?}");
        let mut still = board(ORBIT);
        still.hold_still();
        feed(&mut still, 0, fleet("blocked", "working"));
        assert_eq!(spot(&shot(&still, 0, 80, 22), "motion"), seen[4], "and rests where a still board draws it");
        let mid = shot(&d, 101, 80, 22);
        assert!(mid.contains('·'), "a dot where it stood a step before:\n{mid}");
    }

    #[test]
    fn a_finished_satellite_draws_its_check_and_the_rings_sweep_in() {
        let mut d = board(ORBIT);
        feed(&mut d, 0, fleet("working", "working"));
        let first = shot(&d, 0, 80, 22);
        let rest = shot(&d, 10, 80, 22);
        let braille = |s: &str| s.chars().filter(|c| ('\u{2801}'..='\u{28ff}').contains(c)).count();
        assert!(braille(&first) < braille(&rest), "the rings sweep in:\n{first}");
        assert!(!first.contains("blocks") && rest.contains("blocks"), "satellites arrive with the sweep:\n{first}");
        feed(&mut d, 100, fleet("working", "done"));
        let drawing = shot(&d, 100, 80, 22);
        assert!(beside(&drawing, m::check(0), "docs"), "{drawing}");
        assert!(shot(&d, 120, 80, 22).contains("✓"), "then the check");
    }

    #[test]
    fn odd_data_the_one_line_form_and_news() {
        let mut d = board(ORBIT);
        d.hold_still();
        for (k, v) in [json!(null), json!({"agents": []}), json!({"agents": [{"state": 7}, {"name": "x".repeat(40)}, 3]})]
            .into_iter()
            .enumerate()
        {
            feed(&mut d, k as u64, v);
            for (w, h) in [(30, 6), (60, 20), (160, 40), (12, 3)] {
                assert_eq!(shot(&d, k as u64, w, h).lines().count(), h as usize);
            }
        }
        feed(&mut d, 3, fleet("blocked", "working"));
        let Ok(PanelData::Motion2(Data::Orbit(o))) = &d.panels[0].data else { panic!() };
        let line = |w: usize| d.orbit_line(0, o, w).iter().map(|s| s.content.to_string()).collect::<String>();
        assert_eq!(line(80), "◐ 3 working · ▲ 1 blocked · ○ 1 idle");
        assert_eq!(line(20), "◐ 3 · ▲ 1 · ○ 1");
        assert_eq!(line(12), "▲ 1 blocked");
        assert_eq!(line(3), "▲ 1");
        feed(&mut d, 4, fleet("working", "working"));
        feed(&mut d, 5, fleet("error", "working"));
        let Ok(PanelData::Motion2(Data::Orbit(o))) = &d.panels[0].data else { panic!() };
        assert_eq!(d.orbit_news(0, o), ["motion error: waiting on review"]);
    }
}
