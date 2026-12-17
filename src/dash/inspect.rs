//! Describe only the validated declaration. Loading would prepare commands and read caches.
use super::spec::{Dashboard, Fetch, Kind, Via};
use crate::{mcp::Target, views};
use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
struct Plan {
    title: String,
    notice: &'static str,
    stale_after: u64,
    sources: Vec<Source>,
    panels: Vec<Panel>,
    actions: Vec<Action>,
}

#[derive(Serialize)]
struct Source {
    id: String,
    refresh_every: Option<u64>,
    #[serde(flatten)]
    operation: Operation,
}

#[derive(Serialize)]
struct Panel {
    id: Option<String>,
    title: String,
    kind: Kind,
    source_id: Option<String>,
}

#[derive(Serialize)]
struct Action {
    key: String,
    label: String,
    panel_id: Option<String>,
    on: Option<String>,
    input: bool,
    #[serde(flatten)]
    operation: Operation,
}

#[derive(Serialize)]
struct Operation {
    kind: &'static str,
    effect: String,
}

fn label(s: &str) -> String {
    if s.contains("://") || views::looks_secret(s) {
        return "[hidden]".into();
    }
    let mut out = String::new();
    for c in s.chars() {
        if c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

fn basename(path: &Path) -> &str {
    path.to_str()
        .filter(|s| !s.contains("://"))
        .and_then(|_| path.file_name()?.to_str())
        .filter(|s| {
            s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
                && !views::looks_secret(s)
        })
        .unwrap_or("[hidden]")
}

impl Operation {
    fn exec(program: &str) -> Self {
        Self {
            kind: "exec",
            effect: format!("runs local program {}", basename(Path::new(program))),
        }
    }

    fn tool(via: &Via, tool: &str) -> Self {
        let tool = label(tool);
        let (kind, effect) = match via {
            Via::Connector(name) => (
                "connector",
                format!(
                    "starts Claude CLI for connector {} and calls {tool} (may incur charges)",
                    label(name)
                ),
            ),
            Via::Mcp(Target::Stdio { command }) => (
                "mcp_stdio",
                format!(
                    "starts local MCP server {} and calls {tool}",
                    basename(Path::new(&command[0]))
                ),
            ),
            Via::Mcp(Target::Http { url }) => {
                let host = url
                    .strip_prefix("https://")
                    .or_else(|| url.strip_prefix("http://"))
                    .and_then(|s| s.split(['/', '?', '#']).next())
                    .filter(|s| {
                        !s.is_empty()
                            && s.chars()
                                .all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c))
                    })
                    .unwrap_or("[hidden]");
                (
                    "mcp_http",
                    format!("sends a network request to MCP server {host} for {tool}"),
                )
            }
            Via::Exec => unreachable!("exec actions have no tool"),
        };
        Self { kind, effect }
    }
}

impl Plan {
    fn new(d: Dashboard) -> Self {
        let sources = d.sources.iter().map(|s| {
            let operation = match &s.fetch {
                Fetch::File(p) => Operation { kind: "file", effect: format!("reads local file {}", basename(p)) },
                Fetch::Exec(argv) => Operation::exec(&argv[0]),
                Fetch::Agents(reader) => Operation {
                    kind: "agents",
                    effect: format!(
                        "reads local Claude Code and Codex {} (may include prompts and tool arguments)",
                        reader.describe()
                    ),
                },
                Fetch::Tool { via, tool, .. } => Operation::tool(via, tool),
            };
            Source { id: s.id.clone(), refresh_every: s.every, operation }
        }).collect();
        let panels = d
            .panels
            .iter()
            .map(|p| Panel {
                id: p.id.clone(),
                title: label(&p.title),
                kind: p.kind,
                source_id: p.source.map(|i| d.sources[i].id.clone()),
            })
            .collect();
        let actions = d
            .actions
            .iter()
            .map(|a| Action {
                key: label(&a.key.to_string()),
                label: label(&a.label),
                panel_id: a.panel.and_then(|i| d.panels[i].id.clone()),
                on: a.on.as_deref().map(label),
                input: a.input.is_some(),
                operation: match &a.via {
                    Via::Exec => Operation::exec(a.args[0].as_str().unwrap_or_default()),
                    via => Operation::tool(via, &a.tool),
                },
            })
            .collect();
        Self {
            title: label(&d.title),
            notice: "Static plan only. No sources fetched or approvals checked. Actions may change data. Safety is unverified.",
            stale_after: d.stale_after_secs,
            sources,
            panels,
            actions,
        }
    }

    fn print(&self) {
        println!(
            "{} (stale after {}s)\n{}",
            self.title, self.stale_after, self.notice
        );
        println!("Sources ({})", self.sources.len());
        for s in &self.sources {
            let cadence = s
                .refresh_every
                .map_or_else(|| "no timer".into(), |n| format!("every {n}s"));
            println!(
                "  {} [{}] {} · {}",
                s.id, s.operation.kind, s.operation.effect, cadence
            );
        }
        println!("Panels ({})", self.panels.len());
        for p in &self.panels {
            let id =
                p.id.as_ref()
                    .map_or_else(String::new, |id| format!(" ({id})"));
            println!(
                "  {}{id} [{}] <- {}",
                p.title,
                p.kind.name(),
                p.source_id.as_deref().unwrap_or("no source")
            );
        }
        println!("Actions ({})", self.actions.len());
        for a in &self.actions {
            let button =
                a.on.as_ref()
                    .map_or_else(String::new, |on| format!(" button {on}"));
            let input = if a.input { " + input" } else { "" };
            println!(
                "  [{}] {} ({}{button}{input}) · {} · {}",
                a.key,
                a.label,
                a.panel_id.as_deref().unwrap_or("board"),
                a.operation.kind,
                a.operation.effect
            );
        }
    }
}

fn path(name: &str) -> Result<PathBuf> {
    if name.ends_with(".toml") || name.contains('/') {
        return Ok(super::spec_path(name)?.1);
    }
    if !views::valid_name(name) {
        bail!("dashboard name must be 1-64 letters, digits, - or _");
    }
    // Mirror views::resolve without moving legacy folders or creating links.
    let config =
        PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".config");
    let current = config.join("faceplate");
    let root = if current.is_dir() {
        current
    } else {
        config.join("rex-mcp-view")
    };
    Ok(root.join("dashboards").join(format!("{name}.toml")))
}

pub fn show(name: &str, json: bool) -> Result<()> {
    let text = std::fs::read_to_string(path(name)?).context("cannot read dashboard spec")?;
    // TOML diagnostics can quote an entire line containing arguments or credentials.
    let dash = Dashboard::parse(&text)
        .map_err(|_| anyhow!("invalid dashboard spec (details withheld)"))?;
    let plan = Plan::new(dash);
    if json {
        println!("{}", serde_json::to_string(&plan)?);
    } else {
        plan.print();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_targets_hide_values() {
        for value in ["https://host/private", "program --private", "name\x1b[2J"] {
            assert_eq!(basename(Path::new(value)), "[hidden]");
        }
        for url in [
            "https://private@host/path",
            "https://private\\host",
            "private",
        ] {
            let via = Via::Mcp(Target::Http { url: url.into() });
            assert!(!Operation::tool(&via, "list").effect.contains("private"));
        }
    }
}
