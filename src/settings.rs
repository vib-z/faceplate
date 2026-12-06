//! `~/.config/rex-mcp-view/settings.toml`: the owner's settings, beside
//! theme.toml.
//!
//! ```toml
//! [chrome]
//! mode = "minimal"   # "always" | "minimal" | "none"
//! reveal = "click"   # "click" | "hover" | "both"
//! ```
//!
//! A missing file or key takes the default; a wrong one is refused, named.

use anyhow::{Context, Result, bail};

use crate::dash::spec::{Chrome, Reveal};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Settings {
    pub mode: Option<Chrome>,
    pub reveal: Option<Reveal>,
}

pub fn load() -> Result<Settings> {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let path = std::path::Path::new(&home).join(".config/rex-mcp-view/settings.toml");
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text).with_context(|| format!("reading {}", path.display())),
        Err(_) => Ok(Settings::default()),
    }
}

pub fn parse(text: &str) -> Result<Settings> {
    let doc: toml::Table = toml::from_str(text)?;
    let mut out = Settings::default();
    for (key, value) in &doc {
        let Some(chrome) = value.as_table().filter(|_| key == "chrome") else {
            bail!("{key}: not a setting (settings.toml has [chrome] with mode and reveal)");
        };
        for (k, v) in chrome {
            let word = v.as_str();
            // The value as written: "tap", 3, true.
            let v = serde_json::to_string(v).unwrap_or_default();
            match k.as_str() {
                "mode" => {
                    out.mode = Some(word.and_then(Chrome::from_word).with_context(|| {
                        format!("chrome.mode = {v}: use \"always\", \"minimal\" or \"none\"")
                    })?)
                }
                "reveal" => {
                    out.reveal = Some(word.and_then(Reveal::from_word).with_context(|| {
                        format!("chrome.reveal = {v}: use \"click\", \"hover\" or \"both\"")
                    })?)
                }
                _ => bail!("chrome.{k}: not a setting (use mode or reveal)"),
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_default_parse_each_value_and_refuse_a_bad_one() {
        assert_eq!(parse("").unwrap(), Settings::default());
        assert_eq!(parse("[chrome]\n").unwrap(), Settings::default());
        for (w, m) in [("always", Chrome::Always), ("minimal", Chrome::Minimal), ("hover", Chrome::Minimal), ("none", Chrome::None)] {
            assert_eq!(parse(&format!("[chrome]\nmode = \"{w}\"")).unwrap().mode, Some(m));
        }
        for (w, r) in [("click", Reveal::Click), ("hover", Reveal::Hover), ("both", Reveal::Both)] {
            assert_eq!(parse(&format!("[chrome]\nreveal = \"{w}\"")).unwrap().reveal, Some(r));
        }
        let e = format!("{:#}", parse("[chrome]\nreveal = \"tap\"").unwrap_err());
        assert!(e.contains("chrome.reveal") && e.contains("\"tap\"") && e.contains("\"click\", \"hover\" or \"both\""), "{e}");
        let e = format!("{:#}", parse("[chrome]\nmode = 3").unwrap_err());
        assert!(e.contains("chrome.mode = 3") && e.contains("\"minimal\""), "{e}");
        assert!(format!("{:#}", parse("[chrome]\nlook = \"x\"").unwrap_err()).contains("chrome.look"));
        assert!(format!("{:#}", parse("theme = 1").unwrap_err()).contains("theme"));
    }
}
