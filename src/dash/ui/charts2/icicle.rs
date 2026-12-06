//! Icicle: a hierarchy as stacked rows, the way a terminal reads a sunburst
//! (ncdu, dust). The top row names where you are, `all › eng`; under it a
//! band per level, each tile as wide as its share of the row above it, with
//! a gap (or `▏`) between tiles. Enter zooms into a tile and Esc goes back
//! up; the tile slides out to the full width in four steps.

use crossterm::event::{KeyCode, KeyEvent};

use super::super::Effect;
use super::super::motion::wipe;
use super::*;

/// Where an icicle is zoomed, as node keys from the top, and where it was
/// before, for the slide between them. Keys, not names: two tiles with one
/// name are two places.
#[derive(Debug, Clone, Default)]
pub(in crate::dash::ui) struct Zoom {
    path: Vec<String>,
    from: Vec<String>,
    at: u64,
}

/// Left eighths, for a tile widening in eighths.
const LEFT: [&str; 8] = ["", "▏", "▎", "▍", "▌", "▋", "▊", "▉"];

/// The node a path of keys leads to, as deep as it still goes.
fn find(t: &c2::Tree, path: &[String]) -> usize {
    let mut at = 0;
    for key in path {
        match t.nodes[at].children.iter().find(|&&c| t.nodes[c].key == *key) {
            Some(&c) => at = c,
            None => break,
        }
    }
    at
}

/// The node at exactly this path, if the tree still has it.
fn exact(t: &c2::Tree, path: &[String]) -> Option<usize> {
    let n = find(t, path);
    (t.nodes[n].depth == path.len()).then_some(n)
}

/// The keys from the top down to `n`, without the root.
fn keys(t: &c2::Tree, n: usize) -> Vec<String> {
    let mut out = vec![];
    let mut at = n;
    while let Some(p) = t.nodes[at].parent {
        out.push(t.nodes[at].key.clone());
        at = p;
    }
    out.reverse();
    out
}

fn under(t: &c2::Tree, n: usize, root: usize) -> bool {
    let mut at = Some(n);
    while let Some(k) = at {
        if k == root {
            return true;
        }
        at = t.nodes[k].parent;
    }
    false
}

/// Each node's place as fractions of the whole, `[x0, x1)`: children share
/// their parent's span by value; a parent worth more than its children
/// leaves the rest blank.
fn spans(t: &c2::Tree) -> Vec<(f64, f64)> {
    let mut s = vec![(0.0, 1.0); t.nodes.len()];
    for &k in &t.order {
        let (a, b) = s[k];
        let v = t.nodes[k].value;
        let mut sum = 0.0;
        for &c in &t.nodes[k].children {
            let at = |x: f64| if v > 0.0 { a + (b - a) * x / v } else { a };
            s[c] = (at(sum), at(sum + t.nodes[c].value));
            sum += t.nodes[c].value;
        }
    }
    s
}

/// How many levels sit under `root`.
fn levels(t: &c2::Tree, root: usize) -> usize {
    t.order.iter().filter(|&&k| under(t, k, root)).map(|&k| t.nodes[k].depth).max().unwrap_or(0) - t.nodes[root].depth
}

/// `12.4k in all · 3 levels · 26 parts · biggest eng 58%`, with what the
/// box leaves out said right after the total.
pub(super) fn icicle_summary(t: &c2::Tree, root: usize, fmt: &NumFmt, notes: Vec<String>) -> String {
    let r = &t.nodes[root];
    let mut parts = vec![if root == 0 {
        format!("{} in all", fmt_num(r.value, fmt))
    } else {
        format!("{} {} · {} of all", r.name, fmt_num(r.value, fmt), cm::share_text(r.value, t.nodes[0].value))
    }];
    parts.extend(notes);
    let l = levels(t, root);
    if l > 0 {
        parts.push(format!("{l} {}", if l == 1 { "level" } else { "levels" }));
    }
    let n = t.order.iter().filter(|&&k| k != root && under(t, k, root)).count();
    parts.push(format!("{n} {}", if n == 1 { "part" } else { "parts" }));
    if let Some(&b) = r.children.first() {
        parts.push(format!("biggest {} {}", t.nodes[b].name, cm::share_text(t.nodes[b].value, r.value)));
    }
    parts.join(" · ")
}

