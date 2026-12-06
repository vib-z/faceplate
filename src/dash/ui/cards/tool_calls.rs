//! Tool calls: the calls kind when its calls carry an input, after AI
//! Elements' Tool and the AI SDK's tool parts. Each call is a small card:
//! its state as glyph and word, the tool's name and how long it took, its
//! input folded on one line, and the first line of its output or error.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::super::Dash;
use super::cells as width;
use crate::dash::collab::{self, Call, Collab, State};
use crate::dash::model::PanelData;
use crate::motion as m;

use crate::dash::cards::tool_word as word;

/// A call's identity across fetches: the AI SDK's id, else name and time.
fn key(c: &Call, k: usize) -> String {
    match c.row.get("toolCallId").or_else(|| c.row.get("id")) {
        Some(id) => id.to_string(),
        None => format!("{}@{}", c.call, c.at.map_or(k as i64, |a| a)),
    }
}

fn took(s: f64) -> String {
    if s < 10.0 { format!("{s:.1}s") } else { collab::dur_precise(s.round() as i64) }
}

impl Dash {
    /// The calls before the last change, by key.
    fn calls_before(&self, i: usize) -> std::collections::HashMap<String, State> {
        match &self.panels[i].before {
            Some(PanelData::Collab(Collab::Calls(x))) => x.iter().enumerate().map(|(k, c)| (key(c, k), c.state)).collect(),
            _ => Default::default(),
        }
    }

