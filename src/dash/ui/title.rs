//! The pane's title: what the board is and its headline state, as an
//! artifact is titled. "Plan usage · Claude week 35% · Codex week 77%".
//! Rex gets it as the program-status message; other terminals as the window
//! title (OSC 2). It is never drawn inside the board.

use std::io::Write;
use std::time::{Duration, Instant};

use super::Dash;
use crate::dash::model::PanelData;
use crate::dash::spec::Kind;

/// The most characters a title takes.
pub const MAX: usize = 60;
/// The longest part of a summary that goes in a headline.
const PART: usize = 24;
/// The title changes at most this often.
const EVERY: Duration = Duration::from_secs(2);

/// Kinds that say one number or a few: they lead the headline.
fn number_like(k: Kind) -> bool {
    matches!(
        k,
        Kind::Kpi | Kind::Odometer | Kind::StatCard | Kind::Quota | Kind::Gauge | Kind::Meter | Kind::TokenMeter
    )
}

/// The leading whole words of `s` that fit `max` characters; None when
/// not even the first does. A part that starts with a number keeps the
/// number and its change, not the words after them ("since last change").
fn words(s: &str, max: usize) -> Option<String> {
    let numeric = s.split_whitespace().next().is_some_and(|w| !w.chars().any(char::is_alphabetic));
    // A bar or sparkline is drawing, not words: it stays in the board.
    let drawn = |w: &str| w.chars().all(|c| matches!(c, '\u{2580}'..='\u{259F}' | '\u{2800}'..='\u{28FF}' | '━' | '─'));
    let mut out = String::new();
    for w in s.split_whitespace().filter(|w| !drawn(w)) {
        if numeric && w.chars().all(char::is_alphabetic) {
            break;
        }
        let next = if out.is_empty() { w.to_string() } else { format!("{out} {w}") };
        if next.chars().count() > max {
            break;
        }
        out = next;
    }
    (!out.is_empty()).then_some(out)
}

/// Trouble in a summary: ✕ (failed, down, overdue), or ▲ with a word that
/// asks for the owner (▲ is also a rise, as in "▲ +11.6%").
fn trouble(part: &str) -> bool {
    part.starts_with('✕')
        || part.starts_with('▲') && ["blocked", "waiting", "awaiting", "needs"].iter().any(|w| part.contains(w))
}

