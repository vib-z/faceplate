//! The command palette: `:` or Ctrl-P, then type part of a name to find a
//! panel, an action or a key. Enter runs the selected match, ↑ ↓ move,
//! Esc closes. Each row shows the key that does the same thing.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph},
};
use serde_json::Value;

use super::{Dash, Effect, Hit, Popup, keys};
use crate::dash::mapping::{NumFmt, display};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Item {
    Panel(usize),
    Page(usize),
    Action(usize),
    Key(KeyCode),
    /// A `.md` path the last frame drew: the reader opens on it.
    Read(usize),
}

/// A match: what it runs, what kind it is, its name and its key.
pub(super) struct Found {
    pub item: Item,
    pub kind: &'static str,
    pub name: String,
    pub key: String,
}

/// How well `q` matches `text`, case ignored: every letter of `q` in order,
/// scoring letters that start a word and letters in a run. `None` when `q`
/// is not in `text` in order.
pub(super) fn fuzzy(q: &str, text: &str) -> Option<i32> {
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let mut score = 0;
    let mut at = 0;
    let mut prev: Option<usize> = None;
    for c in q.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let i = at + text[at..].iter().position(|&t| t == c)?;
        score += 1;
        if i == 0 || !text[i - 1].is_alphanumeric() {
            score += 2;
        }
        if prev.is_some_and(|p| p + 1 == i) {
            score += 3;
        }
        prev = Some(i);
        at = i + 1;
    }
    Some(score)
}

impl Dash {
    pub(super) fn open_commands(&mut self) {
        self.popup = Some(Popup::Commands {
            query: String::new(),
            selected: 0,
        });
    }

    /// Every panel, action and key whose name holds `query` in order, best
    /// first; an empty query lists them all in screen order.
    pub(super) fn commands(&self, query: &str) -> Vec<Found> {
        let hidden = self.hidden();
        let plain = |t: &str| display(&Value::String(t.to_string()), &NumFmt::default());
        let mut all: Vec<Found> = vec![];
        for (i, p) in self.dash.panels.iter().enumerate() {
            all.push(Found {
                item: Item::Panel(i),
                kind: "panel",
                name: plain(&p.title),
                key: if hidden.contains(&i) { "m" } else { "Tab" }.into(),
            });
        }
        for (t, tab) in self.tabs().iter().enumerate() {
            all.push(Found {
                item: Item::Page(t),
                kind: "page",
                name: plain(&tab.name),
                key: if t < 9 {
                    (t + 1).to_string()
                } else {
                    String::new()
                },
            });
        }
        for (a, act) in self.dash.actions.iter().enumerate() {
            all.push(Found {
                item: Item::Action(a),
                kind: "action",
                name: act.label.clone(),
                key: act.key.to_string(),
            });
        }
        for b in keys::BINDINGS {
            if let Some(k) = b.press.filter(|k| *k != KeyCode::Char(':')) {
                all.push(Found {
                    item: Item::Key(k),
                    kind: "key",
                    name: b.what.split(" (").next().unwrap_or(b.what).to_string(),
                    key: b.keys.split("  ").next().unwrap_or(b.keys).to_string(),
                });
            }
        }
        for (k, (path, _)) in self.readable.borrow().iter().enumerate() {
            all.push(Found {
                item: Item::Read(k),
                kind: "file",
                name: format!("read {path}"),
                key: String::new(),
            });
        }
        let mut scored: Vec<(i32, Found)> = all
            .into_iter()
            .filter_map(|f| fuzzy(query, &f.name).map(|s| (s, f)))
            .collect();
        scored.sort_by_key(|(s, _)| -s);
        scored.into_iter().map(|(_, f)| f).collect()
    }

    pub(super) fn commands_key(&mut self, code: KeyCode) -> Option<Effect> {
        let Some(Popup::Commands { query, selected }) = &mut self.popup else {
            return None;
        };
        match code {
            KeyCode::Esc => self.popup = None,
            KeyCode::Up => *selected = selected.saturating_sub(1),
            KeyCode::Down => *selected += 1,
            KeyCode::Backspace => {
                query.pop();
                *selected = 0;
            }
            KeyCode::Char(c) => {
                query.push(c);
                *selected = 0;
            }
            KeyCode::Enter => {
                let (query, selected) = (query.clone(), *selected);
                let found = self.commands(&query);
                let pick = found.get(selected.min(found.len().saturating_sub(1)))?;
                return self.run_command(pick.item);
            }
            _ => {}
        }
        None
    }

