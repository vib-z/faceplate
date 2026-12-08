//! MCP tool result -> A2UI v1.0 messages. Pure: no I/O, no clock.

use serde_json::{Map, Value, json};

pub const BASIC_CATALOG: &str = "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json";
pub const SURFACE: &str = "main";

const MAX_DEPTH: usize = 6;
const MAX_ITEMS: usize = 200;
const MAX_CHARS: usize = 4000;

/// A tool's link to an MCP App (`_meta.ui.resourceUri` on the tool, plus the
/// resource's `_meta.ui` when we have read it).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AppLink {
    pub resource_uri: String,
    pub visibility: Option<Value>,
    pub csp: Option<Value>,
    pub permissions: Option<Value>,
}

impl AppLink {
    /// Read the App link from a tool definition, if it has one.
    pub fn from_tool(tool: &Value) -> Option<AppLink> {
        let ui = tool.pointer("/_meta/ui")?;
        let uri = ui.get("resourceUri")?.as_str()?;
        if !uri.starts_with("ui://") {
            return None;
        }
        Some(AppLink {
            resource_uri: uri.to_string(),
            visibility: ui.get("visibility").cloned(),
            csp: ui.get("csp").cloned(),
            permissions: ui.get("permissions").cloned(),
        })
    }
}

/// Translate a tool result (a `CallToolResult`, its `content` array, or any
/// other JSON value) into the A2UI messages for one surface.
pub fn translate(result: &Value, title: &str, app: Option<&AppLink>) -> Vec<Value> {
    if let Some(messages) = find_a2ui(result) {
        return sanitize_messages(messages);
    }
    let mut b = Builder::default();
    let mut children = vec![b.text(title, "h2")];
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        children.push(b.text("Error: the tool reported a failure", "caption"));
    }
    if let Some(app) = app {
        children.push(b.app_card(app));
    }
    children.extend(b.result_body(result));
    if children.len() == 1 + usize::from(app.is_some()) {
        children.push(b.text("(empty result)", "caption"));
    }
    let root = b.add(
        json!({"component": "Column", "children": children}),
        Some("root"),
    );
    debug_assert_eq!(root, "root");
    surface_messages(b.comps)
}

/// A2UI messages for a list of (already built) components whose root is `root`.
pub fn surface_messages(components: Vec<Value>) -> Vec<Value> {
    vec![
        json!({"version": "v1.0", "createSurface": {"surfaceId": SURFACE, "catalogId": BASIC_CATALOG, "dataModel": {}}}),
        json!({"version": "v1.0", "updateComponents": {"surfaceId": SURFACE, "components": components}}),
    ]
}

#[derive(Default)]
struct Builder {
    comps: Vec<Value>,
    next: usize,
}

impl Builder {
    fn add(&mut self, mut comp: Value, id: Option<&str>) -> String {
        let id = id.map(str::to_string).unwrap_or_else(|| {
            self.next += 1;
            format!("c{}", self.next)
        });
        comp["id"] = Value::String(id.clone());
        self.comps.push(comp);
        id
    }

    fn text(&mut self, text: &str, variant: &str) -> String {
        self.add(
            json!({"component": "Text", "text": clean(text), "variant": variant}),
            None,
        )
    }

    fn column(&mut self, children: Vec<String>) -> String {
        self.add(json!({"component": "Column", "children": children}), None)
    }

    fn card(&mut self, children: Vec<String>) -> String {
        let inner = self.column(children);
        self.add(json!({"component": "Card", "child": inner}), None)
    }

    fn app_card(&mut self, app: &AppLink) -> String {
        let mut lines = vec![format!("uri: {}", app.resource_uri)];
        for (k, v) in [
            ("visibility", &app.visibility),
            ("csp", &app.csp),
            ("permissions", &app.permissions),
        ] {
            lines.push(format!(
                "{k}: {}",
                v.as_ref().map_or("(not declared)".into(), compact)
            ));
        }
        let head = self.text("MCP App", "h3");
        let body = self.text(&lines.join("\n"), "body");
        let label = self.text("Open App (not in v1)", "body");
        let button = self.add(
            json!({
                "component": "Button",
                "child": label,
                "action": {"event": {"name": "open_app"}},
                "checks": [{"condition": false, "message": "Opening App HTML is not in v1"}]
            }),
            None,
        );
        self.card(vec![head, body, button])
    }

