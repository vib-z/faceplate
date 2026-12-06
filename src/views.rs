//! Saved views that refresh: a view file, a cached result, and how a refresh
//! runs (MCP call, or `claude -p` for claude.ai connectors).

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

use crate::mcp::Target;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Mcp {
        target: Target,
    },
    /// A claude.ai connector, by its server name as Claude shows it, e.g. "Google Calendar".
    Connector {
        server: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub name: String,
    pub source: Source,
    pub tool: String,
    pub args: Value,
    pub stale_after_secs: u64,
    /// The owner confirmed, when saving, that this connector tool only reads.
    #[serde(default)]
    pub read_only_confirmed: bool,
    pub saved_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cache {
    pub fetched_at: i64,
    pub result: Value,
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
}

pub fn views_dir() -> PathBuf {
    home().join(".config/rex-mcp-view/views")
}

pub fn cache_dir() -> PathBuf {
    home().join(".cache/rex-mcp-view")
}

pub fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn file(dir: &Path, name: &str) -> Result<PathBuf> {
    if !valid_name(name) {
        bail!("view name must be 1-64 letters, digits, - or _");
    }
    Ok(dir.join(format!("{name}.json")))
}

fn write_json(path: &Path, v: &impl Serialize) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("no parent dir")?)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn save_view(dir: &Path, view: &View) -> Result<PathBuf> {
    let path = file(dir, &view.name)?;
    write_json(&path, view)?;
    Ok(path)
}

pub fn load_view(dir: &Path, name: &str) -> Result<View> {
    let path = file(dir, name)?;
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("no saved view {name} ({})", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}

pub fn save_cache(dir: &Path, name: &str, cache: &Cache) -> Result<()> {
    write_json(&file(dir, name)?, cache)
}

pub fn load_cache(dir: &Path, name: &str) -> Option<Cache> {
    serde_json::from_str(&std::fs::read_to_string(file(dir, name).ok()?).ok()?).ok()
}

/// No cache, or older than the view's stale-after time.
pub fn is_stale(fetched_at: Option<i64>, now: i64, stale_after_secs: u64) -> bool {
    fetched_at.is_none_or(|t| now.saturating_sub(t) >= stale_after_secs as i64)
}

/// "just now", "5m ago", "2h ago", "3d ago".
pub fn ago(secs: i64) -> String {
    match secs.max(0) {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{}m ago", s / 60),
        s if s < 86_400 => format!("{}h ago", s / 3600),
        s => format!("{}d ago", s / 86_400),
    }
}

/// "45s", "30m", "2h", "1d" (or plain seconds).
pub fn parse_duration(s: &str) -> Result<u64> {
    let s = s.trim();
    let (n, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len()));
    let n: u64 = n.parse().with_context(|| format!("bad duration {s}"))?;
    Ok(n * match unit {
        "" | "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        _ => bail!("bad duration unit in {s}: use s, m, h or d"),
    })
}

/// A view file must never hold a secret: refuse values that look like one.
pub fn looks_secret(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "passwd",
        "apikey",
        "api_key",
        "api-key",
        "bearer",
        "authorization",
        ".env",
    ]
    .iter()
    .any(|w| l.contains(w))
}

/// `scheme://user:pass@host/...`: credentials in a URL.
fn url_has_userinfo(url: &str) -> bool {
    url.split_once("://")
        .is_some_and(|(_, rest)| rest.split('/').next().unwrap_or("").contains('@'))
}

/// Tool names that write or send. Such tools are never saved as views.
pub fn write_verb(tool: &str) -> bool {
    let t = tool.to_ascii_lowercase();
    [
        "send", "create", "delete", "update", "save", "trash", "remove", "write", "post", "reply",
        "forward", "label", "unlabel", "mark", "move", "edit", "set", "add", "apply", "approve",
        "merge", "submit", "respond", "share", "unshare", "cancel", "upload", "publish", "import",
        "generate", "copy", "rename", "resolve", "retire", "restore", "untrash", "bulk",
        "complete", "skip", "run", "trigger", "execute",
    ]
    .iter()
    .any(|v| t == *v || t.starts_with(&format!("{v}_")) || t.starts_with(&format!("{v}-")))
}

