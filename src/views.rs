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

#[cfg(test)]
thread_local! {
    /// Tests that print times (gallery captures) set the clock.
    pub static FROZEN_NOW: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
}

pub fn now() -> i64 {
    #[cfg(test)]
    if let Some(t) = FROZEN_NOW.with(|c| c.get()) {
        return t;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
}

/// `~/.config/faceplate`: library, confirmations, settings and theme. A
/// `~/.config/rex-mcp-view` from before the rename is moved here on first
/// use, with a link left at the old path (see `resolve`).
pub fn config_dir() -> PathBuf {
    config_dir_in(&home())
}

pub fn config_dir_in(home: &Path) -> PathBuf {
    renamed(home, ".config")
}

pub fn views_dir() -> PathBuf {
    config_dir().join("views")
}

/// `~/.cache/faceplate`, or the old `~/.cache/rex-mcp-view` as for config.
pub fn cache_dir() -> PathBuf {
    renamed(&home(), ".cache")
}

fn renamed(home: &Path, parent: &str) -> PathBuf {
    let (dir, warning) = resolve(home, parent);
    if let Some(w) = warning {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| eprintln!("{w}"));
    }
    dir
}

/// The folder under `home/parent`, moving the one from before the rename
/// to the new name once (a link left at the old path for an older binary);
/// with a warning when both are real folders. Never merges them.
fn resolve(home: &Path, parent: &str) -> (PathBuf, Option<String>) {
    let new = home.join(parent).join("faceplate");
    let old = home.join(parent).join("rex-mcp-view");
    let old_is_link = old.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
    if new.is_dir() {
        let both = old.is_dir() && !old_is_link;
        let w = format!(
            "faceplate: {} is used; {} from before the rename is not read. Move its files into the new folder.",
            new.display(),
            old.display()
        );
        return (new, both.then_some(w));
    }
    if !old.is_dir() {
        return (new, None);
    }
    if new.symlink_metadata().is_ok() {
        if new.is_dir() {
            // Another faceplate moved it after the first look.
            return (new, None);
        }
        // Something that is not a folder holds the new name: keep reading the old one.
        let w = format!(
            "faceplate: {} is not a folder, so {} is read instead. Move it away to finish the rename.",
            new.display(),
            old.display()
        );
        return (old, Some(w));
    }
    if old_is_link {
        // The owner keeps this folder elsewhere; read it through its link.
        return (old, None);
    }
    if std::fs::rename(&old, &new).is_err() {
        // Another faceplate starting at the same moment may have just moved it.
        return if new.is_dir() { (new, None) } else { (old, None) };
    }
    #[cfg(unix)]
    let _ = std::os::unix::fs::symlink(&new, &old);
    (new, None)
}

/// When the move left `~/.config/rex-mcp-view` as a link to the config
/// folder: the old path and the new one, so an answer that names the old
/// path is known to mean this same folder.
pub fn moved_config() -> Option<(String, String)> {
    moved_config_in(&home())
}

fn moved_config_in(home: &Path) -> Option<(String, String)> {
    let old = home.join(".config/rex-mcp-view");
    let new = config_dir_in(home);
    let linked = old.symlink_metadata().ok()?.file_type().is_symlink();
    let same = std::fs::canonicalize(&old).ok()? == std::fs::canonicalize(&new).ok()?;
    (linked && same).then(|| (old.to_string_lossy().into_owned(), new.to_string_lossy().into_owned()))
}

/// `FACEPLATE_<name>`, else the old `MCP_VIEW_<name>`.
pub fn env(name: &str) -> Option<String> {
    std::env::var(format!("FACEPLATE_{name}"))
        .or_else(|_| std::env::var(format!("MCP_VIEW_{name}")))
        .ok()
}

/// Text for a terminal outside Ratatui: every control character but a
/// newline is written out (`\u{7}`), so data and specs never reach the
/// terminal as escapes.
pub fn terminal_safe(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_control() && c != '\n' {
            out.extend(c.escape_debug());
        } else {
            out.push(c);
        }
    }
    out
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

/// Written whole and synced before renaming, readable only by the owner.
pub(crate) fn write_json(path: &Path, v: &impl Serialize) -> Result<()> {
    write_json_with_sync(path, v, std::fs::File::sync_all)
}

