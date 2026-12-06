//! Saved dashboards: `dash save` puts a checked spec in the library, and
//! `dash` with no name lists the library, or in a terminal opens it as a
//! picker: Enter or a click opens a dashboard, q there comes back here.

use anyhow::{Result, bail};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, MouseButton, MouseEventKind};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use std::time::Duration;

use super::spec::{Dashboard, Fetch, Via};
use super::{Options, cached_states, dashboards_dir, spec_path};
use crate::mcp::Target;
use crate::theme::Palette;
use crate::views;

pub struct Entry {
    pub name: String,
    pub title: String,
    /// Connector names, server commands or URLs, once each.
    pub sources: Vec<String>,
    pub panels: usize,
    /// When its oldest shown data was fetched.
    pub refreshed: Option<i64>,
    pub broken: Option<String>,
}

pub fn entries() -> Vec<Entry> {
    let mut names: Vec<String> = std::fs::read_dir(dashboards_dir())
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter_map(|e| Some(e.file_name().to_str()?.strip_suffix(".toml")?.to_string()))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
        .into_iter()
        .map(|name| match super::load(&name) {
            Ok((name, dash)) => {
                let mut sources: Vec<String> = vec![];
                for s in &dash.sources {
                    let who = match &s.fetch {
                        Fetch::Tool {
                            via: Via::Connector(c),
                            ..
                        } => c.clone(),
                        Fetch::Tool {
                            via: Via::Mcp(Target::Stdio { command }),
                            ..
                        } => command[0].clone(),
                        Fetch::Tool {
                            via: Via::Mcp(Target::Http { url }),
                            ..
                        } => url.clone(),
                        Fetch::File(p) => p.display().to_string(),
                        Fetch::Exec(argv) => argv[0].clone(),
                        Fetch::Agents(_) => "agent sessions".into(),
                        // Only actions run Via::Exec; a source never does.
                        Fetch::Tool { via: Via::Exec, .. } => continue,
                    };
                    if !sources.contains(&who) {
                        sources.push(who);
                    }
                }
                let refreshed = cached_states(&name, &dash)
                    .iter()
                    .filter_map(|s| s.now.as_ref().map(|f| f.at))
                    .min();
                Entry {
                    title: dash.title.clone(),
                    sources,
                    panels: dash.panels.len(),
                    refreshed,
                    broken: None,
                    name,
                }
            }
            Err(e) => Entry {
                title: name.clone(),
                name,
                sources: vec![],
                panels: 0,
                refreshed: None,
                broken: Some(format!("{e:#}")),
            },
        })
        .collect()
}

fn about(e: &Entry, now: i64) -> String {
    if let Some(b) = &e.broken {
        return format!("✕ {b}");
    }
    let when = e
        .refreshed
        .map_or("never refreshed".into(), |t| format!("refreshed {}", views::ago(now - t)));
    format!("{} · {} panels · {when}", e.sources.join(", "), e.panels)
}

/// `dash` without a terminal: one line each.
pub fn print() -> Result<()> {
    let all = entries();
    if all.is_empty() {
        println!(
            "no dashboards in {} (see docs/DASHBOARDS.md)",
            dashboards_dir().display()
        );
    }
    let w = all.iter().map(|e| e.name.len()).max().unwrap_or(0);
    let now = views::now();
    for e in &all {
        let line = format!("{:<w$}  {} · {}", e.name, e.title, about(e, now));
        println!("{}", views::terminal_safe(&line));
    }
    Ok(())
}

/// `dash save NAME FILE|-`: check the spec, then keep it in the library.
pub fn save(name: &str, file: &str, replace: bool) -> Result<()> {
    let text = if file == "-" {
        std::io::read_to_string(std::io::stdin())?
    } else {
        std::fs::read_to_string(file)?
    };
    Dashboard::parse(&text)?;
    let (name, path) = spec_path(name)?;
    if path.exists() && !replace {
        bail!(
            "{name} is already saved ({}); pass --replace to overwrite it",
            path.display()
        );
    }
    std::fs::create_dir_all(dashboards_dir())?;
    std::fs::write(&path, text)?;
    println!("saved {name} ({}); open it with: faceplate dash {name}", path.display());
    Ok(())
}

