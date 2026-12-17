//! faceplate: live terminal dashboards that you and your agents both read.
//! MCP tool results, MCP App tools and TOML dashboards as A2UI terminal UI.

mod agents;
mod dash;
mod fleet;
mod mcp;
mod motion;
mod replay;
mod rex;
mod settings;
mod teach;
mod theme;
mod translate;
mod ui;
mod views;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::time::Instant;

use mcp::{Gate, Target};
use translate::{AppLink, translate};
use ui::{Action, App, Item, ItemKind, Status, Update};
use views::{Cache, Source, View};

#[derive(Parser)]
#[command(
    name = "faceplate",
    version,
    about = "faceplate: live terminal dashboards that you and your agents both read"
)]
struct Cli {
    /// Run in this pane instead of opening a Rex split pane beside it.
    #[arg(long, global = true)]
    inline: bool,
    /// Open in a Rex floating layer instead of a split pane (painted with ANSI black).
    #[arg(long, global = true)]
    float: bool,
    /// Keyboard focus for the new pane or layer: auto (only when launched from the
    /// pane the owner is typing in), true or false. Agents pass --focus=false.
    #[arg(long, global = true, value_enum, default_value_t = rex::Focus::Auto, num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    focus: rex::Focus,
    /// Colours: terminal (default: the terminal's own theme), tokens or tokens-light.
    /// Overrides ~/.config/faceplate/theme.toml and a dashboard's [theme].
    #[arg(long, global = true, value_enum)]
    theme: Option<theme::Preset>,
    /// Draw once as plain text and exit (non-interactive). Also used when stdout is not a terminal.
    #[arg(long, global = true)]
    print: bool,
    /// With --print: JSON for agents (each panel's data, caption and error, and
    /// each source's fetch time) instead of the drawn text. Implies --print.
    #[arg(long, global = true)]
    json: bool,
    /// With --json and `dash NAME` or `agents`, print one full snapshot, then one line
    /// per change to panels, source errors or inbox coverage. Stop with Ctrl+C.
    #[arg(long, global = true, requires = "json")]
    follow: bool,
    /// Width for --print.
    #[arg(long, global = true, default_value_t = 100)]
    width: u16,
    /// Dashboards: hide the header, footer, panel boxes and controls until they
    /// are revealed (`chrome = "minimal"`, the default unless a board or
    /// settings.toml says otherwise).
    #[arg(long, global = true)]
    minimal: bool,
    /// What reveals minimal chrome for this run: click (and focus), hover or both.
    /// Overrides settings.toml's [chrome] reveal.
    #[arg(long, global = true, value_parser = reveal_word)]
    reveal: Option<dash::spec::Reveal>,
    /// Delete the input file after reading it (used for stdin handed to a layer).
    #[arg(long, global = true, hide = true)]
    delete_input: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Turn a demonstration and local JSON samples into a live dashboard.
    Teach(teach::Args),
    /// Find the moment a handoff needs checking. Reads agent JSON lines on stdin.
    Replay(replay::Args),
    /// Show an MCP tool result (a CallToolResult, or just its content) from FILE or stdin.
    Render {
        file: Option<String>,
        #[arg(long)]
        title: Option<String>,
    },
    /// Connect to an MCP server: `connect -- CMD ARGS...` (stdio) or `connect --url URL`.
    Connect {
        #[arg(long)]
        url: Option<String>,
        /// Browse only: never call a tool or read a resource.
        #[arg(long)]
        no_call: bool,
        /// Call this tool at start (read-only tools run; others ask first).
        #[arg(long)]
        call: Option<String>,
        /// Arguments for tool calls, as a JSON object.
        #[arg(long, default_value = "{}")]
        args: String,
        #[arg(last = true)]
        command: Vec<String>,
    },
    /// Save a view that refreshes: a source, a read-only tool and its arguments.
    Save {
        name: String,
        #[arg(long)]
        tool: String,
        #[arg(long, default_value = "{}")]
        args: String,
        /// Refresh when older than this (s, m, h, d).
        #[arg(long, default_value = "30m")]
        stale: String,
        #[arg(long)]
        url: Option<String>,
        /// A claude.ai connector by name, e.g. "Google Calendar".
        #[arg(long)]
        connector: Option<String>,
        /// Seed the cache with a result you already have.
        #[arg(long)]
        result: Option<PathBuf>,
        #[arg(last = true)]
        command: Vec<String>,
    },
    /// Open a saved view: cached result at once, refreshed when stale; r refreshes.
    Open { name: String },
    /// Open a dashboard (`dash NAME`), check a spec (`dash check NAME`), save one to the
    /// library (`dash save NAME FILE|-`), or browse the library (`dash`).
    /// Specs live in ~/.config/faceplate/dashboards/NAME.toml; see docs/DASHBOARDS.md.
    Dash {
        name: Option<String>,
        /// The dashboard to check or save, after `check` or `save`.
        target: Option<String>,
        /// With `save`: the spec file, or - for stdin.
        file: Option<String>,
        /// With `save`: overwrite a dashboard already saved under that name.
        #[arg(long)]
        replace: bool,
        /// With `check`: seed a source's cache with a result you already have, as ID=FILE.
        #[arg(long)]
        seed: Vec<String>,
        /// Describe a dashboard spec without fetching any source or running a command.
        #[arg(long, requires = "name", conflicts_with_all = ["target", "file", "replace", "seed", "follow"])]
        inspect: bool,
    },
    /// Your Claude Code and Codex sessions on this machine: who is working, who
    /// waits for you, who needs you. Reads local session files and sends nothing.
    Agents {
        /// Sessions changed within this long (s, m, h, d). Default 24h.
        #[arg(long)]
        since: Option<String>,
        /// Made-up sessions that move, for screenshots. Reads no session file.
        #[arg(long)]
        demo: bool,
        /// Show only requests, possible prompts and waiting turns, without logs.
        #[arg(long)]
        inbox: bool,
        /// Local inbox only. Scan the newest N files within --since (1 to 200, default 40).
        #[arg(long, requires = "inbox", conflicts_with = "demo", value_parser = clap::value_parser!(u16).range(1..=200))]
        limit: Option<u16>,
        /// Replace inbox projects and session IDs with aliases for this run.
        #[arg(long, requires = "inbox")]
        redact: bool,
    },
    /// Every pane of this Rex session: state (OSC 7501), message, title and program.
    /// The agent board reads it: `exec = ["faceplate", "rex-status", "--json"]`.
    RexStatus {
        /// Print JSON instead of a table.
        #[arg(long)]
        json: bool,
        /// Leave out the pane this runs in (the dashboard itself).
        #[arg(long)]
        others: bool,
    },
}

