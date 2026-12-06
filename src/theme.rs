//! The owner's design tokens (copied from rex-tui-kit) mapped onto the
//! renderer's hard-coded ANSI colours.

use ratatui::{buffer::Buffer, style::Color};
use serde_json::Value;

const TOKENS: &str = include_str!("../tokens/tokens.json");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub ink: Color,
    pub muted: Color,
    pub line: Color,
    pub paper: Color,
    pub idle: Color,
    pub working: Color,
    pub done: Color,
    pub blocked: Color,
    pub error: Color,
}

/// The "needle" spinner frames from the tokens' motion section.
pub fn needle_frames() -> &'static [String] {
    static FRAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    FRAMES.get_or_init(|| {
        let t: Value = serde_json::from_str(TOKENS).unwrap_or_default();
        t["motion"]["needle"]["frames"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|f| f.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    })
}

fn hex(v: &Value) -> Color {
    let s = v.as_str().unwrap_or("#808080").trim_start_matches('#');
    let n = u32::from_str_radix(s, 16).unwrap_or(0x808080);
    Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

impl Palette {
    pub fn load(mode: Mode) -> Palette {
        let t: Value = serde_json::from_str(TOKENS).expect("tokens.json is valid JSON");
        let m = match mode {
            Mode::Dark => "dark",
            Mode::Light => "light",
        };
        let c = |k: &str| hex(&t["colors"][m][k]);
        let s = |k: &str| hex(&t["states"][k][m]);
        Palette {
            ink: c("ink"),
            muted: c("muted"),
            line: c("line"),
            paper: c("paper"),
            idle: s("idle"),
            working: s("working"),
            done: s("done"),
            blocked: s("blocked"),
            error: s("error"),
        }
    }

    /// Repaint a rendered buffer in the owner's palette.
    pub fn apply(&self, buf: &mut Buffer) {
        for cell in buf.content.iter_mut() {
            let boxy = cell
                .symbol()
                .chars()
                .next()
                .is_some_and(|c| ('\u{2500}'..='\u{257F}').contains(&c));
            let bg = match cell.bg {
                Color::Reset | Color::Black => self.paper,
                Color::Gray | Color::DarkGray => self.line,
                Color::Blue | Color::Cyan => self.working,
                other => self.map(other, boxy),
            };
            let fg = match cell.fg {
                // Text on a filled (non-paper) background, e.g. a primary button.
                Color::Reset | Color::White if bg != self.paper => self.paper,
                other => self.map(other, boxy),
            };
            cell.set_fg(fg).set_bg(bg);
        }
    }

    fn map(&self, c: Color, boxy: bool) -> Color {
        match c {
            Color::Reset | Color::White | Color::Black => self.ink,
            Color::DarkGray if boxy => self.line,
            Color::DarkGray | Color::Gray => self.muted,
            Color::Cyan | Color::LightCyan | Color::Blue | Color::LightBlue => self.working,
            Color::Green | Color::LightGreen => self.done,
            Color::Yellow | Color::LightYellow => self.blocked,
            Color::Red | Color::LightRed => self.error,
            Color::Magenta | Color::LightMagenta => self.idle,
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;

    #[test]
    fn copy_matches_the_kit_when_present() {
        let home = std::env::var("HOME").unwrap_or_default();
        let kit = std::path::Path::new(&home).join("code/rex-tui-kit/tokens/tokens.json");
        if let Ok(upstream) = std::fs::read_to_string(&kit) {
            assert_eq!(
                TOKENS,
                upstream,
                "tokens/tokens.json differs from {}: copy it again",
                kit.display()
            );
        }
    }

    #[test]
    fn palette_reads_tokens() {
        let d = Palette::load(Mode::Dark);
        assert_eq!(d.ink, Color::Rgb(0xf5, 0xf5, 0xf5));
        assert_eq!(d.paper, Color::Rgb(0x0a, 0x0a, 0x0a));
        assert_eq!(d.error, Color::Rgb(0xff, 0x63, 0x69));
        assert_eq!(
            Palette::load(Mode::Light).done,
            Color::Rgb(0x14, 0x7d, 0x50)
        );
    }

    #[test]
    fn apply_maps_borders_to_line_and_text_to_muted() {
        let p = Palette::load(Mode::Dark);
        let mut buf = Buffer::empty(Rect::new(0, 0, 2, 1));
        buf[(0, 0)].set_symbol("─").set_fg(Color::DarkGray);
        buf[(1, 0)].set_symbol("a").set_fg(Color::DarkGray);
        p.apply(&mut buf);
        assert_eq!(buf[(0, 0)].fg, p.line);
        assert_eq!(buf[(1, 0)].fg, p.muted);
        assert_eq!(buf[(1, 0)].bg, p.paper);
    }
}
