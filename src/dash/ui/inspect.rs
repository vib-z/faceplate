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
    widgets::{Block, BorderType, Paragraph},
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
        // A detail drawer slides in over what is under it.
        let drawer = self.drawer_motion(panel, r.width);
        let under = self.under_drawer(f, r, drawer.as_ref());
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
        let w = inner.width.saturating_sub(2) as usize;
        let body: Vec<Line> = if self.is_a2ui(panel) {
            // A2UI detail lines have already been escaped. Keep their data
            // marker on continuation rows and do not decode JSON escapes.
            lines.iter().flat_map(|line| {
                let data = line.strip_prefix("│ ").unwrap_or(line);
                super::states::wrap(data, w.saturating_sub(2).max(1)).into_iter()
                    .map(|row| Line::from(format!("│ {row}")))
            }).collect()
        } else {
            lines.iter().flat_map(|l| match l.split_once(": ") {
                Some((k, v)) => self.field_rows(Some(k), v, key_w, w),
                None => self.field_rows(None, l, 0, w),
            }).collect()
        };
        let text_r = Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), inner.height);
        // A drawer's history over its fields.
        let top = drawer.as_ref().map_or(0, |m| self.draw_history(f, panel, text_r, m));
        let max = body.len().saturating_sub((inner.height - top) as usize);
        self.wheel.popup.set((body.len(), scroll.min(max), (inner.height - top) as usize));
        let text = Paragraph::new(body);
        f.render_widget(
            text.scroll((scroll.min(max) as u16, 0)),
            Rect::new(text_r.x, text_r.y + top, text_r.width, text_r.height - top),
        );
        self.place_drawer(f, r, &under, drawer.as_ref());
    }
}

impl Dash {
    /// One field as rows: the key in its column, the value wrapped under
    /// the value column (a hanging indent). A list of numbers leads with its
    /// shape and range, then every number; a list of objects puts one item a
    /// row, its fields as `name value · name value`.
    fn field_rows(&self, key: Option<&str>, value: &str, key_w: usize, w: usize) -> Vec<Line<'static>> {
        let pal = &self.palette;
        let pad = if key.is_some() && w >= key_w + 12 { key_w + 2 } else { 0 };
        let vw = w.saturating_sub(pad).max(1);
        let mut rows: Vec<(String, Style)> = vec![];
        let text = self.st(pal.text);
        let muted = self.st(pal.muted);
        match value.starts_with(['[', '{']).then(|| serde_json::from_str::<serde_json::Value>(value).ok()).flatten() {
            Some(serde_json::Value::Array(xs)) if xs.len() >= 2 && xs.iter().all(serde_json::Value::is_number) => {
                let ns: Vec<f64> = xs.iter().filter_map(serde_json::Value::as_f64).collect();
                let (lo, hi) = ns.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
                let words = format!(" {} values · {lo}–{hi}", ns.len());
                // The whole shape, sampled evenly when the row is narrow.
                let room = vw.saturating_sub(words.chars().count()).min(ns.len()).max(1);
                let pick = |k: usize| ns[if room == 1 { ns.len() - 1 } else { k * (ns.len() - 1) / (room - 1) }];
                let levels: Vec<f64> = (0..room).map(pick).map(|v| if hi > lo { (v - lo) / (hi - lo) } else { 0.5 }).collect();
                rows.push((format!("{}{words}", crate::motion::level_text(&levels)), text));
                let all: Vec<String> = xs.iter().map(|x| x.to_string()).collect();
                rows.extend(super::states::wrap(&all.join(", "), vw).into_iter().map(|l| (l, muted)));
            }
            Some(serde_json::Value::Array(xs)) if !xs.is_empty() && xs.iter().all(serde_json::Value::is_object) => {
                rows.push((format!("{} item{}", xs.len(), if xs.len() == 1 { "" } else { "s" }), muted));
                for x in &xs {
                    let fields: Vec<String> = x
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(k, v)| match v {
                            serde_json::Value::String(s) => format!("{k} {s}"),
                            serde_json::Value::Array(a) => format!("{k} [{} values]", a.len()),
                            serde_json::Value::Object(_) => format!("{k} {{…}}"),
                            other => format!("{k} {other}"),
                        })
                        .collect();
                    let item = super::states::wrap(&fields.join(" · "), vw.saturating_sub(2).max(1));
                    for (n, l) in item.into_iter().enumerate() {
                        rows.push((format!("{}{l}", if n == 0 { "• " } else { "  " }), text));
                    }
                }
            }
            _ => rows.extend(super::states::wrap(value, vw).into_iter().map(|l| (l, text))),
        }
        if rows.is_empty() {
            rows.push((String::new(), text));
        }
        // Too narrow for a key column: the key on a row of its own.
        let head = key.filter(|_| pad == 0).map(|k| Line::from(Span::styled(k.to_string(), muted)));
        head.into_iter()
            .chain(rows.into_iter().enumerate().map(|(n, (l, st))| {
                let lead = match key {
                    Some(k) if n == 0 && pad > 0 => format!("{k:<key_w$}  "),
                    _ => " ".repeat(pad),
                };
                Line::from(vec![Span::styled(lead, muted), Span::styled(l, st)])
            }))
            .collect()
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

    /// Long values wrap under the value column; a list of numbers leads
    /// with its shape and range and keeps every number; a list of objects
    /// is one bulleted item a row.
    #[test]
    fn values_wrap_under_their_column_and_lists_read_as_lists() {
        let d = board();
        let lines = [
            "note: one two three four five six seven eight nine ten eleven twelve".to_string(),
            "trend: [1,2,3,4,5,6,7,8,9,10]".to_string(),
            r#"hosts: [{"name":"web","cpu":42},{"name":"db","cpu":7}]"#.to_string(),
        ];
        let key_w = 5;
        let rows: Vec<String> = lines
            .iter()
            .flat_map(|l| {
                let (k, v) = l.split_once(": ").unwrap();
                d.field_rows(Some(k), v, key_w, 30)
            })
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect::<String>())
            .collect();
        assert!(rows.iter().all(|r| r.chars().count() <= 30), "{rows:#?}");
        // Continuations start under the value, never back at the key.
        let note: Vec<&String> = rows.iter().take_while(|r| !r.starts_with("trend")).collect();
        assert!(note.len() > 1 && note[1..].iter().all(|r| r.starts_with("       ")), "{rows:#?}");
        let trend = rows.iter().find(|r| r.starts_with("trend")).unwrap();
        assert!(trend.contains("10 values · 1–10") && trend.contains('▁') && trend.contains('█'), "{trend}");
        assert!(rows.iter().any(|r| r.contains("1, 2, 3")), "every number stays: {rows:#?}");
        assert!(rows.iter().any(|r| r.contains("2 items")), "{rows:#?}");
        assert!(rows.iter().any(|r| r.contains("• name web · cpu 42")), "{rows:#?}");
        // Too narrow for a key column: the key on its own row.
        let narrow = d.field_rows(Some("note"), "a b c", 5, 10);
        assert_eq!(narrow[0].spans[0].content, "note");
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
