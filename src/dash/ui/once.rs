//! Never say the same thing twice: a board of one panel draws it without a
//! box, a panel title that repeats the board's is not drawn, the age shows
//! once, and nothing is drawn selected until the owner picks it.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer, style::Modifier};
use serde_json::{Value, json};

use super::{Dash, Fetched};
use crate::dash::spec::Dashboard;
use crate::theme::{Palette, Preset};

const USAGE: &str = r#"title = "Plan usage"
[[source]]
id = "use"
file = "use.json"

[[panel]]
title = "Plan usage"
source = "use"
kind = "quota"
items = "limits"
size = "full"
"#;

fn limits() -> Value {
    json!({"limits": [
        {"name": "Claude week", "used": 39.0, "limit": 100, "unit": "%", "resets": "2026-12-12T14:00:00+00:00"},
        {"name": "Codex week", "used": 87.0, "limit": 100, "unit": "%", "resets": "2026-12-12T17:00:59+00:00"},
    ]})
}

fn board(spec: &str, data: Value) -> Dash {
    let mut d = Dash::new(Dashboard::parse(spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
    let result = json!({"content": [{"type": "text", "text": data.to_string()}]});
    for s in 0..d.sources.len() {
        d.set_fetched(s, Fetched { at: crate::views::now(), result: result.clone() });
    }
    d.panels.iter_mut().for_each(|p| p.changed = None);
    d.hold_still();
    d
}

fn draw(d: &Dash, w: u16, h: u16) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| d.draw(f)).unwrap();
    t.backend().buffer().clone()
}

fn text(b: &Buffer) -> String {
    crate::dash::print_buffer(b)
}

/// A cell under the header and over the footer is drawn reversed.
fn inverse_row(b: &Buffer) -> bool {
    let h = b.area.height;
    (1..h.saturating_sub(1)).any(|y| (0..b.area.width).any(|x| b[(x, y)].modifier.contains(Modifier::REVERSED)))
}

#[test]
fn a_one_panel_board_says_each_thing_once() {
    for focused in [false, true] {
        let mut d = board(USAGE, limits());
        d.pane_focus(focused);
        let b = draw(&d, 60, 8);
        let s = text(&b);
        assert!(!s.contains(['╭', '╮', '╰', '╯', '│']), "no box:\n{s}");
        assert_eq!(s.matches("Plan usage").count(), 1, "the title once:\n{s}");
        assert_eq!(s.matches("just now").count(), 1, "the age once:\n{s}");
        assert!(s.contains("Claude week") && s.contains("Codex week"), "{s}");
        assert!(!inverse_row(&b), "no row selected at rest:\n{s}");
        assert!(!s.contains("Claude week ·"), "no caption repeating a row:\n{s}");
    }
}

#[test]
fn a_different_title_is_a_dim_line_on_a_one_panel_board() {
    let d = board(&USAGE.replacen("title = \"Plan usage\"\nsource", "title = \"Weekly limits\"\nsource", 1), limits());
    let b = draw(&d, 60, 8);
    let s = text(&b);
    let (y, line) = s.lines().enumerate().find(|(_, l)| l.contains("Weekly limits")).expect(&s);
    let x = line.find("Weekly").unwrap() as u16;
    assert!(b[(x, y as u16)].modifier.contains(Modifier::DIM), "{s}");
    assert!(!s.contains('╭'), "{s}");
}

#[test]
fn a_board_of_two_keeps_its_boxes_and_drops_a_title_that_repeats_its_own() {
    let spec = format!("{USAGE}\n[[panel]]\ntitle = \"Limits, by plan\"\nsource = \"use\"\nkind = \"bar\"\nlabel = \"limits[].name\"\nvalue = \"limits[].used\"\n");
    let d = board(&spec, limits());
    let s = text(&draw(&d, 100, 16));
    assert!(s.contains('╭') && s.contains("╭ Limits, by plan "), "boxes:\n{s}");
    assert_eq!(s.matches("Plan usage").count(), 1, "the panel named like the board is not named again:\n{s}");
    assert!(crate::dash::ui::same_words("Plan usage", "plan-usage!"));
    assert!(!crate::dash::ui::same_words("Plan usage", "Plan usage today"));
}

#[test]
fn a_selection_shows_after_a_key_and_fades_after_thirty_seconds() {
    let mut d = board(USAGE, limits());
    let at = |d: &Dash, frame: u64| {
        let mut c = d.clock.get();
        c.pinned = Some(frame);
        d.clock.set(c);
    };
    at(&d, 100);
    assert!(!inverse_row(&draw(&d, 60, 8)));
    d.key(KeyEvent::from(KeyCode::Down));
    let b = draw(&d, 60, 8);
    assert!(inverse_row(&b), "{}", text(&b));
    assert!(text(&b).contains("Codex week ·"), "the caption names it:\n{}", text(&b));
    at(&d, 100 + 299);
    assert!(inverse_row(&draw(&d, 60, 8)));
    at(&d, 100 + 300);
    let b = draw(&d, 60, 8);
    assert!(!inverse_row(&b) && !text(&b).contains("Codex week ·"), "{}", text(&b));
    // The index is kept: the next key carries on from it.
    assert_eq!(d.panels[0].selected, 1);
}

#[test]
fn a_panel_that_failed_says_so_once() {
    let spec = format!("{USAGE}\n[[panel]]\ntitle = \"Limits, by plan\"\nsource = \"use\"\nkind = \"bar\"\nlabel = \"limits[].name\"\nvalue = \"limits[].used\"\n");
    let mut d = Dash::new(Dashboard::parse(&spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
    d.set_failed(0, "timed out".into());
    let s = text(&draw(&d, 100, 16));
    let row = s.lines().find(|l| l.contains("╭ Limits, by plan")).expect(&s);
    assert!(!row.contains("failed"), "the corner leaves it to the body: {row}");
    assert!(s.contains("✕ refresh failed") && s.contains("timed out"), "{s}");
}

#[test]
fn a_minimal_one_panel_board_at_rest_is_its_content_alone() {
    let mut d = board(USAGE, limits());
    d.dash.chrome = crate::dash::spec::Chrome::Minimal;
    let s = text(&draw(&d, 60, 8));
    assert!(!s.contains(['╭', '│', '·']), "no box, no corner dot:\n{s}");
    assert!(s.matches("Plan usage").count() <= 1 && s.matches("just now").count() <= 1, "{s}");
    assert!(s.contains("Claude week") && !inverse_row(&draw(&d, 60, 8)), "{s}");
}