    /// How long a call has run: its own duration, or live from its start
    /// while it works, in whole seconds as the clock counts them.
    fn call_time(&self, c: &Call) -> Option<String> {
        let now = self.clock.get().now.unwrap_or_else(crate::views::now);
        match (c.state, c.at) {
            (State::Working, Some(at)) if c.secs.is_none() => Some(collab::dur_precise((now - at).max(0))),
            _ => c.secs.map(took),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::dash::ui) fn draw_tool_calls(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        x: &[Call],
        vis: &[usize],
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let tick = self.tick();
        let n = |s: State| x.iter().filter(|c| c.state == s).count();
        // The title: the count, failures, and what waits on the owner,
        // breathing: the panel's one loop.
        let mut note = self.filter_note(i, vis.len(), x.len());
        if note.is_empty() {
            note.push(Span::styled(collab::count(x.len(), "call", "calls"), self.st(pal.muted)));
            if n(State::Error) > 0 {
                note.push(Span::styled(format!(" · ✕ {} failed", n(State::Error)), self.st(pal.bad)));
            }
            if n(State::Blocked) > 0 {
                note.push(Span::styled(format!(" · {} {} awaiting", self.breathe(), n(State::Blocked)), self.st(pal.warn)));
            }
        }
        self.note_first(f, i, r, vec![note]);
        if vis.is_empty() {
            return self.quiet(f, r, if x.is_empty() { "no calls yet" } else { "nothing matches" });
        }
        let w = r.width as usize;
        let before = self.calls_before(i);
        let since = self.since(i, tick);
        // A call that just finished: its check draws and its output types in.
        let fresh = |c: &Call, k: usize| {
            self.panels[i].before.is_some() && before.get(&key(c, k)) != Some(&c.state) && since.is_some_and(|s| s < 5)
        };
        // The word column holds a working call's dots too, so names align.
        let dots = |c: &Call| if c.state == State::Working && !tick.still { 4 } else { 0 };
        let word_w = vis.iter().map(|&j| width(&word(&x[j])) + dots(&x[j])).max().unwrap_or(0);
        let actions: Vec<String> =
            self.dash.actions.iter().filter(|a| a.panel == Some(i)).map(|a| format!("{} {}", a.key, a.label)).collect();
        let mut rows: Vec<(Line<'static>, Option<usize>)> = vec![];
        // Entrance: collab_rows cascades the calls in view, in their places,
        // so a view that opens on the newest calls does not scroll.
        for &j in vis {
            let c = &x[j];
            let lines = 2 + usize::from(matches!(c.state, State::Done | State::Error) && !c.output.is_empty());
            let (g, col) = self.collab_glyph(c.state);
            let g = match c.state {
                State::Done if fresh(c, j) => m::check(since.unwrap_or(9)).to_string(),
                _ => g,
            };
            let wd = word(c);
            let mut head = vec![Span::styled(format!("{g} "), self.st(col)), Span::styled(wd.clone(), self.st(col))];
            let mut used = width(&g) + 1 + width(&wd);
            if c.state == State::Working && !tick.still {
                let dots = self.thinking(col);
                used += dots.width() + 1;
                head.push(Span::raw(" "));
                head.push(dots);
            }
            let pad = (word_w + 2).saturating_sub(used - width(&g) - 1).max(2);
            let right = match c.state {
                State::Blocked if !actions.is_empty() => actions.join(" · "),
                _ => self.call_time(c).unwrap_or_default(),
            };
            let room = w.saturating_sub(used + pad + if right.is_empty() { 0 } else { width(&right) + 2 });
            let name = super::super::charts::trunc(&c.call, room);
            head.push(Span::raw(" ".repeat(pad)));
            head.push(Span::styled(name.clone(), Style::default().fg(pal.text).add_modifier(Modifier::BOLD)));
            if !right.is_empty() && room >= 4 {
                let gap = w.saturating_sub(used + pad + width(&name) + width(&right));
                head.push(Span::styled(format!("{}{right}", " ".repeat(gap)), self.st(if c.state == State::Blocked { pal.warn } else { pal.muted })));
            }
            rows.push((Line::from(head), Some(j)));
            let input = c.input.as_ref().map(crate::dash::cards::fold).unwrap_or_default();
            rows.push((Line::from(Span::styled(super::super::charts::trunc(&format!("  {input}"), w), self.st(pal.muted))), Some(j)));
            if lines == 3 {
                // The first line of the output, or the error; it types in
                // when the call has just finished.
                let first = c.output.iter().find(|l| !l.trim().is_empty()).cloned().unwrap_or_default();
                let mut text = super::super::charts::trunc(&format!("  └ {first}"), w);
                if fresh(c, j) && let Some(s) = since {
                    let n = width(&text);
                    let keep = 4 + (n.saturating_sub(4) * (s as usize + 1)).div_ceil(5);
                    text = text.chars().take(keep.min(n)).collect();
                }
                let st = if c.state == State::Error { self.st(pal.bad) } else { self.st(pal.text) };
                rows.push((Line::from(Span::styled(text, st)), Some(j)));
            }
        }
        self.collab_rows(f, i, r, rows, hovered, true);
    }

    /// One line: `✓ 12 · ◐ 1 search_web · ▲ 1 awaiting · ✕ 1 error`.
    pub(in crate::dash::ui) fn tool_calls_line(&self, x: &[Call], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let n = |s: State| x.iter().filter(|c| c.state == s).count();
        let working = x.iter().rev().find(|c| c.state == State::Working);
        let mut parts: Vec<(String, ratatui::style::Color)> = vec![];
        if n(State::Done) > 0 {
            parts.push((format!("✓ {}", n(State::Done)), pal.good));
        }
        if let Some(c) = working {
            parts.push((format!("◐ {} {}", n(State::Working), c.call), pal.accent));
        }
        if n(State::Blocked) > 0 {
            parts.push((format!("▲ {} awaiting", n(State::Blocked)), pal.warn));
        }
        if n(State::Error) > 0 {
            parts.push((format!("✕ {} error", n(State::Error)), pal.bad));
        }
        if n(State::Idle) > 0 {
            parts.push((format!("○ {} denied", n(State::Idle)), pal.idle));
        }
        if parts.is_empty() {
            return vec![Span::styled(super::super::compact::cut_words("no calls yet", w), self.st(pal.muted))];
        }
        // Whole parts only; what waits on the owner and errors outrank
        // the done count when room is short.
        let total = |ps: &[(String, ratatui::style::Color)]| ps.iter().map(|p| width(&p.0)).sum::<usize>() + 3 * ps.len().saturating_sub(1);
        while total(&parts) > w && parts.len() > 1 {
            let drop = parts.iter().position(|p| p.0.starts_with('✓') || p.0.starts_with('○')).unwrap_or(parts.len() - 1);
            parts.remove(drop);
        }
        let mut out = vec![];
        for (k, (t, c)) in parts.into_iter().enumerate() {
            if k > 0 {
                out.push(Span::styled(" · ", self.st(pal.muted)));
            }
            out.push(Span::styled(super::super::compact::cut_words(&t, w), self.st(c)));
        }
        out
    }

    /// A call that turns to an error or to awaiting approval toasts once.
    pub(in crate::dash::ui) fn tool_call_toasts(&mut self, i: usize) {
        let Ok(PanelData::Collab(Collab::Calls(x))) = &self.panels[i].data else { return };
        if self.panels[i].before.is_none() || !x.iter().any(|c| c.input.is_some()) {
            return;
        }
        let before = self.calls_before(i);
        let news: Vec<(State, String)> = x
            .iter()
            .enumerate()
            .filter(|(k, c)| matches!(c.state, State::Error | State::Blocked) && before.get(&key(c, *k)) != Some(&c.state))
            .map(|(_, c)| (c.state, format!("{} {}", c.call, word(c))))
            .collect();
        let title = self.dash.panels[i].title.clone();
        for (st, text) in news.into_iter().take(3) {
            let st = if st == State::Error { super::super::motion::State::Error } else { super::super::motion::State::Blocked };
            self.toast(st, format!("{title}: {text}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, board, feed, fed, panel};
    use crate::dash::collab::{Collab, State};
    use crate::dash::model::PanelData;
    use serde_json::{Value, json};

    /// The call named on each row of a screen: `search_web`, `send_email`.
    fn names(screen: &str) -> Vec<Option<String>> {
        screen
            .lines()
            .map(|l| l.split(|c: char| !(c.is_ascii_lowercase() || c == '_')).find(|w| w.contains('_') && w.len() > 3).map(str::to_string))
            .collect()
    }

    /// At 40x12 the view opens on the newest calls: they arrive where they
    /// rest, and the list never scrolls on the way.
    #[test]
    fn tool_calls_arrive_in_place_when_the_view_opens_on_the_tail() {
        use crate::dash::ui::motion::Clock;
        use crate::dash::ui::motion::tests::{load, screen};
        let title = "tool_calls · an assistant's tools";
        let rest = {
            let d = load("gallery/gallery.toml", 100, &[title]);
            d.hold_still();
            names(&screen(&d, 40, 12))
        };
        assert!(rest.iter().flatten().count() >= 2, "{rest:?}");
        let frames: Vec<Vec<Option<String>>> = (100..112)
            .map(|f| {
                let mut d = load("gallery/gallery.toml", 100, &[title]);
                d.enter();
                d.clock.set(Clock { pinned: Some(f), ..d.clock.get() });
                names(&screen(&d, 40, 12))
            })
            .collect();
        for (k, fr) in frames.iter().enumerate() {
            for (y, n) in fr.iter().enumerate() {
                assert!(n.is_none() || *n == rest[y], "frame {k}, row {y}: {n:?} rests at {:?}", rest[y]);
            }
        }
        assert!(frames[0].iter().flatten().count() < rest.iter().flatten().count(), "the first frame draws in");
        assert_eq!(frames[11], rest);
    }

    const SPEC: &str = r#"[[panel]]
title = "Tools"
id = "tools"
source = "s"
kind = "calls"
items = "parts"
fields = { input = "input", at = "started" }

[[action]]
key = "y"
label = "approve"
panel = "tools"
exec = ["true"]
"#;

    fn parts(last: &str) -> Value {
        json!({"parts": [
            {"toolCallId": "a", "toolName": "search_web", "state": "output-available", "input": {"query": "shadcn charts", "limit": 5}, "output": "5 results\nmore", "duration": 1.4},
            {"toolCallId": "b", "toolName": "run_sql", "state": "output-error", "input": {"query": "select 1"}, "errorText": "relation \"usage\" does not exist", "duration": 0.3},
            {"toolCallId": "c", "toolName": "send_email", "state": last, "input": {"to": "team@example.com"}, "started": "2026-12-05T19:45:25Z", "output": if last == "output-available" { json!("Sent to 3 people") } else { Value::Null }},
        ]})
    }

    #[test]
    fn tool_calls_read_the_ai_sdk_states_and_fold_their_input() {
        let d = fed(SPEC, parts("approval-requested"), 100);
        let Ok(PanelData::Collab(Collab::Calls(x))) = &d.panels[0].data else { panic!() };
        let states: Vec<State> = x.iter().map(|c| c.state).collect();
        assert_eq!(states, [State::Done, State::Error, State::Blocked]);
        assert_eq!(x[1].output, ["relation \"usage\" does not exist"], "errorText is the output");
        assert_eq!(crate::dash::cards::fold(x[0].input.as_ref().unwrap()), "query: \"shadcn charts\" · limit: 5");
        let p = &d.dash.panels[0];
        assert_eq!(crate::dash::cards::variant(p), Some("tool_calls"));
        let data = d.panels[0].data.as_ref().unwrap();
        assert_eq!(data.caption(2, &p.fmt).unwrap(), "send_email · awaiting approval · to: \"team@example.com\"");
        assert!(data.json(&p.fmt).to_string().contains(r#""input":{"query":"shadcn charts","limit":5}"#));
        for (w, s) in [("input-streaming", State::Working), ("approval-responded", State::Working), ("output-denied", State::Idle)] {
            let d = fed(SPEC, parts(w), 100);
            let Ok(PanelData::Collab(Collab::Calls(x))) = &d.panels[0].data else { panic!() };
            assert_eq!(x[2].state, s, "{w}");
        }
    }

    #[test]
    fn the_selected_call_stays_put_when_a_call_is_inserted_above_or_finishes() {
        let mut d = fed(SPEC, parts("approval-requested"), 100);
        let id = |d: &crate::dash::ui::Dash| d.panels[0].data.as_ref().ok().and_then(|x| x.row(d.panels[0].selected)).map(|r| r["toolCallId"].clone());
        // Up from the newest call: the owner looks at b, and following pauses.
        d.key(crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Up));
        assert_eq!(id(&d), Some(json!("b")));
        let mut more = parts("approval-requested");
        more["parts"].as_array_mut().unwrap().insert(0, json!({"toolCallId": "z", "toolName": "fetch", "state": "input-streaming", "input": {}}));
        feed(&mut d, more);
        assert_eq!(id(&d), Some(json!("b")), "still b, now below the new call");
        // Its neighbours change (c is approved and done): still b.
        let mut done = parts("output-available");
        done["parts"].as_array_mut().unwrap().insert(0, json!({"toolCallId": "z", "toolName": "fetch", "state": "input-streaming", "input": {}}));
        feed(&mut d, done);
        assert_eq!(id(&d), Some(json!("b")));
    }

    #[test]
    fn tool_calls_draw_a_card_per_call_at_every_size() {
        let d = fed(SPEC, parts("approval-requested"), 100);
        d.hold_still();
        let s = panel(&d, 70, 12);
        for want in [
            "✓ done               search_web",
            "  query: \"shadcn charts\" · limit: 5",
            "  └ 5 results",
            "✕ error              run_sql",
            "  └ relation \"usage\" does not exist",
            "▲ awaiting approval  send_email",
            "y approve",
            "3 calls · ✕ 1 failed · ▓ 1 awaiting",
        ] {
            assert!(s.contains(want), "{want:?}\n{s}");
        }
        assert!(s.contains("1.4s") && !s.contains("more"), "the first output line only:\n{s}");
        assert_eq!(d.compact_line(0, 80).to_string(), "✓ 1 · ▲ 1 awaiting · ✕ 1 error");
        assert_eq!(d.compact_line(0, 20).to_string(), "▲ 1 awaiting");
        for (w, h) in [(30, 6), (60, 20), (160, 40), (40, 12), (20, 3), (60, 3)] {
            panel(&d, w, h);
            board(&d, w, h);
        }
        // A working call: thinking dots while moving, its live time.
        let d = fed(SPEC, parts("input-available"), 100);
        at(&d, 120);
        let s = panel(&d, 70, 12);
        assert!(s.contains("◐ working ") && s.contains("send_email") && s.contains("1m 15s"), "live time:\n{s}");
        assert_eq!(s.find("search_web").map(|b| s[..b].lines().last().unwrap().chars().count()), s.find("send_email").map(|b| s[..b].lines().last().unwrap().chars().count()), "names align:\n{s}");
        assert!(s.lines().any(|l| l.contains("working") && (l.contains('●') || l.contains('•'))), "dots:\n{s}");
        d.hold_still();
        assert!(!panel(&d, 70, 12).contains('●'), "reduced motion rests on ◐");
    }

    #[test]
    fn a_finished_call_draws_its_check_types_its_output_and_approval_toasts() {
        let mut d = fed(SPEC, parts("input-available"), 100);
        // Entrance: cards arrive top down.
        let first = panel(&d, 70, 12);
        let rows: String = first.lines().filter(|l| l.starts_with('│')).collect();
        assert!(rows.contains("search_web") && !rows.contains("send_email"), "{first}");
        at(&d, 200);
        feed(&mut d, parts("approval-requested"));
        assert!(d.toasts.iter().any(|t| t.text == "Tools: send_email awaiting approval"), "toasts once");
        let n = d.toasts.len();
        at(&d, 300);
        feed(&mut d, parts("output-available"));
        assert_eq!(d.toasts.len(), n, "done does not toast");
        let glyph = |d: &crate::dash::ui::Dash| {
            let s = panel(d, 70, 12);
            let l = s.lines().find(|l| l.contains("send_email")).unwrap().to_string();
            l.chars().nth(1).unwrap()
        };
        let drawn: Vec<char> = (300..306).map(|f| { at(&d, f); glyph(&d) }).collect();
        assert_eq!(drawn, ['⠄', '⢄', '⢤', '⢼', '✓', '✓']);
        at(&d, 300);
        let typing = panel(&d, 70, 12);
        assert!(typing.contains("└ Sen") && !typing.contains("Sent to 3"), "{typing}");
        at(&d, 304);
        assert!(panel(&d, 70, 12).contains("└ Sent to 3 people"));
    }
}
