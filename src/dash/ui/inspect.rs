//! The detail inspector: Enter on a panel shows the selected row's every
//! field as `key  value` lines. From 100 columns it is a drawer over the
//! right half, so the panels stay in sight; narrower, it takes the width.
//! `[` and `]` walk the rows, `c` copies the lines to the clipboard.

use base64::Engine;
use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph, Wrap},
};

use super::{Dash, Effect, Hit, Popup};

/// The OSC 52 sequence that puts `text` on the clipboard.
pub fn osc52(text: &str) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(text);
    format!("\x1b]52;c;{b64}\x07")
}

/// Puts `text` on the clipboard and says how it went. OSC 52 reaches the
/// clipboard of the machine the terminal runs on, when the terminal allows
/// it (many do not, Rex included); a local clipboard tool is the sure way.
pub fn copy(text: &str) -> String {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut out = std::io::stdout();
    let _ = out
        .write_all(osc52(text).as_bytes())
        .and_then(|()| out.flush());
    let lines = text.lines().count();
    for tool in [
        &["pbcopy"][..],
        &["wl-copy"],
        &["xclip", "-selection", "clipboard"],
    ] {
        let child = Command::new(tool[0])
            .args(&tool[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = child else { continue };
        let wrote = child
            .stdin
            .take()
            .is_some_and(|mut i| i.write_all(text.as_bytes()).is_ok());
        if wrote && child.wait().is_ok_and(|s| s.success()) {
            return format!("copied {lines} lines");
        }
    }
    format!("sent {lines} lines to the terminal's clipboard (OSC 52)")
}

/// Where the inspector draws in a screen of `area`, between the header and
/// the footer.
pub(super) fn place(area: Rect) -> Rect {
    let body = Rect::new(
        area.x,
        area.y + 1.min(area.height),
        area.width,
        area.height.saturating_sub(2),
    );
    if area.width >= 100 {
        let half = body.width / 2;
        Rect::new(body.x + half, body.y, body.width - half, body.height)
    } else {
        body
    }
}

impl Dash {
    /// Keys for an inspector on `panel`; `None` when it does not take them.
    pub(super) fn inspector_key(&mut self, panel: usize, code: KeyCode) -> Option<Option<Effect>> {
        match code {
            KeyCode::Char(']') | KeyCode::Char('[') => {
                let step = if code == KeyCode::Char(']') { 1 } else { -1 };
                let now = self.panels[panel].selected as i64;
                if self.len(panel) > 0 {
                    self.select(panel, (now + step).max(0) as usize);
                    self.open_detail(panel);
                }
                Some(None)
            }
            KeyCode::Char('c') => {
                let Some(Popup::Detail { title, lines, .. }) = &self.popup else {
                    return Some(None);
                };
                let text = std::iter::once(title.clone())
                    .chain(lines.iter().cloned())
                    .collect::<Vec<_>>()
                    .join("\n");
                Some(Some(Effect::Copy(text)))
            }
            _ => None,
        }
    }

    pub(super) fn draw_inspector(
        &self,
        f: &mut Frame,
        area: Rect,
        panel: usize,
        title: &str,
        lines: &[String],
        scroll: usize,
    ) {
        let pal = &self.palette;
        let r = place(area);
        if r.height < 3 || r.width < 10 {
            return;
        }
        self.clear(f, r);
        let rows = self.len(panel);
        let mut hint = String::new();
        if rows > 1 {
            hint = format!(
                " row {} of {rows} · [ ] rows ·",
                self.panels[panel].selected + 1
            );
        }
        hint.push_str(" c copies · Esc closes ");
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(self.st(pal.accent))
            .title(Line::from(Span::styled(
                format!(" {title} "),
                Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
            )))
            .title(Line::from(Span::styled(" ✕ ", self.st(pal.muted))).right_aligned())
            .title_bottom(Line::from(Span::styled(hint, self.st(pal.muted))));
        let inner = block.inner(r);
        f.render_widget(block, r);
        self.hit(r, Hit::Popup);
        self.hit(
            Rect::new(r.right().saturating_sub(4), r.y, 3, 1),
            Hit::Close,
        );

        // Keys in a column as wide as the longest, up to half the width.
        let key_w = lines
            .iter()
            .filter_map(|l| l.split_once(": ").map(|(k, _)| k.chars().count()))
            .max()
            .unwrap_or(0)
            .min(inner.width as usize / 2);
        let body: Vec<Line> = lines
            .iter()
            .map(|l| match l.split_once(": ") {
                Some((k, v)) => Line::from(vec![
                    Span::styled(format!("{k:<key_w$}  "), self.st(pal.muted)),
                    Span::styled(v.to_string(), self.st(pal.text)),
                ]),
                None => Line::from(Span::styled(l.clone(), self.st(pal.text))),
            })
            .collect();
        let text = Paragraph::new(body).wrap(Wrap { trim: false });
        let total = text.line_count(inner.width.saturating_sub(2)) as usize;
        let max = total.saturating_sub(inner.height as usize);
        f.render_widget(
            text.scroll((scroll.min(max) as u16, 0)),
            Rect::new(
                inner.x + 1,
                inner.y,
                inner.width.saturating_sub(2),
                inner.height,
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc52_carries_the_text_in_base64() {
        assert_eq!(osc52("hi"), "\x1b]52;c;aGk=\x07");
    }

    #[test]
    fn a_wide_screen_gets_a_drawer_a_narrow_one_the_width() {
        assert_eq!(place(Rect::new(0, 0, 120, 40)), Rect::new(60, 1, 60, 38));
        assert_eq!(place(Rect::new(0, 0, 80, 24)), Rect::new(0, 1, 80, 22));
    }

    use super::super::body::tests::{board, screen};
    use crossterm::event::{KeyEvent, KeyModifiers};

    fn press(d: &mut Dash, code: KeyCode) -> Option<Effect> {
        d.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    /// The board with "Latest deploys" focused and its inspector open.
    fn inspecting() -> Dash {
        let mut d = board();
        d.focus = 12;
        press(&mut d, KeyCode::Enter);
        d
    }

    #[test]
    fn enter_shows_every_field_of_the_row_beside_the_panels() {
        let d = inspecting();
        let s = screen(&d, 120, 40);
        // A drawer over the right half: the left column of panels stays.
        let row = s.lines().find(|l| l.contains("app ")).unwrap();
        assert!(row.find("app ").unwrap() > 60, "{s}");
        assert!(s.contains("Deploys today"), "{s}");
        for want in [
            "app      web",
            "state    ready",
            "branch   main",
            "row 1 of",
        ] {
            assert!(s.contains(want), "{want}: {s}");
        }
        assert!(s.contains("[ ] rows · c copies · Esc closes"), "{s}");

        // Narrower, it takes the width; tiny, it still says what it holds.
        let s = screen(&d, 80, 24);
        let row = s.lines().find(|l| l.contains("app ")).unwrap();
        assert!(row.find("app ").unwrap() < 10, "{s}");
        let s = screen(&d, 40, 12);
        assert!(s.contains("state") && s.contains("ready"), "{s}");
    }

    #[test]
    fn brackets_walk_the_rows_and_c_copies() {
        let mut d = inspecting();
        press(&mut d, KeyCode::Char(']'));
        let s = screen(&d, 120, 40);
        assert!(
            s.contains("row 2 of") && s.contains("state    error"),
            "{s}"
        );
        press(&mut d, KeyCode::Char('['));
        press(&mut d, KeyCode::Char('['));
        assert!(screen(&d, 120, 40).contains("row 1 of"));

        let Some(Effect::Copy(text)) = press(&mut d, KeyCode::Char('c')) else {
            panic!("c should copy");
        };
        assert!(
            text.contains("app: web") && text.contains("state: ready"),
            "{text}"
        );
        assert!(d.popup.is_some(), "copying keeps the inspector open");
        press(&mut d, KeyCode::Esc);
        assert!(d.popup.is_none());
    }
}
