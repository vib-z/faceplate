//! `faceplate rex-status`: every pane of this Rex session with what its program
//! reports (OSC 7501 state and message), its title and its foreground
//! program. The agent board reads it as a source; agents read it directly.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::process::Command;

fn rex(args: &[&str]) -> Result<Value> {
    let out = Command::new("rex")
        .args(args)
        .output()
        .context("running rex (is this a Rex terminal?)")?;
    if !out.status.success() {
        bail!(
            "rex {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    serde_json::from_slice(&out.stdout).context("rex returned non-JSON")
}

/// One call per method per block, all blocks at once (each call is ~30 ms).
fn probe(id: &str) -> [Value; 3] {
    let call = |m: &str| rex(&["block", "call", "-b", id, m]).unwrap_or(Value::Null);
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
                "cwd": fg["cwd"],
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
    let blocks = rex(&["block", "ls", "--json"])?;
    let windows = rex(&["window", "ls", "--json"])?;
    let ids: Vec<String> = blocks["blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["block_id"].as_str().map(str::to_string))
        .collect();
    let probes: Vec<[Value; 3]> = std::thread::scope(|s| {
        let hs: Vec<_> = ids.iter().map(|id| s.spawn(move || probe(id))).collect();
        hs.into_iter()
            .map(|h| h.join().unwrap_or([Value::Null, Value::Null, Value::Null]))
            .collect()
    });
    let me = std::env::var("REX_BLOCK").ok();
    let at = jiff::Timestamp::now().to_string();
    Ok(assemble(&blocks, &windows, &probes, me.as_deref(), others, &at))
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
            json!({"foreground": {"argv0": "claude", "name": "2.1"}}),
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
