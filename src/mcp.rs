//! MCP client on rmcp: advertises the MCP Apps UI extension, lists, calls.

use anyhow::{Context, Result};
use rmcp::{
    ClientHandler, RoleClient,
    model::{
        CallToolRequestParams, ClientConfig, ProgressNotificationParam, ReadResourceRequestParams,
    },
    service::{ClientLifecycleMode, ClientServiceExt, NotificationContext, Peer, RunningService},
};
use serde_json::{Value, json};
use std::sync::mpsc::Sender;

pub const UI_EXTENSION: &str = "io.modelcontextprotocol/ui";
pub const APP_MIME: &str = "text/html;profile=mcp-app";

/// Where a server lives. No auth in v1.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Stdio { command: Vec<String> },
    Http { url: String },
}

/// Our client: the advertised config, plus a channel for progress (0-100).
#[derive(Clone)]
pub struct Handler {
    pub progress: Option<Sender<u8>>,
}

/// The client config we advertise, with the MCP Apps UI capability. rmcp puts
/// it in `initialize` for older servers and in each request's `_meta` for
/// 2026-07-28 servers.
pub fn client_config() -> ClientConfig {
    serde_json::from_value(json!({
        "protocolVersion": "2025-11-25",
        "capabilities": {"extensions": {UI_EXTENSION: {"mimeTypes": [APP_MIME]}}},
        "clientInfo": {"name": "faceplate", "version": env!("CARGO_PKG_VERSION")}
    }))
    .expect("static client config")
}

impl ClientHandler for Handler {
    fn get_info(&self) -> ClientConfig {
        client_config()
    }

    async fn on_progress(&self, p: ProgressNotificationParam, _: NotificationContext<RoleClient>) {
        if let (Some(tx), Some(total)) = (&self.progress, p.total.filter(|t| *t > 0.0)) {
            let _ = tx.send(((p.progress / total) * 100.0).clamp(0.0, 100.0) as u8);
        }
    }
}

pub type Client = RunningService<RoleClient, Handler>;

/// `cwd` is the folder a command server starts in; `None` keeps ours. A
/// board passes the program it resolved and its spec's folder, so the
/// server that starts is the one the owner confirmed.
pub async fn connect(target: &Target, cwd: Option<&std::path::Path>, handler: Handler) -> Result<Client> {
    let mode = ClientLifecycleMode::Auto {
        preferred_versions: vec![rmcp::model::ProtocolVersion::V_2026_07_28],
        legacy_version: Some(rmcp::model::ProtocolVersion::V_2025_11_25),
    };
    match target {
        Target::Stdio { command } => {
            let (prog, args) = command
                .split_first()
                .context("connect: no command after --")?;
            let mut cmd = tokio::process::Command::new(prog);
            cmd.args(args);
            if let Some(dir) = cwd {
                cmd.current_dir(dir);
            }
            let (transport, _stderr) = rmcp::transport::TokioChildProcess::builder(cmd)
                .stderr(std::process::Stdio::null())
                .spawn()
                .with_context(|| format!("starting {prog}"))?;
            Ok(handler.serve_with_lifecycle(transport, mode).await?)
        }
        Target::Http { url } => {
            let transport = rmcp::transport::StreamableHttpClientTransport::from_uri(url.clone());
            Ok(handler.serve_with_lifecycle(transport, mode).await?)
        }
    }
}

/// Tools, resources and prompts as plain JSON (what the UI and translator read).
pub struct Inventory {
    pub tools: Vec<Value>,
    pub resources: Vec<Value>,
    pub prompts: Vec<Value>,
}

pub async fn inventory(peer: &Peer<RoleClient>) -> Result<Inventory> {
    let caps = peer
        .peer_info()
        .map(|i| serde_json::to_value(&i.capabilities).unwrap_or_default())
        .unwrap_or_default();
    fn to_json<T: serde::Serialize>(v: Vec<T>) -> Vec<Value> {
        v.into_iter()
            .map(|x| serde_json::to_value(x).unwrap_or_default())
            .collect()
    }
    let tools = to_json(peer.list_all_tools().await.context("tools/list")?);
    // Lists a server does not offer are empty, not errors.
    let resources = if caps.get("resources").is_some() {
        to_json(peer.list_all_resources().await.unwrap_or_default())
    } else {
        vec![]
    };
    let prompts = if caps.get("prompts").is_some() {
        to_json(peer.list_all_prompts().await.unwrap_or_default())
    } else {
        vec![]
    };
    Ok(Inventory {
        tools,
        resources,
        prompts,
    })
}

