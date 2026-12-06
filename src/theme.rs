//! Colours by role. The default preset, `terminal`, uses only the terminal's
//! default colours and the named ANSI palette, so the user's own theme (and a
//! pane's transparency) shows through. `tokens` and `tokens-light` are the
//! rex-tui-kit palette, an explicit opt-in. A `[theme]` table (user config or
//! dashboard spec) overrides single roles with names, indexes or #rrggbb.

use anyhow::{Context, Result, bail};
use ratatui::{buffer::Buffer, style::Color};
use serde::Deserialize;
use serde_json::Value;
use std::str::FromStr;

const TOKENS: &str = include_str!("../tokens/tokens.json");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    /// The terminal's own colours: default foreground and background plus named ANSI.
    #[default]
    Terminal,
    /// rex-tui-kit's dark truecolor palette.
    Tokens,
    /// rex-tui-kit's light truecolor palette.
    TokensLight,
}

pub const SERIES: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub text: Color,
    pub muted: Color,
    pub line: Color,
    pub background: Color,
    pub accent: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    pub idle: Color,
    /// One colour per series, bar or panel, in order.
    pub series: [Color; SERIES],
}

/// A `[theme]` table: a preset plus single-role overrides.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeSpec {
    pub preset: Option<Preset>,
    pub text: Option<String>,
    pub muted: Option<String>,
    pub line: Option<String>,
    pub background: Option<String>,
    pub accent: Option<String>,
    pub good: Option<String>,
    pub warn: Option<String>,
    pub bad: Option<String>,
    pub idle: Option<String>,
    pub series: Option<Vec<String>>,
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

/// "cyan", "dark-gray", "bright red", "default", "7", "#3ccf8e".
pub fn parse_color(s: &str) -> Result<Color> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("default") {
        return Ok(Color::Reset);
    }
    Color::from_str(t)
        .map_err(|_| anyhow::anyhow!("unknown colour {s:?}: use a name, 0-255 or #rrggbb"))
}

impl Palette {
    pub fn preset(p: Preset) -> Palette {
        use Color::*;
        match p {
            Preset::Terminal => Palette {
                text: Reset,
                muted: DarkGray,
                line: DarkGray,
                background: Reset,
                accent: Cyan,
                good: Green,
                warn: Yellow,
                bad: Red,
                idle: DarkGray,
                series: [Cyan, Magenta, Blue, Green, Yellow, Red],
            },
            Preset::Tokens | Preset::TokensLight => {
                let t: Value = serde_json::from_str(TOKENS).expect("tokens.json is valid JSON");
                let m = if p == Preset::Tokens { "dark" } else { "light" };
                let c = |k: &str| hex(&t["colors"][m][k]);
                let s = |k: &str| hex(&t["states"][k][m]);
                Palette {
                    text: c("ink"),
                    muted: c("muted"),
                    line: c("line"),
                    background: c("paper"),
                    accent: s("working"),
                    good: s("done"),
                    warn: s("blocked"),
                    bad: s("error"),
                    idle: s("idle"),
                    series: [
                        s("done"),
                        s("blocked"),
                        s("working"),
                        s("error"),
                        c("muted"),
                        s("idle"),
                    ],
                }
            }
        }
    }

    /// The palette for this run. Later layers win: the preset (from the last
    /// layer that names one, else `terminal`), then each layer's role
    /// overrides in order (user config, then the dashboard spec). A `--theme`
    /// flag picks its preset outright and ignores the layers. In a floating
    /// layer a default background becomes ANSI black (the theme's own black),
    /// because a layer has no pane background of its own.
    pub fn resolve(flag: Option<Preset>, layers: &[&ThemeSpec], float: bool) -> Result<Palette> {
        let mut p = match flag {
            Some(preset) => Palette::preset(preset),
            None => {
                let preset = layers
                    .iter()
                    .rev()
                    .find_map(|l| l.preset)
                    .unwrap_or_default();
                let mut p = Palette::preset(preset);
                for l in layers {
                    p.overlay(l)?;
                }
                p
            }
        };
        if float && p.background == Color::Reset {
            p.background = Color::Black;
        }
        Ok(p)
    }

    fn overlay(&mut self, t: &ThemeSpec) -> Result<()> {
        for (slot, value) in [
            (&mut self.text, &t.text),
            (&mut self.muted, &t.muted),
            (&mut self.line, &t.line),
            (&mut self.background, &t.background),
            (&mut self.accent, &t.accent),
            (&mut self.good, &t.good),
            (&mut self.warn, &t.warn),
            (&mut self.bad, &t.bad),
            (&mut self.idle, &t.idle),
        ] {
            if let Some(v) = value {
                *slot = parse_color(v)?;
            }
        }
        if let Some(list) = &t.series {
            if list.is_empty() {
                bail!("theme.series is empty");
            }
            for i in 0..SERIES {
                self.series[i] = parse_color(&list[i % list.len()])?;
            }
        }
        Ok(())
    }

    /// Colour for series/bar/panel number `i`.
    pub fn series(&self, i: usize) -> Color {
        self.series[i % SERIES]
    }

    /// Text drawn on a filled cell (a button, a selected row).
    pub fn on_fill(&self) -> Color {
        if matches!(self.background, Color::Reset) {
            Color::Black
        } else {
            self.background
        }
    }