fn main() {
    quiet_broken_pipe();
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("faceplate: {}", views::terminal_safe(&format!("{e:#}")));
        std::process::exit(1);
    }
}

/// `faceplate ... | head` closes stdout early: stop quietly, as `cat` does,
/// instead of the panic `println!` raises on a closed pipe.
fn quiet_broken_pipe() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<String>()
            .map(String::as_str)
            .unwrap_or_default();
        if msg.starts_with("failed printing to stdout") && msg.contains("Broken pipe") {
            std::process::exit(0);
        }
        previous(info);
    }));
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Relaunch in a Rex split pane (or a floating layer with --float).
    Place,
    Print,
    Tui,
}

fn mode(cli: &Cli) -> Mode {
    if cli.print || cli.json {
        Mode::Print
    } else if !cli.inline && rex::env("REX_BLOCK").is_some() {
        Mode::Place
    } else if std::io::stdout().is_terminal() {
        Mode::Tui
    } else {
        Mode::Print
    }
}

fn run(cli: Cli) -> Result<()> {
    if let Cmd::Teach(args) = &cli.cmd {
        return teach::run(args, cli.json, cli.follow);
    }
    if let Cmd::Replay(args) = &cli.cmd {
        return replay::run(args, cli.json, cli.follow);
    }
    if let Cmd::Dash { name: Some(name), inspect: true, .. } = &cli.cmd {
        return dash::inspect::show(name, cli.json);
    }
    let print_only = match &cli.cmd {
        Cmd::Save { .. } => true,
        Cmd::RexStatus { .. } => true,
        Cmd::Dash { name, .. } => match name.as_deref() {
            Some("check" | "save") => true,
            // The library is a picker in a terminal, a plain list otherwise.
            None => !std::io::stdout().is_terminal(),
            Some(_) => false,
        },
        _ => false,
    };
    let mode = if print_only { Mode::Print } else { mode(&cli) };
    if mode == Mode::Place {
        return place(&cli);
    }
    let palette = theme::Palette::resolve(cli.theme, &[&theme::user_config()?], cli.float)?;
    match &cli.cmd {
        Cmd::Teach(_) | Cmd::Replay(_) => unreachable!(),
        Cmd::Render { file, title } => render(&cli, mode, palette, file.as_deref(), title.clone()),
        Cmd::Connect {
            url,
            no_call,
            call,
            args,
            command,
        } => {
            let target = target(url, command)?;
            connect(
                &cli,
                mode,
                palette,
                target,
                *no_call,
                call.clone(),
                parse_args(args)?,
            )
        }
        Cmd::Save {
            name,
            tool,
            args,
            stale,
            url,
            connector,
            result,
            command,
        } => save(
            name,
            tool,
            parse_args(args)?,
            stale,
            url,
            connector,
            result.as_ref(),
            command,
        ),
        Cmd::Open { name } => open(&cli, mode, palette, name),
        Cmd::Dash {
            name,
            target,
            file,
            replace,
            seed,
            ..
        } => match (name.as_deref(), target) {
            (None, _) if mode == Mode::Print => dash::library::print(),
            (None, _) => dash::library::pick(&dash::Options {
                theme: cli.theme,
                float: cli.float,
                print: false,
                json: false,
                follow: false,
                width: cli.width,
                minimal: cli.minimal,
                reveal: cli.reveal,
            }),
            (Some("save"), Some(t)) => {
                dash::library::save(t, file.as_deref().unwrap_or("-"), *replace)
            }
            (Some("save"), None) => bail!("dash save NAME FILE (or - for stdin)"),
            (Some("check"), Some(t)) => {
                if !dash::check(t, seed)? {
                    std::process::exit(1);
                }
                Ok(())
            }
            (Some("check"), None) => bail!("dash check NAME"),
            (Some("gallery"), None) => dash::gallery::open(&dash::Options {
                theme: cli.theme,
                float: cli.float,
                print: mode == Mode::Print,
                json: cli.json,
                follow: false,
                width: cli.width,
                minimal: cli.minimal,
                reveal: cli.reveal,
            }),
            (Some(n), None) => dash::open(
                n,
                &dash::Options {
                    theme: cli.theme,
                    float: cli.float,
                    print: mode == Mode::Print,
                    json: cli.json,
                    follow: cli.follow,
                    width: cli.width,
                minimal: cli.minimal,
                reveal: cli.reveal,
                },
            ),
            (Some(_), Some(_)) => bail!("dash NAME, dash check NAME, or dash save NAME FILE"),
        },
        Cmd::Agents { since, demo, inbox, redact, limit } => agents::open(
            since.as_deref(),
            *demo,
            *inbox,
            *redact,
            *limit,
            &dash::Options {
                theme: cli.theme,
                float: cli.float,
                print: mode == Mode::Print,
                json: cli.json,
                follow: cli.follow,
                width: cli.width,
                minimal: cli.minimal,
                reveal: cli.reveal,
            },
        ),
        Cmd::RexStatus { json, others } => {
            let doc = fleet::collect(*others)?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&doc)?);
            } else {
                print!("{}", fleet::table(&doc));
            }
            Ok(())
        }
    }
}