impl Dash {
    fn icicle_root(&self, i: usize, t: &c2::Tree) -> usize {
        self.icicle.get(&i).map_or(0, |z| find(t, &z.path))
    }

    /// `eng 58% › infra 31% · +4 more`, then shorter.
    pub(super) fn icicle_line(&self, i: usize, t: &c2::Tree, w: usize) -> Vec<Span<'static>> {
        let root = self.icicle_root(i, t);
        let r = &t.nodes[root];
        let mut trail = vec![];
        let mut at = root;
        while let Some(&c) = t.nodes[at].children.first()
            && trail.len() < 2
        {
            trail.push(format!("{} {}", t.nodes[c].name, cm::share_text(t.nodes[c].value, t.nodes[at].value)));
            at = c;
        }
        let head = if root == 0 { String::new() } else { format!("{} › ", r.name) };
        let more = r.children.len().saturating_sub(1);
        let mut forms = vec![];
        if more > 0 {
            forms.push(format!("{head}{} · +{more} more", trail.join(" › ")));
        }
        forms.push(format!("{head}{}", trail.join(" › ")));
        forms.extend(trail.first().map(|f| format!("{head}{f}")));
        forms.push(format!("{} {}", r.name, fmt_num(r.value, &self.dash.panels[i].fmt)));
        let text = forms.iter().find(|t| width(t) as usize <= w).unwrap_or(forms.last().unwrap()).clone();
        vec![Span::styled(text, self.st(self.palette.text))]
    }

    pub(super) fn draw_icicle(&self, f: &mut Frame, i: usize, r: Rect, t: &c2::Tree, hovered: Option<usize>) {
        let pal = &self.palette;
        let fmt = &self.dash.panels[i].fmt;
        let root = self.icicle_root(i, t);
        if r.height < 3 || r.width < 20 {
            let summary = icicle_summary(t, root, fmt, vec![]);
            return self.draw_short(f, i, r, &PanelData::Charts2(Data::Icicle(t.clone())), &summary);
        }
        // Each node's place, once per data.
        let place = self.memo(i, Rect::default(), || spans(t));
        let motion = self.chart_motion(i);
        let old = match motion {
            Motion::Settle(PanelData::Charts2(Data::Icicle(o)), _) => Some((o, spans(o))),
            _ => None,
        };
        let was = |k: usize| old.as_ref().and_then(|(o, s)| exact(o, &keys(t, k)).map(|n| (&o.nodes[n], s[n])));
        let old_root = old.as_ref().map(|(o, _)| o.nodes[find(o, &keys(t, root))].value);
        // The zoom slides from the tile it left to the one it shows.
        let tick = self.tick();
        let zoom = self.icicle.get(&i);
        let slid = zoom.and_then(|z| (!tick.still).then(|| tick.frame.saturating_sub(z.at))).filter(|&s| s < wipe::SLIDE);
        if slid.is_some() {
            self.moving();
        }
        let p = crate::motion::ease(wipe::along(slid, wipe::SLIDE));
        let from = zoom.map_or(root, |z| find(t, &z.from));
        let lerp = |a: f64, b: f64| a + (b - a) * p;
        let (v0, v1) = (lerp(place[from].0, place[root].0), lerp(place[from].1, place[root].1));
        let w = f64::from(r.width);
        let x = |f: f64| (f - v0) / (v1 - v0).max(1e-12) * w;
        let (sel, hov) = self.picks(i, hovered);
        let picked = |k: usize| [sel, hov].iter().flatten().any(|&o| t.order.get(o) == Some(&k));
        // A band per level: a bar row and a label row while they all fit,
        // else one row each with `▏` between tiles.
        let l = levels(t, root);
        let room = usize::from(r.height) - 1;
        let tall = room >= 2 * l;
        // Levels cut short leave the last row to say so.
        let shown = if l <= room { l } else { room.saturating_sub(1) };
        let used = 1 + if tall { 2 * shown } else { shown };
        let sh = u16::from(usize::from(r.height) > used);
        let band_rows: Vec<Vec<usize>> = (1..=shown)
            .map(|d| t.order.iter().copied().filter(|&k| t.nodes[k].depth == t.nodes[root].depth + d && under(t, k, root)).collect())
            .collect();
        // Tiles take their colour from the part right under the zoom.
        let color = |k: usize| {
            let mut at = k;
            while let Some(p) = t.nodes[at].parent
                && p != root
            {
                at = p;
            }
            let rank = t.nodes[root].children.iter().position(|&c| c == at).unwrap_or(0);
            if picked(k) { pal.accent } else { pal.series(rank) }
        };
        let changed = t.order.iter().filter(|&&k| was(k).is_some_and(|(o, _)| o.value != t.nodes[k].value)).count();
        let few = grow::few_changed(changed, t.order.len());
        let buf = f.buffer_mut();
        // The top row: the way down here, and what it is worth.
        let crumb = t.path(root);
        let worth = if root == 0 {
            fmt_num(t.nodes[0].value, fmt)
        } else {
            format!("{} · {} of all", fmt_num(t.nodes[root].value, fmt), cm::share_text(t.nodes[root].value, t.nodes[0].value))
        };
        let (cw, ww) = (width(&crumb), width(&worth));
        let mut spans_top = vec![];
        if let Some(cut) = crumb.rfind(" › ").filter(|_| root != 0) {
            spans_top.push(Span::styled(crumb[..cut + " › ".len()].to_string(), self.st(pal.muted)));
            spans_top.push(Span::styled(crumb[cut + " › ".len()..].to_string(), self.st(pal.text).add_modifier(Modifier::BOLD)));
        } else {
            spans_top.push(Span::styled(crumb.clone(), self.st(pal.text).add_modifier(Modifier::BOLD)));
        }
        put_line(buf, r.x, r.y, &Line::from(spans_top), r.width);
        if cw + 2 + ww <= r.width {
            put(buf, r.right() - ww, r.y, &worth, ww, self.st(pal.muted));
        }
        self.hit(Rect::new(r.x, r.y, r.width, 1), Hit::Item(i, t.order.iter().position(|&k| k == root).unwrap_or(0)));
        let mut missing = 0;
        for (b, row) in band_rows.iter().enumerate() {
            let grown = grow::wave(motion.entering(), b, shown);
            if grown <= 0.0 {
                continue;
            }
            let (bar_y, label_y) = if tall { (r.y + 1 + 2 * b as u16, Some(r.y + 2 + 2 * b as u16)) } else { (r.y + 1 + b as u16, None) };
            for &k in row {
                let (mut a, mut z) = place[k];
                if let Some((_, (oa, oz))) = was(k) {
                    a = motion.settle(Some(oa), a);
                    z = motion.settle(Some(oz), z);
                }
                // Off the sides while a zoom slides; too thin for a cell at rest.
                if x(z) <= 0.0 || x(a) >= w {
                    continue;
                }
                let (xa, xz) = (x(a).max(0.0), x(z).min(w));
                let (c0, c1) = (xa.round() as u16, xz.round() as u16);
                if c1 <= c0 {
                    missing += 1;
                    continue;
                }
                let n = t.nodes[k].name.as_str();
                let pos = t.order.iter().position(|&o| o == k).unwrap_or(0);
                let style = self.st(color(k));
                let cells_w = c1 - c0;
                if tall {
                    // The bar, widening from the left in eighths, a gap at its
                    // end; a tile one cell wide is half a cell.
                    if cells_w == 1 {
                        put(buf, r.x + c0, bar_y, "▌", 1, style);
                        self.hit(Rect::new(r.x + c0, bar_y, 1, 2), Hit::Item(i, pos));
                        continue;
                    }
                    let full = f64::from(cells_w - 1) * grown;
                    let whole = full.floor() as u16;
                    for c in 0..whole {
                        put(buf, r.x + c0 + c, bar_y, "█", 1, style);
                    }
                    let e = ((full - full.floor()) * 8.0).round() as usize;
                    if e > 0 && e < 8 {
                        put(buf, r.x + c0 + whole, bar_y, LEFT[e], 1, style);
                    }
                } else if c0 > 0 {
                    put(buf, r.x + c0, bar_y, "▏", 1, self.st(pal.line));
                }
                // The name and share where they fit, once the band is whole.
                let (ly, lx, lw) = match label_y {
                    Some(y) => (y, c0, cells_w.saturating_sub(1)),
                    None => (bar_y, c0 + u16::from(c0 > 0), cells_w.saturating_sub(1 + u16::from(c0 > 0))),
                };
                if grown >= 1.0 && lw >= 1 {
                    let share = cm::share_text(t.nodes[k].value, t.nodes[root].value);
                    let old_share = was(k).zip(old_root).map(|((o, _), ov)| cm::share_text(o.value, ov));
                    let name_style = if tall && !picked(k) { self.st(pal.text) } else { style.add_modifier(Modifier::BOLD) };
                    let mut line = vec![];
                    if width(n) + 1 + width(&share) <= lw {
                        line.push(Span::styled(format!("{n} "), name_style));
                        line.extend(self.flash(i, old_share.as_deref().filter(|_| few), &share, self.st(pal.muted)));
                    } else if lw >= 4 || width(n) <= lw {
                        line.push(Span::styled(trunc(n, lw as usize), name_style));
                    }
                    put_line(buf, r.x + lx, ly, &Line::from(line), lw);
                }
                let rows = if tall { 2 } else { 1 };
                self.hit(Rect::new(r.x + c0, bar_y, cells_w, rows), Hit::Item(i, pos));
            }
        }
        if sh > 0 {
            let mut notes = vec![];
            if shown < l {
                notes.push(format!("{} more {} below", l - shown, if l - shown == 1 { "level" } else { "levels" }));
            }
            if missing > 0 {
                notes.push(format!("{missing} too small to show"));
            }
            if root != 0 {
                notes.push("Esc goes up".into());
            }
            let s = icicle_summary(t, root, fmt, notes);
            put(buf, r.x, r.bottom() - 1, &fit_parts(&s, r.width), r.width, self.st(pal.muted));
        }
    }

    /// Enter zooms into the picked tile and Esc goes back up; arrows walk
    /// the tiles: ← → along a row, ↑ to the parent, ↓ to the biggest child.
    pub(in crate::dash::ui) fn icicle_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        if self.dash.panels.get(i)?.kind != Kind::Icicle || self.has_filter(i) {
            return None;
        }
        let (zoom, go) = {
            let Ok(PanelData::Charts2(Data::Icicle(t))) = &self.panels[i].data else { return None };
            self.icicle_step(i, t, k.code)?
        };
        if let Some((path, from)) = zoom {
            let at = self.tick().frame;
            self.icicle.insert(i, Zoom { path, from, at });
        }
        self.select(i, go);
        Some(None)
    }

    /// Where a key takes an icicle: the zoom it opens (names in, names it
    /// left) and the tile it picks.
    #[allow(clippy::type_complexity)]
    fn icicle_step(&self, i: usize, t: &c2::Tree, code: KeyCode) -> Option<(Option<(Vec<String>, Vec<String>)>, usize)> {
        let root = self.icicle_root(i, t);
        let sel = t.order.get(self.panels[i].selected).copied().filter(|&s| under(t, s, root)).unwrap_or(root);
        let row: Vec<usize> = t.order.iter().copied().filter(|&o| t.nodes[o].depth == t.nodes[sel].depth && under(t, o, root)).collect();
        let at = row.iter().position(|&o| o == sel).unwrap_or(0);
        let (zoom, go) = match code {
            KeyCode::Enter if sel != root && !t.nodes[sel].children.is_empty() => (Some(sel), sel),
            KeyCode::Esc if root != 0 => (t.nodes[root].parent, root),
            KeyCode::Left | KeyCode::Char('h') => (None, row[at.saturating_sub(1)]),
            KeyCode::Right | KeyCode::Char('l') => (None, row[(at + 1).min(row.len() - 1)]),
            KeyCode::Up | KeyCode::Char('k') => (None, if sel == root { root } else { t.nodes[sel].parent.unwrap_or(root) }),
            KeyCode::Down | KeyCode::Char('j') => (None, t.nodes[sel].children.first().copied().unwrap_or(sel)),
            _ => return None,
        };
        let go = t.order.iter().position(|&o| o == go).unwrap_or(0);
        Some((zoom.map(|z| (keys(t, z), keys(t, root))), go))
    }
}