    pub(super) fn run_command(&mut self, item: Item) -> Option<Effect> {
        self.popup = None;
        match item {
            Item::Panel(i) => {
                let hidden = self.hidden().contains(&i);
                self.set_focus(i);
                if hidden {
                    self.set_zoom(true);
                }
                None
            }
            Item::Page(t) => {
                self.go_tab(t);
                None
            }
            Item::Action(a) => {
                self.request_action(a);
                None
            }
            Item::Key(k) => self.key(KeyEvent::from(k)),
            Item::Read(k) => {
                let path = self.readable.borrow().get(k)?.0.clone();
                self.open_reader(&path);
                None
            }
        }
    }

    pub(super) fn draw_commands(&self, f: &mut Frame, area: Rect, query: &str, selected: usize) {
        let pal = &self.palette;
        let found = self.commands(query);
        *self.drawn_commands.borrow_mut() = found.iter().map(|c| c.item).collect();
        let selected = selected.min(found.len().saturating_sub(1));
        let w = 64.min(area.width.saturating_sub(2));
        let h = (found.len() as u16 + 4).clamp(5, 18).min(area.height);
        let r = Rect::new(
            area.x + (area.width - w) / 2,
            area.y + (area.height.saturating_sub(h)) / 3,
            w,
            h,
        );
        self.float(f, r);
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(self.st(pal.accent))
            .title(Line::from(Span::styled(
                " commands ",
                Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
            )))
            .title(Line::from(Span::styled(" ✕ ", self.st(pal.muted))).right_aligned())
            .title_bottom(Line::from(Span::styled(
                " ↑ ↓ choose · Enter runs · Esc closes ",
                self.st(pal.muted),
            )));
        let inner = block.inner(r);
        f.render_widget(block, r);
        self.hit(r, Hit::Popup);
        self.hit(
            Rect::new(r.right().saturating_sub(4), r.y, 3, 1),
            Hit::Close,
        );
        if inner.height < 2 || inner.width < 10 {
            return;
        }
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(" › ", self.st(pal.accent)),
                Span::styled(query.to_string(), self.st(pal.text)),
                Span::styled("▏", self.st(pal.accent)),
            ])),
            Rect::new(inner.x, inner.y, inner.width, 1),
        );
        let rows = inner.height as usize - 2;
        if found.is_empty() {
            f.render_widget(
                Paragraph::new(Span::styled("   nothing matches", self.st(pal.muted))),
                Rect::new(inner.x, inner.y + 2, inner.width, 1),
            );
            return;
        }
        let top = selected.saturating_sub(rows.saturating_sub(1));
        for (k, c) in found.iter().enumerate().skip(top).take(rows) {
            let y = inner.y + 2 + (k - top) as u16;
            let row = Rect::new(inner.x, y, inner.width, 1);
            let key_w = c.key.chars().count() + 1;
            let name_w = (inner.width as usize).saturating_sub(10 + key_w);
            let name: String = if c.name.chars().count() > name_w {
                c.name
                    .chars()
                    .take(name_w.saturating_sub(1))
                    .chain(['…'])
                    .collect()
            } else {
                c.name.clone()
            };
            let pad = name_w.saturating_sub(name.chars().count());
            let mark = if k == selected { " ▸ " } else { "   " };
            let mut name_st = self.st(pal.text);
            if k == selected || self.hover == Some(Hit::Command(k)) {
                name_st = name_st.add_modifier(Modifier::BOLD);
            }
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(mark, self.st(pal.accent)),
                    Span::styled(format!("{:<7}", c.kind), self.st(pal.muted)),
                    Span::styled(name, name_st),
                    Span::raw(" ".repeat(pad + 1)),
                    Span::styled(c.key.clone(), self.st(pal.accent)),
                ])),
                row,
            );
            self.hit(row, Hit::Command(k));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_finds_letters_in_order_and_prefers_word_starts() {
        assert!(fuzzy("vpd", "Visits per day").is_some());
        assert!(fuzzy("dpv", "Visits per day").is_none(), "order matters");
        assert!(fuzzy("", "anything").is_some());
        assert!(
            fuzzy("ref", "refresh every source")
                > fuzzy("ref", "the focused panel's source refresh"),
            "a word start beats a later run"
        );
        assert!(
            fuzzy("zoom", "zoom the focused panel") > fuzzy("zoom", "zone of mine"),
            "a run beats scattered word starts"
        );
    }
}