/// Checks for `mcp-view save` that need no server: name, secrets, write verbs.
pub fn check_saveable(view: &View) -> Result<()> {
    if !valid_name(&view.name) {
        bail!("view name must be 1-64 letters, digits, - or _");
    }
    if write_verb(&view.tool) {
        bail!(
            "{} looks like a tool that writes or sends: it cannot be saved as a view",
            view.tool
        );
    }
    let mut strings = vec![view.args.to_string()];
    match &view.source {
        Source::Mcp {
            target: Target::Stdio { command },
        } => strings.extend(command.iter().cloned()),
        Source::Mcp {
            target: Target::Http { url },
        } => {
            if url_has_userinfo(url) {
                bail!("refusing to save a URL with credentials in it");
            }
            strings.push(url.clone())
        }
        Source::Connector { server } => strings.push(server.clone()),
    }
    if let Some(s) = strings.iter().find(|s| looks_secret(s)) {
        bail!(
            "refusing to save: {s:?} looks like it holds a secret, and view files never hold secrets"
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// claude.ai connectors: refresh through `claude -p`
// ---------------------------------------------------------------------------

/// `mcp__claude_ai_<Server>__<tool>`, with spaces in the server name as `_`.
pub fn connector_tool_name(server: &str, tool: &str) -> String {
    format!(
        "mcp__claude_ai_{}__{}",
        server.trim().replace(' ', "_"),
        tool
    )
}

pub const CLAUDE_MODEL: &str = "haiku";

/// Arguments for a headless Claude that may use exactly one connector tool.
/// ToolSearch stays on (and allowed): with hundreds of connector tools, Claude
/// Code defers their definitions, and without it the prompt overflows.
pub fn claude_args(full_tool: &str, args: &Value) -> Vec<String> {
    let prompt = format!(
        "Load the tool with ToolSearch (query \"select:{full_tool}\"), then call {full_tool} exactly once, \
         with exactly these arguments: {args}. Do not call any other tool. After the call, reply with the single word: done."
    );
    let allowed = format!("ToolSearch,{full_tool}");
    [
        "-p",
        &prompt,
        "--model",
        CLAUDE_MODEL,
        "--tools",
        "ToolSearch",
        "--allowedTools",
        &allowed,
        "--output-format",
        "stream-json",
        "--verbose",
        "--no-session-persistence",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// The raw `tool_result` of the one allowed call, as a `CallToolResult`, plus
/// the run's cost if the stream reports one. Never the model's prose.
pub fn tool_result_from_stream(
    stream: &str,
    full_tool: &str,
    args: &Value,
) -> Result<(Value, Option<f64>)> {
    let lines: Vec<Value> = stream
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let blocks = |kind: &'static str| {
        lines
            .iter()
            .filter(move |l| l["type"] == kind)
            .flat_map(|l| {
                l["message"]["content"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
    };
    let call = blocks("assistant")
        .find(|b| b["type"] == "tool_use" && b["name"] == full_tool)
        .with_context(|| format!("Claude did not call {full_tool}"))?;
    let input = if call["input"].is_null() {
        json!({})
    } else {
        call["input"].clone()
    };
    let wanted = if args.is_null() {
        json!({})
    } else {
        args.clone()
    };
    if input != wanted {
        bail!(
            "Claude called {full_tool} with different arguments ({input}); not using that result"
        );
    }
    let result = blocks("user")
        .find(|b| b["type"] == "tool_result" && b["tool_use_id"] == call["id"])
        .context("no tool_result for the call in Claude's output")?;
    let content = match &result["content"] {
        Value::String(s) => vec![json!({"type": "text", "text": s})],
        Value::Array(items) => items.iter().map(anthropic_to_mcp_block).collect(),
        _ => vec![],
    };
    let cost = lines
        .iter()
        .rev()
        .find(|l| l["type"] == "result")
        .and_then(|l| l["total_cost_usd"].as_f64());
    Ok((
        json!({"content": content, "isError": result["is_error"] == true}),
        cost,
    ))
}

fn anthropic_to_mcp_block(b: &Value) -> Value {
    match (b["type"].as_str(), &b["source"]) {
        (Some("image"), src) if src["type"] == "base64" => {
            json!({"type": "image", "mimeType": src["media_type"], "data": src["data"]})
        }
        _ => b.clone(),
    }
}

pub fn refresh_connector(server: &str, tool: &str, args: &Value) -> Result<(Value, Option<f64>)> {
    let full = connector_tool_name(server, tool);
    let out = std::process::Command::new("claude")
        .args(claude_args(&full, args))
        .current_dir(home())
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .context("running claude -p (is Claude Code installed?)")?;
    tool_result_from_stream(&String::from_utf8_lossy(&out.stdout), &full, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> View {
        View {
            name: "today".into(),
            source: Source::Connector {
                server: "Google Calendar".into(),
            },
            tool: "list_events".into(),
            args: json!({"timeMin": "2026-12-06T00:00:00Z"}),
            stale_after_secs: 30 * 60,
            read_only_confirmed: true,
            saved_at: 1_765_000_000,
        }
    }

    #[test]
    fn view_and_cache_round_trip() {
        let dir = std::env::temp_dir().join(format!("mcp-view-test-{}", std::process::id()));
        let v = sample();
        save_view(&dir, &v).unwrap();
        assert_eq!(load_view(&dir, "today").unwrap(), v);
        let mcp = View {
            name: "stats".into(),
            source: Source::Mcp {
                target: Target::Stdio {
                    command: vec!["srv".into()],
                },
            },
            ..sample()
        };
        save_view(&dir, &mcp).unwrap();
        assert_eq!(load_view(&dir, "stats").unwrap(), mcp);
        let c = Cache {
            fetched_at: 5,
            result: json!({"content": []}),
        };
        save_cache(&dir, "today", &c).unwrap();
        assert_eq!(load_cache(&dir, "today"), Some(c));
        assert!(load_cache(&dir, "nope").is_none());
        assert!(load_view(&dir, "../etc/passwd").is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn staleness_rules() {
        assert!(is_stale(None, 100, 60), "no cache is stale");
        assert!(!is_stale(Some(100), 159, 60));
        assert!(is_stale(Some(100), 160, 60), "exactly stale-after is stale");
        assert!(!is_stale(Some(100), 50, 60), "clock went back: not stale");
        assert_eq!(ago(5), "just now");
        assert_eq!(ago(7200), "2h ago");
        assert_eq!(ago(3 * 86_400 + 5), "3d ago");
        assert_eq!(parse_duration("30m").unwrap(), 1800);
        assert_eq!(parse_duration("90").unwrap(), 90);
        assert!(parse_duration("3w").is_err());
    }

    #[test]
    fn save_refuses_writers_and_secrets() {
        assert!(check_saveable(&sample()).is_ok());
        for t in [
            "send_message",
            "create_event",
            "delete_event",
            "save_issue",
            "trash_thread",
        ] {
            assert!(
                check_saveable(&View {
                    tool: t.into(),
                    ..sample()
                })
                .is_err(),
                "{t}"
            );
        }
        for t in ["list_events", "search_threads", "get_issue", "list_issues"] {
            assert!(!write_verb(t), "{t}");
        }
        let secret = View {
            args: json!({"api_key": "x"}),
            ..sample()
        };
        assert!(check_saveable(&secret).is_err());
        let url = View {
            source: Source::Mcp {
                target: Target::Http {
                    url: "https://u:p@host/mcp".into(),
                },
            },
            ..sample()
        };
        assert!(check_saveable(&url).is_err());
    }

    #[test]
    fn pulls_the_raw_tool_result_from_stream_json() {
        let stream = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/claude_stream.jsonl"
        ))
        .unwrap();
        let full = connector_tool_name("Google Calendar", "list_events");
        assert_eq!(full, "mcp__claude_ai_Google_Calendar__list_events");
        let args = json!({"timeMin": "2026-12-06T00:00:00Z"});
        let (result, cost) = tool_result_from_stream(&stream, &full, &args).unwrap();
        assert_eq!(result["isError"], false);
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Team standup")
        );
        assert!(
            !result.to_string().contains("You have two events"),
            "never the model's retelling"
        );
        assert_eq!(cost, Some(0.0042));
        assert!(tool_result_from_stream(&stream, &full, &json!({"timeMin": "other"})).is_err());
        assert!(
            tool_result_from_stream(&stream, "mcp__claude_ai_Gmail__search_threads", &args)
                .is_err()
        );
        let a = claude_args(&full, &args);
        let after = |flag: &str| a[a.iter().position(|x| x == flag).unwrap() + 1].clone();
        assert_eq!(after("--allowedTools"), format!("ToolSearch,{full}"));
        assert_eq!(after("--tools"), "ToolSearch");
    }
}
