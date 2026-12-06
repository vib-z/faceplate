//! A small MCP server for tests and live checks (shared by `examples/test_server.rs`
//! and the in-process client-server test). Made-up data only.
//!
//! - `project_stats`: read-only, returns `structuredContent` with a list, an object and a number series.
//! - `weather_app`: read-only, linked to the MCP App `ui://weather/app.html`. Listed only to
//!   clients that advertise the `io.modelcontextprotocol/ui` extension, as the Apps spec asks.
//! - `delete_note`: no `readOnlyHint`, for the confirm gate. It deletes nothing.

use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, ListPromptsResult, ListResourcesResult,
        ListToolsResult, PaginatedRequestParams, ProgressNotificationParam,
        ReadResourceRequestParams, ReadResourceResponse, ServerConfig,
    },
    service::RequestContext,
};
use serde_json::{Value, json};

pub const APP_URI: &str = "ui://weather/app.html";

#[derive(Clone, Default)]
pub struct TestServer;

fn from<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).expect("test server JSON matches rmcp types")
}

/// Did this client advertise the MCP Apps UI extension (in `initialize`, or in
/// the request's `_meta` for 2026-07-28 clients)?
fn client_has_ui(ctx: &RequestContext<RoleServer>) -> bool {
    let key = "io.modelcontextprotocol/ui";
    let from_init = ctx
        .peer
        .peer_info()
        .map(|i| serde_json::to_value(&*i).unwrap_or_default())
        .is_some_and(|v| {
            v.pointer("/capabilities/extensions")
                .and_then(|e| e.get(key))
                .is_some()
        });
    let meta = serde_json::to_value(&ctx.meta).unwrap_or_default();
    let from_meta = meta
        .get("io.modelcontextprotocol/clientCapabilities")
        .and_then(|c| c.pointer("/extensions"))
        .and_then(|e| e.get(key))
        .is_some();
    from_init || from_meta
}

pub fn tools(with_app: bool) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "project_stats",
            "title": "Project stats",
            "description": "Open issues per project, a summary, and calls per day for the last two weeks.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "delete_note",
            "description": "Delete a note by id. Changes data, so it is not read-only.",
            "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}}},
            "annotations": {"destructiveHint": true}
        }),
    ];
    if with_app {
        tools.insert(
            1,
            json!({
                "name": "weather_app",
                "title": "Weather",
                "description": "Today's weather for a city, with an MCP App view.",
                "inputSchema": {"type": "object", "properties": {"city": {"type": "string"}}},
                "annotations": {"readOnlyHint": true},
                "_meta": {"ui": {"resourceUri": APP_URI, "visibility": ["model", "app"]}}
            }),
        );
    }
    tools
}

pub fn project_stats() -> Value {
    json!({
        "projects": [
            {"name": "atlas", "owner": "Ana", "open": 12, "status": "on track"},
            {"name": "beacon", "owner": "Raj", "open": 4, "status": "at risk"},
            {"name": "comet", "owner": "Sam", "open": 0, "status": "done"}
        ],
        "summary": {"projects": 3, "open_issues": 16, "updated": "2026-12-06"},
        "daily_calls": [12, 15, 9, 22, 30, 28, 17, 19, 25, 40, 38, 33, 29, 41]
    })
}

impl ServerHandler for TestServer {
    fn get_info(&self) -> ServerConfig {
        from(json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {"tools": {}, "resources": {}, "prompts": {}},
            "serverInfo": {"name": "faceplate-test-server", "version": "0.1.0"}
        }))
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(from(json!({"tools": tools(client_has_ui(&ctx))})))
    }

    async fn call_tool(
        &self,
        req: CallToolRequestParams,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let args = req.arguments.clone().map(Value::Object).unwrap_or_default();
        let result = match req.name.as_ref() {
            "project_stats" => {
                let token = serde_json::to_value(&ctx.meta)
                    .unwrap_or_default()
                    .get("progressToken")
                    .cloned();
                if let Some(token) = token {
                    for step in 1..=2 {
                        let p: ProgressNotificationParam =
                            from(json!({"progressToken": token, "progress": step, "total": 2}));
                        let _ = ctx.peer.notify_progress(p).await;
                        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                    }
                }
                let s = project_stats();
                json!({"content": [{"type": "text", "text": s.to_string()}], "structuredContent": s})
            }
            "weather_app" => {
                let city = args.get("city").and_then(Value::as_str).unwrap_or("Pune");
                let s = json!({"city": city, "tempC": 24, "condition": "clear", "wind_kmh": 9});
                json!({"content": [{"type": "text", "text": format!("{city}: 24°C, clear")}], "structuredContent": s})
            }
            "delete_note" => {
                let id = args.get("id").and_then(Value::as_str).unwrap_or("(none)");
                json!({"content": [{"type": "text", "text": format!("Pretended to delete note {id}. Nothing was deleted.")}]})
            }
            other => {
                json!({"content": [{"type": "text", "text": format!("unknown tool {other}")}], "isError": true})
            }
        };
        Ok(CallToolResponse::Complete(from(result)))
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        Ok(from(json!({"resources": [
            {"uri": APP_URI, "name": "weather-app", "mimeType": "text/html;profile=mcp-app"}
        ]})))
    }

    async fn read_resource(
        &self,
        req: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        if req.uri != APP_URI {
            return Err(McpError::resource_not_found(
                format!("no resource {}", req.uri),
                None,
            ));
        }
        Ok(ReadResourceResponse::Complete(from(json!({"contents": [{
            "uri": APP_URI,
            "mimeType": "text/html;profile=mcp-app",
            "text": "<!doctype html><html><body><h1>Weather</h1><script>/* never run by faceplate */</script></body></html>",
            "_meta": {"ui": {
                "csp": {"connectDomains": [], "resourceDomains": ["https://cdn.example.com"]},
                "permissions": {"clipboardWrite": {}}
            }}
        }]}))))
    }

    async fn list_prompts(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        Ok(from(
            json!({"prompts": [{"name": "summarize_projects", "description": "Summarize project_stats in three lines."}]}),
        ))
    }
}
