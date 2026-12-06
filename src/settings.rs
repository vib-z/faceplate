//! `~/.config/faceplate/settings.toml`: the owner's settings, beside
//! theme.toml (in the old `~/.config/rex-mcp-view` when only that exists).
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
    load_in(&crate::views::config_dir())
}

fn load_in(dir: &std::path::Path) -> Result<Settings> {
    let path = dir.join("settings.toml");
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
    fn settings_from_before_the_rename_still_apply() {
        let home = std::env::temp_dir().join(format!("faceplate-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let old = home.join(".config/rex-mcp-view");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.toml"), "[chrome]\nmode = \"none\"\n").unwrap();
        // Moved to the new folder on first use, and still read.
        let s = load_in(&crate::views::config_dir_in(&home)).unwrap();
        assert_eq!(s.mode, Some(Chrome::None));
        assert!(home.join(".config/faceplate/settings.toml").exists());
        // An old real folder beside a new one: the new one is read.
        let _ = std::fs::remove_file(&old);
        std::fs::remove_dir_all(home.join(".config/faceplate")).unwrap();
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.toml"), "[chrome]\nmode = \"none\"\n").unwrap();
        std::fs::create_dir_all(home.join(".config/faceplate")).unwrap();
        assert_eq!(load_in(&crate::views::config_dir_in(&home)).unwrap(), Settings::default());
        std::fs::remove_dir_all(&home).unwrap();
    }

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