fn reveal_word(s: &str) -> Result<dash::spec::Reveal, String> {
    dash::spec::Reveal::from_word(s).ok_or_else(|| format!("{s:?}: use click, hover or both"))
}

fn parse_args(s: &str) -> Result<Value> {
    let v: Value = serde_json::from_str(s).context("--args must be a JSON object")?;
    if !v.is_object() {
        bail!("--args must be a JSON object");
    }
    Ok(v)
}

fn target(url: &Option<String>, command: &[String]) -> Result<Target> {
    match (url, command.is_empty()) {
        (Some(u), true) => Ok(Target::Http { url: u.clone() }),
        (None, false) => Ok(Target::Stdio {
            command: command.to_vec(),
        }),
        _ => bail!("give either --url URL or -- CMD ARGS..."),
    }
}

fn output(cli: &Cli, app: &App) {
    println!("{}", ui::print(app, cli.width));
}

// ---------------------------------------------------------------------------
// Place in a Rex split pane or floating layer
// ---------------------------------------------------------------------------

fn place(cli: &Cli) -> Result<()> {
    let mut args: Vec<String> = std::env::args().collect();
    let exe = std::env::current_exe()?.display().to_string();
    args[0] = exe;
    args.insert(1, "--inline".into());
    if let Cmd::Render { file, .. } = &cli.cmd
        && file.as_deref().is_none_or(|f| f == "-")
    {
        // The new pane has no stdin: hand the input over in a private temp file.
        let path = stdin_to_temp()?;
        let at = args.iter().position(|a| a == "render").unwrap_or(1);
        match args.iter().skip(at).position(|a| a == "-") {
            Some(i) => args[at + i] = path,
            None => args.push(path),
        }
        args.push("--delete-input".into());
    }
    let out = if cli.float {
        rex::float(args, cli.focus)?
    } else {
        // A board's pane starts with its title, before any data.
        let label = match &cli.cmd {
            Cmd::Dash { name: Some(n), target: None, .. } if n != "gallery" => {
                dash::load(n).map(|(_, d)| d.title).unwrap_or_else(|_| "faceplate".into())
            }
            Cmd::Agents { .. } => "Agents".into(),
            _ => "faceplate".into(),
        };
        rex::split(args, cli.focus, &label)?
    };
    println!("{}", serde_json::to_string(&out)?);
    Ok(())
}