fn write_json_with_sync(
    path: &Path,
    v: &impl Serialize,
    sync: impl FnOnce(&std::fs::File) -> std::io::Result<()>,
) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::create_dir_all(path.parent().context("no parent dir")?)?;
    let tmp = path.with_extension("json.tmp");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(&serde_json::to_vec_pretty(v)?)?;
    sync(&file)?;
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
    let unit = match unit {
        "" | "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        _ => bail!("bad duration unit in {s}: use s, m, h or d"),
    };
    n.checked_mul(unit).with_context(|| format!("duration {s} is too long"))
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
pub(crate) fn url_has_userinfo(url: &str) -> bool {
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

/// Checks for `faceplate save` that need no server: name, secrets, write verbs.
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

/// One claude.ai connector tool call, made through `claude -p`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectorCall {
    pub server: String,
    pub tool: String,
    pub args: Value,
}

impl ConnectorCall {
    pub fn full(&self) -> String {
        connector_tool_name(&self.server, &self.tool)
    }
    fn wanted_args(&self) -> Value {
        if self.args.is_null() {
            json!({})
        } else {
            self.args.clone()
        }
    }
}

/// Arguments for one headless Claude run that makes exactly these calls.
/// ToolSearch stays on (and allowed): with hundreds of connector tools, Claude
/// Code defers their definitions, and without it the prompt overflows.
pub fn claude_args(calls: &[ConnectorCall]) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    for c in calls {
        if !names.contains(&c.full()) {
            names.push(c.full());
        }
    }
    let list: String = calls
        .iter()
        .enumerate()
        .map(|(i, c)| {
            format!(
                "\n{}. {} with exactly these arguments: {}",
                i + 1,
                c.full(),
                c.wanted_args()
            )
        })
        .collect();
    let prompt = format!(
        "Load the tools with ToolSearch (query \"select:{}\"), then make each of these calls exactly once \
         (in parallel if you can):{list}\nDo not call any other tool. After the calls, reply with the single word: done.",
        names.join(",")
    );
    let allowed = format!("ToolSearch,{}", names.join(","));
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

/// The raw `tool_result` of each call, as a `CallToolResult`, matched by its
/// `tool_use` id after checking the call's name and arguments against the
/// spec; never the model's prose. Plus the run's cost if the stream has one.
pub fn tool_results_from_stream(
    stream: &str,
    calls: &[ConnectorCall],
) -> (Vec<Result<Value>>, Option<f64>) {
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
    let uses: Vec<Value> = blocks("assistant")
        .filter(|b| b["type"] == "tool_use")
        .collect();
    let results: Vec<Value> = blocks("user")
        .filter(|b| b["type"] == "tool_result")
        .collect();
    let input = |u: &Value| {
        if u["input"].is_null() {
            json!({})
        } else {
            u["input"].clone()
        }
    };
    let out = calls
        .iter()
        .map(|c| {
            let full = c.full();
            let wanted = c.wanted_args();
            let named: Vec<&Value> = uses.iter().filter(|u| u["name"] == full.as_str()).collect();
            let Some(call) = named.iter().find(|u| input(u) == wanted) else {
                return Err(match named.first() {
                    Some(u) => anyhow::anyhow!(
                        "Claude called {full} with different arguments ({}); not using that result",
                        input(u)
                    ),
                    None => anyhow::anyhow!("Claude did not call {full}"),
                });
            };
            let result = results
                .iter()
                .find(|r| r["tool_use_id"] == call["id"])
                .with_context(|| format!("no tool_result for {full} in Claude's output"))?;
            let content = match &result["content"] {
                Value::String(s) => vec![json!({"type": "text", "text": s})],
                Value::Array(items) => items.iter().map(anthropic_to_mcp_block).collect(),
                _ => vec![],
            };
            Ok(json!({"content": content, "isError": result["is_error"] == true}))
        })
        .collect();
    let cost = lines
        .iter()
        .rev()
        .find(|l| l["type"] == "result")
        .and_then(|l| l["total_cost_usd"].as_f64());
    (out, cost)
}

fn anthropic_to_mcp_block(b: &Value) -> Value {
    match (b["type"].as_str(), &b["source"]) {
        (Some("image"), src) if src["type"] == "base64" => {
            json!({"type": "image", "mimeType": src["media_type"], "data": src["data"]})
        }
        _ => b.clone(),
    }
}