    /// The body of a result: structured data first, then the content blocks.
    fn result_body(&mut self, result: &Value) -> Vec<String> {
        let (content, structured) = match result {
            Value::Array(items) if items.iter().all(is_content_block) => {
                (Some(items.as_slice()), None)
            }
            Value::Object(o)
                if o.contains_key("content") || o.contains_key("structuredContent") =>
            {
                (
                    o.get("content")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice),
                    o.get("structuredContent").filter(|v| !v.is_null()),
                )
            }
            other => return vec![self.value(other, 0)],
        };
        let mut out = Vec::new();
        if let Some(s) = structured {
            out.push(self.value(s, 0));
        }
        for block in content.unwrap_or_default().iter().take(MAX_ITEMS) {
            // Most servers repeat structuredContent as JSON text: show it once.
            if let (Some(s), Some(parsed)) = (structured, block_json(block))
                && &parsed == s
            {
                continue;
            }
            out.push(self.block(block));
        }
        out
    }

    fn block(&mut self, block: &Value) -> String {
        let kind = block.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "text" => {
                let text = block.get("text").and_then(Value::as_str).unwrap_or("");
                match parse_json(text) {
                    Some(v) => self.value(&v, 0),
                    None => self.text(text, "body"),
                }
            }
            "image" => {
                let mime = block.get("mimeType").and_then(Value::as_str).unwrap_or("");
                let data = block.get("data").and_then(Value::as_str).unwrap_or("");
                let url = format!("data:{mime};base64,{data}");
                let url = if safe_image_url(&url) {
                    url
                } else {
                    String::new()
                };
                self.add(
                    json!({"component": "Image", "url": url, "description": format!("image ({mime})")}),
                    None,
                )
            }
            "audio" => {
                let mime = block.get("mimeType").and_then(Value::as_str).unwrap_or("?");
                let n = block
                    .get("data")
                    .and_then(Value::as_str)
                    .map_or(0, |d| d.len() * 3 / 4);
                self.text(
                    &format!("[audio {mime}, about {n} bytes, not played]"),
                    "caption",
                )
            }
            "resource_link" => self.resource_card(block, None),
            "resource" => {
                let res = block.get("resource").unwrap_or(&Value::Null);
                let body = match (
                    res.get("text").and_then(Value::as_str),
                    res.get("blob").and_then(Value::as_str),
                ) {
                    (Some(t), _) => Some(match parse_json(t) {
                        Some(v) => self.value(&v, 1),
                        None => self.text(t, "body"),
                    }),
                    (None, Some(b)) => Some(self.text(
                        &format!("[binary, about {} bytes]", b.len() * 3 / 4),
                        "caption",
                    )),
                    _ => None,
                };
                self.resource_card(res, body)
            }
            _ => self.value(block, 0),
        }
    }

    fn resource_card(&mut self, res: &Value, body: Option<String>) -> String {
        let fields = ["uri", "name", "title", "mimeType", "description"]
            .iter()
            .filter_map(|k| {
                res.get(*k)
                    .and_then(Value::as_str)
                    .map(|v| format!("{k}: {v}"))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let head = self.text("Resource", "h3");
        let meta = self.text(&fields, "body");
        let mut kids = vec![head, meta];
        kids.extend(body);
        self.card(kids)
    }

    /// Any JSON value as components.
    fn value(&mut self, v: &Value, depth: usize) -> String {
        if depth >= MAX_DEPTH {
            return self.text(&truncate(&compact(v)), "caption");
        }
        match v {
            Value::Array(items) if items.is_empty() => self.text("(empty list)", "caption"),
            Value::Array(items) if items.iter().all(Value::is_number) => self.series(items),
            Value::Array(items) if items.iter().all(|i| !i.is_object() && !i.is_array()) => {
                let lines: Vec<String> = items
                    .iter()
                    .take(MAX_ITEMS)
                    .map(|i| format!("• {}", scalar(i)))
                    .collect();
                self.text(&with_more(lines.join("\n"), items.len()), "body")
            }
            Value::Array(items) => {
                let mut kids: Vec<String> = items
                    .iter()
                    .take(MAX_ITEMS)
                    .map(|i| self.item_card(i, depth + 1))
                    .collect();
                if items.len() > MAX_ITEMS {
                    kids.push(self.text(&format!("… {} more", items.len() - MAX_ITEMS), "caption"));
                }
                self.add(json!({"component": "List", "children": kids}), None)
            }
            Value::Object(o) => {
                let kids = self.object_children(o, depth);
                // The top-level object sits in the root column; nested ones get a card.
                if depth == 0 {
                    self.column(kids)
                } else {
                    self.card(kids)
                }
            }
            scalar_value => self.text(&scalar(scalar_value), "body"),
        }
    }

    /// One array item: a Card titled by its first string field.
    fn item_card(&mut self, item: &Value, depth: usize) -> String {
        match item {
            Value::Object(o) => {
                let title = ["title", "name", "summary", "subject", "identifier", "id"]
                    .iter()
                    .find_map(|k| {
                        o.get(*k)
                            .and_then(Value::as_str)
                            .map(|t| (*k, t.to_string()))
                    });
                let mut kids = Vec::new();
                let mut rest = o.clone();
                if let Some((k, t)) = &title {
                    kids.push(self.text(t, "h3"));
                    rest.shift_remove(*k);
                }
                kids.extend(self.object_children(&rest, depth));
                self.card(kids)
            }
            other => self.value(other, depth),
        }
    }

    /// Scalars as one `key: value` Text; nested values as titled child Cards.
    fn object_children(&mut self, o: &Map<String, Value>, depth: usize) -> Vec<String> {
        if depth >= MAX_DEPTH {
            return vec![self.text(&truncate(&compact(&Value::Object(o.clone()))), "caption")];
        }
        let mut lines = Vec::new();
        let mut nested = Vec::new();
        for (k, v) in o.iter().take(MAX_ITEMS) {
            match v {
                Value::Object(_) | Value::Array(_) if !is_empty(v) => nested.push((k, v)),
                _ => lines.push(format!("{k}: {}", scalar(v))),
            }
        }
        let mut kids = Vec::new();
        if !lines.is_empty() {
            kids.push(self.text(&lines.join("\n"), "body"));
        }
        for (k, v) in nested {
            let head = self.text(k, "h4");
            let body = match v {
                Value::Object(inner) => {
                    let inner_kids = self.object_children(inner, depth + 1);
                    self.column(inner_kids)
                }
                _ => self.value(v, depth + 1),
            };
            kids.push(self.card(vec![head, body]));
        }
        if kids.is_empty() {
            kids.push(self.text("(empty object)", "caption"));
        }
        kids
    }

    fn series(&mut self, items: &[Value]) -> String {
        let nums: Vec<f64> = items.iter().filter_map(Value::as_f64).collect();
        let (min, max) = nums
            .iter()
            .fold((f64::MAX, f64::MIN), |(lo, hi), &n| (lo.min(n), hi.max(n)));
        let last = nums.last().copied().unwrap_or_default();
        let text = format!(
            "{}\n{} points · min {} · max {} · last {}",
            sparkline(&nums),
            nums.len(),
            num(min),
            num(max),
            num(last)
        );
        self.text(&text, "body")
    }
}

/// Unicode block sparkline, at most 120 points (the tail).
pub fn sparkline(nums: &[f64]) -> String {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let tail = &nums[nums.len().saturating_sub(120)..];
    let (min, max) = tail
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), &n| (lo.min(n), hi.max(n)));
    tail.iter()
        .map(|&n| {
            if max > min {
                BARS[(((n - min) / (max - min)) * 7.0).round() as usize]
            } else {
                BARS[3]
            }
        })
        .collect()
}

