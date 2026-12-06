//! `faceplate rex-status`: every pane of this Rex session with what its program
//! reports (OSC 7501 state and message), its title and its foreground
//! program. The agent board reads it as a source; agents read it directly.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The most one `rex` call may print.
const MAX_OUT: u64 = 1 << 20;

/// Reader threads of `rex` pipes still running; a test counts them.
static READERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// One `rex` call, stopped at `until`: a `rex` that never answers, or prints
/// more than `MAX_OUT` on either pipe, is killed and gives an error, never a hang. It runs
/// in its own process group, and a stop kills the whole group, so anything
/// it started dies with it, its pipes close and their reader threads end.
// ponytail: a descendant that leaves the group (setsid) keeps its pipe's
// reader alive until it exits; real `rex` starts none.
fn rex(prog: &str, args: &[&str], until: Instant) -> Result<Value> {
    use std::os::unix::process::CommandExt;
    use std::sync::atomic::Ordering;
    let what = || format!("{prog} {}", args.join(" "));
    let mut child = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .context("running rex (is this a Rex terminal?)")?;
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel();
        READERS.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let mut b = vec![];
            if let Some(p) = pipe {
                let _ = p.take(MAX_OUT + 1).read_to_end(&mut b);
            }
            READERS.fetch_sub(1, Ordering::SeqCst);
            let _ = tx.send(b);
        });
        rx
    };
    let out = drain(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = drain(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let left = || until.saturating_duration_since(Instant::now());
    // Kill the group while the child is unreaped, so its id still names the
    // group; then let both readers see their pipes close.
    let stop = |child: &mut std::process::Child, why: &str| -> anyhow::Error {
        // SAFETY: killpg only sends a signal.
        unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) };
        let _ = child.wait();
        let _ = out.recv_timeout(Duration::from_millis(500));
        let _ = err.recv_timeout(Duration::from_millis(500));
        anyhow::anyhow!("{} {why}", what())
    };
    let Ok(stdout) = out.recv_timeout(left()) else {
        return Err(stop(&mut child, "gave no answer in time"));
    };
    let Ok(stderr) = err.recv_timeout(left()) else {
        return Err(stop(&mut child, "gave no answer in time"));
    };
    if stdout.len() as u64 > MAX_OUT || stderr.len() as u64 > MAX_OUT {
        return Err(stop(&mut child, "printed more than 1 MB"));
    }
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if left().is_zero() {
            return Err(stop(&mut child, "did not exit in time"));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    if !status.success() {
        bail!("{} failed: {}", what(), String::from_utf8_lossy(&stderr).trim());
    }
    serde_json::from_slice(&stdout).context("rex returned non-JSON")
}

/// One call per method per block, all blocks at once (each call is ~30 ms).
fn probe(prog: &str, id: &str, until: Instant) -> [Value; 3] {
    let call = |m: &str| rex(prog, &["block", "call", "-b", id, m], until).unwrap_or(Value::Null);
    std::thread::scope(|s| {
        let st = s.spawn(|| call("program_status"));
        let title = s.spawn(|| call("title"));
        let process = call("process");
        [
            st.join().unwrap_or(Value::Null),
            title.join().unwrap_or(Value::Null),
            process,
        ]
    })
}

const SHELLS: [&str; 6] = ["zsh", "bash", "fish", "sh", "nu", "-zsh"];

