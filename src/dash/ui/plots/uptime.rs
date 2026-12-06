//! Uptime: a row of buckets per service, a cell each, and the share of time
//! up as text: `api ███▄██▁███ 99.95% · 90d`.

use ratatui::{Frame, layout::Rect, style::Modifier, text::Span};

use super::super::charts::{put, trunc, width};
use super::super::{Dash, Hit};
use super::ladder;
use crate::dash::plots::{Health, Uptime};

/// Height says health, so it reads without colour: full up, half degraded,
/// a floor down.
fn glyph(h: Health) -> &'static str {
    match h {
        Health::Up => "█",
        Health::Degraded => "▄",
        Health::Down => "▁",
        Health::Maintenance => "▒",
        Health::NoData => "·",
    }
}

impl Dash {
    fn health_color(&self, h: Health) -> ratatui::style::Color {
        let p = &self.palette;
        match h {
            Health::Up => p.good,
            Health::Degraded => p.warn,
            Health::Down => p.bad,
            Health::Maintenance => p.idle,
            Health::NoData => p.line,
        }
    }

    pub(super) fn draw_uptime(&self, f: &mut Frame, i: usize, r: Rect, u: &Uptime, hovered: Option<usize>) {
        let pal = &self.palette;
        if u.services.is_empty() || u.width == 0 {
            return self.nothing(f, r);
        }
        let ns = u.services.len();
        let (sel, hov) = self.picks(i, hovered);
        let focused = i == self.focus;
        let axis = r.height as usize > ns;
        let view = r.height as usize - usize::from(axis);
        let pct: Vec<String> = u.services.iter().map(|s| s.share_text()).collect();
        let win = u.window.as_ref().map(|w| format!(" · {w}")).unwrap_or_default();
        let nw = u.services.iter().map(|s| width(&s.name)).max().unwrap_or(3).clamp(3, (r.width / 4).max(6));
        let pw = pct.iter().map(|p| width(p)).max().unwrap_or(0);
        // Narrow: the window goes, then the share, before the bars shrink to nothing.
        let room = |tw: u16| r.width.saturating_sub(nw + 1 + if tw > 0 { tw + 1 } else { 0 });
        let (tw, show_win) = if room(pw + width(&win)) >= 12 {
            (pw + width(&win), true)
        } else if room(pw) >= 6 {
            (pw, false)
        } else {
            (0, false)
        };
        let bw = room(tw).max(1) as usize;
        // Several buckets share a cell when there are more than columns; the
        // newest bucket is always the right-hand cell.
        let per = u.width.div_ceil(bw);
        let cells = u.width.div_ceil(per);
        let group = |c: usize| {
            let end = u.width - (cells - 1 - c) * per;
            (end.saturating_sub(per), end)
        };
        let picked = sel.filter(|_| focused).or(hov);
        let picked_row = picked.map(|k| k % ns);
        let offset = picked_row.map_or(0, |p| p.saturating_sub(view.saturating_sub(1)));
        let bx = r.x + nw + 1;
        let buf = f.buffer_mut();
        for (s, svc) in u.services.iter().enumerate().skip(offset).take(view) {
            let y = r.y + (s - offset) as u16;
            let mut ns_style = self.st(pal.text);
            if picked_row == Some(s) {
                ns_style = ns_style.add_modifier(Modifier::BOLD);
            }
            put(buf, r.x, y, &trunc(&svc.name, nw as usize), nw, ns_style);
            for c in 0..cells {
                let (a, b) = group(c);
                // The worst bucket in the cell speaks for it.
                let Some(k) = (a..b).max_by_key(|&k| (svc.buckets[k].health, std::cmp::Reverse(k))) else { continue };
                let h = svc.buckets[k].health;
                let mut st = self.st(self.health_color(h));
                if picked.is_some_and(|p| p % ns == s && (a..b).contains(&(p / ns))) {
                    st = st.add_modifier(if sel.is_some() && focused { Modifier::REVERSED } else { Modifier::BOLD });
                }
                put(buf, bx + c as u16, y, glyph(h), 1, st);
                self.hit(Rect::new(bx + c as u16, y, 1, 1), Hit::Item(i, k * ns + s));
            }
            if tw > 0 {
                let tx = bx + cells as u16 + 1;
                let worst = svc.buckets.iter().map(|b| b.health).max().unwrap_or(Health::NoData);
                let pst = if worst == Health::Down { self.st(pal.bad) } else { self.st(pal.text) };
                put(buf, tx, y, &pct[s], pw, pst);
                if show_win {
                    put(buf, tx + width(&pct[s]), y, &win, width(&win), self.st(pal.muted));
                }
            }
            self.hit(Rect::new(r.x, y, nw, 1), Hit::Item(i, (u.width - 1) * ns + s));
        }
        // Under the bars: the oldest and newest buckets' names.
        if axis {
            let y = r.y + (ns - offset).min(view) as u16;
            let first = &u.services[0].buckets[0].label;
            let last = &u.services[0].buckets[u.width - 1].label;
            let left = u.window.as_ref().map_or(first.clone(), |w| format!("{w} ago"));
            let right = if u.window.is_some() { "now".to_string() } else { last.clone() };
            if width(&left) + width(&right) + 2 <= cells as u16 {
                put(buf, bx, y, &left, width(&left), self.st(pal.muted));
            }
            if width(&right) <= cells as u16 {
                put(buf, bx + cells as u16 - width(&right), y, &right, width(&right), self.st(pal.muted));
            }
        }
    }

    /// Worst first: "web 97.30% · api 99.95% · +1 · 90d".
    pub(super) fn uptime_line(&self, i: usize, u: &Uptime, w: usize) -> Vec<Span<'static>> {
        let _ = i;
        // Worst first: the lowest share, and a share unknown for a bad bucket
        // ranks as the bucket does.
        let worst = |s: &crate::dash::plots::Service| s.buckets.iter().map(|b| b.health).max().unwrap_or(Health::NoData);
        let mut by: Vec<_> = u.services.iter().collect();
        by.sort_by(|a, b| worst(b).cmp(&worst(a)).then(a.uptime().unwrap_or(2.0).total_cmp(&b.uptime().unwrap_or(2.0))));
        let list = |room: usize| {
            self.named_values(
                by.iter()
                    .map(|s| {
                        let worst = worst(s);
                        let mark = match worst {
                            Health::Down => " ✕",
                            Health::Degraded => " ▲",
                            _ => "",
                        };
                        let text = format!("{}{mark}", s.share_text());
                        let st = self.st(if worst == Health::Down { self.palette.bad } else { self.palette.text });
                        (s.name.clone(), text, st.add_modifier(Modifier::BOLD))
                    })
                    .collect(),
                room,
            )
        };
        let win = u.window.as_ref().map(|w| Span::styled(format!(" · {w}"), self.st(self.palette.muted)));
        let wl = win.as_ref().map_or(0, Span::width);
        ladder(vec![[list(w.saturating_sub(wl)), win.into_iter().collect()].concat(), list(w)], w)
    }
}