fn num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n:.2}")
    }
}

fn is_empty(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.is_empty(),
        Value::Array(a) => a.is_empty(),
        _ => false,
    }
}

fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => truncate(s),
        Value::Null => "—".into(),
        Value::Object(o) if o.is_empty() => "{}".into(),
        Value::Array(a) if a.is_empty() => "[]".into(),
        other => truncate(&other.to_string()),
    }
}

fn compact(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn with_more(text: String, total: usize) -> String {
    if total > MAX_ITEMS {
        format!("{text}\n… {} more", total - MAX_ITEMS)
    } else {
        text
    }
}

fn truncate(s: &str) -> String {
    if s.chars().count() <= MAX_CHARS {
        return s.to_string();
    }
    let cut: String = s.chars().take(MAX_CHARS).collect();
    format!("{cut}…")
}

/// Untrusted text for the screen: no control characters except newline and tab.
pub fn clean(s: &str) -> String {
    strip(&truncate(s))
}

/// `clean` without the length cap: tabs become spaces, and no control
/// character but newline is left.
pub fn strip(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| *c == '\n' || !c.is_control())
        .collect()
}

/// A text value that is a JSON object or array.
pub(crate) fn parse_json(text: &str) -> Option<Value> {
    let t = text.trim();
    if !(t.starts_with('{') || t.starts_with('[')) {
        return None;
    }
    serde_json::from_str(t).ok()
}

