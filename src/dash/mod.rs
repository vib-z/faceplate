//! Dashboards: several MCP sources drawn as native terminal panels, refreshed
//! together, with confirmed actions. `spec` reads the file, `mapping` and
//! `model` turn results into panel data, `ui` is the screen; this module owns
//! the cache, the refresh and action runs, `dash check`, and the event loop.

pub mod blocks;
pub mod cards;
pub mod charts_model;
pub mod charts2_model;
pub mod collab;
pub mod command;
mod follow;
pub mod gallery;
pub mod images;
pub mod inspect;
pub mod layout;
pub mod library;
pub mod mapping;
pub mod model;
pub mod motion2;
pub mod plots;
pub mod spec;
pub mod ui;

use anyhow::{Context, Result, bail};
use crossterm::event;
use ratatui::{Terminal, backend::TestBackend};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use serde_json::value::{RawValue, to_raw_value};
use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use crate::theme::{Palette, Preset};
use crate::views::{self, ConnectorCall};
use spec::{Action, Dashboard, Fetch, Via};
use ui::{Dash, Effect, Fetched, Popup, SourceState};

pub fn dashboards_dir() -> PathBuf {
    views::config_dir().join("dashboards")
}

/// `NAME` (in the dashboards folder) or a path to a `.toml` file.
pub fn spec_path(name: &str) -> Result<(String, PathBuf)> {
    if name.ends_with(".toml") || name.contains('/') {
        let p = PathBuf::from(name);
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| views::valid_name(s))
            .context("the spec file's name must be 1-64 letters, digits, - or _")?;
        return Ok((stem, p));
    }
    if !views::valid_name(name) {
        bail!("dashboard name must be 1-64 letters, digits, - or _");
    }
    Ok((
        name.to_string(),
        dashboards_dir().join(format!("{name}.toml")),
    ))
}

pub fn load(name: &str) -> Result<(String, Dashboard)> {
    let (name, path) = spec_path(name)?;
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("no dashboard {name} ({})", path.display()))?;
    let mut dash = Dashboard::parse(&text).with_context(|| format!("{}", path.display()))?;
    // Absolute once: a command's path and its working folder both start here.
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
    dash.dir = std::path::absolute(dir.unwrap_or(Path::new(".")))?;
    dash.spec = std::fs::canonicalize(&path)?;
    spec_is_utf8(&dash)?;
    let saved = read_cache(&name, &dash).filters;
    dash.filters.restore(&saved);
    blocks::apply(&mut dash, None);
    for s in &mut dash.sources {
        prepare(s, &dash.dir);
    }
    Ok((name, dash))
}

/// An exec source's command, or the command that starts a source's MCP
/// server, resolved once against the spec's folder. The question shows this
/// record, the owner's yes names it, and it is what runs: nothing looks the
/// program up again.
pub(super) fn prepare(s: &mut spec::Source, dir: &Path) {
    let argv = match &s.fetch {
        Fetch::Exec(argv) => argv,
        Fetch::Tool { via: Via::Mcp(crate::mcp::Target::Stdio { command }), .. } => command,
        _ => return,
    };
    s.run = Some(command::Command::resolve(argv, dir).map_err(|e| format!("{e:#}")));
}

// ---------------------------------------------------------------------------
// Cache: the latest and the previous result of each source
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Serialize, Deserialize)]
struct CacheFile {
    /// The spec file these results belong to; another's are not read.
    #[serde(default)]
    spec: String,
    sources: BTreeMap<String, CachedSource>,
    /// Each board filter's chosen value, by id.
    #[serde(default)]
    filters: BTreeMap<String, String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct CachedSource {
    /// What was called; a result for other arguments is dropped.
    #[serde(default)]
    call: String,
    now: Option<Fetched>,
    prev: Option<Fetched>,
}

/// One file per spec file: two dashboards named alike in different folders
/// never share results.
fn cache_file(name: &str, dash: &Dashboard) -> PathBuf {
    // FNV-1a: stable across Rust releases, unlike the std hasher.
    let hash = dash
        .spec
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        });
    views::cache_dir().join(format!("dash-{name}-{hash:016x}.json"))
}

/// What a source reads or runs, resolved: a file's path; a command's
/// program as found on PATH, its working folder and each argument; a tool,
/// its server and arguments. JSON, so no two keep the same text.
fn source_key(s: &spec::Source, dir: &Path) -> String {
    let path = |p: &Path| p.to_string_lossy().into_owned();
    let v = match &s.fetch {
        Fetch::File(p) => {
            let p = dir.join(p);
            let p = std::fs::canonicalize(&p).unwrap_or(p);
            // Not UTF-8: quoted with each odd byte escaped, so two files never
            // share a key (a canonical path starts with '/', never a quote).
            json!({ "file": p.to_str().map_or_else(|| format!("{p:?}"), str::to_string) })
        }
        Fetch::Exec(argv) => match &s.run {
            // Lossless: `Command::resolve` refuses a folder that is not UTF-8.
            Some(Ok(c)) => {
                json!({ "exec": { "program": c.program, "cwd": path(&c.cwd), "args": c.args } })
            }
            _ => json!({ "exec": { "unresolved": argv, "cwd": path(dir) } }),
        },
        Fetch::Tool { via, tool, args } => {
            let via = match via {
                Via::Connector(server) => json!({ "connector": server }),
                Via::Mcp(crate::mcp::Target::Stdio { command }) => json!({ "command": command }),
                Via::Mcp(crate::mcp::Target::Http { url }) => json!({ "url": url }),
                Via::Exec => json!("exec"),
            };
            json!({ "tool": tool, "via": via, "args": args })
        }
        Fetch::Agents(r) => json!({ "builtin": r.describe() }),
    };
    v.to_string()
}

/// A board fed only by the agent sessions keeps no cache file: it neither
/// writes one nor reads one (nor resolves the cache folder).
fn uncached(dash: &Dashboard) -> bool {
    !dash.sources.is_empty() && dash.sources.iter().all(|s| matches!(s.fetch, Fetch::Agents(_)))
}

fn read_cache(name: &str, dash: &Dashboard) -> CacheFile {
    if uncached(dash) {
        return CacheFile::default();
    }
    std::fs::read_to_string(cache_file(name, dash))
        .ok()
        .and_then(|t| serde_json::from_str::<CacheFile>(&t).ok())
        .filter(|c| c.spec == dash.spec.to_string_lossy())
        .unwrap_or_default()
}

pub(super) fn cached_states(name: &str, dash: &Dashboard) -> Vec<SourceState> {
    let mut cache = read_cache(name, dash);
    dash.sources
        .iter()
        .map(|s| {
            let c = cache
                .sources
                .remove(&s.id)
                .filter(|c| c.call == source_key(s, &dash.dir))
                // Session titles and prompts are never read back from a cache.
                .filter(|_| !matches!(s.fetch, Fetch::Agents(_)))
                .unwrap_or_default();
            SourceState {
                now: c.now,
                prev: c.prev,
                ..Default::default()
            }
        })
        .collect()
}

/// The cache is a convenience: failing to write it never fails a read, but
/// the owner hears of it once, since saved filters live there too. In the
/// terminal board it is a toast (and in `@`); elsewhere one stderr line.
fn save_cache(name: &str, d: &mut Dash, in_board: bool) {
    let Err(e) = write_cache(name, &d.dash, &d.sources) else {
        return;
    };
    if std::mem::replace(&mut d.cache_told, true) {
        return;
    }
    let line = format!("cache not saved: {e:#}; saved filters may be lost");
    if in_board {
        d.tell(line);
    } else {
        eprintln!("{line}");
    }
}

fn write_cache(name: &str, dash: &Dashboard, states: &[SourceState]) -> Result<()> {
    if uncached(dash) {
        return Ok(());
    }
    let file = CacheFile {
        spec: dash.spec.to_string_lossy().into_owned(),
        sources: dash
            .sources
            .iter()
            .zip(states)
            // Session titles and prompts stay in memory, never in the cache.
            .filter(|(s, _)| !matches!(s.fetch, Fetch::Agents(_)))
            .map(|(s, st)| {
                (
                    s.id.clone(),
                    CachedSource {
                        call: source_key(s, &dash.dir),
                        now: st.now.clone(),
                        prev: st.prev.clone(),
                    },
                )
            })
            .collect(),
        filters: dash.filters.saved(),
    };
    views::write_json(&cache_file(name, dash), &file)
}

// ---------------------------------------------------------------------------
// The owner's "these connector tools only read" answers
// ---------------------------------------------------------------------------

#[cfg(test)]
thread_local! {
    /// A test's own answers file, so tests never read or write the owner's.
    static ANSWERS: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn read_only_file() -> PathBuf {
    #[cfg(test)]
    if let Some(p) = ANSWERS.with(|a| a.borrow().clone()) {
        return p;
    }
    views::config_dir().join("read-only.json")
}

/// What the owner confirms before a source runs: a connector tool by name;
/// a prepared command, or the command that starts an MCP server, by its
/// program's path, its folder and every argument, so a changed command asks
/// again. A command that cannot run asks nothing: it fails with its reason.
/// A server at a URL starts nothing here and asks nothing.
/// A board of one's own that reads the agent sessions is confirmed by its
/// spec file; the board built into the binary (`faceplate agents`) asks nothing.
fn trust_label(s: &spec::Source, dash: &Dashboard) -> Option<Approval> {
    match &s.fetch {
        Fetch::Exec(_) => {
            matches!(s.run, Some(Ok(_))).then(|| Approval::Exec(source_key(s, &dash.dir)))
        }
        Fetch::Agents(_) => (!crate::agents::stock(dash)).then(|| agents_label(dash)),
        Fetch::Tool { via: Via::Mcp(crate::mcp::Target::Stdio { .. }), .. } => match &s.run {
            Some(Ok(c)) => Some(server_label(c)),
            _ => None,
        },
        Fetch::Tool { via: Via::Connector(server), tool, .. } => {
            Some(Approval::Connector { server: server.clone(), tool: tool.clone() })
        }
        _ => None,
    }
}

/// The yes that lets a board start an MCP server from this command.
fn server_label(c: &command::Command) -> Approval {
    // Lossless: `Command::resolve` refuses a folder that is not UTF-8.
    let cwd = c.cwd.to_string_lossy();
    Approval::Mcp(json!({ "program": c.program, "cwd": cwd, "args": c.args }).to_string())
}

/// The one door a board's MCP server opens by, for sources and actions
/// alike. A URL connects as written. A command starts only as it was
/// resolved (that program, in that folder, with those arguments) and only
/// once the owner said yes to exactly that; otherwise nothing starts.
fn board_server(
    target: &crate::mcp::Target,
    run: Option<&Result<command::Command, String>>,
) -> Result<(crate::mcp::Target, Option<PathBuf>), String> {
    use crate::mcp::Target;
    let Target::Stdio { command } = target else {
        return Ok((target.clone(), None));
    };
    match run {
        Some(Ok(c)) if confirmed().contains(&server_label(c)) => {
            let argv = std::iter::once(c.program.clone()).chain(c.args.iter().cloned()).collect();
            Ok((Target::Stdio { command: argv }, Some(c.cwd.clone())))
        }
        Some(Ok(_)) => Err(NOT_CONFIRMED.into()),
        Some(Err(e)) => Err(format!("starting {}: {e}", command[0])),
        None => Err(format!("starting {}: the command was never prepared", command[0])),
    }
}

fn agents_label(dash: &Dashboard) -> Approval {
    // Lossless: `spec_is_utf8` refuses a sessions board whose path is not UTF-8.
    Approval::Agents(dash.spec.to_string_lossy().into_owned())
}

/// A board that reads the sessions is confirmed by its spec file's path, and
/// two paths that are not UTF-8 could read as the same text: such a board
/// does not open, as a command in such a folder never runs.
fn spec_is_utf8(dash: &Dashboard) -> Result<()> {
    if dash.sources.iter().any(|s| matches!(s.fetch, Fetch::Agents(_))) {
        command::utf8(&dash.spec, "the board")?;
    }
    Ok(())
}

/// One yes the owner gave, typed by what it lets run, so no answer for one
/// kind of source can ever stand for another: a connector named `agents` or
/// `exec` is still only a connector, and a command's yes never starts an MCP
/// server, nor a server's runs a command. A connector's yes names both the
/// server and the tool.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
enum Approval {
    Connector { server: String, tool: String },
    Exec(String),
    Agents(String),
    /// An MCP server a board starts from a command: its program's path,
    /// folder and arguments.
    Mcp(String),
}

impl Approval {
    fn saved_entry(&self) -> serde_json::Result<Box<RawValue>> {
        // v0.1.1 can read the joined label when the separator is unambiguous.
        if let Self::Connector { server, tool } = self
            && !server.contains(' ')
            && !tool.contains(' ')
        {
            return to_raw_value(&json!({ "connector": format!("{server} {tool}") }));
        }
        to_raw_value(self)
    }
}

/// An entry of the answers file. Older connector answers joined their names
/// with a single space, either in a typed entry or in a bare string.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Saved {
    Typed(Approval),
    LegacyConnector { connector: String },
    Bare(String),
}

impl Saved {
    fn approval(self) -> Option<Approval> {
        let label = match self {
            Self::Typed(a) => return Some(a),
            Self::LegacyConnector { connector } => connector,
            Self::Bare(label) => {
                // A bare "exec <JSON object>" was reserved for commands.
                // Keep that distinction even when the command key is malformed.
                if let Some(key) = label.strip_prefix("exec ")
                    && key.trim_start().starts_with('{')
                    && serde_json::from_str::<serde::de::IgnoredAny>(key).is_ok()
                {
                    serde_json::from_str::<ExecKey>(key).ok()?;
                    return Some(Approval::Exec(key.to_string()));
                }
                label
            }
        };
        let (server, tool) = label.split_once(' ')?;
        if tool.contains(' ') {
            return None;
        }
        Some(Approval::Connector { server: server.into(), tool: tool.into() })
    }
}

/// A prepared command (an exec source's, or a server's) as the question
/// shows it, one value a line, as an exec action's confirm does: the folder,
/// the program, then each argument, in quotes with tabs and newlines written out.
fn command_lines(s: &spec::Source) -> Option<Vec<String>> {
    match &s.run {
        Some(Ok(c)) => Some(c.lines()),
        _ => None,
    }
}

fn confirmed() -> Vec<Approval> {
    confirmed_in(&read_only_file())
}

fn confirmed_in(path: &Path) -> Vec<Approval> {
    read_approvals(path).0
}

fn read_approvals(path: &Path) -> (Vec<Approval>, Vec<Box<RawValue>>) {
    let entries: Vec<Box<RawValue>> = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let mut all = Vec::new();
    let mut unrecognised = Vec::new();
    for entry in entries {
        match serde_json::from_str::<Saved>(entry.get()) {
            Ok(saved) => all.extend(saved.approval()),
            // Keep the original JSON, including any fields we cannot decode.
            Err(_) => unrecognised.push(entry),
        }
    }
    let all = match views::moved_config() {
        Some((old, new)) => carry_over(all, &old, &new),
        None => all,
    };
    (all, unrecognised)
}

/// A command confirmed before the rename names its folder under the old
/// config path. The move left that path as a link to the new folder, so the
/// same program, arguments and folder keep their yes under the new path.
/// Only the folder and the program move, and only when they lie under the
/// old path; every argument stays byte for byte. A key that does not read
/// as a resolved command carries nothing.
fn carry_over(mut all: Vec<Approval>, old: &str, new: &str) -> Vec<Approval> {
    let carried: Vec<Approval> = all
        .iter()
        .filter_map(|a| match a {
            Approval::Exec(c) => moved_exec(c, old, new).map(Approval::Exec),
            _ => None,
        })
        .filter(|a| !all.contains(a))
        .collect();
    all.extend(carried);
    all
}

// The stored key uses named fields. These struct variants require objects
// and reject duplicate, missing and unknown fields.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum ExecKey {
    Object { exec: ExecFields },
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum ExecFields {
    Object { program: String, cwd: String, args: Vec<String> },
}

/// An exec key with its folder or program moved from `old` to `new`, built
/// as `source_key` builds it; nothing when neither lies under `old`.
fn moved_exec(key: &str, old: &str, new: &str) -> Option<String> {
    let ExecKey::Object { exec: ExecFields::Object { program, cwd, args } } =
        serde_json::from_str(key).ok()?;
    // Under `old` and plain below it: no "." or "..", which could leave it.
    let under = |p: &str| -> Option<String> {
        let rest = p.strip_prefix(old)?;
        let plain = Path::new(rest).components().all(|c| {
            matches!(c, std::path::Component::RootDir | std::path::Component::Normal(_))
        });
        (rest.is_empty() || rest.starts_with('/') && plain).then(|| format!("{new}{rest}"))
    };
    let (p, c) = (under(&program), under(&cwd));
    if p.is_none() && c.is_none() {
        return None;
    }
    let program = p.unwrap_or(program);
    let cwd = c.unwrap_or(cwd);
    Some(json!({ "exec": { "program": program, "cwd": cwd, "args": args } }).to_string())
}

/// Saves typed answers and carries unrecognised entries through unchanged.
fn remember_read_only(yes: &[Approval]) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;

    let path = read_only_file();
    std::fs::create_dir_all(path.parent().context("no approval store directory")?)?;
    // Renaming the answers file changes its inode. Lock its stable sibling.
    let lock = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path.with_extension("lock"))
        .context("opening the approval store lock")?;
    lock.lock().context("locking the approval store")?;

    let (mut all, unrecognised) = read_approvals(&path);
    for a in yes {
        if !all.contains(a) {
            all.push(a.clone());
        }
    }
    let mut entries = all.iter().map(Approval::saved_entry).collect::<serde_json::Result<Vec<_>>>()?;
    entries.extend(unrecognised);
    views::write_json(&path, &entries)
}

/// Connector, command and command-server sources among `ids` the owner has
/// not confirmed.
fn unconfirmed(dash: &Dashboard, ids: &[usize]) -> Vec<usize> {
    let yes = confirmed();
    ids.iter()
        .copied()
        .filter(|i| trust_label(&dash.sources[*i], dash).is_some_and(|l| !yes.contains(&l)))
        .collect()
}

pub(crate) const NOT_CONFIRMED: &str = "not confirmed read-only: press r to be asked again";
/// Without a terminal (`--print`, `--json`, follow, `dash check`) nothing asks.
const NOT_OPENED: &str = "not confirmed: open it once and press y";

// ---------------------------------------------------------------------------
// Refresh and actions
// ---------------------------------------------------------------------------

pub enum Msg {
    Fetched(usize, Fetched),
    Failed(usize, String),
    Note(String),
    ActionDone {
        action: usize,
        result: Result<Value, String>,
    },
}

const EXEC_TIMEOUT: Duration = Duration::from_secs(20);

/// The most a file or a command's output may hold.
pub(crate) const MAX_READ: u64 = 8 << 20;

