//! `mcp-view dash gallery`: every panel kind on made-up data. The spec and
//! its data ship in the binary and are written to the cache folder, so the
//! gallery opens from any folder. The test below keeps the captures in
//! docs/GALLERY.md in step with how each kind draws.

use anyhow::Result;

use super::Options;

const SPEC: &str = include_str!("../../gallery/gallery.toml");
const DATA: [(&str, &str); 5] = [
    ("prices", include_str!("../../gallery/data/prices.json")),
    ("metrics", include_str!("../../gallery/data/metrics.json")),
    ("fleet", include_str!("../../gallery/data/fleet.json")),
    ("checks", include_str!("../../gallery/data/checks.json")),
    ("logs", include_str!("../../gallery/data/logs.json")),
];

pub fn open(o: &Options) -> Result<()> {
    let dir = crate::views::cache_dir().join("gallery");
    std::fs::create_dir_all(dir.join("data"))?;
    std::fs::write(dir.join("gallery.toml"), SPEC)?;
    for (name, text) in DATA {
        std::fs::write(dir.join("data").join(format!("{name}.json")), text)?;
    }
    super::open(&dir.join("gallery.toml").to_string_lossy(), o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::spec::Dashboard;
    use crate::dash::ui::{Dash, Fetched};
    use crate::theme::{Palette, Preset};
    use ratatui::{backend::TestBackend, Terminal};
    use serde_json::json;

    const SIZES: [(u16, u16); 3] = [(30, 6), (60, 20), (160, 40)];
    const START: &str = "<!-- captures: written by `UPDATE_GALLERY=1 cargo test gallery` -->";
    const END: &str = "<!-- end of captures -->";

    /// The TOML block that starts with `head` and holds `line`.
    fn block(head: &str, line: &str) -> String {
        let body = SPEC
            .split(head)
            .find(|b| b.lines().any(|l| l == line))
            .expect("block in the gallery spec");
        let body = body.split("\n[[").next().unwrap_or(body);
        format!("{head}{}", body.trim_end())
    }

    fn capture(dash: &Dashboard, panel: usize, (w, h): (u16, u16)) -> String {
        let mut one = dash.clone();
        one.panels = vec![dash.panels[panel].clone()];
        let mut d = Dash::new(one, Palette::preset(Preset::Terminal), vec![]);
        for (i, s) in dash.sources.iter().enumerate() {
            let text = DATA.iter().find(|(n, _)| *n == s.id).expect("data").1;
            let result = json!({"content": [{"type": "text", "text": text}]});
            d.set_fetched(i, Fetched { at: crate::views::now(), result });
        }
        let mut term = Terminal::new(TestBackend::new(w, h)).expect("backend");
        term.draw(|f| d.draw(f)).expect("draw");
        crate::dash::print_buffer(term.backend().buffer())
    }

    /// Every kind's larger gallery panel, its spec and three captures.
    fn captures() -> String {
        let dash = Dashboard::parse(SPEC).expect("gallery spec");
        let mut out = String::new();
        let mut seen = vec![];
        for (i, p) in dash.panels.iter().enumerate().rev() {
            let kind = format!("{:?}", p.kind).to_lowercase();
            if seen.contains(&kind) {
                continue;
            }
            seen.push(kind.clone());
            let mut part = format!("### {kind}\n\n```toml\n");
            if let Some(s) = p.source {
                let id = &dash.sources[s].id;
                part += &block("[[source]]\n", &format!("id = {id:?}"));
                part += "\n\n";
            }
            part += &block("[[panel]]\n", &format!("title = {:?}", p.title));
            part += "\n```\n";
            for size in SIZES {
                part += &format!("\n{}x{}:\n\n```text\n{}\n```\n", size.0, size.1, capture(&dash, i, size));
            }
            out = format!("{part}\n{out}");
        }
        out
    }

    #[test]
    fn gallery_captures_match_docs() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/GALLERY.md");
        let doc = std::fs::read_to_string(&path).expect("docs/GALLERY.md");
        let (head, rest) = doc.split_once(START).expect("start marker");
        let (_, tail) = rest.split_once(END).expect("end marker");
        let want = format!("{head}{START}\n\n{}{END}{tail}", captures());
        if std::env::var_os("UPDATE_GALLERY").is_some() {
            std::fs::write(&path, want).expect("write docs/GALLERY.md");
        } else {
            assert!(
                doc == want,
                "docs/GALLERY.md is out of date: run UPDATE_GALLERY=1 cargo test gallery"
            );
        }
    }

    #[test]
    fn every_kind_is_in_the_gallery() {
        let dash = Dashboard::parse(SPEC).expect("gallery spec");
        let kinds: std::collections::BTreeSet<String> =
            dash.panels.iter().map(|p| format!("{:?}", p.kind)).collect();
        assert_eq!(kinds.len(), 9, "add the new kind to gallery/gallery.toml: {kinds:?}");
        for (name, text) in DATA {
            serde_json::from_str::<serde_json::Value>(text)
                .unwrap_or_else(|e| panic!("gallery/data/{name}.json: {e}"));
        }
    }
}
