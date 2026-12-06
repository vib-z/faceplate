//! Dashboards: several MCP sources drawn as native terminal panels, refreshed
//! together, with confirmed actions. `spec` reads the file, `mapping` and
//! `model` turn results into panel data, `ui` is the screen; this module owns
//! the cache, the refresh and action runs, `dash check`, and the event loop.

pub mod mapping;
pub mod model;
pub mod spec;
pub mod ui;

use anyhow::{Context, Result, bail};
use crossterm::event::{self, Event, KeyEventKind};
use ratatui::{Terminal, backend::TestBackend};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use crate::theme::{Palette, Preset};
use crate::views::{self, ConnectorCall};
use spec::{Action, Dashboard, Via};
use ui::{Dash, Effect, Fetched, Popup, SourceState};

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
}

pub fn dashboards_dir() -> PathBuf {
    home().join(".config/rex-mcp-view/dashboards")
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
    let dash = Dashboard::parse(&text).with_context(|| format!("{}", path.display()))?;
    Ok((name, dash))
}

/// `mcp-view dash` with no name: the dashboards there are.
pub fn list() -> Result<()> {
    let dir = dashboards_dir();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter_map(|e| {
                    e.file_name()
                        .to_str()?
                        .strip_suffix(".toml")
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    if names.is_empty() {
        println!(
            "no dashboards in {} (see docs/DASHBOARDS.md)",
            dir.display()
        );
    }
    for n in names {
        println!("{n}");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Cache: the latest and the previous result of each source
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Serialize, Deserialize)]
struct CacheFile {
    sources: BTreeMap<String, CachedSource>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct CachedSource {
    /// What was called; a result for other arguments is dropped.
    #[serde(default)]
    call: String,
    now: Option<Fetched>,
    prev: Option<Fetched>,
}

fn cache_file(name: &str) -> PathBuf {
    views::cache_dir().join(format!("dash-{name}.json"))
}

fn call_key(s: &spec::Source) -> String {
    format!("{} {}", s.via.describe(&s.tool), s.args)
}

fn read_cache(name: &str) -> CacheFile {
    std::fs::read_to_string(cache_file(name))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn cached_states(name: &str, dash: &Dashboard) -> Vec<SourceState> {
    let mut cache = read_cache(name);
    dash.sources
        .iter()
        .map(|s| {
            let c = cache
                .sources
                .remove(&s.id)
                .filter(|c| c.call == call_key(s))
                .unwrap_or_default();
            SourceState {
                now: c.now,
                prev: c.prev,
                ..Default::default()
            }
        })
        .collect()
}

fn write_cache(name: &str, dash: &Dashboard, states: &[SourceState]) -> Result<()> {
    let file = CacheFile {
        sources: dash
            .sources
            .iter()
            .zip(states)
            .map(|(s, st)| {
                (
                    s.id.clone(),
                    CachedSource {
                        call: call_key(s),
                        now: st.now.clone(),
                        prev: st.prev.clone(),
                    },
                )
            })
            .collect(),
    };
    views::write_json(&cache_file(name), &file)
}

// ---------------------------------------------------------------------------
// The owner's "these connector tools only read" answers
// ---------------------------------------------------------------------------

fn read_only_file() -> PathBuf {
    home().join(".config/rex-mcp-view/read-only.json")
}

fn label(server: &str, tool: &str) -> String {
    format!("{server} {tool}")
}

fn confirmed() -> Vec<String> {
    std::fs::read_to_string(read_only_file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn remember_read_only(tools: &[String]) -> Result<()> {
    let mut all = confirmed();
    for t in tools {
        if !all.contains(t) {
            all.push(t.clone());
        }
    }
    views::write_json(&read_only_file(), &all)
}

/// Connector sources among `ids` the owner has not confirmed as read-only.
fn unconfirmed(dash: &Dashboard, ids: &[usize]) -> Vec<usize> {
    let yes = confirmed();
    ids.iter()
        .copied()
        .filter(|i| {
            let s = &dash.sources[*i];
            matches!(&s.via, Via::Connector(server) if !yes.contains(&label(server, &s.tool)))
        })
        .collect()
}

const NOT_CONFIRMED: &str = "not confirmed read-only: press r to be asked again";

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

/// Direct sources in parallel through rmcp; every connector source in one
/// `claude -p` run.
fn spawn_refresh(rt: &tokio::runtime::Runtime, dash: &Dashboard, ids: &[usize], tx: &Sender<Msg>) {
    let mut calls: Vec<(usize, ConnectorCall)> = vec![];
    for &i in ids {
        let s = &dash.sources[i];
        match &s.via {
            Via::Mcp(target) => {
                let (target, tool, args, tx) =
                    (target.clone(), s.tool.clone(), s.args.clone(), tx.clone());
                rt.spawn(async move {
                    let msg = match crate::mcp::call_read_only(&target, &tool, &args).await {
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
            Via::Connector(server) => calls.push((
                i,
                ConnectorCall {
                    server: server.clone(),
                    tool: s.tool.clone(),
                    args: s.args.clone(),
                },
            )),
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
            let (target, tool) = (target.clone(), action.tool.clone());
            rt.spawn(async move {
                let result = crate::mcp::call_once(&target, &tool, &args)
                    .await
                    .map_err(|e| format!("{e:#}"));
                let _ = tx.send(Msg::ActionDone {
                    action: index,
                    result,
                });
            });
        }
    }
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
            let (error, lines) = match &result {
                Ok(r) => (r["isError"] == true, result_lines(r)),
                Err(e) => (true, vec![e.clone()]),
            };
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

/// Start refreshing `ids`; connector sources not yet confirmed read-only ask
/// first (in a terminal) or fail (in `--print`).
fn start_refresh(
    d: &mut Dash,
    rt: &tokio::runtime::Runtime,
    tx: &Sender<Msg>,
    ids: Vec<usize>,
    pending: &mut Vec<usize>,
) {
    let ask = unconfirmed(&d.dash, &ids);
    if !ask.is_empty() && d.interactive && !d.print {
        let tools = ask
            .iter()
            .map(|i| match &d.dash.sources[*i].via {
                Via::Connector(server) => label(server, &d.dash.sources[*i].tool),
                Via::Mcp(_) => unreachable!("only connector sources ask"),
            })
            .collect();
        *pending = ids;
        d.popup = Some(Popup::ReadOnly { tools });
        return;
    }
    let run: Vec<usize> = ids.into_iter().filter(|i| !ask.contains(i)).collect();
    for i in ask {
        d.set_failed(i, NOT_CONFIRMED.into());
    }
    d.start_refresh(&run);
    spawn_refresh(rt, &d.dash, &run, tx);
}

// ---------------------------------------------------------------------------
// Open
// ---------------------------------------------------------------------------

pub struct Options {
    pub theme: Option<Preset>,
    pub float: bool,
    pub print: bool,
    pub width: u16,
}

pub fn open(name: &str, o: &Options) -> Result<()> {
    let (name, dash) = load(name)?;
    let palette = Palette::resolve(
        o.theme,
        &[&crate::theme::user_config()?, &dash.theme],
        o.float,
    )?;
    let cached = cached_states(&name, &dash);
    let mut d = Dash::new(dash, palette, cached);
    d.print = o.print;
    d.interactive = !o.print && std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let rt = tokio::runtime::Runtime::new()?;
    let (tx, rx) = channel::<Msg>();
    let mut pending: Vec<usize> = vec![];

    if o.print {
        let stale = d.stale(views::now());
        start_refresh(&mut d, &rt, &tx, stale, &mut pending);
        while d.refreshing() {
            match rx.recv_timeout(Duration::from_secs(300)) {
                Ok(m) => apply(&mut d, m),
                Err(_) => break,
            }
        }
        write_cache(&name, &d.dash, &d.sources)?;
        println!("{}", print(&d, o.width));
        return Ok(());
    }

    let stale = d.stale(views::now());
    if !stale.is_empty() {
        start_refresh(&mut d, &rt, &tx, stale, &mut pending);
    }
    let mut term = crate::ui::init_terminal();
    let mut last_state = String::new();
    let result = (|| -> Result<()> {
        loop {
            let mut fetched = false;
            while let Ok(m) = rx.try_recv() {
                fetched |= matches!(m, Msg::Fetched(..));
                apply(&mut d, m);
            }
            if fetched {
                write_cache(&name, &d.dash, &d.sources)?;
            }
            let state = if d.busy() {
                "working"
            } else if d.sources.iter().any(|s| s.error.is_some()) {
                "error"
            } else {
                "idle"
            };
            if state != last_state {
                crate::rex::report(state, None, Some(&d.dash.title));
                last_state = state.to_string();
            }
            term.draw(|f| d.draw(f))?;
            if !event::poll(Duration::from_millis(100))? {
                continue;
            }
            let ev = event::read()?;
            let mut effect = match &ev {
                Event::Key(k) if k.kind == KeyEventKind::Press => d.key(*k),
                Event::Mouse(m) => d.mouse(*m),
                _ => None,
            };
            // Back after a while (focus returns, or any input): refresh what went stale.
            let input = matches!(ev, Event::Key(_) | Event::FocusGained)
                || matches!(&ev, Event::Mouse(m) if !matches!(m.kind, crossterm::event::MouseEventKind::Moved));
            if effect.is_none() && input && d.popup.is_none() && !d.busy() {
                let stale = d.stale(views::now());
                let quiet: Vec<usize> = stale
                    .into_iter()
                    .filter(|i| d.sources[*i].error.as_deref() != Some(NOT_CONFIRMED))
                    .collect();
                if !quiet.is_empty() {
                    effect = Some(Effect::Refresh(quiet));
                }
            }
            match effect {
                Some(Effect::Quit) => return Ok(()),
                Some(Effect::Refresh(ids)) => start_refresh(&mut d, &rt, &tx, ids, &mut pending),
                Some(Effect::ReadOnly(yes)) => {
                    let ids = std::mem::take(&mut pending);
                    if yes {
                        let tools: Vec<String> = unconfirmed(&d.dash, &ids)
                            .iter()
                            .map(|i| {
                                let s = &d.dash.sources[*i];
                                match &s.via {
                                    Via::Connector(server) => label(server, &s.tool),
                                    Via::Mcp(_) => unreachable!(),
                                }
                            })
                            .collect();
                        remember_read_only(&tools)?;
                    }
                    let ask = unconfirmed(&d.dash, &ids);
                    for i in &ask {
                        d.set_failed(*i, NOT_CONFIRMED.into());
                    }
                    let run: Vec<usize> = ids.into_iter().filter(|i| !ask.contains(i)).collect();
                    d.start_refresh(&run);
                    spawn_refresh(&rt, &d.dash, &run, &tx);
                }
                Some(Effect::Run { action, args }) => {
                    d.action_running = true;
                    d.status = Some((format!("running {}…", d.dash.actions[action].label), false));
                    let a = d.dash.actions[action].clone();
                    spawn_action(&rt, action, &a, args, &tx);
                }
                None => {}
            }
        }
    })();
    crate::ui::restore_terminal();
    crate::rex::report("idle", None, None);
    write_cache(&name, &d.dash, &d.sources)?;
    result
}

/// Draw once as plain text, as tall as the dashboard needs.
pub fn print(d: &Dash, width: u16) -> String {
    let mut term =
        Terminal::new(TestBackend::new(width, d.screen_height(width))).expect("test backend");
    term.draw(|f| d.draw(f)).expect("draw");
    print_buffer(term.backend().buffer())
}

pub fn print_buffer(buf: &ratatui::buffer::Buffer) -> String {
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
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
    let (name, dash) = load(name)?;
    println!(
        "spec ok: {} ({} sources, {} panels, {} actions)",
        dash.title,
        dash.sources.len(),
        dash.panels.len(),
        dash.actions.len()
    );
    let mut states = cached_states(&name, &dash);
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
    }
    if !seeds.is_empty() {
        write_cache(&name, &dash, &states)?;
    }
    let mut ok = true;
    for (i, p) in dash.panels.iter().enumerate() {
        let head = format!("panel {} {:?} ({:?})", i + 1, p.title, p.kind).to_lowercase();
        let Some(s) = p.source else {
            println!("  ok  {head}: static text");
            continue;
        };
        let Some(now) = &states[s].now else {
            println!(
                "  --  {head}: no cached result for source {:?} yet (pass --seed {}=FILE, or open the dashboard)",
                dash.sources[s].id, dash.sources[s].id
            );
            continue;
        };
        let data = match model::evaluate(p, Some(&now.result)) {
            Ok(d) => d,
            Err(e) => {
                ok = false;
                println!("  ✕   {head}: {e}");
                continue;
            }
        };
        let summary = match &data {
            model::PanelData::Kpi(v) => format!("shows {}", mapping::display(v, &p.fmt)),
            model::PanelData::Gauge { value, max } => format!("shows {value} of {max}"),
            model::PanelData::Series(pts) => format!(
                "{} {}: {}",
                pts.len(),
                if p.kind == spec::Kind::Bar {
                    "bars"
                } else {
                    "points"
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
        };
        let warnings = empty_paths(p, &now.result);
        println!(
            "  {}  {head}: {summary}",
            if warnings.is_empty() { "ok" } else { "!!" }
        );
        for w in warnings {
            println!("        {w}");
        }
    }
    for a in &dash.actions {
        let row = a.panel.and_then(|p| {
            let s = dash.panels[p].source?;
            model::evaluate(&dash.panels[p], states[s].now.as_ref().map(|f| &f.result))
                .ok()?
                .row(0)
        });
        let filled = match spec::fill(&a.args, row.as_ref()) {
            Ok(v) => format!("with the first row: {v}"),
            Err(e) => format!("({e:#})"),
        };
        println!(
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