fn is_content_block(v: &Value) -> bool {
    let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
    ["text", "image", "audio", "resource", "resource_link"].contains(&kind)
}

fn block_json(block: &Value) -> Option<Value> {
    (block.get("type")? == "text").then(|| parse_json(block.get("text")?.as_str()?))?
}

// ---------------------------------------------------------------------------
// A2UI pass-through
// ---------------------------------------------------------------------------

fn is_a2ui_message(v: &Value) -> bool {
    let Some(o) = v.as_object() else { return false };
    o.get("version")
        .and_then(Value::as_str)
        .is_some_and(|s| s.starts_with('v'))
        && [
            "createSurface",
            "updateComponents",
            "updateDataModel",
            "deleteSurface",
        ]
        .iter()
        .any(|k| o.contains_key(*k))
}

fn as_a2ui(v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::Array(items) if !items.is_empty() && items.iter().all(is_a2ui_message) => {
            Some(items.clone())
        }
        v if is_a2ui_message(v) => Some(vec![v.clone()]),
        _ => None,
    }
}

/// Find an A2UI payload in a result: `structuredContent`, a JSON text block,
/// or an embedded resource whose mime type mentions a2ui.
fn find_a2ui(result: &Value) -> Option<Vec<Value>> {
    if let Some(found) = as_a2ui(result) {
        return Some(found);
    }
    if let Some(found) = result.get("structuredContent").and_then(as_a2ui) {
        return Some(found);
    }
    let content = result
        .get("content")
        .and_then(Value::as_array)
        .or(result.as_array())?;
    content.iter().find_map(|block| {
        if let Some(v) = block_json(block) {
            return as_a2ui(&v);
        }
        let res = block.get("resource")?;
        let mime = res.get("mimeType").and_then(Value::as_str).unwrap_or("");
        let text = res.get("text").and_then(Value::as_str)?;
        if !mime.contains("a2ui") {
            return None;
        }
        let v: Value = serde_json::from_str(text).ok()?;
        as_a2ui(&v).or_else(|| {
            // JSON Lines: one message per line.
            text.lines()
                .map(|l| serde_json::from_str::<Value>(l).ok())
                .collect::<Option<Vec<_>>>()
        })
    })
}

