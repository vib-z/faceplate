//! `--json --follow`: a dashboard for an agent that waits on changes. One
//! JSON line with every panel, then one line each time panels change.
//! Nothing is drawn.

mod inbox;

use super::model::PanelData;
use super::ui::Dash;
use super::{Msg, apply, images, json_view, launch, start_refresh, save_cache, unconfirmed};
use anyhow::Result;
use serde_json::{Value, json};
use std::io::Write;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// What the agent last saw: each panel's data, error, source error and
/// picture status, and each source's error (a source with no panel can fail
/// too).
struct Seen {
    panels: Vec<(Option<Result<PanelData, String>>, Value, Value, Value)>,
    errors: Vec<Value>,
    inbox: Option<Vec<Value>>,
    coverage: Option<Value>,
}

/// Only the CLI owns stdout. Other writers keep their own stopping rule.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn stdout_connected() -> impl FnMut(usize) -> bool {
    use std::os::fd::{AsFd, AsRawFd};
    use std::os::unix::fs::FileTypeExt;

    let stdout = std::io::stdout();
    let pipe = stdout.as_fd().try_clone_to_owned()
        .and_then(|fd| std::fs::File::from(fd).metadata())
        .is_ok_and(|meta| meta.file_type().is_fifo());
    move |_| {
        if !pipe {
            return true;
        }
        // Darwin needs write interest to report a hangup. A full pipe can
        // lack POLLOUT while the reader is still connected.
        let mut fd = libc::pollfd { fd: stdout.as_raw_fd(), events: libc::POLLOUT, revents: 0 };
        // SAFETY: poll receives one live, writable pollfd and a zero timeout.
        let ready = unsafe { libc::poll(&mut fd, 1, 0) };
        ready <= 0 || fd.revents & (libc::POLLERR | libc::POLLHUP) == 0
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn stdout_connected() -> impl FnMut(usize) -> bool {
    |_| true
}

/// Follow `d`, writing lines to `out` while `more(change lines so far)`
/// holds. `cache` names the dashboard whose cache each fetch updates.
pub fn run(d: &mut Dash, cache: Option<&str>, out: &mut dyn Write, mut more: impl FnMut(usize) -> bool) -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    let (tx, rx) = channel::<Msg>();
    let stale = d.stale(crate::views::now());
    start_refresh(d, &rt, &tx, stale, &mut Default::default());
    while d.refreshing() {
        match rx.recv_timeout(Duration::from_secs(300)) {
            Ok(m) => apply(d, m),
            Err(_) => break,
        }
    }
    // The first snapshot is saved too, so a blocked cache is told now.
    if let Some(name) = cache {
        save_cache(name, d, false);
    }
    images::prefetch(d, false);
    let mut seen = None;
    let mut changes = 0;
    if let Some(l) = line(d, &mut seen) {
        if !emit(out, &l)? {
            return Ok(());
        }
    }
    while more(changes) {
        launch(d, &rt, &tx, &due(d), true);
        let mut fetched = match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(m) => {
                apply(d, m);
                true
            }
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        while let Ok(m) = rx.try_recv() {
            apply(d, m);
            fetched = true;
        }
        if let (true, Some(name)) = (fetched, cache) {
            save_cache(name, d, false);
        }
        // New data can name new pictures, and a picture that settles sends
        // no message: every tick loads what is new and looks again.
        images::prefetch(d, false);
        if let Some(l) = line(d, &mut seen) {
            if !emit(out, &l)? {
                return Ok(());
            }
            changes += 1;
        }
    }
    Ok(())
}