/// A file or command source's data, wrapped as a tool result whose text the
/// mapping reads (JSON, or text with pipe tables). A command runs as it was
/// prepared when the spec loaded.
async fn fetch_local(s: &spec::Source, dir: &Path) -> Result<Value> {
    match &s.fetch {
        // Off the runtime's workers: a slow disk never holds a fetch thread.
        Fetch::File(p) => {
            let (path, shown) = (dir.join(p), p.display().to_string());
            let root = s.filled.then(|| dir.to_path_buf());
            let text = tokio::task::spawn_blocking(move || {
                let root = root.as_deref().map(|r| (r, "a file path filled from a filter"));
                read_file(&path, &shown, root, MAX_READ, "file sources read")
            })
                .await
                .context("the file read stopped")??;
            Ok(json!({"content": [{"type": "text", "text": text}]}))
        }
        Fetch::Exec(argv) => match &s.run {
            Some(Ok(c)) => run_command(c, &argv[0]).await,
            Some(Err(e)) => bail!("running {}: {e}", argv[0]),
            None => bail!("running {}: the command was never prepared", argv[0]),
        },
        Fetch::Agents(r) => {
            let r = r.clone();
            tokio::task::spawn_blocking(move || r.result())
                .await
                .context("the session read stopped")?
        }
        Fetch::Tool { .. } => bail!("not a file or command source"),
    }
}