/// Only raster `data:` images. The renderer reads local paths and SVG can
/// reference files, so anything else is dropped to the text placeholder.
pub fn safe_image_url(url: &str) -> bool {
    ["png", "jpeg", "jpg", "gif", "webp"]
        .iter()
        .any(|t| url.starts_with(&format!("data:image/{t};base64,")))
}

/// Make a passed-through A2UI payload safe for our renderer: one surface on the
/// basic catalog, raster `data:` images only, no audio or video sources.
pub fn sanitize_messages(messages: Vec<Value>) -> Vec<Value> {
    let mut first_surface: Option<String> = None;
    messages
        .into_iter()
        .map(|mut m| {
            m["version"] = json!("v1.0");
            for key in [
                "createSurface",
                "updateComponents",
                "updateDataModel",
                "deleteSurface",
            ] {
                if let Some(payload) = m.get_mut(key) {
                    let id = payload
                        .get("surfaceId")
                        .and_then(Value::as_str)
                        .unwrap_or(SURFACE)
                        .to_string();
                    let first = first_surface.get_or_insert(id.clone());
                    if *first == id {
                        payload["surfaceId"] = json!(SURFACE);
                    }
                    if key == "createSurface" {
                        payload["catalogId"] = json!(BASIC_CATALOG);
                    }
                    if let Some(comps) = payload.get_mut("components").and_then(Value::as_array_mut)
                    {
                        comps.iter_mut().for_each(sanitize_component);
                    }
                }
            }
            m
        })
        .collect()
}