fn stdin_to_temp() -> Result<String> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut data = Vec::new();
    std::io::stdin().read_to_end(&mut data)?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let path = std::env::temp_dir().join(format!("faceplate-{}-{nanos}.json", std::process::id()));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?
        .write_all(&data)?;
    Ok(path.display().to_string())
}

// ---------------------------------------------------------------------------
// render
// ---------------------------------------------------------------------------

fn render(
    cli: &Cli,
    mode: Mode,
    palette: theme::Palette,
    file: Option<&str>,
    title: Option<String>,
) -> Result<()> {
    let mut bytes = Vec::new();
    let cap = dash::MAX_READ;
    match file {
        None | Some("-") => std::io::stdin().lock().take(cap + 1).read_to_end(&mut bytes)?,
        Some(path) => std::fs::File::open(path)
            .and_then(|file| file.take(cap + 1).read_to_end(&mut bytes))
            .with_context(|| format!("reading {path}"))?,
    };
    anyhow::ensure!(bytes.len() as u64 <= cap, "render input is over 8 MB");
    let text = std::str::from_utf8(&bytes).context("render input is not UTF-8")?;
    if cli.delete_input && let Some(path) = file.filter(|path| *path != "-") {
        let _ = std::fs::remove_file(path);
    }
    let value: Value = serde_json::from_str(&text).context("input is not JSON")?;
    let title = title.unwrap_or_else(|| {
        file.filter(|f| *f != "-" && !cli.delete_input)
            .and_then(|f| {
                std::path::Path::new(f)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "tool result".into())
    });
    let app = App::new(palette, title.clone(), &translate(&value, &title, None))?;
    if mode == Mode::Print {
        output(cli, &app);
        return Ok(());
    }
    let (_tx, rx) = channel();
    ui::run(app, rx, |_, _| {})
}

#[cfg(test)]
#[test]
fn render_refuses_over_eight_mb_before_parsing() {
    let input = std::env::temp_dir().join(format!("faceplate-render-cap-{}.json", std::process::id()));
    std::fs::File::create(&input).unwrap().set_len(dash::MAX_READ + 1).unwrap();
    let path = input.to_str().unwrap();
    let cli = Cli::parse_from(["faceplate", "--print", "render", path]);
    let palette = theme::Palette::preset(theme::Preset::Terminal);
    let error = render(&cli, Mode::Print, palette, Some(path), None).unwrap_err();
    std::fs::remove_file(&input).unwrap();
    assert_eq!(error.to_string(), "render input is over 8 MB");
}

// ---------------------------------------------------------------------------
// connect
// ---------------------------------------------------------------------------

fn tool_summary(t: &Value) -> Value {
    json!({
        "name": t["name"],
        "title": t.get("title").or(t.pointer("/annotations/title")).cloned().unwrap_or(Value::Null),
        "description": t["description"],
        "readOnly": mcp::read_only(t),
        "app": AppLink::from_tool(t).map(|a| a.resource_uri),
    })
}

fn report_dropped_entries(dropped: usize) {
    if dropped > 0 {
        let entries = if dropped == 1 { "entry" } else { "entries" };
        eprintln!("Skipped {dropped} {entries} in the server's tool and prompt lists because each needs a text name.");
    }
}

fn connect(
    cli: &Cli,
    mode: Mode,
    palette: theme::Palette,
    target: Target,
    no_call: bool,
    call: Option<String>,
    args: Value,
) -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    let (tx, rx) = channel::<Update>();
    let (ptx, prx) = channel::<u8>();
    {
        let tx = tx.clone();
        std::thread::spawn(move || prx.iter().for_each(|p| drop(tx.send(Update::Progress(p)))));
    }
    let client = rt.block_on(mcp::connect(
        &target,
        None,
        mcp::Handler {
            progress: Some(ptx),
        },
    ))?;
    let peer = client.peer().clone();
    let inv = rt.block_on(mcp::inventory(&peer))?;
    report_dropped_entries(inv.dropped);
    let server = peer
        .peer_info()
        .map(|i| serde_json::to_value(&*i).unwrap_or_default())
        .unwrap_or_default();

    if mode == Mode::Print {
        let (title, msgs) = match &call {
            Some(name) => {
                let tool = inv
                    .tools
                    .iter()
                    .find(|t| t["name"] == name.as_str())
                    .with_context(|| format!("no tool {name}"))?;
                if let Gate::Refuse(why) = mcp::gate(tool, false, no_call) {
                    bail!("refusing to call {name}: {why}");
                }
                let mut app_link = AppLink::from_tool(tool);
                let result = rt.block_on(mcp::call(&peer, name, &args))?;
                if let Some(a) = app_link.as_mut() {
                    rt.block_on(mcp::complete_app(&peer, a, &inv.resources, !no_call));
                }
                (name.clone(), translate(&result, name, app_link.as_ref()))
            }
            None => {
                let summary = json!({
                    "server": server.get("serverInfo").cloned().unwrap_or(Value::Null),
                    "protocolVersion": server["protocolVersion"],
                    "tools": inv.tools.iter().map(tool_summary).collect::<Vec<_>>(),
                    "resources": inv.resources.iter().map(|r| json!({"uri": r["uri"], "name": r["name"], "mimeType": r["mimeType"]})).collect::<Vec<_>>(),
                    "prompts": inv.prompts.iter().map(|p| json!({"name": p["name"], "description": p["description"]})).collect::<Vec<_>>(),
                });
                (
                    "server".to_string(),
                    translate(&summary, "MCP server", None),
                )
            }
        };
        output(cli, &App::new(palette, title, &msgs)?);
        rt.block_on(client.cancel()).ok();
        return Ok(());
    }

    // Item list: headings, tools, resources, prompts. `detail` keeps each item's JSON.
    let mut items = vec![];
    let mut detail = vec![];
    let mut push = |label: String, kind: ItemKind, v: Value| {
        items.push(Item { label, kind });
        detail.push(v);
    };
    push(
        format!("TOOLS ({})", inv.tools.len()),
        ItemKind::Heading,
        Value::Null,
    );
    for t in &inv.tools {
        let kind = ItemKind::Tool {
            read_only: mcp::read_only(t),
            app: AppLink::from_tool(t).is_some(),
        };
        push(
            t["name"].as_str().expect("inventory tool name").to_string(),
            kind,
            t.clone(),
        );
    }
    push(
        format!("RESOURCES ({})", inv.resources.len()),
        ItemKind::Heading,
        Value::Null,
    );
    for r in &inv.resources {
        push(
            r["name"]
                .as_str()
                .or(r["uri"].as_str())
                .unwrap_or("?")
                .to_string(),
            ItemKind::Resource,
            r.clone(),
        );
    }
    push(
        format!("PROMPTS ({})", inv.prompts.len()),
        ItemKind::Heading,
        Value::Null,
    );
    for p in &inv.prompts {
        push(
            p["name"].as_str().expect("inventory prompt name").to_string(),
            ItemKind::Prompt,
            p.clone(),
        );
    }

    let name = server
        .pointer("/serverInfo/name")
        .and_then(Value::as_str)
        .unwrap_or("MCP server")
        .to_string();
    let mut app = App::new(
        palette,
        name.clone(),
        &translate(
            &json!({"server": server, "tools": inv.tools.len(), "resources": inv.resources.len(), "prompts": inv.prompts.len()}),
            &name,
            None,
        ),
    )?;
    app.info = server["protocolVersion"].as_str().unwrap_or("").to_string();
    app.items = items;
    app.selected = 1.min(app.items.len() - 1);
    app.keys = "↑↓ select · enter call/read · space/pgdn scroll · q quit";
    app.status = Status::idle(if no_call {
        "browsing (--no-call)"
    } else {
        "ready"
    });

    let call_tool = |i: usize, app: &mut App| {
        let tool = detail[i].clone();
        let name = app.items[i].label.clone();
        app.status = Status::working(format!("calling {name}"));
        let (peer, tx, args, resources) = (
            peer.clone(),
            tx.clone(),
            args.clone(),
            inv.resources.clone(),
        );
        rt.spawn(async move {
            let started = Instant::now();
            match mcp::call(&peer, &name, &args).await {
                Ok(result) => {
                    let mut link = AppLink::from_tool(&tool);
                    if let Some(a) = link.as_mut() {
                        mcp::complete_app(&peer, a, &resources, true).await;
                    }
                    let _ = tx.send(Update::Show(translate(&result, &name, link.as_ref())));
                    let state = if result["isError"] == true {
                        Status::Error(format!("{name} returned an error"))
                    } else {
                        Status::idle(format!("{name} · {:.1}s", started.elapsed().as_secs_f32()))
                    };
                    let _ = tx.send(Update::Status(state));
                }
                Err(e) => drop(tx.send(Update::Status(Status::Error(format!("{e:#}"))))),
            }
        });
    };

    let on_action = |a: Action, app: &mut App| match a {
        Action::Select(i) => {
            let v = &detail[i];
            let link = AppLink::from_tool(v);
            app.show(&translate(v, &app.items[i].label.clone(), link.as_ref()));
        }
        Action::Call(i) => match &app.items[i].kind {
            ItemKind::Tool { .. } => match mcp::gate(&detail[i], true, no_call) {
                Gate::Run => call_tool(i, app),
                Gate::Confirm => app.confirm_call(i),
                Gate::Refuse(why) => app.status = Status::Error(why.to_string()),
            },
            ItemKind::Resource if no_call => {
                app.status = Status::Error("reading is off (--no-call)".into())
            }
            ItemKind::Resource => {
                let uri = detail[i]["uri"].as_str().unwrap_or("").to_string();
                app.status = Status::working(format!("reading {uri}"));
                let (peer, tx) = (peer.clone(), tx.clone());
                rt.spawn(async move {
                    let params = serde_json::from_value(json!({"uri": uri}));
                    let res = match params {
                        Ok(p) => peer.read_resource(p).await.map_err(anyhow::Error::from),
                        Err(e) => Err(e.into()),
                    };
                    match res.and_then(|r| Ok(serde_json::to_value(r)?)) {
                        Ok(v) => {
                            // Contents become resource blocks; App HTML is shown as text, never rendered.
                            let blocks: Vec<Value> = v["contents"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|c| json!({"type": "resource", "resource": c}))
                                .collect();
                            let _ = tx.send(Update::Show(translate(
                                &json!({"content": blocks}),
                                &uri,
                                None,
                            )));
                            let _ = tx.send(Update::Status(Status::idle(format!("read {uri}"))));
                        }
                        Err(e) => drop(tx.send(Update::Status(Status::Error(format!("{e:#}"))))),
                    }
                });
            }
            _ => {}
        },
        Action::Confirmed(i) => call_tool(i, app),
        Action::Refresh => {}
    };

    if let Some(name) = &call {
        match app
            .items
            .iter()
            .position(|it| it.label == *name && matches!(it.kind, ItemKind::Tool { .. }))
        {
            Some(i) => {
                app.selected = i;
                on_action(Action::Call(i), &mut app);
            }
            None => app.status = Status::Error(format!("no tool {name}")),
        }
    }
    let result = ui::run(app, rx, on_action);
    rt.block_on(client.cancel()).ok();
    result
}