impl Dash {
    /// `<board title> · <headline>`, at most `MAX` characters, whole items
    /// only. Trouble first: failed sources, stale data, then the panels' own
    /// ▲ and ✕ items; then the panels' summaries, number-like kinds first.
    pub fn pane_title(&self) -> String {
        let title = super::charts::trunc(&self.dash.title, MAX);
        let mut items: Vec<String> = vec![];
        let failed = self.sources.iter().filter(|s| s.error.is_some()).count();
        if failed > 0 {
            items.push(format!("✕ {failed} failed"));
        }
        if (0..self.dash.panels.len()).any(|i| self.freshness(i).is_some_and(|f| f.short.contains("stale"))) {
            items.push("stale".into());
        }
        let mut order: Vec<usize> = (0..self.dash.panels.len()).collect();
        order.sort_by_key(|&i| !number_like(self.dash.panels[i].kind));
        let parts: Vec<(usize, Vec<String>)> = order
            .into_iter()
            .filter(|&i| matches!(self.panels[i].data, Ok(ref d) if !matches!(d, PanelData::Text(_))))
            .map(|i| (i, self.panel_summary(i).split(" · ").map(str::to_string).collect()))
            .collect();
        for (_, ps) in &parts {
            items.extend(ps.iter().filter(|p| trouble(p)).map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")));
        }
        // Number-like panels say the headline; the others only when none can.
        let numbers = parts.iter().any(|(i, _)| number_like(self.dash.panels[*i].kind));
        for (i, ps) in &parts {
            let short = ps.iter().filter(|p| !trouble(p)).all(|p| p.chars().count() <= PART);
            if numbers != number_like(self.dash.panels[*i].kind) || !(short || numbers) {
                continue;
            }
            let said = ps.iter().filter(|p| !trouble(p)).filter_map(|p| words(p, PART));
            // A range's name ("30d") says which window, not what is in it.
            let window = |p: &str| {
                p.strip_suffix(['s', 'm', 'h', 'd', 'w', 'y'])
                    .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            };
            for p in said.filter(|p| p.chars().any(|c| c.is_ascii_digit()) && !window(p)) {
                // A lone number needs its panel's name: "Working 4".
                let p = if !p.starts_with(|c: char| c.is_ascii_digit() || "+-−$€£¥▲▼".contains(c)) {
                    p.clone()
                } else {
                    format!("{} {p}", self.dash.panels[*i].title.replace(" · ", " "))
                };
                items.push(p);
            }
        }
        let mut out = title;
        let mut seen = std::collections::HashSet::new();
        for item in items {
            // A marked item says its mark and word once: "▲ blocked 29%"
            // then "▲ blocked" keeps the first, the more specific.
            let key = match item.chars().next() {
                Some(m @ ('▲' | '✕')) => {
                    let word = item.split_whitespace().find(|w| w.chars().all(char::is_alphabetic));
                    format!("{m} {}", word.unwrap_or(&item))
                }
                _ => item.clone(),
            };
            if !seen.insert(key) {
                continue;
            }
            if out.chars().count() + 3 + item.chars().count() <= MAX {
                out = format!("{out} · {item}");
            }
        }
        out
    }
}

/// Sends the pane's title and state when they change, the title at most
/// every two seconds.
#[derive(Default)]
pub struct Title {
    state: String,
    sent: String,
    at: Option<Instant>,
    pushed: bool,
}

impl Title {
    /// The title to send now, if any: it changed, and two seconds passed.
    pub fn next(&mut self, d: &Dash, now: Instant) -> Option<String> {
        if d.print || !d.interactive {
            return None;
        }
        let t = d.pane_title();
        if t == self.sent || self.at.is_some_and(|a| now.duration_since(a) < EVERY) {
            return None;
        }
        self.sent = t.clone();
        self.at = Some(now);
        Some(t)
    }

    /// Tell the terminal: Rex as its status message (with `state`), any other
    /// as the window title, the old one saved first.
    pub fn report(&mut self, d: &Dash, state: &str) {
        let title = self.next(d, Instant::now());
        if title.is_none() && state == self.state {
            return;
        }
        self.state = state.to_string();
        if std::env::var_os("REX_BLOCK").is_some() {
            crate::rex::report(state, None, Some(&self.sent));
        } else if let Some(t) = title {
            let mut out = std::io::stdout();
            if !self.pushed {
                // Save the old title (xterm's stack), restored on exit.
                let _ = out.write_all(b"\x1b[22;2t");
                self.pushed = true;
            }
            let clean: String = t.chars().filter(|c| !c.is_control()).collect();
            let _ = write!(out, "\x1b]2;{clean}\x07");
            let _ = out.flush();
        }
    }