pub async fn call(peer: &Peer<RoleClient>, name: &str, args: &Value) -> Result<Value> {
    let params: CallToolRequestParams = serde_json::from_value(json!({
        "name": name,
        "arguments": if args.is_object() { args.clone() } else { json!({}) },
        "_meta": {"progressToken": format!("faceplate-{name}")}
    }))?;
    let result = peer
        .call_tool(params)
        .await
        .with_context(|| format!("tools/call {name}"))?;
    Ok(serde_json::to_value(result)?)
}

/// Connect, re-check that `tool` is still marked `readOnlyHint: true`, call
/// it, and disconnect. Saved views and dashboard sources refresh this way.
pub async fn call_read_only(target: &Target, cwd: Option<&std::path::Path>, tool: &str, args: &Value) -> Result<Value> {
    let client = connect(target, cwd, Handler { progress: None }).await?;
    let peer = client.peer().clone();
    let out = async {
        let inv = inventory(&peer).await?;
        let t = inv
            .tools
            .iter()
            .find(|t| t["name"] == tool)
            .with_context(|| format!("the server no longer has {tool}"))?;
        if !read_only(t) {
            anyhow::bail!("{tool} is not marked readOnlyHint: true: not refreshing");
        }
        call(&peer, tool, args).await
    }
    .await;
    client.cancel().await.ok();
    out
}

/// Connect, call `tool` (no read-only check: the caller has the owner's yes),
/// and disconnect.
pub async fn call_once(target: &Target, cwd: Option<&std::path::Path>, tool: &str, args: &Value) -> Result<Value> {
    let client = connect(target, cwd, Handler { progress: None }).await?;
    let out = call(client.peer(), tool, args).await;
    client.cancel().await.ok();
    out
}

/// Fill an App link's CSP and permissions from the resource's `_meta.ui`:
/// the resources/list entry if it has them, else (when allowed) resources/read.
pub async fn complete_app(
    peer: &Peer<RoleClient>,
    app: &mut crate::translate::AppLink,
    resources: &[Value],
    may_read: bool,
) {
    let listed = resources
        .iter()
        .find(|r| r["uri"] == app.resource_uri.as_str())
        .and_then(|r| r.pointer("/_meta/ui"))
        .cloned();
    let ui = match listed {
        Some(ui) => Some(ui),
        None if may_read => {
            let params: Option<ReadResourceRequestParams> =
                serde_json::from_value(json!({"uri": app.resource_uri})).ok();
            match params {
                Some(p) => peer.read_resource(p).await.ok().and_then(|r| {
                    let v = serde_json::to_value(r).ok()?;
                    v.pointer("/contents/0/_meta/ui").cloned()
                }),
                None => None,
            }
        }
        None => None,
    };
    if let Some(ui) = ui {
        app.csp = app.csp.take().or_else(|| ui.get("csp").cloned());
        app.permissions = app
            .permissions
            .take()
            .or_else(|| ui.get("permissions").cloned());
    }
}