// ---------------------------------------------------------------------------
// saved views
// ---------------------------------------------------------------------------

fn save_confirmation(server: &str, tool: &str) -> String {
    use dash::command::quoted;
    format!(
        "{} {}: Claude cannot see this tool's annotations.\nDoes it only read (never write, send or delete)? [y/N] ",
        quoted(server),
        quoted(tool),
    )
}

#[cfg(test)]
#[test]
fn save_confirmation_displays_the_exact_quoted_names() {
    let prompt = save_confirmation("Team \u{200b}界", "find  \u{200b}界");
    assert_eq!(
        prompt.lines().next().unwrap(),
        r#""Team \u{200b}\u{754c}" "find  \u{200b}\u{754c}": Claude cannot see this tool's annotations."#,
    );
}

#[allow(clippy::too_many_arguments)]
fn save(
    name: &str,
    tool: &str,
    args: Value,
    stale: &str,
    url: &Option<String>,
    connector: &Option<String>,
    result: Option<&PathBuf>,
    command: &[String],
) -> Result<()> {
    let source = match connector {
        Some(server) if url.is_none() && command.is_empty() => Source::Connector {
            server: server.clone(),
        },
        Some(_) => bail!("give one source: --connector, --url or -- CMD"),
        None => Source::Mcp {
            target: target(url, command)?,
        },
    };
    let mut view = View {
        name: name.to_string(),
        source,
        tool: tool.to_string(),
        args,
        stale_after_secs: views::parse_duration(stale)?,
        read_only_confirmed: false,
        saved_at: views::now(),
    };
    views::check_saveable(&view)?;
    match &view.source {
        Source::Mcp { target } => {
            let rt = tokio::runtime::Runtime::new()?;
            let inv = rt.block_on(async {
                let client = mcp::connect(target, None, mcp::Handler { progress: None }).await?;
                let inv = mcp::inventory(client.peer()).await;
                client.cancel().await.ok();
                inv
            })?;
            report_dropped_entries(inv.dropped);
            let t = inv
                .tools
                .iter()
                .find(|t| t["name"] == tool)
                .with_context(|| format!("the server has no tool {tool}"))?;
            if !mcp::read_only(t) {
                bail!(
                    "{tool} is not marked readOnlyHint: true, so it cannot refresh on its own; not saved"
                );
            }
        }
        Source::Connector { server } => {
            if !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
                bail!(
                    "saving a claude.ai connector view needs the owner to confirm in a terminal that {tool} only reads"
                );
            }
            eprint!("{}", save_confirmation(server, tool));
            let mut answer = String::new();
            std::io::stdin().read_line(&mut answer)?;
            if !answer.trim().eq_ignore_ascii_case("y") {
                bail!("not confirmed; not saved");
            }
            view.read_only_confirmed = true;
        }
    }
    let path = views::save_view(&views::views_dir(), &view)?;
    if let Some(file) = result {
        let value: Value = serde_json::from_str(&std::fs::read_to_string(file)?)
            .context("--result is not JSON")?;
        let fetched_at = std::fs::metadata(file)?
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs() as i64;
        views::save_cache(
            &views::cache_dir(),
            name,
            &Cache {
                fetched_at,
                result: value,
            },
        )?;
    }
    println!("saved {}", path.display());
    Ok(())
}