/// The status document from `rex block ls`, `rex window ls` and each block's
/// `[program_status, title, process]`. Pure, so it is tested without Rex.
pub fn assemble(
    blocks: &Value,
    windows: &Value,
    probes: &[[Value; 3]],
    me: Option<&str>,
    others: bool,
    at: &str,
) -> Value {
    let window_label = |id: &Value| {
        windows["windows"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|w| &w["window_id"] == id)
            .and_then(|w| w["label"].as_str())
            .unwrap_or("")
            .to_string()
    };
    let rows: Vec<Value> = blocks["blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .zip(probes)
        .filter(|(b, _)| !(others && me.is_some() && b["block_id"].as_str() == me))
        .map(|(b, [st, title, process])| {
            let rec = &st["records"][0];
            let fg = &process["foreground"];
            let program = fg["argv0"]
                .as_str()
                .or(fg["name"].as_str())
                .map(|p| p.rsplit('/').next().unwrap_or(p))
                .unwrap_or("")
                .to_string();
            let shell = SHELLS.contains(&program.as_str());
            // Programs that report status say what they are doing; a plain
            // shell is idle, and anything else in the foreground is working.
            let state = match rec["state"].as_str() {
                Some(s) => s.to_string(),
                None if fg.is_null() => "unknown".into(),
                None if shell => "idle".into(),
                None => "working".into(),
            };
            json!({
                "block_id": b["block_id"],
                "label": b["label"],
                "window": window_label(&b["window_id"]),
                "window_id": b["window_id"],
                "state": state,
                "app": rec["app"].as_str().unwrap_or(if shell { "" } else { &program }),
                "msg": rec["msg"],
                "since": rec["updated_at"],
                "title": title["title"],
                "program": program,
                "self": me.is_some() && b["block_id"].as_str() == me,
            })
        })
        .collect();
    json!({
        "session": windows["label"],
        "at": at,
        "blocks": rows,
    })
}

pub fn collect(others: bool) -> Result<Value> {
    Ok(collect_by("rex", others, Instant::now() + Duration::from_secs(30))?.0)
}

/// `collect` with every `rex` call stopped at `until`, and each pane's
/// foreground folder by block id. The folders are for matching agent
/// sessions only: they stay out of the document, so no cache keeps them.
pub fn collect_by(prog: &str, others: bool, until: Instant) -> Result<(Value, HashMap<String, String>)> {
    let blocks = rex(prog, &["block", "ls", "--json"], until)?;
    let windows = rex(prog, &["window", "ls", "--json"], until)?;
    let ids: Vec<String> = blocks["blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["block_id"].as_str().map(str::to_string))
        .collect();
    let probes: Vec<[Value; 3]> = std::thread::scope(|s| {
        let hs: Vec<_> = ids.iter().map(|id| s.spawn(move || probe(prog, id, until))).collect();
        hs.into_iter()
            .map(|h| h.join().unwrap_or([Value::Null, Value::Null, Value::Null]))
            .collect()
    });
    let me = std::env::var("REX_BLOCK").ok();
    let at = jiff::Timestamp::now().to_string();
    let cwds = ids
        .iter()
        .zip(&probes)
        .filter_map(|(id, [_, _, process])| Some((id.clone(), process["foreground"]["cwd"].as_str()?.to_string())))
        .collect();
    Ok((assemble(&blocks, &windows, &probes, me.as_deref(), others, &at), cwds))
}

/// A plain table: one pane per line, the state as a word.
pub fn table(doc: &Value) -> String {
    let rows = doc["blocks"].as_array().cloned().unwrap_or_default();
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let lw = rows
        .iter()
        .map(|r| s(&r["label"]).chars().count())
        .max()
        .unwrap_or(5)
        .max(5);
    let mut out = format!(
        "{:<9} {:<lw$} {:<12} {}\n",
        "STATE", "LABEL", "PROGRAM", "MESSAGE"
    );
    for r in &rows {
        let msg = match s(&r["msg"]) {
            m if m.is_empty() => s(&r["title"]),
            m => m,
        };
        out.push_str(&format!(
            "{:<9} {:<lw$} {:<12} {}{}\n",
            s(&r["state"]),
            s(&r["label"]),
            s(&r["program"]),
            crate::translate::clean(&msg).replace('\n', " "),
            if r["self"] == true { "  (this pane)" } else { "" }
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rex_that_stalls_floods_or_forks_is_stopped_in_time_with_its_descendants() {
        let dir = std::env::temp_dir().join(format!("faceplate-fake-rex-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, body) in [("slow", "sleep 30\n"), ("loud", "yes '{}'\n")] {
            let fake = dir.join(name);
            std::fs::write(&fake, format!("#!/bin/sh\n{body}")).unwrap();
            std::process::Command::new("chmod").arg("+x").arg(&fake).status().unwrap();
            let start = Instant::now();
            let got = collect_by(fake.to_str().unwrap(), true, Instant::now() + Duration::from_millis(500));
            assert!(got.is_err(), "{name}");
            assert!(start.elapsed() < Duration::from_secs(3), "{name}: {:?}", start.elapsed());
        }
        // A `rex` whose child holds both pipes for 60 s: after each of three
        // timeouts no descendant is left and no pipe reader is still running.
        // (One test, so no other `rex` call shares the reader count.)
        let pids = dir.join("pids");
        let fake = dir.join("forks");
        std::fs::write(
            &fake,
            format!("#!/bin/sh\nsleep 60 &\necho $! >> '{}'\nsleep 60\n", pids.display()),
        )
        .unwrap();
        std::process::Command::new("chmod").arg("+x").arg(&fake).status().unwrap();
        let alive = |pid: &str| {
            std::process::Command::new("kill")
                .args(["-0", pid])
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        for round in 1..=3 {
            let got = collect_by(fake.to_str().unwrap(), true, Instant::now() + Duration::from_secs(1));
            assert!(got.is_err());
            let started = std::fs::read_to_string(&pids).unwrap();
            assert_eq!(started.lines().count(), round);
            let gone = Instant::now() + Duration::from_secs(2);
            while started.lines().any(alive) && Instant::now() < gone {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(!started.lines().any(alive), "round {round}: a descendant outlived the timeout");
            assert_eq!(READERS.load(std::sync::atomic::Ordering::SeqCst), 0, "round {round}");
        }
        // A `rex` that answers on stdout but floods stderr, leaving a child
        // that holds stderr: the flood stops it and the child dies with it.
        let pid = dir.join("err-pid");
        let fake = dir.join("shouts");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nsleep 60 >/dev/null &\necho $! > '{}'\necho '{{}}'\nexec 1>&-\n\
                 head -c {} /dev/zero >&2\n",
                pid.display(),
                2 * MAX_OUT
            ),
        )
        .unwrap();
        std::process::Command::new("chmod").arg("+x").arg(&fake).status().unwrap();
        let got = rex(fake.to_str().unwrap(), &[], Instant::now() + Duration::from_secs(5));
        assert!(got.is_err_and(|e| e.to_string().contains("more than 1 MB")));
        let started = std::fs::read_to_string(&pid).unwrap();
        let gone = Instant::now() + Duration::from_secs(2);
        while started.lines().any(alive) && Instant::now() < gone {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!started.lines().any(alive), "a descendant outlived the stderr flood");
        assert_eq!(READERS.load(std::sync::atomic::Ordering::SeqCst), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn assembles_one_row_per_pane() {
        let blocks = json!({"blocks": [
            {"block_id": "block:a", "label": "lane-a", "window_id": "window:1"},
            {"block_id": "block:b", "label": "shell", "window_id": "window:1"},
            {"block_id": "block:c", "label": "build", "window_id": "window:2"},
            {"block_id": "block:me", "label": "board", "window_id": "window:2"}
        ]});
        let windows = json!({"label": "dawn", "windows": [
            {"window_id": "window:1", "label": "Main"},
            {"window_id": "window:2", "label": "Side"}
        ]});
        let agent = [
            json!({"records": [{"state": "working", "app": "claude-code", "msg": "editing ui.rs", "updated_at": "2026-12-06T02:36:31Z"}]}),
            json!({"title": "Lane A"}),
            json!({"foreground": {"argv0": "claude", "name": "2.1", "cwd": "/work/a"}}),
        ];
        let shell = [
            json!({"records": []}),
            json!({"title": "~"}),
            json!({"foreground": {"argv0": "-zsh"}}),
        ];
        let cargo = [
            Value::Null,
            Value::Null,
            json!({"foreground": {"argv0": "/usr/local/bin/cargo"}}),
        ];
        let me = [Value::Null, Value::Null, Value::Null];
        let probes = [agent, shell, cargo, me];
        let doc = assemble(&blocks, &windows, &probes, Some("block:me"), false, "now");
        let rows = doc["blocks"].as_array().unwrap();
        assert_eq!(doc["session"], "dawn");
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0]["state"], "working");
        assert_eq!(rows[0]["msg"], "editing ui.rs");
        assert_eq!(rows[0]["since"], "2026-12-06T02:36:31Z");
        assert_eq!(rows[0]["window"], "Main");
        assert_eq!(rows[0]["title"], "Lane A");
        assert!(rows.iter().all(|r| r.get("cwd").is_none()), "a pane's folder stays out of rex-status");
        assert_eq!(rows[1]["state"], "idle", "a plain shell is idle");
        assert_eq!(rows[2]["state"], "working", "a foreground program works");
        assert_eq!(rows[2]["app"], "cargo");
        assert_eq!(rows[3]["state"], "unknown");
        assert_eq!(rows[3]["self"], true);
        let others = assemble(&blocks, &windows, &probes, Some("block:me"), true, "now");
        assert_eq!(others["blocks"].as_array().unwrap().len(), 3);
        let t = table(&doc);
        assert!(t.contains("working   lane-a"), "{t}");
        assert!(t.contains("(this pane)"), "{t}");
    }
}