fn sanitize_component(c: &mut Value) {
    let kind = c
        .get("component")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    match kind.as_str() {
        "Image" => {
            let ok = c
                .get("url")
                .and_then(Value::as_str)
                .is_some_and(safe_image_url);
            if !ok {
                c["url"] = json!("");
            }
        }
        "AudioPlayer" | "Video" => c["url"] = json!(""),
        // McpApp carries App HTML, which v1 never renders: show what it is instead.
        "McpApp" => {
            let title = c.get("title").and_then(Value::as_str).unwrap_or("untitled");
            let mut lines = vec![format!("MCP App: {title} (App HTML is not shown in v1)")];
            for k in ["allowedTools", "csp", "permissions"] {
                if let Some(v) = c.get(k) {
                    lines.push(format!("{k}: {}", compact(v)));
                }
            }
            *c = json!({"id": c["id"], "component": "Text", "text": lines.join("\n"), "variant": "caption"});
        }
        _ => {}
    }
    for (_, v) in c.as_object_mut().into_iter().flatten() {
        if let Value::String(s) = v {
            *s = clean(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comps(msgs: &[Value]) -> &Vec<Value> {
        msgs[1]["updateComponents"]["components"]
            .as_array()
            .unwrap()
    }

    fn kinds(msgs: &[Value]) -> Vec<String> {
        comps(msgs)
            .iter()
            .map(|c| c["component"].as_str().unwrap().to_string())
            .collect()
    }

    fn texts(msgs: &[Value]) -> String {
        comps(msgs)
            .iter()
            .filter_map(|c| c["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn plain_text_becomes_text() {
        let m = translate(
            &json!({"content": [{"type": "text", "text": "Hello **world**"}]}),
            "t",
            None,
        );
        assert_eq!(m[0]["createSurface"]["catalogId"], BASIC_CATALOG);
        assert_eq!(kinds(&m), ["Text", "Text", "Column"]);
        assert!(texts(&m).contains("Hello **world**"));
    }

    #[test]
    fn json_text_array_of_objects_becomes_list_of_cards() {
        let m = translate(&fixture("calendar_events.json"), "list_events", None);
        let k = kinds(&m);
        assert!(k.contains(&"List".to_string()));
        assert!(k.iter().filter(|c| *c == "Card").count() >= 2);
        let t = texts(&m);
        assert!(t.contains("Team standup"), "{t}");
        assert!(t.contains("location: Room 4"), "{t}");
    }

    #[test]
    fn structured_content_wins_and_duplicate_text_is_dropped() {
        let s = json!({"projects": [{"name": "alpha", "open": 3}], "summary": {"total": 1}, "daily_calls": [1, 5, 2, 8]});
        let r =
            json!({"content": [{"type": "text", "text": s.to_string()}], "structuredContent": s});
        let m = translate(&r, "stats", None);
        let t = texts(&m);
        assert_eq!(t.matches("alpha").count(), 1, "{t}");
        assert!(t.contains("4 points · min 1 · max 8 · last 8"), "{t}");
        assert!(t.contains("▁▅▂█"), "{t}");
    }

    #[test]
    fn object_becomes_key_value_card_with_nested_cards() {
        let m = translate(
            &json!({"name": "x", "owner": {"login": "o"}, "tags": ["a", "b"]}),
            "obj",
            None,
        );
        let t = texts(&m);
        assert!(t.contains("name: x"));
        assert!(t.contains("login: o"));
        assert!(t.contains("• a\n• b"));
        assert!(kinds(&m).iter().filter(|c| *c == "Card").count() >= 2);
    }

    #[test]
    fn images_only_as_raster_data_urls() {
        let r = json!({"content": [
            {"type": "image", "mimeType": "image/png", "data": "iVBORw0KGgo="},
            {"type": "image", "mimeType": "image/svg+xml", "data": "PHN2Zz4="}
        ]});
        let m = translate(&r, "img", None);
        let imgs: Vec<&Value> = comps(&m)
            .iter()
            .filter(|c| c["component"] == "Image")
            .collect();
        assert_eq!(imgs[0]["url"], "data:image/png;base64,iVBORw0KGgo=");
        assert_eq!(imgs[1]["url"], "");
    }

    #[test]
    fn app_link_adds_card_with_disabled_button() {
        let tool = json!({"name": "weather", "_meta": {"ui": {"resourceUri": "ui://weather/app.html", "visibility": ["model", "app"]}}});
        let app = AppLink::from_tool(&tool).unwrap();
        let m = translate(
            &json!({"content": [{"type": "text", "text": "Sunny"}]}),
            "weather",
            Some(&app),
        );
        let t = texts(&m);
        assert!(t.contains("uri: ui://weather/app.html"));
        assert!(t.contains("csp: (not declared)"));
        let button = comps(&m)
            .iter()
            .find(|c| c["component"] == "Button")
            .unwrap();
        assert_eq!(button["checks"][0]["condition"], false);
        assert!(
            AppLink::from_tool(&json!({"_meta": {"ui": {"resourceUri": "https://x"}}})).is_none()
        );
    }

    #[test]
    fn a2ui_payload_passes_through_sanitized() {
        let m = translate(&fixture("a2ui_passthrough.json"), "ignored", None);
        assert_eq!(m[0]["createSurface"]["surfaceId"], SURFACE);
        assert_eq!(m[0]["createSurface"]["catalogId"], BASIC_CATALOG);
        let c = comps(&m);
        let img = c.iter().find(|c| c["component"] == "Image").unwrap();
        assert_eq!(img["url"], "", "local paths must not reach the renderer");
        let app = c.iter().find(|c| c["id"] == "app").unwrap();
        assert_eq!(app["component"], "Text");
        assert!(!app.to_string().contains("script"));
        assert!(!texts(&m).contains("ignored"));
    }

    #[test]
    fn error_flag_and_control_chars() {
        let m = translate(
            &json!({"isError": true, "content": [{"type": "text", "text": "bad\u{1b}[31m thing"}]}),
            "t",
            None,
        );
        let t = texts(&m);
        assert!(t.contains("Error"));
        assert!(!t.contains('\u{1b}'));
    }

    #[test]
    fn bare_content_array_and_limits() {
        let big: Vec<Value> = (0..500).map(|i| json!({"id": i})).collect();
        let m = translate(&Value::Array(big), "big", None);
        assert!(texts(&m).contains("… 300 more"));
        let deep = (0..20).fold(json!(1), |acc, _| json!({"k": acc}));
        let m = translate(&deep, "deep", None);
        assert!(comps(&m).len() < 40);
    }
}