/// Fetch a view's result now. Connect tools are re-checked for readOnlyHint.
async fn refresh(view: &View) -> Result<(Value, String)> {
    match &view.source {
        Source::Mcp { target } => Ok((
            mcp::call_read_only(target, None, &view.tool, &view.args).await?,
            "refreshed from the server".to_string(),
        )),
        Source::Connector { server } => {
            if !view.read_only_confirmed || views::write_verb(&view.tool) {
                bail!(
                    "{} was not confirmed read-only when saved: not refreshing",
                    view.tool
                );
            }
            let call = views::ConnectorCall {
                server: server.clone(),
                tool: view.tool.clone(),
                args: view.args.clone(),
            };
            let (mut results, cost) =
                tokio::task::spawn_blocking(move || views::run_connectors(&[call])).await??;
            let result = results.remove(0)?;
            Ok((
                result,
                cost.map_or("refreshed via claude -p".into(), |c| {
                    format!("refreshed via claude -p (${c:.4})")
                }),
            ))
        }
    }
}

fn open(cli: &Cli, mode: Mode, palette: theme::Palette, name: &str) -> Result<()> {
    let view = views::load_view(&views::views_dir(), name)?;
    let cache = views::load_cache(&views::cache_dir(), name);
    let title = format!("{} · {}", view.name, view.tool);
    let shown = |result: &Value| translate(result, &view.tool, None);
    let placeholder = translate(
        &json!({"content": [{"type": "text", "text": "No data yet."}]}),
        &view.tool,
        None,
    );
    let cost_note = match &view.source {
        Source::Connector { .. } => "refresh = 1 Claude call",
        Source::Mcp { .. } => "",
    };
    let stale = views::is_stale(
        cache.as_ref().map(|c| c.fetched_at),
        views::now(),
        view.stale_after_secs,
    );
    let rt = tokio::runtime::Runtime::new()?;

    if mode == Mode::Print {
        let (result, fetched_at) = match (&cache, stale) {
            (Some(c), false) => (c.result.clone(), c.fetched_at),
            _ => {
                let (result, _) = rt.block_on(refresh(&view))?;
                let c = Cache {
                    fetched_at: views::now(),
                    result,
                };
                views::save_cache(&views::cache_dir(), name, &c)?;
                (c.result, c.fetched_at)
            }
        };
        let mut app = App::new(palette, title, &shown(&result))?;
        app.fetched_at = Some(fetched_at);
        app.info = cost_note.into();
        output(cli, &app);
        return Ok(());
    }

    let mut app = App::new(
        palette,
        title,
        &cache.as_ref().map_or(placeholder, |c| shown(&c.result)),
    )?;
    app.fetched_at = cache.as_ref().map(|c| c.fetched_at);
    app.info = cost_note.into();
    app.keys = "r refresh · ↑↓ scroll · q quit";
    let (tx, rx) = channel::<Update>();
    let start_refresh = |app: &mut App, tx: &Sender<Update>| {
        if matches!(app.status, Status::Working { .. }) {
            return;
        }
        app.status = Status::working(match &view.source {
            Source::Connector { .. } => "refreshing via claude -p (costs a Claude call)",
            Source::Mcp { .. } => "refreshing from the server",
        });
        let (tx, view, name) = (tx.clone(), view.clone(), name.to_string());
        rt.spawn(async move {
            match refresh(&view).await {
                Ok((result, note)) => {
                    let c = Cache {
                        fetched_at: views::now(),
                        result,
                    };
                    if let Err(e) = views::save_cache(&views::cache_dir(), &name, &c) {
                        let _ = tx.send(Update::Status(Status::Error(format!("cache: {e:#}"))));
                    }
                    let _ = tx.send(Update::Show(translate(&c.result, &view.tool, None)));
                    let _ = tx.send(Update::Fetched(c.fetched_at));
                    let _ = tx.send(Update::Status(Status::idle(note)));
                }
                Err(e) => drop(tx.send(Update::Status(Status::Error(format!("{e:#}"))))),
            }
        });
    };
    if stale {
        start_refresh(&mut app, &tx);
    } else {
        app.status = Status::idle("fresh");
    }
    ui::run(app, rx, |a, app| {
        if let Action::Refresh = a {
            start_refresh(app, &tx);
        }
    })
}
