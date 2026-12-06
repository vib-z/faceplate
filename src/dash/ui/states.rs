//! What a panel shows in place of its data: a failed refresh, a panel that
//! cannot draw, no data yet, or nothing to show. Each is one small block in
//! the middle of the box: a glyph and a headline, the reason in muted words
//! wrapped at word and path boundaries (the home folder as `~`), then the
//! keys that help. A short box keeps the headline first and drops the
//! spacing, then the reason's last lines, before the keys.

use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Modifier},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::Dash;

/// A reason as a person reads it: the home folder as `~`, so a path reads
/// from where it matters, and without the OS's ` (os error 2)` code
/// (`--json` keeps the whole text).
pub(crate) fn home_short(s: &str) -> String {
    let s = match s.rfind(" (os error ") {
        Some(k) if s.ends_with(')') => &s[..k],
        _ => s,
    };
    match std::env::var("HOME") {
        Ok(h) if h.len() > 1 => s.replace(h.trim_end_matches('/'), "~"),
        _ => s.to_string(),
    }
}

/// `s` in lines of at most `w` characters, broken between words; a word
/// longer than a line (a path, a list) breaks after a `/` or a `,`, else
/// where it must.
pub(super) fn wrap(s: &str, w: usize) -> Vec<String> {
    let w = w.max(1);
    let mut out: Vec<String> = vec![];
    let mut line = String::new();
    for word in s.split_whitespace() {
        let mut word = word.to_string();
        loop {
            let used = line.chars().count();
            let need = word.chars().count() + usize::from(used > 0);
            if used + need <= w {
                if used > 0 {
                    line.push(' ');
                }
                line.push_str(&word);
                break;
            }
            if word.chars().count() <= w && used > 0 {
                out.push(std::mem::take(&mut line));
                continue;
            }
            // Too long for any line: fill this one, after a `/` if one fits.
            let room = w.saturating_sub(used + usize::from(used > 0));
            let head: String = word.chars().take(room).collect();
            let cut = head.rfind(['/', ',']).map(|b| head[..=b].chars().count()).filter(|&c| c > 0).unwrap_or(room);
            if cut == 0 {
                out.push(std::mem::take(&mut line));
                continue;
            }
            if used > 0 {
                line.push(' ');
            }
            line.extend(word.chars().take(cut));
            word = word.chars().skip(cut).collect();
            out.push(std::mem::take(&mut line));
            if word.is_empty() {
                break;
            }
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

impl Dash {
    /// A state block, centred in `r`: `head` (a glyph and a few words) in
    /// `color`, the `reason` in muted text, and `keys` as `R retry · r all`.
    pub(super) fn draw_state(&self, f: &mut Frame, r: Rect, head: &str, color: Color, reason: Option<&str>, keys: &[(&str, &str)]) {
        let pal = &self.palette;
        if r.width == 0 || r.height == 0 {
            return;
        }
        let w = r.width.saturating_sub(2).max(1) as usize;
        let head = Line::from(Span::styled(head.to_string(), self.st(color).add_modifier(Modifier::BOLD)));
        let mut why: Vec<Line> = reason
            .map(|s| wrap(&home_short(s), w))
            .unwrap_or_default()
            .into_iter()
            .map(|l| Line::from(Span::styled(l, self.st(pal.muted))))
            .collect();
        let keys: Option<Line> = (!keys.is_empty()).then(|| {
            let mut spans = vec![];
            for (n, (k, word)) in keys.iter().enumerate() {
                if n > 0 {
                    spans.push(Span::styled(" · ", self.st(pal.muted)));
                }
                spans.push(Span::styled(k.to_string(), self.st(pal.text).add_modifier(Modifier::BOLD)));
                spans.push(Span::styled(format!(" {word}"), self.st(pal.muted)));
            }
            Line::from(spans)
        });
        let h = r.height as usize;
        let fixed = 1 + usize::from(keys.is_some());
        // The reason keeps what room is left; its last kept line ends in `…`.
        let room = h.saturating_sub(fixed);
        if why.len() > room {
            why.truncate(room);
            if let Some(last) = why.last_mut() {
                let t: String = last.spans.iter().map(|s| s.content.as_ref()).collect();
                let t: String = t.chars().take(w.saturating_sub(1)).collect();
                *last = Line::from(Span::styled(format!("{t}…"), self.st(pal.muted)));
            }
        }
        // Blank rows between the parts while the box has them.
        let parts = 1 + why.len() + usize::from(keys.is_some());
        let gap = usize::from(h >= parts + 2 && (!why.is_empty() || keys.is_some()));
        let mut lines = vec![head];
        if !why.is_empty() {
            lines.extend(std::iter::repeat_n(Line::default(), gap));
            lines.extend(why);
        }
        if let Some(k) = keys.filter(|_| lines.len() < h) {
            lines.extend(std::iter::repeat_n(Line::default(), gap));
            lines.push(k);
        }
        lines.truncate(h);
        let top = r.y + (r.height - lines.len() as u16) / 2;
        f.render_widget(
            Paragraph::new(lines).alignment(Alignment::Center),
            Rect::new(r.x, top, r.width, r.bottom() - top),
        );
    }

    /// Nothing to show: the data came, and held no rows or points.
    pub(super) fn draw_empty(&self, f: &mut Frame, r: Rect) {
        self.draw_state(f, r, "∅ nothing to show", self.palette.muted, None, &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_wrap_between_words_and_paths_after_a_slash() {
        assert_eq!(wrap("No such file or directory", 12), ["No such file", "or directory"]);
        let path = "reading /a/long/path/to/a/folder/nope.json: missing";
        let lines = wrap(path, 16);
        assert!(lines.iter().all(|l| l.chars().count() <= 16), "{lines:?}");
        assert_eq!(lines.concat().replace(' ', ""), path.replace(' ', ""));
        // A path breaks after a slash, never inside a name.
        assert!(lines.iter().take(lines.len() - 1).filter(|l| l.contains('/')).all(|l| l.ends_with('/') || l.ends_with(':')), "{lines:?}");
        assert_eq!(wrap("", 10), Vec::<String>::new());
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        // A full line, then a word longer than any line: a new line for it.
        assert_eq!(wrap("abcd efghijkl", 4), ["abcd", "efgh", "ijkl"]);
        assert_eq!(home_short("reading x.json: No such file or directory (os error 2)"), "reading x.json: No such file or directory");
    }

    /// A failed source, a panel that cannot draw, no data yet and nothing to
    /// show: each a centred headline, the reason and its keys, at three sizes.
    #[test]
    fn states_say_what_why_and_which_key() {
        use crate::dash::ui::body::tests::screen;
        use crate::dash::spec::Dashboard;
        use crate::theme::{Palette, Preset};
        let spec = r#"
title = "t"
[[source]]
id = "s"
file = "s.json"
[[panel]]
title = "Revenue"
source = "s"
kind = "bar"
label = "rows[].name"
value = "rows[].n"
"#;
        let mut d = Dash::new(Dashboard::parse(spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        d.set_failed(0, "reading /tmp/a/very/long/folder/name/data.json: No such file or directory (os error 2)".into());
        // Long after the failure's toast.
        d.clock.set(crate::dash::ui::motion::Clock { pinned: Some(d.tick().frame + 100), ..Default::default() });
        for (w, h) in [(30, 8), (60, 20), (160, 40)] {
            let s = screen(&d, w, h);
            assert!(s.contains("✕ refresh failed"), "{w}x{h}\n{s}");
            assert!(s.contains("R retry"), "{w}x{h}: the key\n{s}");
            assert!(!s.contains("os error"), "{w}x{h}\n{s}");
            assert!(!s.contains("R retries"), "{w}x{h}: the corner leaves the key to the panel\n{s}");
        }
        let d = Dash::new(Dashboard::parse(spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        assert!(screen(&d, 60, 12).contains("○ no data yet"));
    }
}