pub fn read_only(tool: &Value) -> bool {
    tool.pointer("/annotations/readOnlyHint")
        .and_then(Value::as_bool)
        == Some(true)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Gate {
    /// Read-only: call without asking.
    Run,
    /// Not marked read-only: the owner must confirm in the UI.
    Confirm,
    /// Not allowed here, with the reason.
    Refuse(&'static str),
}

pub fn gate(tool: &Value, interactive: bool, no_call: bool) -> Gate {
    match (no_call, read_only(tool), interactive) {
        (true, _, _) => Gate::Refuse("calling is off (--no-call)"),
        (false, true, _) => Gate::Run,
        (false, false, true) => Gate::Confirm,
        (false, false, false) => Gate::Refuse(
            "not marked readOnlyHint: true, and there is no one to confirm in a non-interactive run",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advertises_the_ui_extension() {
        let v = serde_json::to_value(client_config()).unwrap();
        assert_eq!(
            v["capabilities"]["extensions"][UI_EXTENSION]["mimeTypes"][0],
            APP_MIME
        );
    }

    #[test]
    fn gate_rules() {
        let ro = json!({"name": "a", "annotations": {"readOnlyHint": true}});
        let rw = json!({"name": "b", "annotations": {"destructiveHint": true}});
        let bare = json!({"name": "c"});
        assert_eq!(gate(&ro, false, false), Gate::Run);
        assert_eq!(gate(&rw, true, false), Gate::Confirm);
        assert_eq!(gate(&bare, true, false), Gate::Confirm);
        assert!(matches!(gate(&rw, false, false), Gate::Refuse(_)));
        assert!(matches!(gate(&ro, true, true), Gate::Refuse(_)));
        assert!(!read_only(
            &json!({"annotations": {"readOnlyHint": "true"}})
        ));
    }
}

#[cfg(test)]
#[path = "../tests/support/test_server.rs"]
mod test_server;

#[cfg(test)]
mod client_server {
    use super::*;
    use rmcp::ServiceExt;

    async fn start(lifecycle: Option<ClientLifecycleMode>, handler: Handler) -> Client {
        let (c, s) = tokio::io::duplex(1 << 16);
        tokio::spawn(async move {
            if let Ok(svc) = test_server::TestServer.serve(s).await {
                let _ = svc.waiting().await;
            }
        });
        match lifecycle {
            Some(mode) => handler.serve_with_lifecycle(c, mode).await.unwrap(),
            None => handler.serve(c).await.unwrap(),
        }
    }

    #[tokio::test]
    async fn lists_calls_and_sees_the_app_tool() {
        let (ptx, prx) = std::sync::mpsc::channel();
        let auto = ClientLifecycleMode::Auto {
            preferred_versions: vec![rmcp::model::ProtocolVersion::V_2026_07_28],
            legacy_version: Some(rmcp::model::ProtocolVersion::V_2025_11_25),
        };
        for lifecycle in [None, Some(auto)] {
            let client = start(
                lifecycle,
                Handler {
                    progress: Some(ptx.clone()),
                },
            )
            .await;
            let peer = client.peer().clone();
            let inv = inventory(&peer).await.unwrap();
            let names: Vec<&str> = inv
                .tools
                .iter()
                .filter_map(|t| t["name"].as_str())
                .collect();
            assert_eq!(
                names,
                ["project_stats", "weather_app", "delete_note"],
                "the UI capability reached the server"
            );
            assert_eq!(inv.resources.len(), 1);
            assert_eq!(inv.prompts.len(), 1);

            let weather = &inv.tools[1];
            let mut link = crate::translate::AppLink::from_tool(weather).unwrap();
            assert_eq!(link.resource_uri, test_server::APP_URI);
            complete_app(&peer, &mut link, &inv.resources, true).await;
            assert_eq!(
                link.csp.as_ref().unwrap()["resourceDomains"][0],
                "https://cdn.example.com"
            );

            assert_eq!(gate(&inv.tools[0], false, false), Gate::Run);
            assert_eq!(gate(&inv.tools[2], true, false), Gate::Confirm);

            let result = call(&peer, "project_stats", &json!({})).await.unwrap();
            assert_eq!(result["structuredContent"]["summary"]["open_issues"], 16);
            let msgs = crate::translate::translate(&result, "project_stats", None);
            assert!(msgs[1].to_string().contains("14 points"));
            client.cancel().await.unwrap();
        }
        let progress: Vec<u8> = prx.try_iter().collect();
        assert!(
            progress.contains(&100),
            "progress notifications reached the handler: {progress:?}"
        );
    }

    #[tokio::test]
    async fn no_app_tool_without_the_capability() {
        let (c, s) = tokio::io::duplex(1 << 16);
        tokio::spawn(async move {
            if let Ok(svc) = test_server::TestServer.serve(s).await {
                let _ = svc.waiting().await;
            }
        });
        let client = ().serve(c).await.unwrap();
        let tools = client.peer().list_all_tools().await.unwrap();
        assert!(tools.iter().all(|t| t.name != "weather_app"));
        client.cancel().await.unwrap();
    }
}