/// The picker's header after its title, for a screen `w` wide: how many
/// dashboards, then their folder with the home folder as `~`, shortened
/// from the left at a `/` with `…` to fit, or left out when even that
/// does not.
fn head(dir: &str, n: usize, w: usize) -> (String, String) {
    let count = format!("  {n} dashboard{}", if n == 1 { "" } else { "s" });
    let dir = super::ui::states::home_short(dir);
    let room = w.saturating_sub(" Dashboards".len() + count.chars().count() + 3);
    let len = dir.chars().count();
    let dir = if len <= room {
        dir
    } else {
        // The longest tail that starts at a `/` and fits after the `…`.
        let cut = dir
            .char_indices()
            .filter(|&(_, c)| c == '/')
            .map(|(b, _)| b)
            .find(|&b| dir[b..].chars().count() < room);
        match cut {
            Some(b) => format!("…{}", &dir[b..]),
            None => return (count, String::new()),
        }
    };
    (count, format!("   {dir}"))
}

/// The picker. Opening a dashboard hands the terminal to it until it quits.
pub fn pick(o: &Options) -> Result<()> {
    let pal = Palette::resolve(o.theme, &[&crate::theme::user_config()?], o.float)?;
    let mut sel = 0usize;
    loop {
        let all = entries();
        sel = sel.min(all.len().saturating_sub(1));
        let mut term = crate::ui::init_terminal();
        crate::rex::report("idle", None, Some("Dashboards"));
        let mut hover: Option<usize> = None;
        // Entries that fit on screen, as last drawn.
        let mut fit = 1usize;
        let chosen = (|| -> Result<Option<String>> {
            loop {
                let mut rows_at: Vec<(Rect, usize)> = vec![];
                term.draw(|f| {
                    let a = f.area();
                    let st = |c| Style::default().fg(c);
                    let (count, dir) = head(&dashboards_dir().display().to_string(), all.len(), a.width as usize);
                    let head = Line::from(vec![
                        Span::styled(" Dashboards", st(pal.text).add_modifier(Modifier::BOLD)),
                        Span::styled(count, st(pal.text)),
                        Span::styled(dir, st(pal.muted)),
                    ]);
                    f.render_widget(Paragraph::new(head), Rect::new(a.x, a.y, a.width, 1));
                    if all.is_empty() {
                        f.render_widget(
                            Paragraph::new(" nothing saved yet: ask Claude for a dashboard, or faceplate dash save NAME FILE")
                                .style(st(pal.muted)),
                            Rect::new(a.x, a.y + 2, a.width, 1),
                        );
                    }
                    let now = views::now();
                    let tw = all.iter().map(|e| e.title.chars().count()).max().unwrap_or(0).min(32);
                    // Two rows an entry under the head, one row for the foot.
                    fit = (a.height.saturating_sub(3) / 2).max(1) as usize;
                    // The list follows the selection.
                    let first = sel.saturating_sub(fit - 1);
                    for (k, e) in all.iter().enumerate().skip(first) {
                        let y = a.y + 2 + (k - first) as u16 * 2;
                        if y + 1 >= a.height.saturating_sub(1) {
                            break;
                        }
                        let picked = k == sel;
                        let mut ts = st(if picked { pal.accent } else { pal.text }).add_modifier(Modifier::BOLD);
                        if hover == Some(k) {
                            ts = ts.add_modifier(Modifier::UNDERLINED);
                        }
                        let line = Line::from(vec![
                            Span::styled(if picked { " › " } else { "   " }, st(pal.accent)),
                            Span::styled(format!("{:<tw$}", e.title), ts),
                            Span::styled(format!("  {}", e.name), st(pal.muted)),
                        ]);
                        let sub = Line::from(Span::styled(
                            format!("   {}", about(e, now)),
                            st(if e.broken.is_some() { pal.bad } else { pal.muted }),
                        ));
                        let r = Rect::new(a.x, y, a.width, 2);
                        f.render_widget(Paragraph::new(vec![line, sub]), r);
                        rows_at.push((r, k));
                    }
                    let foot = " ↑↓ select · enter or click open · q quit";
                    f.render_widget(
                        Paragraph::new(foot).style(st(pal.muted)),
                        Rect::new(a.x, a.y + a.height.saturating_sub(1), a.width, 1),
                    );
                })?;
                if !event::poll(Duration::from_millis(500))? {
                    continue;
                }
                let at = |x: u16, y: u16| {
                    rows_at
                        .iter()
                        .find(|(r, _)| y >= r.y && y < r.y + r.height && x >= r.x && x < r.x + r.width)
                        .map(|(_, k)| *k)
                };
                // Everything queued at once, in order: a run of wheel ticks
                // summed into one step, as on a dashboard.
                let events = super::ui::scroll::drain(event::read()?)?;
                if let Some(chosen) = choose(&events, &mut sel, &mut hover, fit, all.len(), at) {
                    return Ok(chosen.map(|k| all[k].name.clone()));
                }
            }
        })();
        crate::ui::restore_terminal();
        match chosen? {
            None => return Ok(()),
            Some(name) => {
                if let Err(e) = super::open(&name, o) {
                    eprintln!("faceplate: {}", views::terminal_safe(&format!("{e:#}")));
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
        }
    }
}

/// One drained batch in the picker, strictly in order: a run of wheel
/// ticks moves the selection before the next event acts on it. `Some`
/// leaves the picker: the entry to open, or `None` for `q`. Esc never
/// quits.
fn choose(
    events: &[Event],
    sel: &mut usize,
    hover: &mut Option<usize>,
    fit: usize,
    len: usize,
    at: impl Fn(u16, u16) -> Option<usize>,
) -> Option<Option<usize>> {
    let mut notches = 0i64;
    for ev in events {
        let tick = match ev {
            Event::Mouse(m) if m.kind == MouseEventKind::ScrollDown => 1,
            Event::Mouse(m) if m.kind == MouseEventKind::ScrollUp => -1,
            _ => 0,
        };
        if tick != 0 {
            notches += tick;
            continue;
        }
        *sel = wheel(*sel, std::mem::take(&mut notches), fit, len);
        match ev {
            Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
                KeyCode::Char('q') => return Some(None),
                KeyCode::Up | KeyCode::Char('k') => *sel = sel.saturating_sub(1),
                KeyCode::Down | KeyCode::Char('j') => *sel = (*sel + 1).min(len.saturating_sub(1)),
                KeyCode::Enter if len > 0 => return Some(Some(*sel)),
                _ => {}
            },
            Event::Mouse(m) => match m.kind {
                MouseEventKind::Moved => *hover = at(m.column, m.row),
                MouseEventKind::Down(MouseButton::Left) => {
                    if let Some(k) = at(m.column, m.row) {
                        *sel = k;
                        return Some(Some(k));
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    *sel = wheel(*sel, notches, fit, len);
    None
}

/// The selection after `notches` wheel ticks, by the dashboards' step.
fn wheel(sel: usize, notches: i64, fit: usize, len: usize) -> usize {
    let step = super::ui::scroll::step(notches, fit);
    (sel as i64 + step).clamp(0, len.saturating_sub(1) as i64) as usize
}

#[cfg(test)]
mod tests {
    use super::{choose, head, wheel};
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::from(code))
    }

    #[test]
    fn enter_behind_a_wheel_tick_opens_the_entry_the_wheel_chose() {
        let tick = Event::Mouse(MouseEvent { kind: MouseEventKind::ScrollDown, column: 0, row: 0, modifiers: KeyModifiers::NONE });
        let mut sel = 0;
        assert_eq!(choose(&[tick, key(KeyCode::Enter)], &mut sel, &mut None, 4, 3, |_, _| None), Some(Some(1)));
    }

    #[test]
    fn esc_never_leaves_the_picker_and_q_does() {
        let mut sel = 0;
        assert_eq!(choose(&[key(KeyCode::Esc)], &mut sel, &mut None, 4, 3, |_, _| None), None);
        assert_eq!(choose(&[key(KeyCode::Char('q'))], &mut sel, &mut None, 4, 3, |_, _| None), Some(None));
    }

    #[test]
    fn the_wheel_moves_the_list_by_the_shared_step() {
        assert_eq!(wheel(0, 1, 4, 20), 1, "a short list: a row a notch");
        assert_eq!(wheel(0, 1, 12, 20), 3, "a long one: three");
        assert_eq!(wheel(0, 30, 12, 20), 4, "a fast run: a third of the view");
        assert_eq!(wheel(2, -30, 12, 20), 0);
        assert_eq!(wheel(19, 5, 4, 20), 19);
        assert_eq!(wheel(0, 3, 4, 0), 0);
    }

    #[test]
    fn the_header_counts_and_shortens_the_folder_from_the_left() {
        let home = std::env::var("HOME").unwrap();
        let dir = format!("{home}/.config/faceplate/dashboards");
        assert_eq!(head(&dir, 4, 120), ("  4 dashboards".into(), "   ~/.config/faceplate/dashboards".into()));
        assert_eq!(head(&dir, 1, 120).0, "  1 dashboard");
        let (count, short) = head(&dir, 4, 56);
        assert_eq!(short, "   …/faceplate/dashboards");
        assert!(" Dashboards".len() + count.len() + short.chars().count() <= 56);
        assert_eq!(head(&dir, 4, 30).1, "", "no room: the folder gives way, the count stays");
    }
}