    /// Repaint a buffer drawn by a2ui-tui (hard-coded ANSI names) in this palette.
    pub fn apply(&self, buf: &mut Buffer) {
        for cell in buf.content.iter_mut() {
            let boxy = cell
                .symbol()
                .chars()
                .next()
                .is_some_and(|c| ('\u{2500}'..='\u{257F}').contains(&c));
            let bg = match cell.bg {
                Color::Reset | Color::Black => self.background,
                Color::Gray | Color::DarkGray => self.line,
                Color::Blue | Color::Cyan => self.accent,
                other => self.map(other, boxy),
            };
            let fg = match cell.fg {
                Color::Reset | Color::White if bg != self.background => self.on_fill(),
                other => self.map(other, boxy),
            };
            cell.set_fg(fg).set_bg(bg);
        }
    }

    fn map(&self, c: Color, boxy: bool) -> Color {
        match c {
            Color::Reset | Color::White | Color::Black => self.text,
            Color::DarkGray if boxy => self.line,
            Color::DarkGray | Color::Gray => self.muted,
            Color::Cyan | Color::LightCyan | Color::Blue | Color::LightBlue => self.accent,
            Color::Green | Color::LightGreen => self.good,
            Color::Yellow | Color::LightYellow => self.warn,
            Color::Red | Color::LightRed => self.bad,
            Color::Magenta | Color::LightMagenta => self.idle,
            other => other,
        }
    }
}

/// `~/.config/rex-mcp-view/theme.toml`: the user's own theme keys (as in a
/// dashboard's `[theme]`, at the top level) for every view and dashboard.
pub fn user_config() -> Result<ThemeSpec> {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let path = std::path::Path::new(&home).join(".config/rex-mcp-view/theme.toml");
    match std::fs::read_to_string(&path) {
        Ok(text) => toml::from_str(&text).with_context(|| format!("reading {}", path.display())),
        Err(_) => Ok(ThemeSpec::default()),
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
    fn tokens_presets_read_the_kit() {
        let d = Palette::preset(Preset::Tokens);
        assert_eq!(d.text, Color::Rgb(0xf5, 0xf5, 0xf5));
        assert_eq!(d.background, Color::Rgb(0x0a, 0x0a, 0x0a));
        assert_eq!(d.bad, Color::Rgb(0xff, 0x63, 0x69));
        assert_eq!(
            Palette::preset(Preset::TokensLight).good,
            Color::Rgb(0x14, 0x7d, 0x50)
        );
    }

    #[test]
    fn terminal_preset_has_no_rgb_and_no_background() {
        let p = Palette::resolve(None, &[], false).unwrap();
        assert_eq!(p, Palette::preset(Preset::Terminal));
        assert_eq!(p.background, Color::Reset);
        let all = [
            p.text, p.muted, p.line, p.accent, p.good, p.warn, p.bad, p.idle,
        ];
        assert!(
            all.iter()
                .chain(&p.series)
                .all(|c| !matches!(c, Color::Rgb(..)))
        );
        let float = Palette::resolve(None, &[], true).unwrap();
        assert_eq!(
            float.background,
            Color::Black,
            "a floating layer paints ANSI black"
        );
    }

    #[test]
    fn user_layers_win_and_the_flag_wins_over_them() {
        let config = ThemeSpec {
            accent: Some("magenta".into()),
            ..Default::default()
        };
        let spec = ThemeSpec {
            accent: Some("#112233".into()),
            background: Some("default".into()),
            series: Some(vec!["red".into(), "bright blue".into()]),
            ..Default::default()
        };
        let p = Palette::resolve(None, &[&config, &spec], false).unwrap();
        assert_eq!(p.accent, Color::Rgb(0x11, 0x22, 0x33));
        assert_eq!(p.series(0), Color::Red);
        assert_eq!(p.series(3), Color::LightBlue);
        let tokens = ThemeSpec {
            preset: Some(Preset::Tokens),
            ..Default::default()
        };
        assert_eq!(
            Palette::resolve(None, &[&tokens], false)
                .unwrap()
                .background,
            Color::Rgb(0x0a, 0x0a, 0x0a)
        );
        assert_eq!(
            Palette::resolve(Some(Preset::Terminal), &[&tokens, &spec], false).unwrap(),
            Palette::preset(Preset::Terminal)
        );
        let bad = ThemeSpec {
            good: Some("chartreuse-ish".into()),
            ..Default::default()
        };
        assert!(Palette::resolve(None, &[&bad], false).is_err());
    }

    #[test]
    fn apply_maps_borders_to_line_and_text_to_muted() {
        let p = Palette::preset(Preset::Tokens);
        let mut buf = Buffer::empty(Rect::new(0, 0, 2, 1));
        buf[(0, 0)].set_symbol("─").set_fg(Color::DarkGray);
        buf[(1, 0)].set_symbol("a").set_fg(Color::DarkGray);
        p.apply(&mut buf);
        assert_eq!(buf[(0, 0)].fg, p.line);
        assert_eq!(buf[(1, 0)].fg, p.muted);
        assert_eq!(buf[(1, 0)].bg, p.background);
    }
}