/// Make all `calls` in one `claude -p` run (the cheap model, only these tools).
pub fn run_connectors(calls: &[ConnectorCall]) -> Result<(Vec<Result<Value>>, Option<f64>)> {
    let out = std::process::Command::new("claude")
        .args(claude_args(calls))
        .current_dir(home())
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .context("running claude -p (is Claude Code installed?)")?;
    Ok(tool_results_from_stream(
        &String::from_utf8_lossy(&out.stdout),
        calls,
    ))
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

    fn temp_home(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("faceplate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    #[test]
    fn the_old_folder_moves_to_the_new_name_once_and_links_back() {
        let home = temp_home("move");
        let old = home.join(".config/rex-mcp-view");
        std::fs::create_dir_all(old.join("dashboards")).unwrap();
        std::fs::write(old.join("read-only.json"), "{}").unwrap();
        let new = home.join(".config/faceplate");
        assert_eq!(resolve(&home, ".config"), (new.clone(), None));
        assert!(new.join("read-only.json").exists() && new.join("dashboards").is_dir(), "the files moved");
        #[cfg(unix)]
        {
            assert!(old.symlink_metadata().unwrap().file_type().is_symlink(), "the old path is a link");
            assert_eq!(std::fs::read_link(&old).unwrap(), new);
            assert!(old.join("read-only.json").exists(), "an older binary still finds it");
        }
        // Done once: the next call finds the new folder and says nothing.
        assert_eq!(resolve(&home, ".config"), (new, None));
        // The cache moves the same way.
        std::fs::create_dir_all(home.join(".cache/rex-mcp-view")).unwrap();
        std::fs::write(home.join(".cache/rex-mcp-view/x.json"), "{}").unwrap();
        assert_eq!(resolve(&home, ".cache").0, home.join(".cache/faceplate"));
        assert!(home.join(".cache/faceplate/x.json").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn with_both_folders_the_new_one_wins_and_a_warning_names_both() {
        let home = temp_home("both");
        let (old, new) = (home.join(".config/rex-mcp-view"), home.join(".config/faceplate"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("read-only.json"), "{}").unwrap();
        std::fs::create_dir_all(&new).unwrap();
        let (dir, warning) = resolve(&home, ".config");
        assert_eq!(dir, new);
        let warning = warning.expect("a warning");
        assert!(warning.contains(&old.display().to_string()) && warning.contains(&new.display().to_string()), "{warning}");
        assert!(old.join("read-only.json").exists() && !new.join("read-only.json").exists(), "nothing merged");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn with_neither_folder_it_is_the_new_name() {
        let home = temp_home("none");
        assert_eq!(resolve(&home, ".config"), (home.join(".config/faceplate"), None));
        assert!(!home.join(".config/rex-mcp-view").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn an_old_folder_kept_behind_a_link_is_read_through_it() {
        let home = temp_home("oldlink");
        let elsewhere = home.join("kept");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("read-only.json"), "{}").unwrap();
        std::fs::create_dir_all(home.join(".config")).unwrap();
        let old = home.join(".config/rex-mcp-view");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&elsewhere, &old).unwrap();
            assert_eq!(resolve(&home, ".config"), (old.clone(), None));
            assert!(old.join("read-only.json").exists() && !home.join(".config/faceplate").exists(), "nothing moved");
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_file_at_the_new_name_keeps_the_old_folder_in_use() {
        let home = temp_home("newfile");
        let old = home.join(".config/rex-mcp-view");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("read-only.json"), "{}").unwrap();
        std::fs::write(home.join(".config/faceplate"), "not a folder").unwrap();
        let (dir, warning) = resolve(&home, ".config");
        assert_eq!(dir, old);
        assert!(warning.expect("a warning").contains("not a folder"));
        assert!(old.join("read-only.json").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn starts_at_the_same_moment_all_end_in_the_new_folder() {
        let home = temp_home("race");
        let old = home.join(".config/rex-mcp-view");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("read-only.json"), "{}").unwrap();
        let new = home.join(".config/faceplate");
        let dirs: Vec<PathBuf> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..8).map(|_| s.spawn(|| resolve(&home, ".config").0)).collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for d in &dirs {
            assert!(d.join("read-only.json").exists(), "{} sees the data", d.display());
        }
        assert!(new.join("read-only.json").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn after_the_move_the_old_path_is_known_to_be_the_same_folder() {
        let home = temp_home("moved");
        std::fs::create_dir_all(home.join(".config/rex-mcp-view/dashboards")).unwrap();
        // Asking resolves the folder, which moves it and leaves the link.
        let new = home.join(".config/faceplate");
        #[cfg(unix)]
        {
            let old = home.join(".config/rex-mcp-view");
            assert_eq!(moved_config_in(&home), Some((old.display().to_string(), new.display().to_string())));
        }
        let fresh = temp_home("notmoved");
        assert_eq!(moved_config_in(&fresh), None, "no old folder, nothing to carry");
        std::fs::remove_dir_all(&fresh).unwrap();
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn old_env_names_still_work_and_new_ones_win() {
        // Names no other test reads, so setting them cannot race.
        unsafe { std::env::set_var("MCP_VIEW_RENAME_PROBE", "old") };
        assert_eq!(env("RENAME_PROBE").as_deref(), Some("old"));
        unsafe { std::env::set_var("FACEPLATE_RENAME_PROBE", "new") };
        assert_eq!(env("RENAME_PROBE").as_deref(), Some("new"));
        assert_eq!(env("RENAME_PROBE_UNSET"), None);
    }

    #[test]
    fn view_and_cache_round_trip() {
        let dir = std::env::temp_dir().join(format!("faceplate-test-{}", std::process::id()));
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
    fn a_failed_temp_file_sync_leaves_the_previous_json_in_place() {
        let dir = temp_home("json-sync");
        let path = dir.join("data.json");
        let old = json!({"previous": true});
        let new = json!({"updated": true});
        write_json(&path, &old).unwrap();
        let result = write_json_with_sync(&path, &new, |_| {
            let temporary = std::fs::read(path.with_extension("json.tmp")).unwrap();
            assert_eq!(serde_json::from_slice::<Value>(&temporary).unwrap(), new);
            Err(std::io::Error::other("test sync failure"))
        });
        assert_eq!(result.unwrap_err().to_string(), "test sync failure");
        assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap(), old);
        std::fs::remove_dir_all(dir).unwrap();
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

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    fn call(server: &str, tool: &str, args: Value) -> ConnectorCall {
        ConnectorCall {
            server: server.into(),
            tool: tool.into(),
            args,
        }
    }

    #[test]
    fn pulls_the_raw_tool_result_from_stream_json() {
        let stream = fixture("claude_stream.jsonl");
        let c = call(
            "Google Calendar",
            "list_events",
            json!({"timeMin": "2026-12-06T00:00:00Z"}),
        );
        assert_eq!(c.full(), "mcp__claude_ai_Google_Calendar__list_events");
        let (results, cost) = tool_results_from_stream(&stream, std::slice::from_ref(&c));
        let result = results[0].as_ref().unwrap();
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
        let other_args = call(
            "Google Calendar",
            "list_events",
            json!({"timeMin": "other"}),
        );
        assert!(tool_results_from_stream(&stream, &[other_args]).0[0].is_err());
        let other_tool = call("Gmail", "search_threads", json!({}));
        assert!(tool_results_from_stream(&stream, &[other_tool]).0[0].is_err());
        let a = claude_args(std::slice::from_ref(&c));
        let after = |flag: &str| a[a.iter().position(|x| x == flag).unwrap() + 1].clone();
        assert_eq!(after("--allowedTools"), format!("ToolSearch,{}", c.full()));
        assert_eq!(after("--tools"), "ToolSearch");
    }

    #[test]
    fn batch_takes_each_result_by_its_tool_use_id() {
        let stream = fixture("claude_batch.jsonl");
        let calls = [
            call(
                "Google Calendar",
                "list_events",
                json!({"orderBy": "startTime"}),
            ),
            call("Linear", "list_issues", json!({"assignee": "me"})),
            call("Gmail", "search_threads", json!({"query": "is:unread"})),
            call(
                "Linear",
                "list_issues",
                json!({"assignee": "me", "state": "Done"}),
            ),
            call("Gmail", "list_labels", json!({})),
        ];
        let (results, cost) = tool_results_from_stream(&stream, &calls);
        assert_eq!(cost, Some(0.0123));
        let text = |i: usize| {
            results[i].as_ref().unwrap()["content"][0]["text"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert!(
            text(0).contains("Planning"),
            "calendar result, though it arrived last"
        );
        assert!(text(1).contains("ENG-1"));
        assert!(text(2).contains("threads"));
        assert_eq!(
            results[2].as_ref().unwrap()["isError"],
            true,
            "the tool's own error flag is kept"
        );
        let err = results[3].as_ref().unwrap_err().to_string();
        assert!(err.contains("different arguments"), "{err}");
        assert!(
            results[4]
                .as_ref()
                .unwrap_err()
                .to_string()
                .contains("did not call")
        );
        let a = claude_args(&calls);
        let allowed = &a[a.iter().position(|x| x == "--allowedTools").unwrap() + 1];
        assert_eq!(
            allowed,
            "ToolSearch,mcp__claude_ai_Google_Calendar__list_events,mcp__claude_ai_Linear__list_issues,\
             mcp__claude_ai_Gmail__search_threads,mcp__claude_ai_Gmail__list_labels",
            "each tool allowed once"
        );
    }
}
