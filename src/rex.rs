//! Rex glue: open in a split pane or a floating layer, decide focus, report
//! OSC 7501 status.

use anyhow::{Context, Result, bail};
use base64::Engine;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::io::Write;
use std::process::Command;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Focus {
    /// Focus only when launched from the block the owner is typing in.
    #[default]
    Auto,
    True,
    False,
}

/// OSC 7501 program status report for the root record.
pub fn osc7501(state: &str, progress: Option<u8>, msg: Option<&str>) -> String {
    let mut pairs = vec![format!("state={state}"), "app=faceplate".to_string()];
    if let Some(p) = progress.filter(|_| matches!(state, "working" | "blocked")) {
        pairs.push(format!("progress={}", p.min(100)));
    }
    if let Some(m) = msg {
        // One line, no control characters, at most 2048 bytes decoded.
        let mut line: String = m.chars().filter(|c| !c.is_control()).collect();
        while line.len() > 2048 {
            line.pop();
        }
        pairs.push(format!(
            "msg={}",
            base64::engine::general_purpose::STANDARD.encode(line)
        ));
    }
    format!("\x1b]7501;{}\x1b\\", pairs.join(":"))
}

pub fn report(state: &str, progress: Option<u8>, msg: Option<&str>) {
    let mut out = std::io::stdout();
    let _ = out.write_all(osc7501(state, progress, msg).as_bytes());
    let _ = out.flush();
}

/// "auto" focus, the rule rex-tui-kit's agent-board uses: take the keyboard
/// only when `block_id` is the focused block of the session's active window,
/// which means the owner launched us from where they are typing.
pub fn auto_focus(session_view: &Value, block_id: &str) -> bool {
    let active = &session_view["active_window_id"];
    !active.is_null()
        && session_view["windows"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|w| &w["window_id"] == active)
            .is_some_and(|w| w["focused_block_id"] == block_id)
}