/// A prepared command run without a shell; its stdout is the result, up to
/// 8 MB and 20 seconds. `name` is how errors call it.
async fn run_command(c: &command::Command, name: &str) -> Result<Value> {
    let mut cmd = tokio::process::Command::new(&c.program);
    cmd.args(&c.args)
        .current_dir(&c.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd.spawn().with_context(|| format!("running {}", name))?;
    let (Some(mut stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        bail!("running {}: no output pipes", name);
    };
    // Stdout up to the cap; a child that prints more is stopped then.
    let run = async {
        use tokio::io::AsyncReadExt;
        let errs = tokio::spawn(async move {
            let mut e = vec![];
            let _ = stderr.take(MAX_READ).read_to_end(&mut e).await;
            e
        });
        let mut out = vec![];
        (&mut stdout)
            .take(MAX_READ + 1)
            .read_to_end(&mut out)
            .await?;
        if out.len() as u64 > MAX_READ {
            let _ = child.kill().await;
            bail!(
                "{} printed over 8 MB and was stopped; sources read up to 8 MB",
                name
            );
        }
        let status = child.wait().await?;
        Ok((status, out, errs.await.unwrap_or_default()))
    };
    let (status, stdout, stderr) = tokio::time::timeout(EXEC_TIMEOUT, run)
        .await
        .map_err(|_| anyhow::anyhow!("{} ran past 20s and was stopped", name))?
        .with_context(|| format!("running {}", name))?;
    let out = std::process::Output {
        status,
        stdout,
        stderr,
    };
    if !out.status.success() {
        let err = crate::translate::clean(String::from_utf8_lossy(&out.stderr).trim());
        let tail: String = {
            let chars: Vec<char> = err.chars().collect();
            chars[chars.len().saturating_sub(300)..].iter().collect()
        };
        bail!(
            "{} failed ({}): {}",
            name,
            out.status,
            tail.replace('\n', " ")
        );
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    Ok(json!({"content": [{"type": "text", "text": text}]}))
}

/// A file source's text. Links are followed: a source reads what its owner
/// names. The file a path leads to passes the same no-secrets name check as
/// the spec's spelling, and only a regular file is read: a pipe or a device
/// is refused before anything waits on it. A path filled from a filter must
/// lead inside `root`, the board's folder, links and all. Each refusal
/// starts with `shown`, the path as written, and the reason, and ends with
/// the full paths, so a narrow footer still shows why.
fn read_file(path: &Path, shown: &str, root: Option<(&Path, &str)>, cap: u64, who: &str) -> Result<String> {
    read_real(&resolve(path, shown, root)?, shown, cap, who)
}

/// Where `path` leads, links and all, checked: inside `root` when given,
/// and with no secret-looking name.
fn resolve(path: &Path, shown: &str, root: Option<(&Path, &str)>) -> Result<PathBuf> {
    let failed = |e: std::io::Error, p: &Path| anyhow::anyhow!("{shown}: {e} ({})", p.display());
    let real = std::fs::canonicalize(path).map_err(|e| failed(e, path))?;
    if let Some((root, rule)) = root
        && !real.starts_with(std::fs::canonicalize(root).map_err(|e| failed(e, root))?)
    {
        bail!(
            "{shown} leads outside the board's folder, where {rule} must stay: {} is {}",
            path.display(),
            real.display()
        );
    }
    let name = real
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    if views::looks_secret(&name) {
        bail!("{shown} leads to {name:?}, which looks like it holds a secret, and dashboards never read secrets");
    }
    Ok(real)
}

/// The text of a file `resolve` checked, opened without following a link
/// or waiting on a pipe; the opened file itself must be a regular file.
fn read_real(real: &Path, shown: &str, cap: u64, who: &str) -> Result<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let failed = |e: std::io::Error| anyhow::anyhow!("{shown}: {e} ({})", real.display());
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(real)
        .map_err(failed)?;
    if !file.metadata().map_err(failed)?.is_file() {
        bail!("{shown} is not a regular file (a pipe or a device), so it is not read");
    }
    let mut text = String::new();
    file.take(cap + 1).read_to_string(&mut text).map_err(failed)?;
    if text.len() as u64 > cap {
        let mb = cap >> 20;
        bail!("{shown} is over {mb} MB; {who} up to {mb} MB");
    }
    Ok(text)
}

/// The reader reads up to 1 MB.
const MAX_MARKDOWN: u64 = 1 << 20;

/// A `.md` file for the reader, read fresh: the path from `dir` (the spec's
/// folder), absolute, or under `~`, with a file source's checks: no secret
/// name, a regular file only, and up to 1 MB. With `root`, the board's
/// folder, it must lead inside it, links and all, as a data-filled `file`
/// source must. Returns where it is.
pub(crate) fn read_markdown(dir: &Path, spelled: &str, root: Option<&Path>) -> Result<(PathBuf, String)> {
    if !ui::links::is_md(spelled) {
        bail!("{spelled} is not a .md file, and the reader reads only those");
    }
    if views::looks_secret(spelled) {
        bail!("{spelled} looks like it holds a secret, and dashboards never read secrets");
    }
    let path = dir.join(spec::expand_home(spelled));
    let real = resolve(&path, spelled, root.map(|r| (r, "a path from data or a shown file")))?;
    // The name the path leads to must be a .md file too.
    let name = real.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    if !ui::links::is_md(&name) {
        bail!("{spelled} leads to {name}, not a .md file, and the reader reads only those");
    }
    let text = read_real(&real, spelled, MAX_MARKDOWN, "the reader reads")?;
    Ok((path, text))
}

/// Direct sources in parallel through rmcp, files and commands in parallel,
/// every connector source in one `claude -p` run.
fn spawn_refresh(rt: &tokio::runtime::Runtime, dash: &Dashboard, ids: &[usize], tx: &Sender<Msg>) {
    let mut calls: Vec<(usize, ConnectorCall)> = vec![];
    for &i in ids {
        let s = &dash.sources[i];
        match &s.fetch {
            Fetch::Tool {
                via: Via::Mcp(target),
                tool,
                args,
            } => {
                let (target, cwd) = match board_server(target, s.run.as_ref()) {
                    Ok(t) => t,
                    Err(e) => {
                        let _ = tx.send(Msg::Failed(i, e));
                        continue;
                    }
                };
                let (tool, args, tx) = (tool.clone(), args.clone(), tx.clone());
                rt.spawn(async move {
                    let msg = match crate::mcp::call_read_only(&target, cwd.as_deref(), &tool, &args).await {
                        Ok(result) => Msg::Fetched(
                            i,
                            Fetched {
                                at: views::now(),
                                result,
                            },
                        ),
                        Err(e) => Msg::Failed(i, format!("{e:#}")),
                    };
                    let _ = tx.send(msg);
                });
            }
            Fetch::Tool {
                via: Via::Connector(server),
                tool,
                args,
            } => calls.push((
                i,
                ConnectorCall {
                    server: server.clone(),
                    tool: tool.clone(),
                    args: args.clone(),
                },
            )),
            Fetch::File(_) | Fetch::Exec(_) | Fetch::Agents(_) | Fetch::Tool { via: Via::Exec, .. } => {
                let (s, dir, tx) = (s.clone(), dash.dir.clone(), tx.clone());
                rt.spawn(async move {
                    let msg = match fetch_local(&s, &dir).await {
                        Ok(result) => Msg::Fetched(
                            i,
                            Fetched {
                                at: views::now(),
                                result,
                            },
                        ),
                        Err(e) => Msg::Failed(i, format!("{e:#}")),
                    };
                    let _ = tx.send(msg);
                });
            }
        }
    }
    if calls.is_empty() {
        return;
    }
    let tx = tx.clone();
    rt.spawn_blocking(move || {
        let only: Vec<ConnectorCall> = calls.iter().map(|(_, c)| c.clone()).collect();
        match views::run_connectors(&only) {
            Ok((results, cost)) => {
                for ((i, _), r) in calls.iter().zip(results) {
                    let _ = tx.send(match r {
                        Ok(result) => Msg::Fetched(
                            *i,
                            Fetched {
                                at: views::now(),
                                result,
                            },
                        ),
                        Err(e) => Msg::Failed(*i, format!("{e:#}")),
                    });
                }
                let cost = cost.map_or(String::new(), |c| format!(" (${c:.4})"));
                let _ = tx.send(Msg::Note(format!(
                    "{} connector source{} refreshed in 1 claude -p run{cost}",
                    calls.len(),
                    if calls.len() == 1 { "" } else { "s" }
                )));
            }
            Err(e) => {
                for (i, _) in &calls {
                    let _ = tx.send(Msg::Failed(*i, format!("{e:#}")));
                }
            }
        }
    });
}

fn spawn_action(
    rt: &tokio::runtime::Runtime,
    index: usize,
    action: &Action,
    args: Value,
    command: Option<command::Command>,
    unprepared: Option<String>,
    tx: &Sender<Msg>,
) {
    let tx = tx.clone();
    match &action.via {
        Via::Connector(server) => {
            let call = ConnectorCall {
                server: server.clone(),
                tool: action.tool.clone(),
                args,
            };
            rt.spawn_blocking(move || {
                let result = views::run_connectors(std::slice::from_ref(&call))
                    .and_then(|(mut r, _)| r.remove(0))
                    .map_err(|e| format!("{e:#}"));
                let _ = tx.send(Msg::ActionDone {
                    action: index,
                    result,
                });
            });
        }
        Via::Mcp(target) => {
            let run = command.ok_or_else(|| {
                unprepared.unwrap_or_else(|| "its program could not be found when the confirm opened".into())
            });
            let server = board_server(target, Some(&run));
            let tool = action.tool.clone();
            rt.spawn(async move {
                let result = match server {
                    Ok((target, cwd)) => crate::mcp::call_once(&target, cwd.as_deref(), &tool, &args)
                        .await
                        .map_err(|e| format!("{e:#}")),
                    Err(e) => Err(e),
                };
                let _ = tx.send(Msg::ActionDone {
                    action: index,
                    result,
                });
            });
        }
        Via::Exec => {
            // The command the confirm showed: an absolute program and folder.
            rt.spawn(async move {
                let result = match command {
                    Some(c) => run_command(&c, &c.program)
                        .await
                        .map_err(|e| format!("{e:#}")),
                    None => Err("no command was confirmed".into()),
                };
                let _ = tx.send(Msg::ActionDone {
                    action: index,
                    result,
                });
            });
        }
    }
}

/// An exec action's filled args as argv: strings as they are, other values
/// as they print.
pub fn exec_argv(args: &Value) -> Vec<String> {
    args.as_array()
        .map(|a| a.iter().map(exec_arg).collect())
        .unwrap_or_default()
}

fn exec_arg(v: &Value) -> String {
    v.as_str().map_or_else(|| mapping::display(v, &mapping::NumFmt::default()), String::from)
}

fn result_lines(result: &Value) -> Vec<String> {
    match mapping::data_root(result) {
        Value::String(s) => s.lines().map(crate::translate::clean).collect(),
        Value::Null => vec!["(no content)".into()],
        other => model::detail_lines(&other),
    }
}

/// Apply one message from a refresh or action run.
fn apply(d: &mut Dash, msg: Msg) {
    match msg {
        Msg::Fetched(i, f) => d.set_fetched(i, f),
        Msg::Failed(i, e) => d.set_failed(i, e),
        Msg::Note(n) => d.status = Some((n, false)),
        Msg::ActionDone { action, result } => {
            d.action_running = false;
            let label = d.dash.actions[action].label.clone();
            let a2ui = d.dash.actions[action].on.is_some();
            let (error, mut lines) = match &result {
                Ok(r) if a2ui => {
                    let lines = match mapping::data_root(r) {
                        Value::String(s) => s.lines().map(str::to_owned).collect(),
                        Value::Null => vec!["(no content)".into()],
                        other => model::detail_lines_with(&other, command::visible),
                    };
                    (r["isError"] == true, lines)
                }
                Ok(r) => (r["isError"] == true, result_lines(r)),
                Err(e) => (true, vec![e.clone()]),
            };
            if a2ui {
                for line in &mut lines {
                    *line = format!("│ {}", command::visible(line));
                }
            }
            d.status = Some((
                format!("{label}: {}", if error { "failed" } else { "done" }),
                error,
            ));
            d.popup = Some(Popup::Result {
                title: format!("{label} · {}", if error { "failed" } else { "done" }),
                lines,
                error,
                scroll: 0,
            });
        }
    }
}

/// Start refreshing `ids`; connector and command sources not yet confirmed
/// ask first (in a terminal) or fail (in `--print`). The question covers
/// every source of the board still unconfirmed, so a board asks once. A
/// source already fetching is skipped, so fetches of one source never stack.
fn start_refresh(
    d: &mut Dash,
    rt: &tokio::runtime::Runtime,
    tx: &Sender<Msg>,
    ids: Vec<usize>,
    pending: &mut Pending,
) {
    let ids: Vec<usize> = ids
        .into_iter()
        .filter(|i| !d.sources[*i].refreshing)
        .collect();
    if ids.is_empty() {
        return;
    }
    let ask = unconfirmed(&d.dash, &ids);
    if !ask.is_empty() && d.interactive && !d.print {
        let every: Vec<usize> = (0..d.dash.sources.len()).collect();
        let ask = unconfirmed(&d.dash, &every);
        let mut tools: Vec<String> = ask
            .iter()
            .filter_map(|i| match &d.dash.sources[*i].fetch {
                Fetch::Tool { via: Via::Connector(server), tool, .. } => {
                    Some(format!("{} {}", command::quoted(server), command::quoted(tool)))
                }
                _ => None,
            })
            .collect();
        tools.sort();
        tools.dedup(); // one line per tool, however many sources call it
        let (mut commands, mut servers): (Vec<Vec<String>>, Vec<Vec<String>>) = (vec![], vec![]);
        for i in &ask {
            let s = &d.dash.sources[*i];
            let Some(c) = command_lines(s) else { continue };
            let list = if matches!(s.fetch, Fetch::Exec(_)) { &mut commands } else { &mut servers };
            if !list.contains(&c) {
                list.push(c);
            }
        }
        let sessions = ask
            .iter()
            .any(|i| matches!(d.dash.sources[*i].fetch, Fetch::Agents(_)));
        let mut shown: Vec<Approval> = vec![];
        for l in ask.iter().filter_map(|i| trust_label(&d.dash.sources[*i], &d.dash)) {
            if !shown.contains(&l) {
                shown.push(l);
            }
        }
        let mut ids = ids;
        for i in ask {
            if !ids.contains(&i) {
                ids.push(i);
            }
        }
        *pending = Pending { ids, shown };
        d.popup = Some(Popup::ReadOnly {
            tools,
            commands,
            servers,
            sessions,
            scroll: 0,
            review: Default::default(),
        });
        return;
    }
    let run: Vec<usize> = ids.into_iter().filter(|i| !ask.contains(i)).collect();
    for i in ask {
        d.set_failed(i, NOT_OPENED.into());
    }
    launch(d, rt, tx, &run, false);
}

/// What waits on the read-only question: the sources to fetch after it,
/// and exactly the approvals it showed.
#[derive(Default)]
struct Pending {
    ids: Vec<usize>,
    shown: Vec<Approval>,
}

/// After the read-only question: a yes saves exactly what the question
/// showed, nothing else. Then every waiting source is checked against the
/// saved answers again: what is still not confirmed fails, the rest fetch.
fn resume(
    d: &mut Dash,
    rt: &tokio::runtime::Runtime,
    tx: &Sender<Msg>,
    pending: Pending,
    yes: bool,
) -> Result<()> {
    let Pending { ids, shown } = pending;
    if yes {
        remember_read_only(&shown)?;
    }
    let ask = unconfirmed(&d.dash, &ids);
    for i in &ask {
        d.set_failed(*i, NOT_CONFIRMED.into());
    }
    let run: Vec<usize> = ids.into_iter().filter(|i| !ask.contains(i)).collect();
    launch(d, rt, tx, &run, false);
    Ok(())
}

/// Every fetch starts here. A source already fetching is skipped, so two
/// fetches of one source never run at once. A live fetch shows no needle.
fn launch(d: &mut Dash, rt: &tokio::runtime::Runtime, tx: &Sender<Msg>, ids: &[usize], live: bool) {
    let mut run: Vec<usize> = vec![];
    for &i in ids {
        if !d.sources[i].refreshing && !run.contains(&i) {
            run.push(i);
        }
    }
    if live {
        d.start_live(&run);
    } else {
        d.start_refresh(&run);
    }
    spawn_refresh(rt, &d.dash, &run, tx);
}

/// Live sources whose interval has passed: fetched in the background, never
/// asking anything (an unconfirmed connector waits for the person's `r`).
fn start_live(d: &mut Dash, rt: &tokio::runtime::Runtime, tx: &Sender<Msg>) {
    let due = d.due(Instant::now());
    if due.is_empty() {
        return;
    }
    let ask = unconfirmed(&d.dash, &due);
    let run: Vec<usize> = due.into_iter().filter(|i| !ask.contains(i)).collect();
    launch(d, rt, tx, &run, true);
}

// ---------------------------------------------------------------------------
// Open
// ---------------------------------------------------------------------------

pub struct Options {
    pub theme: Option<Preset>,
    pub float: bool,
    pub print: bool,
    /// With `print`: JSON for agents instead of the drawn text.
    pub json: bool,
    /// With `json`: keep running and print a line each time panels change.
    pub follow: bool,
    pub width: u16,
    /// `--minimal`: minimal chrome, whatever the board says.
    pub minimal: bool,
    /// `--reveal`: what shows minimal chrome, whatever settings.toml says.
    pub reveal: Option<spec::Reveal>,
}

impl Options {
    /// The board's chrome and what reveals it. Chrome: `--minimal`, then the
    /// board's own `chrome =`, then settings.toml, then minimal. Reveal:
    /// `--reveal`, then settings.toml, then click. A printed board (`--print`,
    /// `--json`, `--follow`) keeps its frames unless one of them asks.
    pub(crate) fn board(&self, mut dash: Dashboard, s: crate::settings::Settings) -> (Dashboard, spec::Reveal) {
        dash.chrome = if self.minimal {
            spec::Chrome::Minimal
        } else if dash.chrome_given {
            dash.chrome
        } else {
            let snapshot = self.print || self.json || self.follow;
            s.mode.unwrap_or(if snapshot { spec::Chrome::Always } else { spec::Chrome::Minimal })
        };
        (dash, self.reveal.or(s.reveal).unwrap_or_default())
    }
}

pub fn open(name: &str, o: &Options) -> Result<()> {
    let (name, dash) = load(name)?;
    open_board(&name, dash, o)
}

/// A board already loaded: a spec file's, or one built into the binary.
pub fn open_board(name: &str, dash: Dashboard, o: &Options) -> Result<()> {
    let name = name.to_string();
    let palette = Palette::resolve(
        o.theme,
        &[&crate::theme::user_config()?, &dash.theme],
        o.float,
    )?;
    let cached = cached_states(&name, &dash);
    let (dash, reveal) = o.board(dash, crate::settings::load()?);
    let mut d = Dash::new(dash, palette, cached);
    d.reveal = reveal;
    d.print = o.print;
    d.interactive = !o.print && std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    images::prefetch(&d, false);
    if o.follow {
        return follow::run(&mut d, Some(&name), &mut std::io::stdout().lock(), follow::stdout_connected());
    }
    let rt = tokio::runtime::Runtime::new()?;
    let (tx, rx) = channel::<Msg>();
    let mut pending = Pending::default();

    if o.print {
        let stale = d.stale(views::now());
        start_refresh(&mut d, &rt, &tx, stale, &mut pending);
        while d.refreshing() {
            match rx.recv_timeout(Duration::from_secs(300)) {
                Ok(m) => apply(&mut d, m),
                Err(_) => break,
            }
        }
        save_cache(&name, &mut d, false);
        images::prefetch(&d, false);
        images::settle(Duration::from_secs(20));
        if o.json {
            println!("{}", serde_json::to_string_pretty(&json_view(&d))?);
        } else {
            println!("{}", print(&d, o.width));
        }
        return Ok(());
    }

    let stale = d.stale(views::now());
    if !stale.is_empty() {
        start_refresh(&mut d, &rt, &tx, stale, &mut pending);
    }
    let mut term = crate::ui::init_terminal();
    // Panels that open on cached data draw in once, as on their first data.
    d.enter();
    d.chrome_intro();
    if d.dash.panels.iter().any(|p| p.kind == spec::Kind::Image) {
        d.charts.picker = Some(images::probe());
    }
    let mut frames = ui::Frames::default();
    let mut title = ui::Title::default();
    let result = (|| -> Result<()> {
        loop {
            let mut fetched = false;
            while let Ok(m) = rx.try_recv() {
                frames.touch();
                fetched |= matches!(m, Msg::Fetched(..));
                apply(&mut d, m);
            }
            if fetched {
                save_cache(&name, &mut d, true);
                images::prefetch(&d, false);
            }
            start_live(&mut d, &rt, &tx);
            images::retry(&d);
            let state = if d.busy() {
                "working"
            } else if d.sources.iter().any(|s| s.error.is_some()) {
                "error"
            } else {
                "idle"
            };
            title.report(&d, state);
            // Draws only on change; idle writes nothing.
            frames.draw(&mut term, &d)?;
            if !event::poll(Duration::from_millis(100))? {
                continue;
            }
            // Everything already queued, then one draw: a swipe's dozens of
            // wheel ticks make one frame, not dozens behind the finger.
            let events = ui::scroll::drain(event::read()?)?;
            frames.touch();
            if !handle_events(&mut d, &rt, &tx, &mut pending, &events)? {
                return Ok(());
            }
        }
    })();
    crate::ui::restore_terminal();
    crate::rex::report("idle", None, None);
    title.restore();
    save_cache(&name, &mut d, false);
    result
}

fn handle_events(
    d: &mut Dash,
    rt: &tokio::runtime::Runtime,
    tx: &Sender<Msg>,
    pending: &mut Pending,
    events: &[event::Event],
) -> Result<bool> {
    // Each effect lands before the next event is handled, so a
    // refresh queued behind an action sees it running.
    let mut effect = |d: &mut Dash, effect: Effect| -> Result<bool> {
        match effect {
            Effect::Quit => return Ok(false),
            Effect::Refresh(ids) => {
                // Pictures are read again too, those of source-less panels included.
                images::prefetch(d, true);
                start_refresh(d, rt, tx, ids, pending)
            }
            Effect::ReadOnly(yes) => {
                resume(d, rt, tx, std::mem::take(pending), yes)?;
            }
            Effect::Copy(text) => d.status = Some((ui::copy(&text), false)),
            Effect::Run { action, args, command, unprepared } => {
                d.action_running = true;
                d.status = Some((format!("running {}…", d.dash.actions[action].label), false));
                let a = d.dash.actions[action].clone();
                // The confirm showed the server's command: its yes is the server's.
                if let (Via::Mcp(_), Some(c)) = (&a.via, &command) {
                    remember_read_only(&[server_label(c)])?;
                }
                spawn_action(rt, action, &a, args, command, unprepared, tx);
            }
        }
        Ok(true)
    };
    let (mut acted, mut quit, mut failed) = (false, false, None);
    let input = d.batch_with(
        events,
        Instant::now(),
        &mut |d, e| {
            acted = true;
            match effect(d, e) {
                Ok(go) => {
                    quit = !go;
                    go
                }
                Err(err) => {
                    failed = Some(err);
                    false
                }
            }
        },
    );
    if let Some(e) = failed {
        return Err(e);
    }
    if quit {
        return Ok(false);
    }
    // Back after a while (focus returns, or any input): refresh what
    // went stale. Wheel ticks and pointer moves are not input.
    if !acted && input && d.popup.is_none() && !d.busy() {
        let stale = d.stale(views::now());
        let quiet: Vec<usize> = stale
            .into_iter()
            .filter(|i| d.sources[*i].error.as_deref() != Some(NOT_CONFIRMED))
            .collect();
        if !quiet.is_empty() {
            effect(d, Effect::Refresh(quiet))?;
        }
    }
    Ok(true)
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Freshness {
    Fresh,
    Stale,
    VeryStale,
    Refreshing,
    Failed,
    Missing,
}

impl SourceState {
    /// A manual retry takes the corner until it finishes. A background
    /// fetch leaves the previous warning visible.
    fn health(&self, now: i64, every: Option<u64>, stale_after: u64) -> (Freshness, Option<u64>) {
        let age = self.now.as_ref().map(|f| now.abs_diff(f.at.min(now)));
        let state = if self.refreshing && !self.live {
            Freshness::Refreshing
        } else if self.error.is_some() {
            Freshness::Failed
        } else if let Some(secs) = age {
            let secs = u128::from(secs);
            let base = u128::from(every.unwrap_or(stale_after));
            let warn = if every.is_some() { 2 * base } else { base };
            if secs >= 5 * base {
                Freshness::VeryStale
            } else if secs >= warn {
                Freshness::Stale
            } else {
                Freshness::Fresh
            }
        } else {
            Freshness::Missing
        };
        (state, age)
    }
}

/// The dashboard for agents: every panel's data as values, its summary (the
/// line it draws when folded), its caption and error, and when each source
/// was fetched.
pub fn json_view(d: &Dash) -> Value {
    let now = views::now();
    let panels: Vec<Value> = d
        .dash
        .panels
        .iter()
        .zip(&d.panels)
        .enumerate()
        .map(|(i, (p, ps))| {
            let source_error = p.source.and_then(|s| d.sources[s].error.clone());
            // A picture's load is part of its panel: ready, loading or failed.
            let picture = match &ps.data {
                Ok(model::PanelData::Image { src, .. }) => Some(match images::get(&images::resolve(&d.dash.dir, src)) {
                    Some((images::Loaded::Ready(_), _)) => ("ready", None),
                    Some((images::Loaded::Failed(e), _)) => ("failed", Some(format!("{}: {e}", charts_model::short_src(src)))),
                    _ => ("loading", None),
                }),
                _ => None,
            };
            let error = match (&ps.data, source_error.clone()) {
                (Err(e), Some(s)) if e == "no data yet" => Some(s),
                (Err(e), _) => Some(e.clone()),
                (Ok(_), Some(s)) => Some(format!("refresh failed: {s}")),
                (Ok(_), None) => picture.as_ref().and_then(|p| p.1.clone()),
            };
            let mut data = ps.data.as_ref().ok().map(|data| data.json(&p.fmt));
            if let (Some(Value::Object(o)), Some((status, _))) = (&mut data, &picture) {
                o.insert("status".into(), json!(status));
            }
            if let (Some(Value::Object(o)), Ok(d)) = (&mut data, &ps.data) {
                o.extend(cards::table_json(p, d));
            }
            let mut o = json!({
                "id": p.id,
                "title": p.title,
                "kind": p.kind.name(),
                "data": data,
                "previous": ps.prev_number,
                "summary": d.panel_summary(i),
                "caption": d.caption_text(i),
                "error": error,
                "source_id": p.source.map(|s| &d.dash.sources[s].id),
                "source_error": source_error,
            });
            d.blocks_json(i, &mut o);
            o
        })
        .collect();
    let sources: Vec<Value> = d
        .dash
        .sources
        .iter()
        .zip(&d.sources)
        .map(|(s, st)| {
            let (freshness, age_seconds) = st.health(now, s.every, d.dash.stale_after_secs);
            json!({
                "id": s.id,
                "from": s.fetch.describe(),
                "fetched_at": st.now.as_ref().map(|f| f.at),
                "age": st.now.as_ref().map(|f| views::ago(now.saturating_sub(f.at))),
                "age_seconds": age_seconds,
                "has_data": st.now.is_some(),
                "freshness": freshness,
                "refresh_every": s.every,
                "error": st.error,
            })
        })
        .collect();
    // The agents source's own document: each session and the summary.
    let agents = d.dash.sources.iter().zip(&d.sources).find(|(s, _)| matches!(s.fetch, Fetch::Agents(_)));
    let agents = agents
        .and_then(|(_, st)| st.now.as_ref())
        .and_then(|f| f.result["content"][0]["text"].as_str())
        .and_then(|t| serde_json::from_str::<Value>(t).ok());
    let mut out = json!({
        "title": d.dash.title,
        "updated": d.oldest(),
        "age": d.oldest().map(|t| views::ago(now.saturating_sub(t))),
        "live_every": d.live_every(),
        "panels": panels,
        "sources": sources,
        "filters": d.filters_json(),
    });
    if let Some(a) = agents {
        out["agents"] = a;
    }
    out
}

/// Draw once as plain text, as tall as the dashboard needs.
pub fn print(d: &Dash, width: u16) -> String {
    // A snapshot shows every animation at rest, on its most informative frame.
    d.hold_still();
    let mut term =
        Terminal::new(TestBackend::new(width, d.screen_height(width))).expect("test backend");
    term.draw(|f| d.draw_snapshot(f)).expect("draw");
    print_buffer(term.backend().buffer())
}

pub fn print_buffer(buf: &ratatui::buffer::Buffer) -> String {
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| views::terminal_safe(buf[(x, y)].symbol()))
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------------------
// dash check
// ---------------------------------------------------------------------------

/// Validate a spec and dry-run every panel against the cache (seeded from
/// `ID=FILE` results first). Returns whether everything passed.
pub fn check(name: &str, seeds: &[String]) -> Result<bool> {
    check_to(name, seeds, &mut std::io::stdout().lock())
}

/// `check`, written to `out`. Every line is terminal-safe: a spec's or a
/// result's control characters are written out, never sent.
fn check_to(name: &str, seeds: &[String], out: &mut dyn std::io::Write) -> Result<bool> {
    macro_rules! say {
        ($($t:tt)*) => {
            writeln!(out, "{}", views::terminal_safe(&format!($($t)*)))?
        };
    }
    let (name, dash) = load(name)?;
    say!(
        "spec ok: {} ({} sources, {} panels, {} actions)",
        dash.title,
        dash.sources.len(),
        dash.panels.len(),
        dash.actions.len()
    );
    let mut states = cached_states(&name, &dash);
    let mut seeded = vec![false; dash.sources.len()];
    for seed in seeds {
        let (id, file) = seed.split_once('=').context("--seed takes ID=FILE")?;
        let i = dash
            .sources
            .iter()
            .position(|s| s.id == id)
            .with_context(|| format!("--seed: no source {id:?}"))?;
        let result: Value = serde_json::from_str(
            &std::fs::read_to_string(file).with_context(|| format!("reading {file}"))?,
        )
        .with_context(|| format!("{file} is not JSON"))?;
        let at = std::fs::metadata(file)?
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs() as i64;
        let st = &mut states[i];
        st.prev = st.now.take();
        st.now = Some(Fetched { at, result });
        seeded[i] = true;
    }
    // Files and confirmed commands are local: check runs them fresh. A
    // command the owner has not confirmed never runs here.
    let local: Vec<usize> = (0..dash.sources.len())
        .filter(|i| !seeded[*i] && !matches!(dash.sources[*i].fetch, Fetch::Tool { .. }))
        .collect();
    let ask = unconfirmed(&dash, &local);
    let mut ok = true;
    if !local.is_empty() {
        let rt = tokio::runtime::Runtime::new()?;
        for i in local {
            let s = &dash.sources[i];
            if ask.contains(&i) {
                say!("  --  source {:?}: {NOT_OPENED}", s.id);
                continue;
            }
            match rt.block_on(fetch_local(s, &dash.dir)) {
                Ok(result) => {
                    states[i].now = Some(Fetched {
                        at: views::now(),
                        result,
                    })
                }
                Err(e) => {
                    ok = false;
                    states[i].now = None;
                    say!("  ✕   source {:?}: {e:#}", s.id);
                }
            }
        }
    }
    for s in dash.sources.iter().filter(|s| s.every.is_some()) {
        say!(
            "  live  source {:?}: every {}",
            s.id,
            ui::fmt_every(s.every.unwrap_or(0))
        );
    }
    // A seed is a dry run: it never reaches the cache the dashboard opens from.
    for (i, p) in dash.panels.iter().enumerate() {
        let head = format!("panel {} {:?} ({:?})", i + 1, p.title, p.kind).to_lowercase();
        let Some(s) = p.source else {
            if let Ok(d @ model::PanelData::Image { .. }) = model::evaluate(p, None) {
                say!("  ok  {head}: {}", charts_model::summary(&d, &p.fmt));
                continue;
            }
            say!("  ok  {head}: static text");
            continue;
        };
        let Some(now) = &states[s].now else {
            say!(
                "  --  {head}: no cached result for source {:?} yet (pass --seed {}=FILE, or open the dashboard)",
                dash.sources[s].id, dash.sources[s].id
            );
            continue;
        };
        let data = match model::evaluate(p, Some(&now.result)) {
            Ok(d) => d,
            Err(e) => {
                ok = false;
                say!("  ✕   {head}: {e}");
                continue;
            }
        };
        let summary = match &data {
            model::PanelData::Kpi(v) => format!("shows {}", mapping::display(v, &p.fmt)),
            model::PanelData::Gauge { value, max } => format!("shows {value} of {max}"),
            model::PanelData::Series(pts) => format!(
                "{} {}: {}",
                pts.len(),
                match p.kind {
                    spec::Kind::Bar => "bars",
                    spec::Kind::Pie => "slices",
                    _ => "points",
                },
                pts.iter()
                    .take(6)
                    .map(|x| format!("{} {}", x.label, mapping::fmt_num(x.value, &p.fmt)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            model::PanelData::Table { cells, headers, .. } => {
                format!("{} rows × {} columns", cells.len(), headers.len())
            }
            model::PanelData::List(items) => format!("{} items", items.len()),
            model::PanelData::Text(t) => format!("{} characters of text", t.chars().count()),
            other @ (model::PanelData::Matrix(_)
            | model::PanelData::Histogram { .. }
            | model::PanelData::Scatter(_)
            | model::PanelData::Candles(_)
            | model::PanelData::Bullets(_)
            | model::PanelData::Scorecard(_)
            | model::PanelData::Image { .. }
            | model::PanelData::Agenda { .. }
            | model::PanelData::Plot(_)) => charts_model::summary(other, &p.fmt),
            model::PanelData::Charts2(d) => d.summary(&p.fmt),
            model::PanelData::Collab(c) => c.summary(views::now()),
            model::PanelData::Motion2(d) => d.summary(&p.fmt),
            model::PanelData::Motion(items) => format!(
                "{} {}: {}",
                items.len(),
                if items.len() == 1 { "item" } else { "items" },
                items
                    .iter()
                    .take(4)
                    .map(|x| x.caption.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            model::PanelData::Card(c) => c.summary(&p.fmt),
        };
        let warnings = empty_paths(p, &now.result);
        say!(
            "  {}  {head}: {summary}",
            if warnings.is_empty() { "ok" } else { "!!" }
        );
        for w in warnings {
            say!("        {w}");
        }
    }
    for a in &dash.actions {
        let row = a.panel.and_then(|p| {
            let s = dash.panels[p].source?;
            model::evaluate(&dash.panels[p], states[s].now.as_ref().map(|f| &f.result))
                .ok()?
                .row(0)
        });
        // An input action shows where the typed text goes.
        let row = match (row, &a.input) {
            (Some(Value::Object(mut m)), Some(_)) => {
                m.insert("input".into(), "<input>".into());
                Some(Value::Object(m))
            }
            (None, Some(_)) => Some(json!({ "input": "<input>" })),
            (row, _) => row,
        };
        let filled = match spec::fill(&a.args, row.as_ref()) {
            Ok(v) => format!("with the first row: {v}"),
            Err(e) => format!("({e:#})"),
        };
        say!(
            "  key {}  {}: {} {filled}",
            a.key,
            a.label,
            a.via.describe(&a.tool)
        );
    }
    Ok(ok)
}

/// Paths of a panel that match nothing in `result`, with why.
fn empty_paths(p: &spec::Panel, result: &Value) -> Vec<String> {
    let root = mapping::data_root(result);
    let skip = p.rows.as_ref().map_or(0, Vec::len);
    let mut rows = vec![];
    match &p.rows {
        Some(prefix) => mapping::walk(prefix, &root, &mut rows),
        None => rows.push(&root),
    }
    let mut exprs: Vec<&mapping::Expr> = [&p.value, &p.label, &p.group_by]
        .into_iter()
        .flatten()
        .collect();
    exprs.extend(p.columns.iter().map(|c| &c.expr));
    if let Some(spec::Max::Expr(e)) = &p.max {
        exprs.push(e);
    }
    if rows.is_empty() {
        return exprs
            .first()
            .map(|e| vec![format!("no rows: {}", mapping::hint(&e.alts[0], &root))])
            .unwrap_or_default();
    }
    exprs
        .into_iter()
        .filter(|e| rows.iter().all(|r| e.at(r, skip).is_null()))
        .map(|e| {
            format!(
                "{} matched nothing: {}",
                e.src,
                mapping::hint(&e.alts[0], &root)
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_confirmed_before_the_rename_keeps_its_yes_after_the_move() {
        let old = "/h/.config/rex-mcp-view";
        let new = "/h/.config/faceplate";
        let before = r#"{"exec":{"program":"/usr/bin/python3","cwd":"/h/.config/rex-mcp-view/dashboards","args":["../feeds/u.py"]}}"#;
        let after = r#"{"exec":{"program":"/usr/bin/python3","cwd":"/h/.config/faceplate/dashboards","args":["../feeds/u.py"]}}"#;
        let (before, after) = (Approval::Exec(before.into()), Approval::Exec(after.into()));
        let gmail = Approval::Connector { server: "Gmail".into(), tool: "search_threads".into() };
        let all = carry_over(vec![gmail, before.clone()], old, new);
        assert!(all.contains(&after) && all.contains(&before));
        assert_eq!(all.len(), 3, "a connector answer is left as it is");
        // A neighbour whose name only starts the same is not the moved folder.
        let other = r#"{"exec":{"program":"/bin/x","cwd":"/h/.config/rex-mcp-view-old/b","args":[]}}"#;
        assert_eq!(carry_over(vec![Approval::Exec(other.into())], old, new).len(), 1);
    }

    #[test]
    fn a_sessions_board_whose_path_is_not_utf8_never_opens() {
        use std::os::unix::ffi::OsStrExt;
        let mut board = crate::agents::board(None, true).unwrap();
        assert!(spec_is_utf8(&board).is_ok());
        // Both read as "/b/\u{fffd}.toml" when made lossy: one key, two boards.
        for bytes in [&b"/b/\xff.toml"[..], b"/b/\xfe.toml"] {
            board.spec = std::ffi::OsStr::from_bytes(bytes).into();
            let e = spec_is_utf8(&board).unwrap_err().to_string();
            assert!(e.contains("not a UTF-8 path"), "{e}");
        }
    }

    #[test]
    fn the_folder_move_never_rewrites_an_argument() {
        let (old, new) = ("/h/.config/rex-mcp-view", "/h/.config/faceplate");
        let key = |program: &str, cwd: &str, args: &[&str]| {
            let c = command::Command { program: program.into(), cwd: cwd.into(), args: args.iter().map(|a| a.to_string()).collect() };
            let s = spec::Source { id: "s".into(), fetch: Fetch::Exec(vec![]), every: None, run: Some(Ok(c)), filled: false };
            Approval::Exec(source_key(&s, Path::new("/")))
        };
        let args = ["/h/.config/rex-mcp-view/x", "\"/h/.config/rex-mcp-view\"", "a\tb"];
        let before = key("/h/.config/rex-mcp-view/bin/feed", "/h/.config/rex-mcp-view/d", &args);
        let all = carry_over(vec![before.clone()], old, new);
        // The folder and program move; the arguments are as they were.
        assert_eq!(all, [before, key("/h/.config/faceplate/bin/feed", "/h/.config/faceplate/d", &args)]);
        // A key that names the old path only in an argument carries nothing.
        let elsewhere = key("/usr/bin/cat", "/tmp", &["/h/.config/rex-mcp-view/x"]);
        assert_eq!(carry_over(vec![elsewhere.clone()], old, new), [elsewhere]);
        // Nor does one that leaves the folder, or one that does not read as a command.
        let up = key("/h/.config/rex-mcp-view/../x", "/tmp", &[]);
        assert_eq!(carry_over(vec![up.clone()], old, new), [up]);
        let odd = Approval::Exec(r#"{"exec":{"cwd":"/h/.config/rex-mcp-view","args":[],"program":"/x","more":1}}"#.into());
        assert_eq!(carry_over(vec![odd.clone()], old, new), [odd]);
    }

    #[test]
    fn answers_saved_before_types_keep_their_meaning() {
        let file = r#"["Gmail search_threads", "exec {\"exec\":1}", "agents /b.toml",
            {"agents": "/b.toml"}]"#;
        let all: Vec<Approval> = serde_json::from_str::<Vec<Saved>>(file)
            .unwrap()
            .into_iter()
            .filter_map(Saved::approval)
            .collect();
        assert_eq!(
            all,
            [
                Approval::Connector { server: "Gmail".into(), tool: "search_threads".into() },
                Approval::Connector { server: "agents".into(), tool: "/b.toml".into() },
                Approval::Agents("/b.toml".into()),
            ]
        );
        // Written back typed, each reads as the same answer.
        let typed = serde_json::to_string(&all).unwrap();
        let again: Vec<Approval> = serde_json::from_str::<Vec<Saved>>(&typed)
            .unwrap()
            .into_iter()
            .filter_map(Saved::approval)
            .collect();
        assert_eq!(again, all);
    }

    #[test]
    fn chrome_comes_from_the_flag_then_the_board_then_settings_then_minimal() {
        use crate::settings::Settings;
        use spec::{Chrome, Reveal};
        let board = |chrome: Option<&str>| {
            let key = chrome.map_or(String::new(), |c| format!("chrome = \"{c}\"\n"));
            Dashboard::parse(&format!("title = \"t\"\n{key}")).unwrap()
        };
        let o = |minimal, reveal| Options { theme: None, float: false, print: false, json: false, follow: false, width: 80, minimal, reveal };
        let none = Settings::default();
        let set = Settings { mode: Some(Chrome::Always), reveal: Some(Reveal::Hover) };
        // The default for everyone: minimal, revealed by a click.
        assert_eq!(o(false, None).board(board(None), none).0.chrome, Chrome::Minimal);
        assert_eq!(o(false, None).board(board(None), none).1, Reveal::Click);
        // Settings beat the default; the board beats settings; the flag beats all.
        assert_eq!(o(false, None).board(board(None), set).0.chrome, Chrome::Always);
        assert_eq!(o(false, None).board(board(Some("none")), set).0.chrome, Chrome::None);
        assert_eq!(o(false, None).board(board(Some("always")), none).0.chrome, Chrome::Always, "a board that says always keeps its chrome");
        for c in ["always", "hover", "none"] {
            assert_eq!(o(true, None).board(board(Some(c)), set).0.chrome, Chrome::Minimal);
        }
        // Reveal: the flag, then settings, then click.
        assert_eq!(o(false, None).board(board(None), set).1, Reveal::Hover);
        assert_eq!(o(false, Some(Reveal::Both)).board(board(None), set).1, Reveal::Both);
        // A printed board keeps its frames unless asked.
        let print = Options { print: true, ..o(false, None) };
        assert_eq!(print.board(board(None), none).0.chrome, Chrome::Always);
        assert_eq!(print.board(board(Some("minimal")), none).0.chrome, Chrome::Minimal);
    }

    fn fixtures() -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
    }

    /// A source as `load` prepares it.
    fn source(fetch: Fetch, dir: &Path) -> spec::Source {
        let mut s = spec::Source {
            id: "s".into(),
            fetch,
            every: None,
            run: None,
            filled: false,
        };
        prepare(&mut s, dir);
        s
    }

    fn fetch(f: Fetch) -> Result<Value> {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(fetch_local(&source(f, &fixtures()), &fixtures()))
    }

    #[test]
    fn the_reader_reads_only_md_files_a_file_source_could_read() {
        let dir = scratch("reader");
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::write(dir.join("docs/plan.md"), "# Plan").unwrap();
        // Relative to the spec's folder, or absolute.
        let (path, text) = read_markdown(&dir, "docs/plan.md", None).unwrap();
        assert_eq!((path, text.as_str()), (dir.join("docs/plan.md"), "# Plan"));
        let abs = dir.join("docs/plan.md");
        assert_eq!(read_markdown(Path::new("/"), abs.to_str().unwrap(), None).unwrap().1, "# Plan");
        // Under ~: HOME in front.
        let e = format!("{:#}", read_markdown(&dir, "~/faceplate-no-such-file.md", None).unwrap_err());
        let home = std::env::var("HOME").unwrap();
        assert!(e.contains(&format!("{home}/faceplate-no-such-file.md")), "{e}");
        // Read fresh each time it opens.
        std::fs::write(dir.join("docs/plan.md"), "# Plan, again").unwrap();
        assert_eq!(read_markdown(&dir, "docs/plan.md", None).unwrap().1, "# Plan, again");
        // Refused: not .md, a secret name, a link to one, not a regular
        // file, over 1 MB, missing.
        std::fs::write(dir.join("token.md"), "x").unwrap();
        std::os::unix::fs::symlink(dir.join("token.md"), dir.join("innocent.md")).unwrap();
        std::fs::create_dir_all(dir.join("folder.md")).unwrap();
        std::fs::write(dir.join("big.md"), vec![b'a'; (MAX_MARKDOWN + 1) as usize]).unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        std::os::unix::fs::symlink(dir.join("notes.txt"), dir.join("txt-link.md")).unwrap();
        for (path, why) in [
            ("notes.txt", "not a .md file"),
            ("txt-link.md", "leads to notes.txt, not a .md file"),
            ("token.md", "secret"),
            ("innocent.md", "secret"),
            ("folder.md", "not a regular file"),
            ("big.md", "over 1 MB; the reader reads up to 1 MB"),
            ("gone.md", "No such file"),
        ] {
            let e = format!("{:#}", read_markdown(&dir, path, None).unwrap_err());
            assert!(e.contains(why) && !e.contains('\n'), "{path}: {e}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_and_commands_read_like_tool_results() {
        let json = fetch(Fetch::File("local/orders.json".into())).unwrap();
        assert_eq!(
            mapping::data_root(&json)["orders"][2]["customer"],
            "Mei Chen"
        );
        let table = fetch(Fetch::File("local/latency.txt".into())).unwrap();
        assert_eq!(
            mapping::data_root(&table)[1]["p95"],
            98.0,
            "a pipe table is rows"
        );
        let cat = fetch(Fetch::Exec(vec!["cat".into(), "local/orders.json".into()])).unwrap();
        assert_eq!(cat, json, "a command runs from the spec's folder");

        let missing = fetch(Fetch::File("local/nope.json".into())).unwrap_err();
        assert!(format!("{missing:#}").contains("local/nope.json"));
        let failed = fetch(Fetch::Exec(vec!["ls".into(), "no-such-dir".into()])).unwrap_err();
        let failed = format!("{failed:#}");
        assert!(
            failed.contains("ls failed") && failed.contains("no-such-dir"),
            "{failed}"
        );
        let absent = fetch(Fetch::Exec(vec!["no-such-program-xyz".into()])).unwrap_err();
        assert!(format!("{absent:#}").contains("running no-such-program-xyz"));
    }

    /// An empty folder of its own for one test.
    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("faceplate-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Review finding 3: a file path filled from a filter stays inside the
    /// board's folder, by its name and by where it leads.
    #[test]
    fn a_file_path_filled_from_a_filter_stays_in_the_boards_folder() {
        let root = scratch("inside");
        let (dir, out) = (root.join("board"), root.join("outside"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("east.json"), r#"{"n": 9}"#).unwrap();
        std::fs::write(dir.join("west.json"), r#"{"n": 1}"#).unwrap();
        std::os::unix::fs::symlink(out.join("east.json"), dir.join("east.json")).unwrap();
        let board = |file: &str, options: &str| {
            let spec = format!("title = \"t\"\n[[filter]]\nid = \"region\"\noptions = {options}\n[[source]]\nid = \"s\"\nfile = {file:?}\n[[panel]]\ntitle = \"P\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n");
            std::fs::write(dir.join("board.toml"), spec).unwrap();
            load(dir.join("board.toml").to_str().unwrap()).map(|l| l.1).map_err(|e| format!("{e:#}"))
        };
        let outside = out.join("east.json").display().to_string();
        for (file, options, left) in [
            ("{filter.region}", format!("[\"west.json\", {outside:?}]"), outside.clone()),
            ("{filter.region}.json", r#"["west", "../outside/east"]"#.to_string(), "../outside/east.json".into()),
            (&format!("{}/{{filter.region}}.json", out.display()), r#"["east"]"#.to_string(), outside.clone()),
        ] {
            let e = board(file, &options).unwrap_err();
            assert!(e.contains(&format!("source \"s\": {left:?} leaves the board's folder, and a file path filled from a filter stays inside it")), "{e}");
        }
        // A link out of the folder is refused when it is read.
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut dash = board("{filter.region}.json", r#"["west", "east"]"#).unwrap();
        let read = |dash: &spec::Dashboard| rt.block_on(fetch_local(&dash.sources[0], &dash.dir)).map_err(|e| format!("{e:#}"));
        assert!(read(&dash).is_ok(), "west is inside");
        dash.filters.list[0].active = 1;
        blocks::apply(&mut dash, None);
        let e = read(&dash).unwrap_err();
        let real = std::fs::canonicalize(out.join("east.json")).unwrap();
        assert!(e.starts_with("east.json leads outside the board's folder") && e.ends_with(&format!(" is {}", real.display())), "{e}");
        // A path written out in full still reads where its owner names.
        std::fs::write(dir.join("board.toml"), format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = {outside:?}\n[[panel]]\ntitle = \"P\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n")).unwrap();
        let (_, plain) = load(dir.join("board.toml").to_str().unwrap()).unwrap();
        assert!(read(&plain).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_file_source_checks_the_file_it_opens_not_the_name() {
        let dir = scratch("paths");
        let rt = tokio::runtime::Runtime::new().unwrap();
        let read = |f: &str| {
            rt.block_on(fetch_local(&source(Fetch::File(f.into()), &dir), &dir))
                .map_err(|e| format!("{e:#}"))
        };
        // A harmless file whose name is excluded, behind an ordinary name.
        std::fs::write(dir.join("token.txt"), r#"{"n": 1}"#).unwrap();
        std::os::unix::fs::symlink(dir.join("token.txt"), dir.join("data.json")).unwrap();
        let err = read("data.json").unwrap_err();
        assert!(
            err.contains("data.json leads to \"token.txt\"") && err.contains("secret"),
            "{err}"
        );
        // A link to an ordinary file is read: the owner named it.
        std::fs::write(dir.join("real.json"), r#"{"n": 2}"#).unwrap();
        std::os::unix::fs::symlink(dir.join("real.json"), dir.join("link.json")).unwrap();
        assert_eq!(mapping::data_root(&read("link.json").unwrap())["n"], 2);
        // A pipe with no writer and a device are refused at once.
        let fifo = dir.join("pipe.json");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        let started = Instant::now();
        let err = read("pipe.json").unwrap_err();
        assert!(
            err.contains("not a regular file") && started.elapsed() < Duration::from_secs(2),
            "{err}"
        );
        assert!(
            read("/dev/zero")
                .unwrap_err()
                .contains("not a regular file")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_and_command_output_over_8_mb_stop_with_a_clear_error() {
        let dir = scratch("big");
        std::fs::write(dir.join("big.json"), vec![b' '; (MAX_READ + 1) as usize]).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let read = |f: Fetch| {
            rt.block_on(fetch_local(&source(f, &dir), &dir))
                .map_err(|e| format!("{e:#}"))
        };
        let err = read(Fetch::File("big.json".into())).unwrap_err();
        assert!(err.contains("over 8 MB"), "{err}");
        // An endless printer is stopped at the cap, long before the timeout.
        let started = Instant::now();
        let err = read(Fetch::Exec(vec!["cat".into(), "/dev/zero".into()])).unwrap_err();
        assert!(
            err.contains("printed over 8 MB") && started.elapsed() < Duration::from_secs(10),
            "{err}"
        );
        assert!(read(Fetch::Exec(vec!["printf".into(), "%s".into(), "{}".into()])).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dashboards_alike_in_name_keep_their_own_cached_results() {
        let dir = scratch("cache");
        let spec = "title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"data.json\"\n\
            [[panel]]\ntitle = \"N\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n";
        for (k, folder) in ["first", "second"].iter().enumerate() {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            std::fs::write(dir.join(folder).join("same.toml"), spec).unwrap();
            std::fs::write(
                dir.join(folder).join("data.json"),
                format!(r#"{{"n": {}}}"#, k + 1),
            )
            .unwrap();
        }
        let (name, first) = load(dir.join("first/same.toml").to_str().unwrap()).unwrap();
        let (_, second) = load(dir.join("second/same.toml").to_str().unwrap()).unwrap();
        let mut d = Dash::new(first.clone(), Palette::preset(Preset::Terminal), vec![]);
        let result = fetch(Fetch::File(dir.join("first/data.json"))).unwrap();
        d.set_fetched(0, Fetched { at: 100, result });
        write_cache(&name, &d.dash, &d.sources).unwrap();
        assert!(
            cached_states(&name, &first)[0].now.is_some(),
            "its own results come back"
        );
        assert!(
            cached_states(&name, &second)[0].now.is_none(),
            "another folder's never do"
        );
        for dash in [&first, &second] {
            let _ = std::fs::remove_file(cache_file(&name, dash));
        }
        let _ = std::fs::remove_dir_all(&dir);
        // Argument boundaries are part of a command's key.
        let exec = |argv: &[&str]| spec::Source {
            fetch: Fetch::Exec(argv.iter().map(|a| a.to_string()).collect()),
            ..first.sources[0].clone()
        };
        let here = Path::new("/tmp");
        assert_ne!(
            source_key(&exec(&["echo", "a b"]), here),
            source_key(&exec(&["echo", "a", "b"]), here)
        );
    }

    #[test]
    fn a_source_already_fetching_is_not_started_again_after_a_confirm() {
        let (_, dash) = load(fixtures().join("dash_local.toml").to_str().unwrap()).unwrap();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        // A live fetch of source 0 is in flight (its answer not yet applied)
        // when the owner answers a question that also held source 0.
        launch(&mut d, &rt, &tx, &[0], true);
        resume(&mut d, &rt, &tx, Pending { ids: vec![0, 1], shown: vec![] }, false).unwrap();
        let mut starts = [0; 3];
        while let Ok(m) = rx.recv_timeout(Duration::from_millis(500)) {
            if let Msg::Fetched(i, _) | Msg::Failed(i, _) = m {
                starts[i] += 1;
            }
        }
        assert_eq!(starts, [1, 1, 0]);
    }

    #[test]
    fn an_exec_source_runs_only_once_the_owner_confirms_that_exact_command() {
        let dir = scratch("trust");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        let probe = dir.join("probe.sh");
        std::fs::write(&probe, "#!/bin/sh\ntouch ran\necho '{\"n\": 1}'\n").unwrap();
        std::process::Command::new("chmod")
            .arg("+x")
            .arg(&probe)
            .status()
            .unwrap();
        let spec = |arg: &str| {
            format!(
                "title = \"t\"\n[[source]]\nid = \"s\"\nexec = [\"./probe.sh\", \"--help\", {arg:?}]\n\
                 [[panel]]\ntitle = \"N\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n"
            )
        };
        std::fs::write(dir.join("t.toml"), spec("a\tb")).unwrap();
        let path = dir.join("t.toml").to_string_lossy().into_owned();
        let ran = dir.join("ran");
        // dash check and --print never run it, and say why.
        check(&path, &[]).unwrap();
        assert!(!ran.exists(), "dash check ran an unconfirmed command");
        let (_, dash) = load(&path).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.print = true;
        start_refresh(&mut d, &rt, &tx, vec![0], &mut Pending::default());
        assert_eq!(d.sources[0].error.as_deref(), Some(NOT_OPENED));
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err() && !ran.exists());
        // In a terminal it asks first, showing the program, each argument and the folder.
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        let mut pending = Pending::default();
        start_refresh(&mut d, &rt, &tx, vec![0], &mut pending);
        let Some(Popup::ReadOnly { commands, .. }) = &d.popup else {
            panic!("no question")
        };
        let real = std::fs::canonicalize(&dir).unwrap();
        let want = vec![
            format!("in       {}", command::quoted(&real.to_string_lossy())),
            format!("program  {}", command::quoted(&real.join("probe.sh").to_string_lossy())),
            "1        \"--help\"".to_string(),
            "2        \"a\\tb\"".to_string(),
        ];
        assert_eq!(commands, &[want]);
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err() && !ran.exists());
        // y waits until every row of the question has been on screen.
        let y = crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char('y'));
        for (w, h, answer) in [(30, 6, None), (120, 40, Some(true))] {
            Terminal::new(TestBackend::new(w, h))
                .unwrap()
                .draw(|f| d.draw(f))
                .unwrap();
            d.a_moment_later();
            assert_eq!(
                d.key(y).map(|e| matches!(e, Effect::ReadOnly(true))),
                answer,
                "{w}x{h}"
            );
        }
        resume(&mut d, &rt, &tx, pending, true).unwrap();
        assert!(
            matches!(
                rx.recv_timeout(Duration::from_secs(5)),
                Ok(Msg::Fetched(0, _))
            ) && ran.exists()
        );
        // The yes is for this command: another argument asks again.
        assert!(unconfirmed(&dash, &[0]).is_empty());
        std::fs::write(dir.join("t.toml"), spec("a b")).unwrap();
        let (_, changed) = load(&path).unwrap();
        assert_eq!(unconfirmed(&changed, &[0]), [0]);
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_agents_board_keeps_no_cache_file() {
        use crate::dash::ui::Fetched;
        let secret = json!({"content": [{"type": "text", "text": "{\"title\": \"a session title\"}"}]});
        for (name, demo) in [("agents-nocache", false), ("agents-nocache-demo", true)] {
            let board = crate::agents::board(None, demo).unwrap();
            let path = cache_file(name, &board);
            let _ = std::fs::remove_file(&path);
            let mut d = Dash::new(board, Palette::preset(Preset::Terminal), vec![]);
            d.set_fetched(0, Fetched { at: views::now(), result: secret.clone() });
            save_cache(name, &mut d, true);
            assert!(!path.exists(), "{name} wrote {}", path.display());
            assert!(d.toasts.is_empty() && !d.cache_told);
        }
        // On a board that mixes it with other sources, its results are neither kept nor read back.
        let mut mixed = Dashboard::parse(
            "title = \"t\"\n[[source]]\nid = \"a\"\nbuiltin = \"agents\"\n[[source]]\nid = \"f\"\nfile = \"f.json\"\n",
        )
        .unwrap();
        mixed.spec = scratch("agents-mixed").join("mixed.toml");
        let mut d = Dash::new(mixed.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.set_fetched(0, Fetched { at: views::now(), result: secret.clone() });
        d.set_fetched(1, Fetched { at: views::now(), result: json!({"n": 1}) });
        write_cache("agents-mixed", &d.dash, &d.sources).unwrap();
        let path = cache_file("agents-mixed", &mixed);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("a session title"), "{text}");
        let states = cached_states("agents-mixed", &mixed);
        assert!(states[0].now.is_none() && states[1].now.is_some());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_cache_that_cannot_be_saved_is_told_once_and_the_data_stays() {
        use crate::dash::ui::Fetched;
        let mut board = Dashboard::parse("title = \"t\"\n[[source]]\nid = \"f\"\nfile = \"f.json\"\n").unwrap();
        board.spec = scratch("cache-blocked").join("b.toml");
        // A folder where the cache file goes: the save fails.
        let path = cache_file("cache-blocked", &board);
        let _ = std::fs::remove_file(&path);
        std::fs::create_dir_all(&path).unwrap();
        let mut d = Dash::new(board, Palette::preset(Preset::Terminal), vec![]);
        d.set_fetched(0, Fetched { at: views::now(), result: json!({"n": 1}) });
        for _ in 0..3 {
            save_cache("cache-blocked", &mut d, true);
        }
        let told: Vec<&str> = d.toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].starts_with("cache not saved: ") && told[0].ends_with("; saved filters may be lost"), "{told:?}");
        assert_eq!(d.sources[0].now.as_ref().map(|n| n.result["n"].clone()), Some(json!(1)));
        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn a_connector_yes_covers_only_the_saved_pair() {
        let dir = scratch("connector-pairs");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        let board = Dashboard::parse(r#"
title = "connectors"
[[source]]
id = "first"
connector = "a b"
tool = "c"
[[source]]
id = "second"
connector = "a"
tool = "b c"
"#).unwrap();
        remember_read_only(&[trust_label(&board.sources[0], &board).unwrap()]).unwrap();
        assert_eq!(unconfirmed(&board, &[0, 1]), [1]);
        remember_read_only(&[trust_label(&board.sources[1], &board).unwrap()]).unwrap();
        assert!(unconfirmed(&board, &[0, 1]).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn old_connector_answers_keep_only_unambiguous_names() {
        let dir = scratch("legacy-connector-pairs");
        let store = dir.join("read-only.json");
        ANSWERS.with(|a| *a.borrow_mut() = Some(store.clone()));
        std::fs::write(&store, r#"["a b c", {"connector":"a b d"}, "a simple", {"connector":"a other"}]"#).unwrap();
        let board = Dashboard::parse(r#"
title = "connectors"
[[source]]
id = "first"
connector = "a b"
tool = "c"
[[source]]
id = "second"
connector = "a"
tool = "b d"
[[source]]
id = "third"
connector = "a"
tool = "simple"
[[source]]
id = "fourth"
connector = "a"
tool = "other"
"#).unwrap();
        assert_eq!(unconfirmed(&board, &[0, 1, 2, 3]), [0, 1]);
        remember_read_only(&[trust_label(&board.sources[0], &board).unwrap()]).unwrap();
        assert_eq!(unconfirmed(&board, &[0, 1, 2, 3]), [1]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn v011_reads_every_answer_in_a_new_store_with_space_free_names() {
        // The typed entries read by v0.1.1 at f77710f.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(rename_all = "lowercase")]
        enum ApprovalV011 {
            Connector(String),
            Exec(String),
            Agents(String),
            Mcp(String),
        }

        let dir = scratch("store-read-by-v011");
        let store = dir.join("read-only.json");
        ANSWERS.with(|a| *a.borrow_mut() = Some(store.clone()));
        std::fs::write(&store, r#"[{"connector":"Gmail search_threads"}]"#).unwrap();
        let exec = r#"{"exec":{"args":[],"cwd":"/tmp","program":"/bin/ls"}}"#;
        let mcp = r#"{"args":["--stdio"],"cwd":"/tmp","program":"/tmp/server"}"#;
        remember_read_only(&[
            Approval::Connector { server: "GitHub".into(), tool: "list_issues".into() },
            Approval::Exec(exec.into()),
            Approval::Agents("/board.toml".into()),
            Approval::Mcp(mcp.into()),
        ]).unwrap();
        let text = std::fs::read_to_string(&store).unwrap();
        let old_reader: Vec<ApprovalV011> = serde_json::from_str(&text).expect("v0.1.1 reads the entire store");
        assert_eq!(old_reader, [
            ApprovalV011::Connector("Gmail search_threads".into()),
            ApprovalV011::Connector("GitHub list_issues".into()),
            ApprovalV011::Exec(exec.into()),
            ApprovalV011::Agents("/board.toml".into()),
            ApprovalV011::Mcp(mcp.into()),
        ]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_older_stores_even_with_an_unrecognised_entry() {
        let dir = scratch("older-stores");
        let store = dir.join("read-only.json");
        ANSWERS.with(|a| *a.borrow_mut() = Some(store.clone()));
        let exec = r#"{"exec":{"args":[],"cwd":"/tmp","program":"/bin/ls"}}"#;
        let mcp = r#"{"args":["--stdio"],"cwd":"/tmp","program":"/tmp/server"}"#;
        let entries = [
            json!({"connector": "Gmail search_threads"}),
            json!({"exec": exec}),
            json!({"agents": "/board.toml"}),
            json!({"mcp": mcp}),
        ];
        let expected = [
            Approval::Connector { server: "Gmail".into(), tool: "search_threads".into() },
            Approval::Exec(exec.into()),
            Approval::Agents("/board.toml".into()),
            Approval::Mcp(mcp.into()),
        ];
        // v0.1.0 wrote the first three kinds; v0.1.1 also wrote MCP approvals.
        for (version, count) in [("v0.1.0", 3), ("v0.1.1", 4)] {
            let mut entries = entries[..count].to_vec();
            std::fs::write(&store, serde_json::to_vec_pretty(&entries).unwrap()).unwrap();
            assert_eq!(confirmed(), expected[..count], "{version} store");
            entries.insert(1, json!({"future": "/other.toml"}));
            std::fs::write(&store, serde_json::to_vec_pretty(&entries).unwrap()).unwrap();
            assert_eq!(confirmed(), expected[..count], "{version} store with an unrecognised entry");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unknown_and_malformed_entries_survive_a_save_without_granting_approval() {
        let dir = scratch("unrecognised-approvals");
        let store = dir.join("read-only.json");
        ANSWERS.with(|a| *a.borrow_mut() = Some(store.clone()));
        let future = r#"{"future": { "cwd": "/tmp", "number": 123456789012345678901234567890 }}"#;
        let malformed = r#"{"connector":{"server":"Gmail","tool":"search_threads","tool":"list_labels"}}"#;
        let known = Approval::Agents("/known.toml".into());
        let new = Approval::Connector { server: "Google Calendar".into(), tool: "list_events".into() };
        std::fs::write(&store, format!(r#"[{future},{{"agents":"/known.toml"}},{malformed}]"#)).unwrap();
        assert_eq!(confirmed(), [known.clone()]);
        remember_read_only(&[new.clone()]).unwrap();
        let text = std::fs::read_to_string(&store).unwrap();
        assert!(text.contains(future), "{text}");
        assert!(text.contains(malformed), "{text}");
        let entries: Vec<Value> = serde_json::from_str(&text).unwrap();
        assert!(entries.contains(&json!({"connector": {"server": "Google Calendar", "tool": "list_events"}})));
        assert_eq!(confirmed(), [known, new]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn malformed_legacy_exec_keys_do_not_carry_over() {
        let old = "/old";
        let new = "/new";
        for key in [
            r#"{"exec":{"program":"/first","program":"/old/feed","cwd":"/old","args":[]}}"#,
            r#"{"exec":{"program":"/first","cwd":"/old","args":[]},"exec":{"program":"/old/feed","cwd":"/old","args":[]}}"#,
            r#"{"exec":{"program":"/old/feed","cwd":"/old","args":[1]}}"#,
            r#"{"exec":{"program":"/old/feed","cwd":"/old"}}"#,
            r#"{"exec":{"program":"/old/feed","cwd":"/old","args":[],"extra":0}}"#,
            r#"{"exec":["/old/feed","/old",[]]}"#,
            r#"[[ "/old/feed", "/old", [] ]]"#,
        ] {
            let before = Approval::Exec(key.into());
            assert_eq!(carry_over(vec![before.clone()], old, new), [before]);
        }
    }

    #[test]
    fn concurrent_approval_writers_keep_both_answers() {
        let process = std::env::current_exe().unwrap();
        let test = "dash::tests::concurrent_approval_writers_keep_both_answers";
        if let Some(store) = std::env::var_os("FACEPLATE_TEST_APPROVAL_STORE") {
            ANSWERS.with(|a| *a.borrow_mut() = Some(store.into()));
            let answer = std::env::var("FACEPLATE_TEST_APPROVAL_ANSWER").unwrap();
            std::fs::write(read_only_file().with_extension(format!("{answer}.ready")), "").unwrap();
            remember_read_only(&[Approval::Agents(format!("/{answer}.toml"))]).unwrap();
            return;
        }
        let dir = scratch("concurrent-approval-writers");
        let store = dir.join("read-only.json");
        ANSWERS.with(|a| *a.borrow_mut() = Some(store.clone()));
        let lock = std::fs::File::create(store.with_extension("lock")).unwrap();
        lock.lock().unwrap();

        let mut children = ["first", "second"].map(|answer| {
            std::process::Command::new(&process)
                .args(["--exact", test])
                .env("FACEPLATE_TEST_APPROVAL_STORE", &store)
                .env("FACEPLATE_TEST_APPROVAL_ANSWER", answer)
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while !["first", "second"].iter().all(|a| store.with_extension(format!("{a}.ready")).exists()) {
            assert!(Instant::now() < deadline, "the writers did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(200));
        let wrote_while_locked = store.exists();
        drop(lock);
        for child in &mut children {
            assert!(child.wait().unwrap().success(), "a writer failed");
        }
        assert!(!wrote_while_locked, "a writer saved while the store was locked");
        let all = confirmed();
        assert_eq!(all.len(), 2);
        assert!(all.contains(&Approval::Agents("/first.toml".into())));
        assert!(all.contains(&Approval::Agents("/second.toml".into())));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_board_approval_and_a_connector_approval_never_stand_for_each_other() {
        let dir = scratch("agents-collide");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        std::fs::write(
            dir.join("mine.toml"),
            "title = \"t\"\n[[source]]\nid = \"a\"\nbuiltin = \"agents\"\n\
             [[panel]]\ntitle = \"N\"\nsource = \"a\"\nkind = \"kpi\"\nvalue = \"summary.sessions\"\n",
        )
        .unwrap();
        let (_, board) = load(&dir.join("mine.toml").to_string_lossy()).unwrap();
        // A connector named `agents` whose tool is the board's canonical path.
        let canon = board.spec.to_string_lossy().into_owned();
        std::fs::write(
            dir.join("conn.toml"),
            format!(
                "title = \"t\"\n[[source]]\nid = \"c\"\nconnector = \"agents\"\ntool = {canon:?}\n\
                 [[panel]]\ntitle = \"N\"\nsource = \"c\"\nkind = \"kpi\"\nvalue = \"n\"\n"
            ),
        )
        .unwrap();
        let (_, conn) = load(&dir.join("conn.toml").to_string_lossy()).unwrap();
        // The board's yes does not let the connector run.
        remember_read_only(&[agents_label(&board)]).unwrap();
        assert!(unconfirmed(&board, &[0]).is_empty());
        assert_eq!(unconfirmed(&conn, &[0]), [0]);
        // The connector's yes, typed or saved bare, does not open the board.
        for saved in [
            serde_json::to_string(&[trust_label(&conn.sources[0], &conn).unwrap()]).unwrap(),
            serde_json::to_string(&[format!("agents {canon}")]).unwrap(),
        ] {
            std::fs::write(dir.join("read-only.json"), saved).unwrap();
            assert!(unconfirmed(&conn, &[0]).is_empty());
            assert_eq!(unconfirmed(&board, &[0]), [0]);
        }
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bare_exec_entry_that_is_no_command_key_is_still_a_connector_approval() {
        let dir = scratch("legacy-exec-connector");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        std::fs::write(
            dir.join("b.toml"),
            "title = \"t\"\n[[source]]\nid = \"c\"\nconnector = \"exec\"\ntool = \"list_items\"\n\
             [[panel]]\ntitle = \"N\"\nsource = \"c\"\nkind = \"kpi\"\nvalue = \"n\"\n",
        )
        .unwrap();
        let (_, board) = load(&dir.join("b.toml").to_string_lossy()).unwrap();
        assert_eq!(unconfirmed(&board, &[0]), [0]);
        std::fs::write(dir.join("read-only.json"), r#"["exec list_items"]"#).unwrap();
        assert!(unconfirmed(&board, &[0]).is_empty());
        // A bare `exec {…}` is still a command's yes.
        let key = r#"{"exec":{"program":"/bin/echo","cwd":"/","args":[]}}"#;
        let saved: Saved = serde_json::from_value(json!(format!("exec {key}"))).unwrap();
        assert_eq!(saved.approval(), Some(Approval::Exec(key.to_string())));
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_stock_agents_board_reads_sessions_without_asking() {
        let dir = scratch("agents-trust");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        // `faceplate agents` and its demo never ask.
        for demo in [false, true] {
            let stock = crate::agents::board(None, demo).unwrap();
            assert!(unconfirmed(&stock, &[0]).is_empty());
        }
        // A board of one's own with the same source asks once.
        std::fs::write(
            dir.join("mine.toml"),
            "title = \"t\"\n[[source]]\nid = \"a\"\nbuiltin = \"agents\"\n\
             [[panel]]\ntitle = \"N\"\nsource = \"a\"\nkind = \"kpi\"\nvalue = \"summary.sessions\"\n",
        )
        .unwrap();
        let path = dir.join("mine.toml").to_string_lossy().into_owned();
        let (_, dash) = load(&path).unwrap();
        assert_eq!(unconfirmed(&dash, &[0]), [0]);
        // dash check and --print / --json refuse it until confirmed.
        let mut out = vec![];
        check_to(&path, &[], &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(out.contains(NOT_OPENED), "{out}");
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.print = true;
        start_refresh(&mut d, &rt, &tx, vec![0], &mut Pending::default());
        assert_eq!(d.sources[0].error.as_deref(), Some(NOT_OPENED));
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        // In a terminal it asks, saying what it reads.
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        start_refresh(&mut d, &rt, &tx, vec![0], &mut Pending::default());
        assert!(matches!(d.popup, Some(Popup::ReadOnly { sessions: true, .. })));
        let t = Terminal::new(TestBackend::new(100, 20)).unwrap();
        let mut t = t;
        t.draw(|f| d.draw(f)).unwrap();
        let screen: String = t.backend().buffer().content().iter().map(|c| c.symbol()).collect();
        assert!(screen.contains("This board reads your Claude Code and Codex sessions."), "{screen}");
        // And which board the yes is for, quoted as a command's values are.
        let inside: String = rows(&t)
            .iter()
            .filter_map(|r| Some(r[r.find('│')? + '│'.len_utf8()..r.rfind('│')?].replace(' ', "")))
            .collect();
        // The scratch path holds no space, so one taken out by wrapping is not missed.
        let board = command::quoted(&dash.spec.to_string_lossy());
        assert!(inside.contains(&format!("board{board}")), "{board} missing:\n{inside}");
        // A yes is kept, keyed on the board.
        remember_read_only(&[agents_label(&dash)]).unwrap();
        assert!(unconfirmed(&dash, &[0]).is_empty());
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_output_writes_control_characters_out() {
        let dir = scratch("controls");
        std::fs::write(
            dir.join("data.json"),
            r#"{"v": "red\u001b[31m alert\u0007", "n": 2}"#,
        )
        .unwrap();
        let spec = r#"title = "Bell\u0007"
[[source]]
id = "s"
file = "data.json"
[[panel]]
title = "P\u001b[2J"
source = "s"
kind = "kpi"
value = "v"
[[panel]]
title = "N"
source = "s"
kind = "text"
"#;
        std::fs::write(dir.join("t.toml"), spec).unwrap();
        let path = dir.join("t.toml").to_string_lossy().into_owned();
        let clean = |t: &str| t.chars().all(|c| c == '\n' || !c.is_control());
        let mut out = vec![];
        check_to(&path, &[], &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(
            clean(&text) && text.contains("spec ok: Bell\\u{7}"),
            "{text:?}"
        );
        let (_, dash) = load(&path).unwrap();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        d.set_fetched(
            0,
            Fetched {
                at: views::now(),
                result: fetch(Fetch::File(dir.join("data.json"))).unwrap(),
            },
        );
        let printed = print(&d, 60);
        assert!(clean(&printed), "{printed:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_command_asked_about_is_the_one_stored_and_run() {
        let dir = scratch("prepared");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        for side in ["one", "two"] {
            let d = dir.join(side);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(
                d.join("probe.sh"),
                "#!/bin/sh\ntouch ran\necho '{\"n\": 1}'\n",
            )
            .unwrap();
            std::process::Command::new("chmod")
                .arg("+x")
                .arg(d.join("probe.sh"))
                .status()
                .unwrap();
            std::fs::write(
                d.join("t.toml"),
                "title = \"t\"\n[[source]]\nid = \"s\"\nexec = [\"./probe.sh\"]\n\
                 [[panel]]\ntitle = \"N\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n",
            )
            .unwrap();
        }
        let link = dir.join("link");
        let point = |to: &str| {
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(dir.join(to), &link).unwrap();
        };
        point("one");
        let path = link.join("t.toml").to_string_lossy().into_owned();
        let one = std::fs::canonicalize(dir.join("one"))
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let (_, dash) = load(&path).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        let mut pending = Pending::default();
        start_refresh(&mut d, &rt, &tx, vec![0], &mut pending);
        let Some(Popup::ReadOnly { commands, .. }) = &d.popup else {
            panic!("no question")
        };
        assert!(commands[0][1].contains(&one), "{:?}", commands[0]);
        // The folder's link moves before the answer: the yes and the run are
        // still for the command the question showed.
        point("two");
        resume(&mut d, &rt, &tx, pending, true).unwrap();
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)),
            Ok(Msg::Fetched(0, _))
        ));
        assert!(
            dir.join("one/ran").exists() && !dir.join("two/ran").exists(),
            "ran another program"
        );
        let keys = confirmed();
        assert!(
            keys.len() == 1 && matches!(&keys[0], Approval::Exec(c) if c.contains(&one)),
            "{keys:?}"
        );
        // Reopened, the yes holds for that program, folder and argv only.
        assert_eq!(
            unconfirmed(&load(&path).unwrap().1, &[0]),
            [0],
            "two was never confirmed"
        );
        point("one");
        assert!(unconfirmed(&load(&path).unwrap().1, &[0]).is_empty());
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_board_asks_once_about_all_its_commands() {
        let dir = scratch("once");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        let mut spec = String::from("title = \"t\"\n");
        for n in 1..=3 {
            spec += &format!(
                "[[source]]\nid = \"s{n}\"\nexec = [\"/bin/echo\", \"{{\\\"n\\\": {n}}}\"]\n\
                 [[panel]]\ntitle = \"N{n}\"\nsource = \"s{n}\"\nkind = \"kpi\"\nvalue = \"n\"\n"
            );
        }
        std::fs::write(dir.join("t.toml"), spec).unwrap();
        let path = dir.join("t.toml").to_string_lossy().into_owned();
        let (_, dash) = load(&path).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        let open = || {
            let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
            d.interactive = true;
            d
        };
        let key = |d: &mut Dash, c: char| {
            d.key(crossterm::event::KeyEvent::from(
                crossterm::event::KeyCode::Char(c),
            ))
        };
        // A refresh of one source asks about all three, in one question.
        let mut d = open();
        let mut pending = Pending::default();
        start_refresh(&mut d, &rt, &tx, vec![0], &mut pending);
        let Some(Popup::ReadOnly { commands, .. }) = &d.popup else {
            panic!("no question")
        };
        assert_eq!(commands.len(), 3);
        // In a short pane y waits while rows are unseen; scrolling down reads them.
        let mut t = Terminal::new(TestBackend::new(60, 14)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        assert!(
            key(&mut d, 'y').is_none() && d.popup.is_some(),
            "y before the end"
        );
        let mut yes = None;
        for _ in 0..20 {
            key(&mut d, ' ');
            t.draw(|f| d.draw(f)).unwrap();
            d.a_moment_later();
            yes = key(&mut d, 'y');
            if yes.is_some() {
                break;
            }
        }
        assert!(matches!(yes, Some(Effect::ReadOnly(true))));
        resume(&mut d, &rt, &tx, pending, true).unwrap();
        assert_eq!(confirmed().len(), 3, "each command keeps its own key");
        let mut got: Vec<usize> = (0..3)
            .map(|_| match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(Msg::Fetched(i, _)) => i,
                _ => panic!("not fetched"),
            })
            .collect();
        got.sort();
        assert_eq!(got, [0, 1, 2]);
        let mut d = open();
        start_refresh(&mut d, &rt, &tx, vec![0, 1, 2], &mut Pending::default());
        assert!(d.popup.is_none(), "asked again");
        // n refuses them all, and stores nothing.
        std::fs::remove_file(dir.join("read-only.json")).unwrap();
        let mut d = open();
        let mut pending = Pending::default();
        start_refresh(&mut d, &rt, &tx, vec![2], &mut pending);
        resume(&mut d, &rt, &tx, pending, false).unwrap();
        assert!(
            d.sources
                .iter()
                .all(|s| s.error.as_deref() == Some(NOT_CONFIRMED))
        );
        assert!(confirmed().is_empty());
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_relative_spec_path_runs_its_relative_command_once_resolved() {
        // Tests run from the crate root, the parent of tests/: a relative path.
        let (_, dash) = load("tests/fixtures/dash_relative.toml").unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let result = rt
            .block_on(fetch_local(&dash.sources[0], &dash.dir))
            .unwrap();
        assert_eq!(mapping::data_root(&result)["n"], 3);
    }

    #[test]
    fn json_view_distinguishes_missing_data_from_a_failed_refresh() {
        let (_, board) = load(fixtures().join("dash_local.toml").to_str().unwrap()).unwrap();
        let mut d = Dash::new(board, Palette::preset(Preset::Terminal), vec![]);
        d.set_fetched(0, Fetched {
            at: views::now(),
            result: fetch(Fetch::File("local/orders.json".into())).unwrap(),
        });
        d.set_failed(0, "offline".into());
        let v = json_view(&d);
        assert_eq!(v["sources"][0]["freshness"], "failed");
        assert_eq!(v["sources"][0]["has_data"], true);
        assert_eq!(v["panels"][0]["source_id"], d.dash.sources[0].id);
        assert_eq!(v["panels"][0]["data"]["value"], 4);
        assert_eq!(v["sources"][1]["freshness"], "missing");
        assert_eq!(v["sources"][1]["has_data"], false);
        assert_eq!(v["sources"][1]["age_seconds"], Value::Null);
    }

    #[test]
    fn json_view_tracks_retries_and_source_free_panels() {
        let board = Dashboard::parse(r#"
title = "Health"
[[source]]
id = "s"
file = "sample.json"
[[panel]]
title = "Note"
kind = "text"
text = "Static"
"#).unwrap();
        let mut d = Dash::new(board, Palette::preset(Preset::Terminal), vec![]);
        d.set_failed(0, "offline".into());
        let v = json_view(&d);
        assert_eq!(v["panels"][0].get("source_id"), Some(&Value::Null));
        assert_eq!(v["sources"][0]["freshness"], "failed");
        assert_eq!(v["sources"][0]["has_data"], false);
        assert_eq!(v["sources"][0].get("age_seconds"), Some(&Value::Null));
        d.start_live(&[0]);
        assert_eq!(json_view(&d)["sources"][0]["freshness"], "failed");
        d.set_failed(0, "offline".into());
        d.start_refresh(&[0]);
        let v = json_view(&d);
        assert_eq!(v["sources"][0]["freshness"], "refreshing");
        assert_eq!(v["sources"][0]["error"], "offline");
        d.set_fetched(0, Fetched { at: i64::MAX, result: json!({}) });
        let v = json_view(&d);
        assert_eq!(v["sources"][0]["freshness"], "fresh");
        assert_eq!(v["sources"][0]["age_seconds"], 0);
        assert_eq!(v["sources"][0]["error"], Value::Null);
    }

    #[test]
    fn json_view_carries_values_text_captions_and_errors() {
        let (_, dash) = load(fixtures().join("dash_local.toml").to_str().unwrap()).unwrap();
        assert_eq!(dash.dir, fixtures());
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        d.set_fetched(
            0,
            Fetched {
                at: 100,
                result: fetch(Fetch::File("local/orders.json".into())).unwrap(),
            },
        );
        d.set_failed(1, "reading local/latency.txt: gone".into());
        d.focus = 3;
        d.touch();
        d.set_fetched(
            2,
            Fetched {
                at: 200,
                result: fetch(Fetch::File("local/orders.json".into())).unwrap(),
            },
        );
        let v = json_view(&d);
        assert_eq!(v["title"], "Shop, live");
        assert_eq!(v["updated"], 100);
        assert_eq!(v["live_every"], 5);
        let p = &v["panels"];
        assert_eq!(p[0]["kind"], "kpi");
        assert_eq!(p[0]["data"]["value"], 4);
        assert_eq!(p[1]["data"]["text"], "$1,196.00");
        assert_eq!(p[2]["data"], Value::Null);
        assert_eq!(p[2]["error"], "reading local/latency.txt: gone");
        assert_eq!(p[0]["summary"], "4");
        assert_eq!(p[2]["summary"], "✕ reading local/latency.txt: gone", "a failure as glyph plus words");
        assert_eq!(p[3]["summary"], "paid 2 · open 1 · refunded 1");
        assert_eq!(p[3]["data"]["points"][0]["label"], "paid");
        assert_eq!(
            p[3]["caption"], "paid · 2 (2 rows)",
            "the focused panel's selection"
        );
        assert_eq!(p[4]["id"], "orders");
        assert_eq!(p[4]["data"]["rows"][2][1], "Mei Chen");
        assert_eq!(v["sources"][1]["error"], "reading local/latency.txt: gone");
        assert_eq!(v["sources"][2]["from"], "exec cat local/orders.json");
        assert_eq!(v["sources"][2]["refresh_every"], 30);
    }

    /// A stand-in MCP server: when it starts it appends a record next to
    /// itself, then exits. Returns that marker's path. A record is the count
    /// of arguments, the folder, then each argument, every one ending in a
    /// NUL (which no argument can hold), so their bounds are exact.
    fn fake_server(dir: &Path) -> PathBuf {
        let srv = dir.join("srv.sh");
        std::fs::write(&srv, "#!/bin/sh\nprintf '%s\\0' \"$#\" \"$PWD\" \"$@\" >> \"$0.started\"\n").unwrap();
        std::process::Command::new("chmod").arg("+x").arg(&srv).status().unwrap();
        dir.join("srv.sh.started")
    }

    /// Each start the marker recorded: its folder, then each argument.
    /// Each start the marker holds: its folder, then its arguments. No
    /// marker is no start; a marker that cannot be read, or a short record
    /// or anything after the last whole record, fails the test.
    fn starts(marker: &Path) -> Vec<Vec<String>> {
        let text = match std::fs::read_to_string(marker) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return vec![],
            Err(e) => panic!("reading {}: {e}", marker.display()),
        };
        let mut rest = text.as_str();
        let mut out = vec![];
        while !rest.is_empty() {
            let mut field = || {
                let (f, after) = rest.split_once('\0').unwrap_or_else(|| panic!("a field without its NUL: {rest:?}"));
                rest = after;
                f.to_string()
            };
            let n: usize = field().parse().expect("a record starts with its count");
            out.push((0..=n).map(|_| field()).collect());
        }
        out
    }

    fn start(dir: &Path, args: &[&str]) -> Vec<String> {
        let mut v = vec![dir.display().to_string()];
        v.extend(args.iter().map(|a| a.to_string()));
        v
    }

    /// A board in `dir` whose one source starts `./srv.sh --stdio <arg>`.
    fn server_board(dir: &Path, arg: &str) -> String {
        let spec = format!(
            "title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"./srv.sh\", \"--stdio\", {arg:?}]\ntool = \"stats\"\n\
             [[panel]]\ntitle = \"N\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n"
        );
        std::fs::write(dir.join("t.toml"), spec).unwrap();
        dir.join("t.toml").to_string_lossy().into_owned()
    }

    fn server_of(dash: &Dashboard) -> &crate::mcp::Target {
        match &dash.sources[0].fetch {
            Fetch::Tool { via: Via::Mcp(t), .. } => t,
            other => panic!("not an MCP source: {other:?}"),
        }
    }

    #[test]
    fn a_board_starts_its_mcp_server_only_once_the_owner_confirms_that_exact_command() {
        let dir = scratch("server-trust");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        let started = fake_server(&dir);
        let path = server_board(&dir, "a\tb");
        let (_, dash) = load(&path).unwrap();
        // Without a terminal it never starts: --print, --json, --follow, dash check.
        for json in [false, true] {
            let o = Options { theme: None, float: false, print: true, json, follow: false, width: 80, minimal: false, reveal: None };
            open(&path, &o).unwrap();
        }
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.print = true;
        follow::run(&mut d, None, &mut Vec::new(), |_| false).unwrap();
        check(&path, &[]).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.print = true;
        start_refresh(&mut d, &rt, &tx, vec![0], &mut Pending::default());
        assert_eq!(d.sources[0].error.as_deref(), Some(NOT_OPENED));
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        // Whatever calls it, the door itself stays shut.
        assert_eq!(board_server(server_of(&dash), dash.sources[0].run.as_ref()), Err(NOT_CONFIRMED.into()));
        assert!(!started.exists(), "a board started an unconfirmed server");
        // In a terminal it asks first, as for a command: folder, program, each argument.
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        let mut pending = Pending::default();
        start_refresh(&mut d, &rt, &tx, vec![0], &mut pending);
        let Some(Popup::ReadOnly { commands, servers, .. }) = &d.popup else {
            panic!("no question")
        };
        let real = std::fs::canonicalize(&dir).unwrap();
        let want = vec![
            format!("in       {}", command::quoted(&real.to_string_lossy())),
            format!("program  {}", command::quoted(&real.join("srv.sh").to_string_lossy())),
            "1        \"--stdio\"".to_string(),
            "2        \"a\\tb\"".to_string(),
        ];
        assert!(commands.is_empty());
        assert_eq!(servers, &[want]);
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err() && !started.exists());
        // y waits until every row of the question has been on screen.
        let y = crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char('y'));
        for (w, h, answer) in [(30, 6, None), (120, 40, Some(true))] {
            Terminal::new(TestBackend::new(w, h)).unwrap().draw(|f| d.draw(f)).unwrap();
            d.a_moment_later();
            assert_eq!(d.key(y).map(|e| matches!(e, Effect::ReadOnly(true))), answer, "{w}x{h}");
        }
        resume(&mut d, &rt, &tx, pending, true).unwrap();
        // The stand-in is no real server: the call fails, but it started.
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Msg::Failed(0, _) | Msg::Fetched(0, _))));
        // In the spec's folder, with exactly those arguments.
        assert_eq!(starts(&started), [start(&real, &["--stdio", "a\tb"])]);
        assert!(unconfirmed(&dash, &[0]).is_empty());
        // The yes is for this command: another argument asks again.
        let (_, changed) = load(&server_board(&dir, "a b")).unwrap();
        assert_eq!(unconfirmed(&changed, &[0]), [0]);
        // So does another folder, with the same spec and server.
        let elsewhere = scratch("server-trust-moved");
        fake_server(&elsewhere);
        let (_, moved) = load(&server_board(&elsewhere, "a\tb")).unwrap();
        assert_eq!(unconfirmed(&moved, &[0]), [0]);
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&elsewhere);
    }

    #[test]
    fn a_yes_saves_only_what_the_question_showed() {
        let dir = scratch("server-shown");
        let answers = dir.join("read-only.json");
        ANSWERS.with(|a| *a.borrow_mut() = Some(answers.clone()));
        let started = fake_server(&dir);
        std::fs::write(
            dir.join("t.toml"),
            "title = \"t\"\n\
             [[source]]\nid = \"a\"\ncommand = [\"./srv.sh\", \"A\"]\ntool = \"stats\"\n\
             [[source]]\nid = \"b\"\ncommand = [\"./srv.sh\", \"B\"]\ntool = \"stats\"\n\
             [[panel]]\ntitle = \"A\"\nsource = \"a\"\nkind = \"kpi\"\nvalue = \"n\"\n\
             [[panel]]\ntitle = \"B\"\nsource = \"b\"\nkind = \"kpi\"\nvalue = \"n\"\n",
        )
        .unwrap();
        let (_, dash) = load(&dir.join("t.toml").to_string_lossy()).unwrap();
        let (a, b) = (trust_label(&dash.sources[0], &dash).unwrap(), trust_label(&dash.sources[1], &dash).unwrap());
        // B already has its yes, so the question shows A alone.
        remember_read_only(&[b.clone()]).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        let mut pending = Pending::default();
        start_refresh(&mut d, &rt, &tx, vec![0, 1], &mut pending);
        let Some(Popup::ReadOnly { servers, .. }) = &d.popup else { panic!("no question") };
        assert_eq!(servers, &[command_lines(&dash.sources[0]).unwrap()]);
        // While it is open, B's yes is taken back.
        std::fs::write(&answers, "[]").unwrap();
        let y = crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char('y'));
        Terminal::new(TestBackend::new(120, 40)).unwrap().draw(|f| d.draw(f)).unwrap();
        d.a_moment_later();
        assert!(matches!(d.key(y), Some(Effect::ReadOnly(true))));
        resume(&mut d, &rt, &tx, pending, true).unwrap();
        // A starts; B, never shown, stays blocked and its yes stays gone.
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Msg::Failed(0, _) | Msg::Fetched(0, _))));
        assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
        assert_eq!(d.sources[1].error.as_deref(), Some(NOT_CONFIRMED));
        assert_eq!(confirmed(), [a]);
        assert_eq!(unconfirmed(&dash, &[0, 1]), [1]);
        let real = std::fs::canonicalize(&dir).unwrap();
        assert_eq!(starts(&started), [start(&real, &["A"])]);
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Each row of a drawn buffer, cell by cell, exactly as drawn.
    fn rows(t: &Terminal<TestBackend>) -> Vec<String> {
        let buf = t.backend().buffer();
        (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect())
            .collect()
    }

    #[test]
    fn a_yes_waits_for_a_popup_wide_enough_to_draw_every_character() {
        // Every value is ASCII once quoted, so only the board's own words
        // can hold a character too wide for a narrow body: here, its confirm.
        let dir = scratch("server-narrow");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        let started = fake_server(&dir);
        std::fs::write(
            dir.join("t.toml"),
            "title = \"t\"\n[[source]]\nid = \"f\"\nfile = \"t.toml\"\n\
             [[panel]]\ntitle = \"N\"\nsource = \"f\"\nkind = \"text\"\n\
             [[action]]\nkey = \"e\"\nlabel = \"Note\"\ncommand = [\"./srv.sh\", \"a界b\"]\ntool = \"note\"\n\
             confirm = \"Note 界?\"\n",
        )
        .unwrap();
        let (_, dash) = load(&dir.join("t.toml").to_string_lossy()).unwrap();
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        let key = |c| crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char(c));
        assert_eq!(d.key(key('e')), None, "{:?}", d.status);
        assert!(matches!(d.popup, Some(Popup::Confirm { .. })), "no confirm");
        // A one-cell body: the whole confirm is on screen, row by row, but
        // the two-cell character of its question cannot be drawn.
        let mut t = Terminal::new(TestBackend::new(7, 3000)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let r = d.review().unwrap();
        assert!(r.page >= r.rows && r.page > 0, "every row is on screen: {r:?}");
        assert!(!rows(&t).concat().contains('界'));
        d.a_moment_later();
        assert_eq!(d.key(key('y')), None);
        assert!(d.status.as_ref().is_some_and(|(s, _)| s.contains("wider")), "{:?}", d.status);
        assert!(d.popup.is_some());
        // Wide enough, the same confirm shows it, and the argument escaped,
        // and takes the yes.
        let mut t = Terminal::new(TestBackend::new(120, 40)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let screen = rows(&t).concat();
        assert!(screen.contains('界') && screen.contains("1        \"a\\u{754c}b\""), "{screen}");
        d.a_moment_later();
        let Some(Effect::Run { command: Some(c), .. }) = d.key(key('y')) else { panic!("{:?}", d.status) };
        remember_read_only(&[server_label(&c)]).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        spawn_action(&rt, 0, &dash.actions[0], json!({}), Some(c), None, &tx);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Msg::ActionDone { .. })));
        let real = std::fs::canonicalize(&dir).unwrap();
        assert_eq!(starts(&started), [start(&real, &["a界b"])]);
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_server_argument_is_drawn_in_ascii_and_starts_byte_for_byte() {
        let dir = scratch("server-ascii");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        let started = fake_server(&dir);
        // A combining mark, a zero-width space and joiner, a right-to-left
        // override, a wide character and a zero-width letter, written as
        // themselves in the board.
        let arg = "e\u{301}x\u{200b}y\u{200d}z\u{202e}w界\u{1160}";
        std::fs::write(
            dir.join("t.toml"),
            format!(
                "title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"./srv.sh\", \"{arg}\"]\ntool = \"stats\"\n\
                 [[panel]]\ntitle = \"N\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n"
            ),
        )
        .unwrap();
        let (_, dash) = load(&dir.join("t.toml").to_string_lossy()).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        let mut pending = Pending::default();
        start_refresh(&mut d, &rt, &tx, vec![0], &mut pending);
        assert!(matches!(d.popup, Some(Popup::ReadOnly { .. })), "no question");
        let mut t = Terminal::new(TestBackend::new(120, 40)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let rows = rows(&t);
        // 1. Each is drawn as its escape, on the argument's row.
        let row = rows.iter().find(|r| r.contains("1        \"e")).unwrap_or_else(|| panic!("{rows:#?}"));
        assert!(row.contains("1        \"e\\u{301}x\\u{200b}y\\u{200d}z\\u{202e}w\\u{754c}\\u{1160}\""), "{row}");
        // 2. Inside the popup, every row from the folder to the argument,
        // wrapped or not, is ASCII.
        let real = std::fs::canonicalize(&dir).unwrap();
        let from = rows.iter().position(|r| r.contains("in       \"")).unwrap_or_else(|| panic!("{rows:#?}"));
        let to = rows.iter().position(|r| r.contains("1        \"")).unwrap();
        assert!(rows[from + 1..to].iter().any(|r| r.contains("program  \"")), "{rows:#?}");
        for r in &rows[from..=to] {
            let inside = &r[r.find('│').unwrap() + '│'.len_utf8()..r.rfind('│').unwrap()];
            assert!(inside.is_ascii(), "{inside:?}");
        }
        assert!(!rows.concat().chars().any(|c| arg.contains(c) && !c.is_ascii()), "{rows:#?}");
        // 3. After the yes, the server gets the argument exactly as written.
        d.a_moment_later();
        let y = crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char('y'));
        assert!(matches!(d.key(y), Some(Effect::ReadOnly(true))), "{:?}", d.status);
        resume(&mut d, &rt, &tx, pending, true).unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Msg::Failed(0, _) | Msg::Fetched(0, _))));
        assert_eq!(starts(&started), [start(&real, &[arg])]);
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Pages the open question to its end in tall frames, then answers y:
    /// its rows, and whether y took it.
    fn page_to_end(d: &mut Dash) -> (usize, bool) {
        use crossterm::event::{KeyCode, KeyEvent};
        let mut t = Terminal::new(TestBackend::new(60, 30_000)).unwrap();
        loop {
            t.draw(|f| d.draw(f)).unwrap();
            let r = d.review().expect("a question is open");
            let Some(Popup::Confirm { scroll, .. } | Popup::ReadOnly { scroll, .. }) = &d.popup else { unreachable!() };
            if (*scroll).min(r.rows.saturating_sub(r.page)) + r.page >= r.rows {
                break;
            }
            d.key(KeyEvent::from(KeyCode::PageDown));
        }
        d.a_moment_later();
        let rows = d.review().unwrap().rows;
        let e = d.key(KeyEvent::from(KeyCode::Char('y')));
        (rows, matches!(e, Some(Effect::Run { .. } | Effect::ReadOnly(true))))
    }

    /// Past 65,535 rows a question cannot be scrolled whole, so y is
    /// refused even with every row the popup can reach paged through.
    fn too_long(n: usize, open: &dyn Fn(usize) -> Dash) -> (usize, bool) {
        let mut d = open(n);
        let (rows, yes) = page_to_end(&mut d);
        if !yes {
            assert!(d.status.as_ref().is_some_and(|(s, _)| s.contains("too long to show whole, so it cannot run")), "{rows} rows: {:?}", d.status);
        }
        (rows, yes)
    }

    #[test]
    fn a_read_only_question_too_long_to_scroll_refuses_y() {
        let open = |n: usize| {
            let mut d = Dash::new(Dashboard::parse("title = \"t\"\n[[source]]\nid = \"f\"\nfile = \"d.json\"\n[[panel]]\nsource = \"f\"\ntitle = \"N\"\nkind = \"text\"\n").unwrap(), Palette::preset(Preset::Terminal), vec![]);
            d.interactive = true;
            d.popup = Some(Popup::ReadOnly {
                tools: vec![],
                commands: vec![std::iter::once("/bin/echo".to_string()).chain((0..n).map(|_| "A=1".to_string())).collect()],
                servers: vec![],
                sessions: false,
                scroll: 0,
                review: Default::default(),
            });
            d
        };
        let (rows, yes) = too_long(65_400, &open);
        assert!(yes && rows <= command::MOST_ROWS, "{rows}");
        let (rows, yes) = too_long(65_600, &open);
        assert!(!yes && rows > command::MOST_ROWS, "{rows}");
    }

    /// An exec action's confirm, from a board, with `n` arguments.
    fn exec_confirm(n: usize) -> Dash {
        let args = vec!["\"A=1\""; n].join(", ");
        let spec = format!("title = \"t\"\n[[source]]\nid = \"f\"\nfile = \"d.json\"\n[[panel]]\ntitle = \"N\"\nsource = \"f\"\nkind = \"text\"\n[[action]]\nkey = \"e\"\nlabel = \"Run\"\nexec = [\"/usr/bin/env\", {args}, \"true\"]\nconfirm = \"Run it?\"\n");
        let mut d = Dash::new(Dashboard::parse(&spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        d.key(crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char('e')));
        assert!(matches!(d.popup, Some(Popup::Confirm { .. })), "no confirm: {:?}", d.status);
        d
    }

    #[test]
    fn a_confirm_too_long_to_scroll_refuses_y() {
        let (rows, yes) = too_long(65_399, &exec_confirm);
        assert!(yes && rows <= command::MOST_ROWS, "{rows}");
        let (rows, yes) = too_long(65_599, &exec_confirm);
        assert!(!yes && rows > command::MOST_ROWS, "{rows}");
    }

    #[test]
    fn an_input_too_long_to_scroll_refuses_y() {
        use crossterm::event::{KeyCode, KeyEvent};
        // Typed into the Input popup, the text is one argument, cut by
        // character into rows of the confirm that follows.
        let open = |n: usize| {
            let spec = "title = \"t\"\n[[source]]\nid = \"f\"\nfile = \"d.json\"\n[[panel]]\ntitle = \"N\"\nsource = \"f\"\nkind = \"text\"\n[[action]]\nkey = \"m\"\nlabel = \"Say\"\ninput = \"Say\"\nexec = [\"/bin/echo\", \"{input}\"]\nconfirm = \"Say it?\"\n";
            let mut d = Dash::new(Dashboard::parse(spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
            d.interactive = true;
            d.key(KeyEvent::from(KeyCode::Char('m')));
            let Some(Popup::Input { text, .. }) = &mut d.popup else { panic!("no input: {:?}", d.status) };
            *text = "x".repeat(n);
            d.key(KeyEvent::from(KeyCode::Enter));
            assert!(matches!(d.popup, Some(Popup::Confirm { .. })), "no confirm: {:?}", d.status);
            d
        };
        let (rows, yes) = too_long(65_400 * 54, &open);
        assert!(yes && rows <= command::MOST_ROWS, "{rows}");
        let (rows, yes) = too_long(65_600 * 54, &open);
        assert!(!yes && rows > command::MOST_ROWS, "{rows}");
    }

    /// A popup as a person sees it at `w`×`h`: every row of its body, paged
    /// through with PgDn, and whether `y` then takes it. No rows when the
    /// popup has no room for any.
    fn look(d: &mut Dash, w: u16, h: u16) -> (Vec<String>, bool) {
        use crossterm::event::{KeyCode, KeyEvent};
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        let mut body: Vec<Option<String>> = vec![];
        let mut cells = None;
        loop {
            t.draw(|f| d.draw(f)).unwrap();
            let r = d.review().expect("a question is open");
            if r.page == 0 {
                body.clear();
                break;
            }
            // The popup's box is every cell drawn as the popup; its body
            // starts a row below its top border, two cells in from each side.
            let (x0, y0, x1) = *cells.get_or_insert_with(|| {
                let (mut x0, mut y0, mut x1) = (u16::MAX, u16::MAX, 0);
                for y in 0..h {
                    for x in 0..w {
                        if d.hit_at(x, y) == Some(ui::Hit::Popup) {
                            (x0, y0, x1) = (x0.min(x), y0.min(y), x1.max(x));
                        }
                    }
                }
                (x0, y0, x1)
            });
            let Some(Popup::Confirm { scroll, .. } | Popup::ReadOnly { scroll, .. }) = &d.popup else { unreachable!() };
            let top = (*scroll).min(r.rows.saturating_sub(r.page));
            body.resize(r.rows, None);
            let buf = t.backend().buffer();
            for k in 0..r.page.min(r.rows - top) {
                let y = y0 + 1 + k as u16;
                body[top + k] = Some((x0 + 2..x1.saturating_sub(1)).map(|x| buf[(x, y)].symbol()).collect());
            }
            if top + r.page >= r.rows {
                break;
            }
            d.key(KeyEvent::from(KeyCode::PageDown));
        }
        d.a_moment_later();
        let yes = matches!(
            d.key(KeyEvent::from(KeyCode::Char('y'))),
            Some(Effect::Run { .. } | Effect::ReadOnly(true))
        );
        let body = body.into_iter().collect::<Option<Vec<_>>>().expect("every row was on screen");
        (body, yes)
    }

    /// Is `line` drawn exactly, from the start of a row, its wrapped rows
    /// joined cell by cell? Each line that shows a value ends in a quote or
    /// JSON's own punctuation, so only the padding after it is let go.
    fn drawn_exactly(body: &[String], line: &str) -> bool {
        let cw = body.first().map_or(0, |r| r.chars().count());
        if cw == 0 {
            return false;
        }
        let n = line.chars().count().div_ceil(cw);
        body.windows(n).any(|rows| rows.concat().trim_end_matches(' ') == line)
    }

    /// The whole class of round 1 to 4 findings at once: for every popup
    /// whose `y` approves or runs something, at every width up to 160 and
    /// two heights, each value is drawn exactly, read back from the cells,
    /// or `y` is refused; and two boards one character apart never draw the
    /// same question that `y` takes.
    fn every_value_drawn_exactly(only: &str) {
        let dir = scratch(&format!("sweep-{}", only.replace(|c: char| !c.is_ascii_alphanumeric(), "-")));
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        fake_server(&dir);
        let real = std::fs::canonicalize(&dir).unwrap();
        let q = |s: &str| serde_json::to_string(s).unwrap(); // a TOML basic string too
        let list = |v: &[String]| v.iter().map(|s| q(s)).collect::<Vec<_>>().join(", ");
        // Words of 1 to 14 letters, one space apart: at most widths some
        // space falls at a row's end.
        let words = (1..=14).map(|n| &"abcdefghijklmn"[..n]).collect::<Vec<_>>().join(" ");
        let gap = format!("{} b", "a".repeat(82));
        let awkward = |gap: &str| -> Vec<String> {
            vec![
                words.clone(),
                gap.into(),
                "  lead".into(),
                "trail  ".into(),
                "dou  ble".into(),
                "   ".into(),
                "z".repeat(130),
                "e\u{754c}".into(),
                "e\\u{754c}".into(),
                "back\\slash".into(),
            ]
        };
        let (main, twin) = (awkward(&gap), awkward(&gap.replace(" b", "b")));
        let srv = |v: &[String]| list(&[&["./srv.sh".to_string()][..], v].concat());
        let command = |v: &[String]| {
            let mut l = vec![
                format!("in       {}", command::quoted(&real.to_string_lossy())),
                format!("program  {}", command::quoted(&real.join("srv.sh").to_string_lossy())),
            ];
            l.extend(v.iter().enumerate().map(|(i, a)| format!("{:<8} {}", i + 1, command::quoted(a))));
            l
        };
        // An action's args: each awkward value under an awkward key.
        let args = |v: &[String]| -> (String, Vec<String>) {
            let mut kv: Vec<(String, String)> = v.iter().map(|s| (format!("k{s}"), s.clone())).collect();
            kv.sort();
            let toml = kv.iter().map(|(k, s)| format!("{} = {}", q(k), q(s))).collect::<Vec<_>>().join(", ");
            let json: serde_json::Map<String, Value> = kv.into_iter().map(|(k, s)| (k, Value::String(s))).collect();
            let shown = serde_json::to_string_pretty(&json).unwrap().lines().map(|l| format!("  {}", command::ascii(l))).collect();
            (format!("args = {{ {toml} }}\n"), shown)
        };
        let kpi = |id: &str| format!("[[panel]]\ntitle = \"N\"\nsource = \"{id}\"\nkind = \"kpi\"\nvalue = \"n\"\n");
        let text = "[[source]]\nid = \"f\"\nfile = \"d.json\"\n[[panel]]\ntitle = \"N\"\nsource = \"f\"\nkind = \"text\"\n";
        std::fs::write(dir.join("d.json"), "{}").unwrap();
        let tool = "list  items ";
        // An action fills `{...}` from a row, so its own values hold no brace.
        let plain = |v: &[String]| -> Vec<String> { v.iter().filter(|s| !s.contains('{')).cloned().collect() };
        // Each popup as (name, the key that opens it or none for a refresh,
        // then for each of a board and its twin: its spec and the lines that
        // must show each value the yes covers).
        type Board = (String, Vec<String>);
        let mut cases: Vec<(&str, Option<char>, Board, Board)> = vec![];
        let mut each = |name, key, spec: &dyn Fn(&[String]) -> Board| cases.push((name, key, spec(&main), spec(&twin)));
        each("exec source", None, &|v| {
            (format!("title = \"t\"\n[[source]]\nid = \"s\"\nexec = [{}]\n{}", srv(v), kpi("s")), command(v))
        });
        each("MCP stdio source", None, &|v| {
            (format!("title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [{}]\ntool = \"stats\"\n{}", srv(v), kpi("s")), command(v))
        });
        each("connector", None, &|v| {
            let mut spec = "title = \"t\"\n".to_string();
            let mut shown = vec![];
            for (i, server) in v.iter().enumerate() {
                let tool = &v[(i + 1) % v.len()];
                spec += &format!("[[source]]\nid = \"c{i}\"\nconnector = {}\ntool = {}\n{}", q(server), q(tool), kpi(&format!("c{i}")));
                shown.push(format!("• {} {}", command::quoted(server), command::quoted(tool)));
            }
            (spec, shown)
        });
        each("connector action", Some('e'), &|v| {
            let server = &v[1];
            let (args, mut shown) = args(&plain(&main));
            shown.push(format!(
                "tool  {} {} (claude.ai connector, via claude -p)",
                command::quoted(server), command::quoted(tool)
            ));
            (
                format!("title = \"t\"\n{text}[[action]]\nkey = \"e\"\nlabel = \"Note\"\nconnector = {}\ntool = {}\n{args}confirm = \"Note it?\"\n", q(server), q(tool)),
                shown,
            )
        });
        each("exec action", Some('e'), &|v| {
            let v = &plain(v);
            (format!("title = \"t\"\n{text}[[action]]\nkey = \"e\"\nlabel = \"Run\"\nexec = [{}]\nconfirm = \"Run it?\"\n", srv(v)), command(v))
        });
        // Its args are drawn as an HTTP action's are, swept below.
        each("MCP stdio action", Some('e'), &|v| {
            let v = &plain(v);
            let on = [&["./srv.sh".to_string()][..], v].concat().iter().map(|s| command::quoted(s)).collect::<Vec<_>>().join(" ");
            let mut shown = vec![format!("tool  {} on {on}", command::quoted(tool))];
            shown.extend(command(v));
            (
                format!("title = \"t\"\n{text}[[action]]\nkey = \"e\"\nlabel = \"Note\"\ncommand = [{}]\ntool = {}\nconfirm = \"Note it?\"\n", srv(v), q(tool)),
                shown,
            )
        });
        // An HTTP action, whose twin differs only in its URL: the round-4
        // URL, and one with a space at many places.
        let site = "https://example.invalid/";
        let urls = [
            ("MCP HTTP action", format!("{site}{}b", "a".repeat(49)), format!("{site}{} b", "a".repeat(49))),
            ("MCP HTTP action, spaced URL", format!("{site}{words}"), format!("{site}{}", words.replacen(" abcdefghij", "abcdefghij", 1))),
        ];
        for (name, a, b) in urls {
            let (args, shown) = args(&plain(&main));
            let post = |url: &str| {
                let mut shown = shown.clone();
                shown.push(format!("tool  {} on {}", command::quoted(tool), command::quoted(url)));
                (format!("title = \"t\"\n{text}[[action]]\nkey = \"e\"\nlabel = \"Post\"\nurl = {}\ntool = {}\n{args}confirm = \"Post it?\"\n", q(url), q(tool)), shown)
            };
            cases.push((name, Some('e'), post(&b), post(&a)));
        }
        let mut boards = vec![];
        for (i, (name, key, a, b)) in cases.into_iter().enumerate() {
            assert_ne!(a, b, "{name}: a twin one character apart");
            let path = |spec: &str, twin: bool| {
                let p = dir.join(format!("{i}{}.toml", if twin { "b" } else { "a" }));
                std::fs::write(&p, spec).unwrap();
                load(&p.to_string_lossy()).unwrap_or_else(|e| panic!("{name}: {e:#}")).1
            };
            boards.push((name, key, (path(&a.0, false), a.1), (path(&b.0, true), b.1)));
        }
        // The sessions board: its path, a folder each value deep.
        let sessions = |gap: &str| {
            let mut p = dir.join("sessions");
            for v in awkward(gap) {
                p = p.join(v);
            }
            std::fs::create_dir_all(&p).unwrap();
            let p = std::fs::canonicalize(p).unwrap().join("b.toml");
            std::fs::write(&p, format!("title = \"t\"\n[[source]]\nid = \"a\"\nbuiltin = \"agents\"\n{}", kpi("a").replace("\"n\"", "\"summary.sessions\""))).unwrap();
            let dash = load(&p.to_string_lossy()).unwrap().1;
            assert_eq!(dash.spec, p);
            let shown = vec![format!("board  {}", command::quoted(&p.to_string_lossy()))];
            (dash, shown)
        };
        boards.push(("sessions board", None, sessions(&gap), sessions(&gap.replace(" b", "b"))));

        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, _rx) = channel::<Msg>();
        let open = |dash: &Dashboard, key: Option<char>| {
            let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
            d.interactive = true;
            match key {
                Some(c) => assert_eq!(d.key(crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char(c))), None, "{:?}", d.status),
                None => start_refresh(&mut d, &rt, &tx, (0..dash.sources.len()).collect(), &mut Pending::default()),
            }
            assert!(matches!(d.popup, Some(Popup::Confirm { .. } | Popup::ReadOnly { .. })), "no question");
            d
        };
        // Each kind of failure: the first value it shows for, and every
        // width and height it shows at.
        let mut failed: BTreeMap<String, (String, Vec<(u16, u16)>)> = BTreeMap::new();
        let mut fail = |what: String, w, h, why: String| {
            failed.entry(what).or_insert((why, vec![])).1.push((w, h));
        };
        let mut accepted = 0;
        for (name, key, (a, a_shown), (b, b_shown)) in boards.iter().filter(|b| b.0 == only) {
            for h in [16, 50] {
                for w in 1..=160 {
                    let mut seen = vec![];
                    for (dash, shown) in [(a, a_shown), (b, b_shown)] {
                        let (body, yes) = look(&mut open(dash, *key), w, h);
                        let wrong: Vec<&String> = shown.iter().filter(|l| !drawn_exactly(&body, l)).collect();
                        if yes && !wrong.is_empty() {
                            fail(format!("{name}: y took a value not drawn exactly"), w, h, format!("{:?}", wrong[0]));
                        }
                        if !yes && wrong.is_empty() && w >= 40 {
                            fail(format!("{name}: y refused a question drawn exactly"), w, h, String::new());
                        }
                        accepted += yes as usize;
                        seen.push((body, yes));
                    }
                    if seen[0].1 && seen[1].1 && seen[0].0 == seen[1].0 {
                        fail(format!("{name}: two boards one space apart drew the same question"), w, h, String::new());
                    }
                }
            }
        }
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
        let report: Vec<String> = failed
            .iter()
            .map(|(what, (why, at))| {
                let at: Vec<String> = at.iter().map(|(w, h)| format!("{w}x{h}")).collect();
                format!("{what} {why}\n  at {} sizes: {}", at.len(), at.join(" "))
            })
            .collect();
        assert!(report.is_empty(), "{}", report.join("\n"));
        assert!(accepted > 0, "no {only}");
    }

    // The sweep, one popup per test so they run side by side.
    #[test]
    fn every_value_drawn_exactly_exec_source() {
        every_value_drawn_exactly("exec source");
    }

    #[test]
    fn every_value_drawn_exactly_mcp_stdio_source() {
        every_value_drawn_exactly("MCP stdio source");
    }

    #[test]
    fn every_value_drawn_exactly_connector() {
        every_value_drawn_exactly("connector");
    }

    #[test]
    fn every_value_drawn_exactly_connector_action() {
        every_value_drawn_exactly("connector action");
    }

    #[test]
    fn every_value_drawn_exactly_sessions_board() {
        every_value_drawn_exactly("sessions board");
    }

    #[test]
    fn every_value_drawn_exactly_exec_action() {
        every_value_drawn_exactly("exec action");
    }

    #[test]
    fn every_value_drawn_exactly_mcp_stdio_action() {
        every_value_drawn_exactly("MCP stdio action");
    }

    #[test]
    fn every_value_drawn_exactly_mcp_http_action() {
        every_value_drawn_exactly("MCP HTTP action");
    }

    #[test]
    fn every_value_drawn_exactly_mcp_http_action_spaced_url() {
        every_value_drawn_exactly("MCP HTTP action, spaced URL");
    }

    #[test]
    fn an_mcp_action_whose_server_cannot_be_prepared_says_why() {
        let dir = scratch("server-why");
        std::fs::write(
            dir.join("t.toml"),
            "title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"d.json\"\n\
             [[panel]]\ntitle = \"N\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n\
             [[action]]\nkey = \"e\"\nlabel = \"Note\"\ncommand = [\"no-such-program-here\"]\n\
             tool = \"note\"\nconfirm = \"Note it?\"\n",
        )
        .unwrap();
        let (_, dash) = load(&dir.join("t.toml").to_string_lossy()).unwrap();
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        let key = |c| crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char(c));
        assert_eq!(d.key(key('e')), None);
        Terminal::new(TestBackend::new(120, 40)).unwrap().draw(|f| d.draw(f)).unwrap();
        d.a_moment_later();
        let Some(Effect::Run { command: None, unprepared, .. }) = d.key(key('y')) else { panic!("{:?}", d.status) };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        spawn_action(&rt, 0, &dash.actions[0], json!({}), None, unprepared, &tx);
        let Ok(Msg::ActionDone { result: Err(why), .. }) = rx.recv_timeout(Duration::from_secs(5)) else { panic!("no answer") };
        assert!(why.contains("\"no-such-program-here\" is not on PATH"), "{why}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_action_event_loop_waits_for_review_before_starting_a_reused_server() {
        let dir = scratch("action-reused-server");
        let store = dir.join("read-only.json");
        ANSWERS.with(|a| *a.borrow_mut() = Some(store.clone()));
        let started = fake_server(&dir);
        let path = dir.join("board.toml");
        std::fs::write(&path, r#"
title = "Reuse a server"
[[source]]
id = "s"
command = ["./srv.sh", "--stdio", "x y", ""]
tool = "stats"
[[panel]]
title = "N"
source = "s"
kind = "kpi"
value = "n"
[[action]]
key = "e"
label = "Note"
source = "s"
tool = "note"
confirm = "Note it?"
"#).unwrap();
        let (_, board) = load(path.to_str().unwrap()).unwrap();
        let approval = trust_label(&board.sources[0], &board).unwrap();
        let mut d = Dash::new(board, Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        let mut pending = Pending::default();
        let key = |c| event::Event::Key(event::KeyCode::Char(c).into());

        assert!(handle_events(&mut d, &rt, &tx, &mut pending, &[key('e'), key('y')]).unwrap());
        assert!(matches!(d.popup, Some(Popup::Confirm { command: Some(_), .. })));
        assert!(!d.action_running && !store.exists());
        assert!(rx.try_recv().is_err() && starts(&started).is_empty());

        let Some(Popup::Confirm { command: Some(c), .. }) = &d.popup else { panic!("no confirm") };
        assert_eq!(Some(c.lines()), command_lines(&d.dash.sources[0]));
        use ratatui::{TerminalOptions, Viewport, backend::CrosstermBackend, layout::Rect};
        let mut terminal = Terminal::with_options(
            CrosstermBackend::new(Vec::new()),
            TerminalOptions { viewport: Viewport::Fixed(Rect::new(0, 0, 120, 40)) },
        ).unwrap();
        assert!(ui::Frames::default().draw(&mut terminal, &d).unwrap());
        d.a_moment_later();
        assert!(handle_events(&mut d, &rt, &tx, &mut pending, &[key('y')]).unwrap());
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Msg::ActionDone { action: 0, .. })));
        assert_eq!(confirmed(), [approval]);
        assert_eq!(starts(&started), [start(&std::fs::canonicalize(&dir).unwrap(), &["--stdio", "x y", ""])]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_due_follow_tick_leaves_an_unconfirmed_server_blocked() {
        let dir = scratch("follow-due-server");
        let store = dir.join("read-only.json");
        ANSWERS.with(|a| *a.borrow_mut() = Some(store.clone()));
        let started = fake_server(&dir);
        let path = dir.join("board.toml");
        std::fs::write(&path, r#"
title = "Follow a server"
[[source]]
id = "s"
command = ["./srv.sh", "--stdio"]
tool = "stats"
refresh_every = "5s"
[[panel]]
title = "N"
source = "s"
kind = "kpi"
value = "n"
"#).unwrap();
        let (_, board) = load(path.to_str().unwrap()).unwrap();
        let every = Duration::from_secs(board.sources[0].every.unwrap());
        let mut d = Dash::new(board, Palette::preset(Preset::Terminal), vec![]);
        d.print = true;
        let mut out = Vec::new();
        let mut tick = false;
        follow::run(&mut d, None, &mut out, |_| {
            if tick {
                return false;
            }
            // The initial refusal sets done_at. Wait a whole interval after
            // that snapshot so the first loop iteration is actually due.
            std::thread::sleep(every);
            tick = true;
            true
        }).unwrap();
        assert!(tick);
        assert_eq!(d.sources[0].error.as_deref(), Some(NOT_OPENED));
        assert_eq!(out.split(|&b| b == b'\n').filter(|line| !line.is_empty()).count(), 1);
        assert!(!store.exists() && starts(&started).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn live_ticks_and_actions_that_reuse_a_source_start_its_server_only_after_a_yes() {
        let dir = scratch("server-reuse");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        let started = fake_server(&dir);
        std::fs::write(
            dir.join("t.toml"),
            "title = \"t\"\n[[source]]\nid = \"s\"\ncommand = [\"./srv.sh\", \"--stdio\", \"x y\"]\ntool = \"stats\"\n\
             refresh_every = \"5s\"\n\
             [[panel]]\ntitle = \"N\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n\
             [[action]]\nkey = \"e\"\nlabel = \"Note\"\nsource = \"s\"\ntool = \"note\"\nconfirm = \"Note it?\"\n",
        )
        .unwrap();
        let (_, dash) = load(&dir.join("t.toml").to_string_lossy()).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        // A live tick in the terminal never asks and never starts it.
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        assert_eq!(d.due(Instant::now()), [0]);
        start_live(&mut d, &rt, &tx);
        // Nor do --follow's ticks after its first snapshot.
        let mut f = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        f.print = true;
        let mut ticks = 0;
        follow::run(&mut f, None, &mut Vec::new(), |_| {
            ticks += 1;
            ticks <= 3
        })
        .unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err() && !started.exists());
        // The action that reuses the source shows its server and starts it
        // only after that yes, from the spec's folder with those arguments.
        let key = crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char('e'));
        assert_eq!(d.key(key), None, "{:?}", d.status);
        let Some(Popup::Confirm { command: Some(c), .. }) = &d.popup else { panic!("no confirm") };
        assert_eq!(Some(c.lines()), command_lines(&dash.sources[0]));
        let c = c.clone();
        let ran = |command| {
            spawn_action(&rt, 0, &dash.actions[0], json!({}), command, None, &tx);
            loop {
                match rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(Msg::ActionDone { result, .. }) => return result,
                    Ok(_) => continue,
                    Err(_) => panic!("no answer"),
                }
            }
        };
        assert_eq!(ran(Some(c.clone())), Err(NOT_CONFIRMED.into()));
        assert!(!started.exists());
        remember_read_only(&[server_label(&c)]).unwrap();
        let _ = ran(Some(c));
        let real = std::fs::canonicalize(&dir).unwrap();
        assert_eq!(starts(&started), [start(&real, &["--stdio", "x y"])]);
        // That yes is the source's too: the next live tick starts it.
        start_live(&mut d, &rt, &tx);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Msg::Failed(0, _) | Msg::Fetched(0, _))));
        assert_eq!(starts(&started), [start(&real, &["--stdio", "x y"]), start(&real, &["--stdio", "x y"])]);
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_commands_yes_never_starts_a_server_nor_a_servers_yes_runs_a_command() {
        let dir = scratch("server-kinds");
        let answers = dir.join("read-only.json");
        ANSWERS.with(|a| *a.borrow_mut() = Some(answers.clone()));
        let started = fake_server(&dir);
        let (_, server) = load(&server_board(&dir, "x")).unwrap();
        std::fs::write(
            dir.join("e.toml"),
            "title = \"t\"\n[[source]]\nid = \"s\"\nexec = [\"./srv.sh\", \"--stdio\", \"x\"]\n\
             [[panel]]\ntitle = \"N\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n",
        )
        .unwrap();
        let (_, exec) = load(&dir.join("e.toml").to_string_lossy()).unwrap();
        // The same program, folder and arguments.
        assert_eq!(server.sources[0].run, exec.sources[0].run);
        remember_read_only(&[trust_label(&exec.sources[0], &exec).unwrap()]).unwrap();
        assert!(unconfirmed(&exec, &[0]).is_empty());
        assert_eq!(unconfirmed(&server, &[0]), [0]);
        assert_eq!(board_server(server_of(&server), server.sources[0].run.as_ref()), Err(NOT_CONFIRMED.into()));
        std::fs::remove_file(&answers).unwrap();
        remember_read_only(&[trust_label(&server.sources[0], &server).unwrap()]).unwrap();
        assert!(unconfirmed(&server, &[0]).is_empty());
        assert_eq!(unconfirmed(&exec, &[0]), [0]);
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&answers).unwrap()).unwrap();
        assert!(saved[0]["mcp"].is_string(), "{saved}");
        // A file written before servers asked still loads, and its yeses hold.
        let old = json!(["Gmail search_threads", { "exec": source_key(&exec.sources[0], &exec.dir) }]);
        std::fs::write(&answers, old.to_string()).unwrap();
        assert!(unconfirmed(&exec, &[0]).is_empty());
        assert_eq!(unconfirmed(&server, &[0]), [0]);
        assert!(!started.exists());
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn url_servers_and_connectors_ask_as_they_did() {
        let dir = scratch("server-url");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        std::fs::write(
            dir.join("t.toml"),
            "title = \"t\"\n[[source]]\nid = \"u\"\nurl = \"http://127.0.0.1:9/mcp\"\ntool = \"stats\"\n\
             [[source]]\nid = \"c\"\nconnector = \"Gmail\"\ntool = \"search_threads\"\n\
             [[panel]]\ntitle = \"N\"\nsource = \"u\"\nkind = \"kpi\"\nvalue = \"n\"\n\
             [[panel]]\ntitle = \"M\"\nsource = \"c\"\nkind = \"kpi\"\nvalue = \"n\"\n",
        )
        .unwrap();
        let (_, dash) = load(&dir.join("t.toml").to_string_lossy()).unwrap();
        // A URL starts nothing here: it asks nothing and connects as written.
        assert!(dash.sources[0].run.is_none() && trust_label(&dash.sources[0], &dash).is_none());
        let url = server_of(&dash);
        assert_eq!(board_server(url, None), Ok((url.clone(), None)));
        // A connector asks by its tool, as before.
        assert_eq!(trust_label(&dash.sources[1], &dash), Some(Approval::Connector { server: "Gmail".into(), tool: "search_threads".into() }));
        assert_eq!(unconfirmed(&dash, &[0, 1]), [1]);
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_mcp_action_starts_its_server_only_after_a_confirm_that_shows_it() {
        let dir = scratch("server-action");
        ANSWERS.with(|a| *a.borrow_mut() = Some(dir.join("read-only.json")));
        let started = fake_server(&dir);
        std::fs::write(
            dir.join("t.toml"),
            "title = \"t\"\n[[source]]\nid = \"f\"\nfile = \"t.toml\"\n\
             [[panel]]\ntitle = \"N\"\nsource = \"f\"\nkind = \"text\"\n\
             [[action]]\nkey = \"e\"\nlabel = \"Note\"\ncommand = [\"./srv.sh\", \"--stdio\"]\ntool = \"note\"\n\
             confirm = \"Note it?\"\n",
        )
        .unwrap();
        let (_, dash) = load(&dir.join("t.toml").to_string_lossy()).unwrap();
        let mut d = Dash::new(dash.clone(), Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        let key = |c| crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char(c));
        assert_eq!(d.key(key('e')), None, "{:?}", d.status);
        assert!(d.popup.is_some(), "{:?}", d.status);
        let real = std::fs::canonicalize(&dir).unwrap();
        let mut t = Terminal::new(TestBackend::new(120, 40)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let screen = print_buffer(t.backend().buffer());
        assert!(screen.contains("starts this MCP server"), "{screen}");
        let Some(Popup::Confirm { command: Some(shown), .. }) = &d.popup else { panic!("no confirm") };
        assert_eq!(shown.lines()[1], format!("program  {}", command::quoted(&real.join("srv.sh").to_string_lossy())));
        assert!(screen.contains("1        \"--stdio\""), "{screen}");
        d.a_moment_later();
        let Some(Effect::Run { command: Some(c), .. }) = d.key(key('y')) else {
            panic!("{:?}", d.status)
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = channel::<Msg>();
        let ran = |command| {
            spawn_action(&rt, 0, &dash.actions[0], json!({}), command, None, &tx);
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(Msg::ActionDone { result, .. }) => result,
                _ => panic!("no answer"),
            }
        };
        // The door stays shut to a run that did not pass the confirm's yes.
        assert_eq!(ran(Some(c.clone())), Err(NOT_CONFIRMED.into()));
        assert!(ran(None).is_err());
        assert!(!started.exists());
        // The run loop keeps the confirm's yes, as it does before it spawns.
        remember_read_only(&[server_label(&c)]).unwrap();
        let _ = ran(Some(c));
        assert_eq!(starts(&started), [start(&real, &["--stdio"])]);
        ANSWERS.with(|a| *a.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
