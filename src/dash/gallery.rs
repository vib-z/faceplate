//! `faceplate dash gallery`: every panel kind on made-up data. The spec and
//! its data ship in the binary and are written to the cache folder, so the
//! gallery opens from any folder. The test below keeps the captures in
//! docs/GALLERY.md in step with how each kind draws.

use anyhow::Result;

use super::Options;

const SPEC: &str = include_str!("../../gallery/gallery.toml");
const DATA: &[(&str, &str)] = &[
    ("prices", include_str!("../../gallery/data/prices.json")),
    ("a2ui", include_str!("../../gallery/data/a2ui.json")),
    ("metrics", include_str!("../../gallery/data/metrics.json")),
    ("fleet", include_str!("../../gallery/data/fleet.json")),
    ("checks", include_str!("../../gallery/data/checks.json")),
    ("logs", include_str!("../../gallery/data/logs.json")),
    ("activity", include_str!("../../gallery/data/activity.json")),
    ("funnel", include_str!("../../gallery/data/funnel.json")),
    ("pipeline", include_str!("../../gallery/data/pipeline.json")),
    ("signups", include_str!("../../gallery/data/signups.json")),
    ("traffic", include_str!("../../gallery/data/traffic.json")),
    ("deals", include_str!("../../gallery/data/deals.json")),
    ("goals", include_str!("../../gallery/data/goals.json")),
    ("hosts", include_str!("../../gallery/data/hosts.json")),
    ("meetings", include_str!("../../gallery/data/meetings.json")),
    ("rollouts", include_str!("../../gallery/data/rollouts.json")),
    ("trace", include_str!("../../gallery/data/trace.json")),
    ("status", include_str!("../../gallery/data/status.json")),
    ("regions", include_str!("../../gallery/data/regions.json")),
    ("ci", include_str!("../../gallery/data/ci.json")),
    ("agents", include_str!("../../gallery/data/agents.json")),
    ("tasks", include_str!("../../gallery/data/tasks.json")),
    ("jobs", include_str!("../../gallery/data/jobs.json")),
    ("events", include_str!("../../gallery/data/events.json")),
    ("approvals", include_str!("../../gallery/data/approvals.json")),
    ("diff", include_str!("../../gallery/data/diff.json")),
    ("thread", include_str!("../../gallery/data/thread.json")),
    ("calls", include_str!("../../gallery/data/calls.json")),
    ("usage", include_str!("../../gallery/data/usage.json")),
    ("patch", include_str!("../../gallery/data/patch.json")),
    ("motion", include_str!("../../gallery/data/motion.json")),
    ("visitors", include_str!("../../gallery/data/visitors.json")),
    ("proposal", include_str!("../../gallery/data/proposal.json")),
    ("cards", include_str!("../../gallery/data/cards.json")),
    ("markets", include_str!("../../gallery/data/markets.json")),
    ("inbox", include_str!("../../gallery/data/inbox.json")),
    ("thinking", include_str!("../../gallery/data/thinking.json")),
    ("edges", include_str!("../../gallery/data/edges.json")),
    ("connectors", include_str!("../../gallery/data/connectors.json")),
    ("checkout", include_str!("../../gallery/data/checkout.json")),
    ("headlines", include_str!("../../gallery/data/headlines.json")),
    ("highlights", include_str!("../../gallery/data/highlights.json")),
    ("charts2", include_str!("../../gallery/data/charts2.json")),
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

    fn capture(dash: &Dashboard, panel: usize, size: (u16, u16)) -> String {
        draw(&alone(dash, panel), size)
    }

    /// Panel `panel` of the gallery on a board of its own, on its feed and at
    /// rest. A tab group keeps the panels it shows.
    fn alone(dash: &Dashboard, panel: usize) -> Dash {
        // The feeds' own moment (their "updated"), so ages and clocks hold still.
        crate::views::FROZEN_NOW.with(|c| c.set(Some(1_796_500_000)));
        let mut one = dash.clone();
        // A tab group keeps the panels it shows, numbered after it.
        let kids = dash.panels[panel].blocks.group.as_ref().map_or(vec![], |g| g.children.clone());
        one.panels = std::iter::once(panel).chain(kids.iter().copied()).map(|i| dash.panels[i].clone()).collect();
        if let Some(g) = &mut one.panels[0].blocks.group {
            g.children = (1..=kids.len()).collect();
        }
        // The panel's own actions, on its new number.
        one.actions.retain(|a| a.panel == Some(panel));
        one.actions.iter_mut().for_each(|a| a.panel = Some(0));
        let mut d = Dash::new(one, Palette::preset(Preset::Terminal), vec![]);
        // Captures are snapshots: every animation rests on its still frame.
        d.hold_still();
        // Each kind as it sits on a board of several: in its box.
        d.keep_box = true;
        for (i, s) in dash.sources.iter().enumerate() {
            let text = DATA.iter().find(|(n, _)| *n == s.id).expect("data").1;
            let result = json!({"content": [{"type": "text", "text": text}]});
            d.set_fetched(i, Fetched { at: crate::views::now(), result });
        }
        crate::dash::images::prefetch(&d, false);
        crate::dash::images::settle(std::time::Duration::from_secs(5));
        d
    }

    fn draw(d: &Dash, (w, h): (u16, u16)) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).expect("backend");
        term.draw(|f| d.draw(f)).expect("draw");
        crate::dash::print_buffer(term.backend().buffer())
    }

    #[test]
    fn a2ui_gallery_shows_the_whole_button_at_print_widths() {
        let dash = Dashboard::parse(SPEC).expect("gallery spec");
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        d.hold_still();
        for (i, s) in d.dash.sources.clone().iter().enumerate() {
            let text = DATA.iter().find(|(n, _)| *n == s.id).expect("data").1;
            d.set_fetched(i, Fetched {
                at: crate::views::now(),
                result: json!({"content": [{"type": "text", "text": text}]}),
            });
        }
        for width in [45, 85, 140] {
            let screen = super::super::print(&d, width);
            let mut lines = screen.lines().peekable();
            assert!(lines.any(|line| line.contains("a2ui · a server")), "missing A2UI at {width}");
            let label = lines.find(|line| line.contains("│ Acknowledge")).unwrap_or_else(|| panic!("missing button label at {width}"));
            assert!(label.ends_with("│ │"), "{width}: {label}");
            assert!(lines.next().is_some_and(|line| line.contains('└') && line.contains('┘')), "button bottom clipped at {width}");
        }
    }

    /// Every gallery panel's summary says something, carries no meaning in
    /// colour alone, and is the line the panel draws when it folds to one.
    /// Review finding 6: a panel that takes ranges reads the rows its window
    /// keeps, and its data has a total; any other refuses ranges.
    #[test]
    fn every_panel_that_takes_ranges_windows_its_rows_and_has_a_total() {
        use crate::dash::{blocks, mapping::Expr, model};
        let dash = Dashboard::parse(SPEC).expect("gallery spec");
        let mut takers = 0;
        for (i, p) in dash.panels.iter().enumerate() {
            if !model::takes_ranges(p) {
                continue;
            }
            takers += 1;
            let name = format!("{} {:?}", p.kind.name(), p.title);
            let d = alone(&dash, i);
            let data = d.panels[0].data.clone().unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(blocks::total(&data, &|_| false).is_some(), "{name}: no total");
            // A window over a time no row has keeps no row.
            let mut ranged = d.dash.panels[0].clone();
            let spans = vec![blocks::parse_span("1s").unwrap()];
            ranged.blocks.range = Some(blocks::Range { spans, by: Expr::parse("no_time_here").unwrap(), active: 0 });
            let result = ranged.source.and_then(|s| d.sources[s].now.as_ref()).map(|f| &f.result);
            assert_ne!(model::evaluate(&ranged, result), Ok(data), "{name}: the window changes nothing");
        }
        assert!(takers > 40, "{takers}");
    }

    #[test]
    fn every_summary_is_the_line_a_folded_panel_draws_and_needs_no_colour() {
        use crate::dash::spec::Kind;
        use crate::dash::ui::SUMMARY_WIDTH;
        // A glyph or a word: what a state colour must come with.
        let says = |t: &str| t.chars().any(|c| c.is_alphanumeric() || "▲▼✓✕◐○●★↑↓!".contains(c));
        let dash = Dashboard::parse(SPEC).expect("gallery spec");
        for (i, p) in dash.panels.iter().enumerate() {
            let d = alone(&dash, i);
            let name = format!("{} {:?}", p.kind.name(), p.title);
            let summary = d.panel_summary(0);
            assert!(!summary.is_empty(), "{name}: an empty summary");
            let line = d.compact_line(0, SUMMARY_WIDTH);
            let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
            assert_eq!(summary, text.trim(), "{name}: the summary is the compact line");
            // Each state colour the line uses comes with a glyph or a word in it.
            let pal = &d.palette;
            for c in [pal.good, pal.warn, pal.bad] {
                let mut spans = line.spans.iter().filter(|s| s.style.fg == Some(c)).peekable();
                assert!(spans.peek().is_none() || spans.any(|s| says(&s.content)), "{name}: {c:?} says it in colour alone: {text}");
            }
            // Number panels fold into the strip, a label and a short value.
            if matches!(p.kind, Kind::Kpi | Kind::Odometer | Kind::Gauge | Kind::StatCard) {
                continue;
            }
            let screen = draw(&d, (SUMMARY_WIDTH + 2, 4));
            assert!(screen.lines().any(|l| l.trim_end().ends_with(&summary)), "{name}: folded, it draws its summary\n{screen}");
        }
    }

    /// Every kind's larger gallery panel, its spec and three captures.
    fn captures() -> String {
        let dash = Dashboard::parse(SPEC).expect("gallery spec");
        let mut out = String::new();
        let mut seen = vec![];
        // A tab group's panels show in its capture, not as their kinds'.
        let held: Vec<usize> = dash.panels.iter().filter_map(|p| p.blocks.group.as_ref()).flat_map(|g| g.children.clone()).collect();
        for (i, p) in dash.panels.iter().enumerate().rev() {
            // A table variant (a spark table) gets its own capture.
            let kind = crate::dash::cards::variant(p).map_or_else(|| p.kind.name(), str::to_string);
            if seen.contains(&kind) || held.contains(&i) {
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
        } else if doc != want {
            // The first differing lines, so a run elsewhere shows the cause.
            let diff: Vec<String> = doc
                .lines()
                .zip(want.lines())
                .enumerate()
                .filter(|(_, (d, w))| d != w)
                .take(13)
                .map(|(i, (d, w))| format!("line {}:\n  want {d}\n  got  {w}", i + 1))
                .collect();
            let (n, m) = (doc.lines().count(), want.lines().count());
            panic!("docs/GALLERY.md is out of date: run UPDATE_GALLERY=1 cargo test gallery\nthe doc has {n} lines, the captures {m}\n{}", diff.join("\n"));
        }
    }

    /// Verify round, finding 4: the status page's incident history is a
    /// changelog, the open incident first with its stage, the rest resolved.
    #[test]
    fn the_status_page_keeps_its_incidents_in_a_changelog() {
        use crate::dash::cards::{Card, changelog};
        use crate::dash::model::{PanelData, evaluate};
        use crate::dash::spec::Kind;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let dash = Dashboard::parse(&std::fs::read_to_string(root.join("recipes/status-page.toml")).expect("read")).expect("parse");
        let p = dash.panels.iter().find(|p| p.title == "Incident history").expect("Incident history");
        assert_eq!(p.kind, Kind::Changelog);
        let text = std::fs::read_to_string(root.join("gallery/data/status_page.json")).expect("data");
        let result = json!({"content": [{"type": "text", "text": text}]});
        let Ok(PanelData::Card(Card::Changelog(e))) = evaluate(p, Some(&result)) else { panic!("not a changelog") };
        assert_eq!((e[0].status.as_deref(), e[0].tag.as_deref(), e[0].title.as_deref()), (Some("investigating"), Some("mail"), Some("mail is degraded")));
        assert!(e[1..].iter().all(|x| x.status.as_deref() == Some("resolved")), "{e:#?}");
        let j = changelog::json(&e);
        assert!(j["entries"].as_array().unwrap().iter().all(|x| x["at_ms"].is_i64()), "{j:#}");
    }

    /// Every recipe parses and draws at the three sizes. The simulated ones
    /// read the frozen feeds in gallery/data, and every panel must find data.
    #[test]
    fn every_recipe_draws_and_sim_recipes_fill_every_panel() {
        use crate::dash::spec::Fetch;
        // The frozen feeds' own moment, so their dates never age out.
        crate::views::FROZEN_NOW.with(|c| c.set(Some(1_796_500_000)));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut n = 0;
        for entry in std::fs::read_dir(root.join("recipes")).expect("recipes/") {
            let path = entry.expect("entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let name = path.display().to_string();
            let dash = Dashboard::parse(&std::fs::read_to_string(&path).expect("read"))
                .unwrap_or_else(|e| panic!("{name}: {e:#}"));
            let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
            // Focused, so a minimal board shows the chrome this checks.
            d.pane_focus(true);
            let mut results = vec![None; dash.sources.len()];
            let mut simulated = !dash.sources.is_empty();
            for (i, s) in dash.sources.iter().enumerate() {
                let file = match &s.fetch {
                    Fetch::Exec(argv) if argv.iter().any(|a| a.ends_with("gallery/sim.py")) => {
                        root.join("gallery/data").join(format!("{}.json", argv[argv.len() - 1]))
                    }
                    Fetch::File(f) => root.join("recipes").join(f),
                    _ => {
                        simulated = false;
                        continue;
                    }
                };
                let text = std::fs::read_to_string(&file)
                    .unwrap_or_else(|e| panic!("{name}: {}: {e}", file.display()));
                let result = json!({"content": [{"type": "text", "text": text}]});
                results[i] = Some(result.clone());
                d.set_fetched(i, Fetched { at: crate::views::now(), result });
            }
            for (w, h) in SIZES {
                let mut term = Terminal::new(TestBackend::new(w, h)).expect("backend");
                term.draw(|f| d.draw(f)).expect("draw");
            }
            // A small pane fills: no blank rows waiting for the wheel, and
            // the header keeps its refresh button whole.
            let mut term = Terminal::new(TestBackend::new(40, 12)).expect("backend");
            term.draw(|f| d.draw(f)).expect("draw");
            let buf = term.backend().buffer();
            let rows: Vec<String> = (0..12)
                .map(|y| (0..40).map(|x| buf[(x, y)].symbol()).collect::<String>())
                .collect();
            let screen = rows.join("\n");
            assert!(
                rows[0].trim_end().ends_with("⟳ refresh"),
                "{name}:\n{screen}"
            );
            assert!(!screen.contains("wheel for more"), "{name}:\n{screen}");
            assert!(
                rows[1..11].iter().all(|r| !r.trim().is_empty()),
                "{name}:\n{screen}"
            );
            if simulated {
                for (p, ps) in dash.panels.iter().zip(&d.panels) {
                    assert!(ps.data.is_ok(), "{name}: panel {:?}: {:?}", p.title, ps.data.as_ref().err());
                    let Some(result) = p.source.and_then(|s| results[s].as_ref()) else { continue };
                    let empty = crate::dash::empty_paths(p, result);
                    assert!(empty.is_empty(), "{name}: panel {:?}: {empty:?}", p.title);
                }
            }
            n += 1;
        }
        assert!(n >= 25, "only {n} recipes");
    }

    #[test]
    fn every_kind_is_in_the_gallery() {
        let dash = Dashboard::parse(SPEC).expect("gallery spec");
        let shown: std::collections::BTreeSet<String> =
            dash.panels.iter().map(|p| format!("{:?}", p.kind)).collect();
        // Every variant of Kind, read from its source, so no count needs updating.
        let src = include_str!("spec.rs");
        let body = &src[src.find("pub enum Kind {").expect("enum Kind")..];
        let body = &body[..body.find("\n}").expect("end of enum Kind")];
        // Declared ahead of their lane's work; remove each as its panel lands.
        const PENDING: &[&str] = &[];
        let missing: Vec<&str> = body
            .lines()
            .filter_map(|l| l.trim().strip_suffix(','))
            .filter(|v| v.starts_with(|c: char| c.is_ascii_uppercase()))
            .filter(|v| v.chars().all(|c| c.is_ascii_alphanumeric()))
            .filter(|v| !shown.contains(*v) && !PENDING.contains(v))
            .collect();
        assert!(missing.is_empty(), "add these kinds to gallery/gallery.toml: {missing:?}");
        for (name, text) in DATA {
            serde_json::from_str::<serde_json::Value>(text)
                .unwrap_or_else(|e| panic!("gallery/data/{name}.json: {e}"));
        }
    }
}