/// One line and a flush; false once the reader has gone.
fn emit(out: &mut dyn Write, v: &Value) -> Result<bool> {
    match writeln!(out, "{v}").and_then(|_| out.flush()) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// The first line has every panel; later ones only the panels whose data,
/// error or source error changed (a tab group's when a count of its tabs
/// did), or none when nothing did. A source's
/// error changing is news even with no panel to show it: that line has
/// every source and no panels. A caption that moves with the clock
/// ("blocked for 56m") is not a change.
fn line(d: &Dash, seen: &mut Option<Seen>) -> Option<Value> {
    let mut view = json_view(d);
    let panels = view["panels"].as_array().cloned().unwrap_or_default();
    let inbox = inbox::snapshot(d, &view);
    let now = Seen {
        panels: d.panels
            .iter()
            .zip(&panels)
            .zip(&d.dash.panels)
            .map(|((ps, p), spec)| {
                (
                    // Compare the projected inbox below. The rendered table repeats age in its cells.
                    (inbox.is_none() || p["id"] != "inbox").then(|| ps.data.clone()),
                    p["error"].clone(),
                    p["source_error"].clone(),
                    // A tab group's data is its tabs' counts, read from the
                    // panels it holds: that is what changes.
                    if spec.blocks.group.is_some() { p["data"].clone() } else { p["data"]["status"].clone() },
                )
            })
            .collect(),
        errors: view["sources"].as_array().into_iter().flatten().map(|s| s["error"].clone()).collect(),
        coverage: inbox.as_ref().and_then(|_| view["agents"].get("coverage")).cloned(),
        inbox,
    };
    let event = match seen.replace(now) {
        None => "full",
        Some(before) => {
            let after = seen.as_ref()?;
            let changed: Vec<Value> = (0..after.panels.len())
                .filter(|&i| {
                    before.panels.get(i) != after.panels.get(i)
                        || (panels[i]["id"] == "inbox" && before.inbox != after.inbox)
                })
                .map(|i| panels[i].clone())
                .collect();
            if changed.is_empty()
                && before.errors == after.errors
                && before.inbox == after.inbox
                && before.coverage == after.coverage
            {
                return None;
            }
            if let Some(rows) = &after.inbox {
                view["inbox_changes"] = inbox::changes(before.inbox.as_deref(), rows);
            }
            view["panels"] = Value::Array(changed);
            "change"
        }
    };
    view["event"] = json!(event);
    Some(view)
}

/// Sources to fetch again: live ones on their interval, the rest once they
/// go stale. A failed fetch waits its interval too, so nothing hammers.
fn due(d: &Dash) -> Vec<usize> {
    let (now, wall) = (Instant::now(), crate::views::now());
    let run: Vec<usize> = (0..d.sources.len())
        .filter(|&i| {
            let st = &d.sources[i];
            let every = d.dash.sources[i].every.unwrap_or(d.dash.stale_after_secs);
            let age = st
                .done_at
                .map(|t| now.saturating_duration_since(t).as_secs())
                .or_else(|| st.now.as_ref().map(|f| (wall - f.at).max(0) as u64));
            !st.refreshing && age.is_none_or(|a| a >= every)
        })
        .collect();
    let ask = unconfirmed(&d.dash, &run);
    run.into_iter().filter(|i| !ask.contains(i)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::spec::Dashboard;
    use crate::dash::ui::Fetched;
    use crate::theme::{Palette, Preset};

    const SPEC: &str = r#"
title = "t"
[[source]]
id = "a"
file = "a.json"
refresh_every = "1s"
[[source]]
id = "b"
file = "b.json"
[[panel]]
title = "A"
source = "a"
kind = "kpi"
value = "n"
[[panel]]
title = "B"
source = "b"
kind = "kpi"
value = "n"
"#;

    fn result(n: i64) -> Fetched {
        Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": format!("{{\"n\": {n}}}")}]}) }
    }

    fn titles(v: &Value) -> Vec<&str> {
        v["panels"].as_array().unwrap().iter().map(|p| p["title"].as_str().unwrap()).collect()
    }

    #[test]
    fn a_line_has_only_the_panels_whose_data_or_error_changed() {
        let mut d = Dash::new(Dashboard::parse(SPEC).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        d.set_fetched(0, result(1));
        d.set_fetched(1, result(2));
        let mut seen = None;
        let first = line(&d, &mut seen).unwrap();
        assert_eq!((first["event"].as_str(), titles(&first)), (Some("full"), vec!["A", "B"]));
        assert_eq!(first["sources"][0]["age"], "just now");
        d.set_fetched(0, result(5));
        let next = line(&d, &mut seen).unwrap();
        assert_eq!((next["event"].as_str(), titles(&next)), (Some("change"), vec!["A"]));
        assert_eq!(next["panels"][0]["data"]["value"], 5.0);
        d.set_fetched(1, result(2));
        assert!(line(&d, &mut seen).is_none(), "the same data again is not a change");
        d.set_failed(1, "boom".into());
        let failed = line(&d, &mut seen).unwrap();
        assert_eq!(titles(&failed), ["B"]);
        assert_eq!(failed["panels"][0]["error"], "refresh failed: boom");
    }

    /// Verify finding 3: a tab group's counts come from the panels it
    /// holds, so a change to one is a change to the group too. Codex's
    /// board: First and Second, a row each, then two rows of First.
    #[test]
    fn a_tab_groups_counts_change_with_the_panels_it_holds() {
        let spec = "title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[panel]]\ntitle = \"Group\"\nkind = \"tab_group\"\npanels = [\"first\", \"second\"]\n[[panel]]\nid = \"first\"\ntitle = \"First\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [\"first[].name\"]\n[[panel]]\nid = \"second\"\ntitle = \"Second\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [\"second[].name\"]\n";
        let mut d = Dash::new(Dashboard::parse(spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        let rows = |first: usize| {
            let v = json!({"first": (0..first).map(|k| json!({"name": format!("f{k}")})).collect::<Vec<_>>(), "second": [{"name": "s"}]});
            Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": v.to_string()}]}) }
        };
        d.set_fetched(0, rows(1));
        let mut seen = None;
        let first = line(&d, &mut seen).unwrap();
        assert_eq!(first["panels"][0]["summary"], "First 1 on show · Second 1");
        d.set_fetched(0, rows(2));
        let next = line(&d, &mut seen).unwrap();
        assert_eq!(titles(&next), ["Group", "First"]);
        assert_eq!(next["panels"][0]["data"]["tabs"][0]["count"], 2);
        assert!(line(&d, &mut seen).is_none());
    }

    #[test]
    fn a_source_error_is_a_change_even_when_the_panel_already_failed() {
        let gauge = SPEC.replacen("kind = \"kpi\"\nvalue = \"n\"", "kind = \"gauge\"\nvalue = \"n\"\nmax = 10", 1);
        let spec = format!("{gauge}[[source]]\nid = \"c\"\nfile = \"c.json\"\n");
        let mut d = Dash::new(Dashboard::parse(&spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        let null = Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": "{\"n\": null}"}]}) };
        d.set_fetched(0, null);
        d.set_fetched(1, result(2));
        d.set_fetched(2, result(3));
        let mut seen = None;
        let first = line(&d, &mut seen).unwrap();
        let own = first["panels"][0]["error"].clone();
        assert!(own.is_string(), "A cannot show a null: {first}");
        d.set_failed(0, "a.json is gone".into());
        let gone = line(&d, &mut seen).expect("the source's failure is news");
        assert_eq!(titles(&gone), ["A"]);
        assert_eq!(gone["panels"][0]["error"], own, "the panel's own error stays");
        assert_eq!(gone["panels"][0]["source_error"], "a.json is gone");
        d.set_failed(2, "c.json is gone".into());
        let lone = line(&d, &mut seen).expect("a source with no panel failed");
        assert_eq!(titles(&lone), Vec::<&str>::new());
        assert_eq!(lone["sources"][2]["error"], "c.json is gone");
        assert!(line(&d, &mut seen).is_none());
    }

    #[test]
    fn following_prints_a_line_when_a_file_changes() {
        let dir = std::env::temp_dir().join(format!("faceplate-follow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.json"), r#"{"n": 1}"#).unwrap();
        std::fs::write(dir.join("b.json"), r#"{"n": 2}"#).unwrap();
        std::fs::write(dir.join("t.toml"), SPEC).unwrap();
        let (_, spec) = crate::dash::load(dir.join("t.toml").to_str().unwrap()).unwrap();
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        d.print = true;
        let file = dir.join("a.json");
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1200));
            std::fs::write(file, r#"{"n": 7}"#).unwrap();
        });
        let start = Instant::now();
        let mut out = vec![];
        run(&mut d, None, &mut out, |changes| changes == 0 && start.elapsed() < Duration::from_secs(10)).unwrap();
        writer.join().unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0]["event"], "full");
        assert_eq!(lines[1]["event"], "change");
        assert_eq!(titles(&lines[1]), ["A"], "b is not live and did not change");
        assert_eq!(lines[1]["panels"][0]["data"]["value"], 7.0);
        assert_eq!(lines[1]["panels"][0]["summary"], "7 ▲ +6 (+600.0%) since last change", "a change line says what the panel says");
    }

    #[test]
    fn a_blocked_cache_is_told_with_the_first_line() {
        let dir = std::env::temp_dir().join(format!("faceplate-follow-cache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.json"), r#"{"n": 1}"#).unwrap();
        std::fs::write(dir.join("b.json"), r#"{"n": 2}"#).unwrap();
        std::fs::write(dir.join("t.toml"), SPEC).unwrap();
        let (_, spec) = crate::dash::load(dir.join("t.toml").to_str().unwrap()).unwrap();
        // A folder where the cache file goes: the save fails.
        let blocked = super::super::cache_file("follow-blocked", &spec);
        let _ = std::fs::remove_file(&blocked);
        std::fs::create_dir_all(&blocked).unwrap();
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        d.print = true;
        let mut out = vec![];
        // No second fetch: only the first line goes out.
        run(&mut d, Some("follow-blocked"), &mut out, |_| false).unwrap();
        std::fs::remove_dir_all(&blocked).ok();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(String::from_utf8(out).unwrap().lines().count(), 1);
        assert!(d.cache_told, "the warning went out with the first snapshot");
    }

    /// A 2x2 PNG.
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEklEQVR4nGP4z8DAAMIM/4EAAB/uBfsL2WiLAAAAAElFTkSuQmCC";

    /// A dashboard of one picture panel whose source names `pic.png` in a
    /// fresh folder; the picture is written there only when `with_png`.
    fn picture(name: &str, with_png: bool) -> (Dash, std::path::PathBuf) {
        use base64::Engine;
        let dir = std::env::temp_dir().join(format!("faceplate-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("data.json"), r#"{"src": "pic.png"}"#).unwrap();
        if with_png {
            std::fs::write(
                dir.join("pic.png"),
                base64::engine::general_purpose::STANDARD
                    .decode(PNG)
                    .unwrap(),
            )
            .unwrap();
        }
        let spec = "title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"data.json\"\n\
                    [[panel]]\ntitle = \"Pic\"\nsource = \"s\"\nkind = \"image\"\nvalue = \"src\"\n";
        let mut dash = Dashboard::parse(spec).unwrap();
        dash.dir = dir.clone();
        (
            Dash::new(dash, Palette::preset(Preset::Terminal), vec![]),
            dir,
        )
    }

    #[test]
    fn a_picture_that_settles_is_a_change() {
        use base64::Engine;
        let (mut d, dir) = picture("settles", false);
        let text = r#"{"src": "pic.png"}"#;
        d.set_fetched(
            0,
            Fetched {
                at: crate::views::now(),
                result: json!({"content": [{"type": "text", "text": text}]}),
            },
        );
        let mut seen = None;
        let first = line(&d, &mut seen).unwrap();
        assert_eq!(first["panels"][0]["data"]["status"], "loading");
        std::fs::write(
            dir.join("pic.png"),
            base64::engine::general_purpose::STANDARD
                .decode(PNG)
                .unwrap(),
        )
        .unwrap();
        super::super::images::prefetch(&d, false);
        super::super::images::settle(Duration::from_secs(5));
        let ready = line(&d, &mut seen).expect("loading to ready is news");
        assert_eq!(
            (ready["event"].as_str(), titles(&ready)),
            (Some("change"), vec!["Pic"])
        );
        assert_eq!(ready["panels"][0]["data"]["status"], "ready");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn follow_loads_the_pictures_its_data_names() {
        #[derive(Clone, Default)]
        struct Tape(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);
        impl Write for Tape {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.borrow_mut().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let (mut d, dir) = picture("loads", true);
        let tape = Tape::default();
        let said = |t: &Tape| String::from_utf8_lossy(&t.0.borrow()).into_owned();
        let start = Instant::now();
        let watch = tape.clone();
        run(&mut d, None, &mut tape.clone(), |_| {
            !said(&watch).contains(r#""status":"ready""#)
                && start.elapsed() < Duration::from_secs(10)
        })
        .unwrap();
        assert!(
            said(&tape).contains(r#""status":"ready""#),
            "{}",
            said(&tape)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