fn rex_json(args: &[&str]) -> Result<Value> {
    let out = Command::new("rex")
        .args(args)
        .output()
        .context("running rex")?;
    if !out.status.success() {
        bail!(
            "rex {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    serde_json::from_slice(&out.stdout).context("rex returned non-JSON")
}

fn resolve_focus(focus: Focus, block: &str, block_id: &str) -> Result<bool> {
    Ok(match focus {
        Focus::True => true,
        Focus::False => false,
        Focus::Auto => auto_focus(
            &rex_json(&["api", "call", "-s", block, "session.view", "{}"])?,
            block_id,
        ),
    })
}

/// The variables a pane we open must share with the command that opened it:
/// PATH to find tools, HOME for the config and library it reads, and every
/// FACEPLATE_ setting (reduced motion among them; the old MCP_VIEW_ names
/// too), in env order.
fn forwarded(vars: impl Iterator<Item = (String, String)>) -> Vec<(String, String)> {
    vars.filter(|(k, _)| k == "PATH" || k == "HOME" || k.starts_with("FACEPLATE_") || k.starts_with("MCP_VIEW_"))
        .collect()
}

/// Rex markers with empty values carry no pane or server.
pub fn env(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

pub fn block() -> Option<String> {
    env("REX_BLOCK")?.into_string().ok()
}

fn rex_block() -> Result<String> {
    block().context("REX_BLOCK is not set")
}

/// Open `command` in a split pane to the right of `$REX_BLOCK`. In a pane,
/// cells we leave at the default background show the user's theme and the
/// pane's transparency. Returns Rex's creation result plus the focus used.
pub fn split(command: Vec<String>, focus: Focus, label: &str) -> Result<Value> {
    let block = rex_block()?;
    let focus = resolve_focus(focus, &block, &block)?;
    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let mut args = vec![
        "split".to_string(),
        "-b".into(),
        block,
        "--split=right".into(),
        format!("--focus={focus}"),
        "--label".into(),
        label.into(),
        "--json".into(),
    ];
    for (name, _) in forwarded(std::env::vars()) {
        args.extend(["--env".into(), name]);
    }
    if !cwd.is_empty() {
        args.extend(["-c".into(), cwd]);
    }
    args.push("--".into());
    args.extend(command);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut out = rex_json(&refs)?;
    out["focus"] = json!(focus);
    Ok(out)
}

/// Open `command` in a new floating layer of the window that holds
/// `$REX_BLOCK`. Returns Rex's `{layer_id, block_ids}` plus the focus used.
pub fn float(command: Vec<String>, focus: Focus) -> Result<Value> {
    let block = rex_block()?;
    // Rex 1.0.2 sets no REX_SESSION in a pane: whoami resolves it from REX_BLOCK.
    let me = rex_json(&["whoami", "--json"])?;
    let window_id = me["window_id"]
        .as_str()
        .context("rex whoami: no window_id")?
        .to_string();
    let block_id = me["block_id"].as_str().unwrap_or(&block).to_string();
    let focus = resolve_focus(focus, &block, &block_id)?;
    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let mut options = json!({"command": command, "cwd": cwd});
    let env: serde_json::Map<String, Value> = forwarded(std::env::vars())
        .into_iter()
        .map(|(k, v)| (k, json!(v)))
        .collect();
    if !env.is_empty() {
        options["env"] = Value::Object(env);
    }
    let args = json!({
        "window_id": window_id,
        "bounds": [0.06, 0.06, 0.88, 0.88],
        "layout": {"block": {"flavor": "com.superlogical.terminal.shell", "label": "faceplate", "options": options}},
        "focus": focus,
    });
    let mut out = rex_json(&[
        "api",
        "call",
        "-s",
        &block,
        "session.new_layer",
        &args.to_string(),
    ])?;
    out["focus"] = json!(focus);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn empty_rex_markers_are_unset() {
        const CHILD: &str = "FACEPLATE_TEST_EMPTY_REX";
        if std::env::var_os(CHILD).is_some() {
            let cli = crate::Cli::parse_from(["faceplate", "dash", "sample"]);
            assert!(crate::mode(&cli) != crate::Mode::Place, "an empty block must not open a Rex pane");
            assert_eq!(env("REX_BLOCK"), None);
            assert_eq!(env("REX_SERVER"), None);
            assert_eq!(rex_block().unwrap_err().to_string(), "REX_BLOCK is not set");
            return;
        }
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "rex::tests::empty_rex_markers_are_unset"])
            .env(CHILD, "1")
            .env("REX_BLOCK", "")
            .env("REX_SERVER", "")
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    }

    #[test]
    fn osc_format() {
        assert_eq!(
            osc7501("idle", None, None),
            "\x1b]7501;state=idle:app=faceplate\x1b\\"
        );
        assert_eq!(
            osc7501("working", Some(150), None),
            "\x1b]7501;state=working:app=faceplate:progress=100\x1b\\"
        );
        assert_eq!(
            osc7501("error", Some(5), Some("a\nb")),
            "\x1b]7501;state=error:app=faceplate:msg=YWI=\x1b\\"
        );
    }

    #[test]
    fn panes_we_open_keep_home_path_and_our_settings() {
        let env = [
            ("PATH", "/bin"),
            ("HOME", "/tmp/throwaway"),
            ("FACEPLATE_REDUCED_MOTION", "1"),
            ("MCP_VIEW_REDUCED_MOTION", "1"),
            ("SECRET_TOKEN", "x"),
            ("TERM", "xterm"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()));
        let names: Vec<String> = forwarded(env.into_iter()).into_iter().map(|(k, _)| k).collect();
        assert_eq!(names, ["PATH", "HOME", "FACEPLATE_REDUCED_MOTION", "MCP_VIEW_REDUCED_MOTION"]);
    }

    #[test]
    fn auto_focus_only_from_where_the_owner_types() {
        let view = json!({"active_window_id": "window:main", "windows": [
            {"window_id": "window:main", "focused_block_id": "block:owner"},
            {"window_id": "window:side", "focused_block_id": "block:agent-alone"}
        ]});
        assert!(
            auto_focus(&view, "block:owner"),
            "focused pane of the active window"
        );
        assert!(
            !auto_focus(&view, "block:agent"),
            "agent pane beside the owner"
        );
        assert!(
            !auto_focus(&view, "block:agent-alone"),
            "focused, but its window is not active"
        );
        let no_active =
            json!({"windows": [{"window_id": "window:main", "focused_block_id": "block:owner"}]});
        assert!(!auto_focus(&no_active, "block:owner"));
    }
}