    /// Give the terminal its old title back.
    pub fn restore(&self) {
        if self.pushed {
            let mut out = std::io::stdout();
            let _ = out.write_all(b"\x1b[23;2t");
            let _ = out.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::motion::Clock;
    use super::super::motion::tests::NOW;
    use super::super::{Fetched, blocks::tests::fed};
    use super::*;
    use serde_json::json;

    fn board(spec: &str, data: serde_json::Value) -> Dash {
        let d = fed(spec, data, 100);
        d.clock.set(Clock { pinned: Some(100), now: Some(NOW), ..Default::default() });
        d
    }

    #[test]
    fn a_quota_board_says_each_limit() {
        let d = board(
            r#"[[panel]]
title = "Plan usage"
source = "s"
kind = "quota"
items = "limits""#,
            json!({"limits": [
                {"name": "Claude week", "used": 35, "limit": 100},
                {"name": "Codex week", "used": 77, "limit": 100},
            ]}),
        );
        assert_eq!(d.pane_title(), format!("{} · Claude week 35% · Codex week 77%", d.dash.title));
    }

    #[test]
    fn a_kpi_board_names_its_numbers_and_never_cuts_one() {
        let d = board(
            r#"[[panel]]
title = "Working"
source = "s"
kind = "kpi"
value = "working"
[[panel]]
title = "Waiting for you"
source = "s"
kind = "kpi"
value = "waiting"
[[panel]]
title = "Tokens spent this week"
source = "s"
kind = "kpi"
value = "tokens"
[[panel]]
title = "Spend this week"
source = "s"
kind = "kpi"
value = "spend""#,
            json!({"working": 4, "waiting": 3, "tokens": 123456, "spend": 12}),
        );
        let t = d.pane_title();
        assert!(t.starts_with(&format!("{} · Working 4 · Waiting for you 3", d.dash.title)), "{t}");
        assert!(t.chars().count() <= MAX, "{t}");
        // Each item after the board's title is whole: a panel name and its number.
        for item in t.split(" · ").skip(1) {
            assert!(item.ends_with(|c: char| c.is_ascii_digit()), "{item:?} in {t}");
        }
    }

    #[test]
    fn trouble_comes_first() {
        let mut d = board(
            r#"[[panel]]
title = "Working"
source = "s"
kind = "kpi"
value = "working""#,
            json!({"working": 4}),
        );
        d.set_failed(0, "boom".into());
        assert!(d.pane_title().contains(" · ✕ 1 failed"), "{}", d.pane_title());
        let at = d.sources[0].now.as_ref().unwrap().at - 10 * 86_400;
        let result = d.sources[0].now.as_ref().unwrap().result.clone();
        d.set_fetched(0, Fetched { at, result });
        let t = d.pane_title();
        assert!(t.split(" · ").nth(1) == Some("stale"), "{t}");
    }

    #[test]
    fn a_recipe_reads_like_an_artifact_title() {
        let d = super::super::motion::tests::load("recipes/agent-fleet.toml", 100, &[]);
        let t = d.pane_title();
        // Its frozen sim data is old, so it is stale, then its agents' trouble.
        assert_eq!(t, "Agent fleet · stale · ▲ 2 blocked · ▲ 2 waiting on you");
        assert!(t.chars().count() <= MAX, "{t}");
    }

    #[test]
    fn the_title_goes_out_on_change_at_most_every_two_seconds() {
        let mut d = board(
            r#"[[panel]]
title = "Working"
source = "s"
kind = "kpi"
value = "n""#,
            json!({"n": 4}),
        );
        d.interactive = true;
        let mut title = Title::default();
        let t0 = Instant::now();
        assert!(title.next(&d, t0).is_some());
        assert_eq!(title.next(&d, t0 + EVERY * 3), None, "unchanged");
        let result = json!({"content": [{"type": "text", "text": "{\"n\": 5}"}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
        assert_eq!(title.next(&d, t0 + Duration::from_millis(500)), None, "too soon");
        assert_eq!(title.next(&d, t0 + EVERY).as_deref(), Some("t · Working 5 ▲ +1 (+25.0%)"));
    }

    #[test]
    fn print_json_and_follow_set_no_title() {
        let mut d = super::super::motion::tests::load("recipes/agent-fleet.toml", 100, &[]);
        d.print = true;
        assert_eq!(Title::default().next(&d, Instant::now()), None);
        let printed = crate::dash::print(&d, 100);
        let json = crate::dash::json_view(&d).to_string();
        for out in [&printed, &json] {
            assert!(!out.contains("\x1b]"), "an OSC in the output");
        }
        // Follow and --json run without a terminal: no person, no title.
        d.print = false;
        d.interactive = false;
        assert_eq!(Title::default().next(&d, Instant::now()), None);
    }

    #[test]
    fn the_gallery_says_blocked_once() {
        let d = crate::dash::ui::motion::tests::load("gallery/gallery.toml", 100, &[]);
        let t = d.pane_title();
        // Was "… · ▲ blocked 29% · ▲ blocked". (The fixture's clock makes
        // its data stale, so "stale" comes first here.)
        assert!(t.starts_with("Gallery · every panel kind · ") && t.ends_with(" · ▲ blocked 29%"), "{t}");
        assert_eq!(t.matches("blocked").count(), 1, "{t}");
        assert!(t.chars().count() <= MAX, "{t}");
    }
}
