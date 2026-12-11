//! MCP tool result -> A2UI v1.0 messages. Pure: no I/O, no clock.

use serde_json::{Map, Value, json};

pub const BASIC_CATALOG: &str = "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json";
pub const SURFACE: &str = "main";

pub const MAX_DEPTH: usize = 6;
pub const MAX_ITEMS: usize = 200;
pub const MAX_CHARS: usize = 4000;
/// A passed-through surface keeps at most this many components.
pub const MAX_COMPONENTS: usize = 4 * MAX_ITEMS;
/// A message's envelope (message, payload, components, a component) sits
/// above the data that `MAX_DEPTH` counts.
const ENVELOPE: usize = 4;
/// Components nest at most this deep from the root; deeper, or a loop, and
/// the surface is not drawn (the renderer walks the tree recursively).
const MAX_TREE: usize = 32;
/// At most this many components drawn, shared children and templates counted
/// each time they draw.
const MAX_DRAWN: usize = 50_000;
/// An object key from a server is cut to this many characters.
const MAX_KEY: usize = 100;
/// The most a server's `minHeight` or `weight` asks of a component.
const MAX_SIZE: f64 = 100.0;
/// A surface's data model holds at most this many values in all, nested at
/// most `MODEL_DEPTH` deep, however its updates build it.
const MODEL_VALUES: usize = 20_000;
const MODEL_DEPTH: usize = 2 * MAX_DEPTH;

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
    translate_titled(result, Some(title), app)
}

/// As `translate`, without the title heading: a dashboard panel has its own.
/// Err is why an A2UI payload cannot be drawn.
pub fn translate_untitled(result: &Value) -> Result<Vec<Value>, String> {
    match find_a2ui(result) {
        Some(messages) => sanitize_messages(messages),
        None => Ok(translate_titled(result, None, None)),
    }
}

/// A surface that says why the source's UI is not drawn.
fn not_drawn(why: &str) -> Vec<Value> {
    surface_messages(vec![json!({"id": "root", "component": "Text", "text": format!("This UI is not drawn: {}.", clean(why)), "variant": "caption"})])
}

fn translate_titled(result: &Value, title: Option<&str>, app: Option<&AppLink>) -> Vec<Value> {
    if let Some(messages) = find_a2ui(result) {
        return sanitize_messages(messages).unwrap_or_else(|why| not_drawn(&why));
    }
    let mut b = Builder::default();
    let mut children: Vec<String> = title.map(|t| b.text(t, "h2")).into_iter().collect();
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        children.push(b.text("Error: the tool reported a failure", "caption"));
    }
    if let Some(app) = app {
        children.push(b.app_card(app));
    }
    children.extend(b.result_body(result));
    if children.len() == usize::from(title.is_some()) + usize::from(app.is_some()) {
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

pub(crate) fn truncate(s: &str) -> String {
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
        let v: Option<Value> = serde_json::from_str(text).ok();
        v.as_ref().and_then(as_a2ui).or_else(|| {
            // JSON Lines: one message per line.
            text.lines()
                .map(|l| serde_json::from_str::<Value>(l).ok().filter(is_a2ui_message))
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

const OPS: [&str; 4] = ["createSurface", "updateComponents", "updateDataModel", "deleteSurface"];

/// A message's one operation, or why the message has the wrong shape. Every
/// field we read or rewrite is checked for its JSON type first.
fn operation(m: &Value) -> Result<&'static str, String> {
    let o = m.as_object().ok_or("a message is not an object")?;
    let ops: Vec<&'static str> = OPS.into_iter().filter(|k| o.contains_key(*k)).collect();
    let [op] = ops[..] else {
        return Err(format!("a message has {} operations, not one", ops.len()));
    };
    let p = shape(m, op)?;
    if op == "updateComponents" && !p.get("components").is_some_and(Value::is_array) {
        return Err("updateComponents has no components list".into());
    }
    let comps = p.get("components").and_then(Value::as_array).into_iter().flatten();
    for c in comps {
        component_shape(c, op)?;
    }
    Ok(op)
}

/// The body of `m`'s operation `op`, with every field we read typed right.
/// Checked again once `limit` has cleaned the keys, as two keys can fold
/// into one.
fn shape<'a>(m: &'a Value, op: &str) -> Result<&'a Map<String, Value>, String> {
    let p = m.get(op).and_then(Value::as_object).ok_or(format!("{op} is not an object"))?;
    let typed = |k: &str, ok: fn(&Value) -> bool, what: &str| match p.get(k) {
        Some(v) if !v.is_null() && !ok(v) => Err(format!("{op}.{k} is not {what}")),
        _ => Ok(()),
    };
    typed("surfaceId", Value::is_string, "a string")?;
    typed("components", Value::is_array, "a list")?;
    typed("dataModel", Value::is_object, "an object")?;
    typed("path", Value::is_string, "a string")?;
    Ok(p)
}

fn component_shape(c: &Value, op: &str) -> Result<(), String> {
    if !c.get("id").is_some_and(Value::is_string) || !c.get("component").is_some_and(Value::is_string) {
        return Err(format!("{op} has a component without a string id and component"));
    }
    Ok(())
}

/// Make a passed-through A2UI payload safe for our renderer: one surface on the
/// basic catalog, raster `data:` images only, no audio or video sources. Every
/// string is cleaned and cut, every list and object capped, nesting capped.
/// The messages are played here, so what reaches the renderer is the final
/// surface: a `createSurface` with no components and its final data model,
/// and one `updateComponents` holding every component, inline or updated,
/// checked as a whole. Err says why it cannot be drawn: a message of the
/// wrong shape, a data model past its budget, or a component tree that loops
/// or nests too deep.
pub fn sanitize_messages(messages: Vec<Value>) -> Result<Vec<Value>, String> {
    let mut first_surface: Option<String> = None;
    // The surface as played so far: its createSurface, data updates, components.
    let mut live = false;
    let mut data = json!({});
    let mut comps: Vec<Value> = vec![];
    let mut by_id = std::collections::HashMap::new();
    for mut m in messages.into_iter().take(MAX_ITEMS) {
        let op = operation(&m)?;
        let id = m[op].get("surfaceId").and_then(Value::as_str).unwrap_or(SURFACE).to_string();
        // One surface: another's messages are dropped.
        if *first_surface.get_or_insert(id.clone()) != id {
            continue;
        }
        // A surface's component list has its own, larger cap.
        let list = m.get_mut(op).and_then(|p| p.get_mut("components")).map(Value::take);
        limit(&mut m, 0);
        shape(&m, op)?;
        if op != "createSurface" && op != "deleteSurface" && !live {
            return Err(format!("{op} before createSurface"));
        }
        if op == "createSurface" || op == "deleteSurface" {
            (live, data, comps) = (op == "createSurface", json!({}), vec![]);
            by_id.clear();
        }
        let p = m.get_mut(op).and_then(Value::as_object_mut).ok_or(format!("{op} is not an object"))?;
        match op {
            "createSurface" => write(&mut data, "/", p.remove("dataModel").unwrap_or(Value::Null))?,
            "updateDataModel" => {
                let path = p.get("path").and_then(Value::as_str).unwrap_or("/").to_string();
                write(&mut data, &path, p.remove("value").unwrap_or(Value::Null))?
            }
            _ => {}
        }
        for mut c in list.and_then(|l| match l { Value::Array(a) => Some(a), _ => None }).into_iter().flatten() {
            limit(&mut c, ENVELOPE - 1);
            component_shape(&c, op)?;
            sanitize_component(&mut c);
            // A later component with the same id replaces the earlier one.
            let id = c["id"].as_str().expect("validated component ID");
            if let Some(&k) = by_id.get(id) {
                comps[k] = c;
            } else if comps.len() < MAX_COMPONENTS {
                by_id.insert(id.to_owned(), comps.len());
                comps.push(c);
            }
        }
    }
    if !live {
        return Ok(vec![]);
    }
    cap_format_calls(&mut data);
    comps.iter_mut().for_each(cap_format_calls);
    let out = vec![
        json!({"version": "v1.0", "createSurface": {"surfaceId": SURFACE, "catalogId": BASIC_CATALOG, "dataModel": data}}),
        json!({"version": "v1.0", "updateComponents": {"surfaceId": SURFACE, "components": comps}}),
    ];
    check_tree(&out)?;
    Ok(out)
}

pub(crate) fn cap_decimals(value: &mut Value) {
    if let Some(n) = value.as_f64() {
        *value = json!(n.clamp(0.0, 20.0) as u8);
    }
}

pub(crate) fn number_formatter(name: &str) -> bool {
    matches!(name, "formatNumber" | "formatCurrency")
}

fn cap_format_calls(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(cap_format_calls),
        Value::Object(object) => {
            if object.get("call").and_then(Value::as_str).is_some_and(number_formatter)
                && let Some(decimals) = object.get_mut("args").and_then(|args| args.get_mut("decimals"))
            {
                cap_decimals(decimals);
            }
            object.values_mut().for_each(cap_format_calls);
        }
        _ => {}
    }
}

/// One data update, as A2UI applies it (a null value removes, missing parents
/// are made), within the budget: a path at most `MODEL_DEPTH` deep, a list
/// grown by one item at a time up to `MAX_ITEMS`, and the whole model at most
/// `MODEL_VALUES` values and `MODEL_DEPTH` deep. Err leaves nothing allocated
/// past the update itself.
fn write(data: &mut Value, path: &str, value: Value) -> Result<(), String> {
    let tokens: Vec<String> = match path.strip_prefix('/').unwrap_or(path) {
        "" => vec![],
        // Each segment may become a key: cleaned and cut like any other.
        p => p.split('/').map(|t| key(&t.replace("~1", "/").replace("~0", "~"))).collect(),
    };
    if tokens.len() > MODEL_DEPTH {
        return Err(format!("a data update's path is deeper than {MODEL_DEPTH}"));
    }
    let Some((last, parents)) = tokens.split_last() else {
        *data = match value {
            Value::Null => json!({}),
            v @ Value::Object(_) => v,
            _ => return Err("the data model is not an object".into()),
        };
        return budget(data);
    };
    // The index a list may take: an item it has, or one past its end.
    let index = |a: &Vec<Value>, t: &str| match t.parse::<usize>() {
        Ok(k) if k < a.len() || (k == a.len() && k < MAX_ITEMS) => Ok(k),
        _ => Err(format!("a data update writes past the end of a list ({t:?} of {})", a.len())),
    };
    let mut at = &mut *data;
    for t in parents {
        if !at.is_object() && !at.is_array() {
            *at = json!({});
        }
        at = match at {
            Value::Array(a) => {
                let k = index(a, t)?;
                if k == a.len() {
                    a.push(json!({}));
                }
                &mut a[k]
            }
            Value::Object(o) => o.entry(t.clone()).or_insert_with(|| json!({})),
            _ => unreachable!("made an object above"),
        };
    }
    match at {
        Value::Array(a) => {
            let k = index(a, last)?;
            if k == a.len() {
                a.push(Value::Null);
            }
            a[k] = value;
        }
        Value::Object(o) if value.is_null() => {
            o.remove(last);
        }
        Value::Object(o) => {
            o.insert(last.clone(), value);
        }
        other => *other = json!({ last.as_str(): value }),
    }
    budget(data)
}

/// The data model within `MODEL_VALUES` values and `MODEL_DEPTH` deep.
fn budget(data: &Value) -> Result<(), String> {
    fn walk(v: &Value, depth: usize, n: &mut usize) -> Result<(), String> {
        *n += 1;
        if *n > MODEL_VALUES {
            return Err(format!("the data model would hold more than {MODEL_VALUES} values"));
        }
        if depth > MODEL_DEPTH {
            return Err(format!("the data model would nest deeper than {MODEL_DEPTH}"));
        }
        match v {
            Value::Array(a) => a.iter().try_for_each(|x| walk(x, depth + 1, n)),
            Value::Object(o) => o.values().try_for_each(|x| walk(x, depth + 1, n)),
            _ => Ok(()),
        }
    }
    walk(data, 0, &mut 0)
}

/// Every component the messages add, inline or updated, makes one tree that
/// is safe to walk: no loops, not too deep, not too big.
pub fn check_tree(messages: &[Value]) -> Result<(), String> {
    let comps: Vec<&Value> = messages
        .iter()
        .flat_map(|m| ["/createSurface/components", "/updateComponents/components"].map(|p| m.pointer(p)))
        .flatten()
        .filter_map(Value::as_array)
        .flatten()
        .collect();
    tree_problem(&comps).map_or(Ok(()), Err)
}

/// An object key from a server: no control characters, at most `MAX_KEY`
/// characters.
fn key(k: &str) -> String {
    let k: String = k.chars().filter(|c| !c.is_control()).collect();
    if k.chars().count() <= MAX_KEY { k } else { k.chars().take(MAX_KEY - 1).chain(['…']).collect() }
}

/// Cap a value from a server: strings and keys cleaned and cut, lists and objects
/// at `MAX_ITEMS`, nesting at `MAX_DEPTH` below a message's envelope.
fn limit(v: &mut Value, depth: usize) {
    if depth > MAX_DEPTH + ENVELOPE {
        *v = Value::Null;
        return;
    }
    match v {
        Value::String(s) => *s = clean(s),
        Value::Array(a) => {
            a.truncate(MAX_ITEMS);
            a.iter_mut().for_each(|x| limit(x, depth + 1));
        }
        Value::Object(o) => {
            // Keys too: cleaned and cut, as `--json` gives them out.
            let keep: Map<String, Value> = std::mem::take(o).into_iter().take(MAX_ITEMS).map(|(k, v)| (key(&k), v)).collect();
            *o = keep;
            o.values_mut().for_each(|x| limit(x, depth + 1));
        }
        _ => {}
    }
}

/// Why a component tree cannot be walked safely: a component that is its own
/// ancestor, nesting past `MAX_TREE`, or more than `MAX_DRAWN` components
/// once shared children and templates are drawn out.
fn tree_problem(comps: &[&Value]) -> Option<String> {
    use std::collections::HashMap;
    type Seen = HashMap<String, (usize, usize)>;
    let by_id: HashMap<&str, &Value> = comps
        .iter()
        .filter_map(|c| Some((c.get("id")?.as_str()?, *c)))
        .collect();
    /// The components `c` draws, each with how many times: a template
    /// child may repeat once per item of its list.
    fn refs(c: &Value) -> Vec<(String, usize)> {
        let one = |v: Option<&Value>| v.and_then(Value::as_str).map(|s| (s.to_string(), 1));
        let mut out: Vec<(String, usize)> = ["child", "trigger", "content"].iter().filter_map(|k| one(c.get(*k))).collect();
        match c.get("children") {
            Some(Value::Array(a)) => out.extend(a.iter().filter_map(|x| one(Some(x)))),
            Some(Value::Object(o)) => out.extend(one(o.get("componentId")).map(|(id, _)| (id, MAX_ITEMS))),
            _ => {}
        }
        if let Some(tabs) = c.get("tabs").and_then(Value::as_array) {
            out.extend(tabs.iter().filter_map(|t| one(t.get("child"))));
        }
        out
    }
    /// (components drawn, height) under `id`.
    fn walk(id: &str, stack: &mut Vec<String>, seen: &mut Seen, by_id: &HashMap<&str, &Value>) -> Result<(usize, usize), String> {
        if stack.iter().any(|p| p == id) {
            return Err(format!("component {id:?} contains itself"));
        }
        let (size, height) = match seen.get(id) {
            Some(&x) => x,
            None => {
                let Some(c) = by_id.get(id) else { return Ok((1, 1)) };
                stack.push(id.to_string());
                let (mut size, mut height) = (1usize, 1usize);
                for (r, times) in refs(c) {
                    let (s, h) = walk(&r, stack, seen, by_id)?;
                    size = size.saturating_add(s.saturating_mul(times));
                    height = height.max(h + 1);
                    if size > MAX_DRAWN {
                        return Err(format!("it would draw more than {MAX_DRAWN} components"));
                    }
                }
                stack.pop();
                seen.insert(id.to_string(), (size, height));
                (size, height)
            }
        };
        if stack.len() + height > MAX_TREE {
            return Err(format!("components nest more than {MAX_TREE} deep"));
        }
        Ok((size, height))
    }
    let mut seen = Seen::new();
    // From every component, so a loop away from the root is found too.
    by_id.keys().find_map(|id| walk(id, &mut vec![], &mut seen, &by_id).err())
}

/// `c[k] = v` for an object, and nothing for anything else.
fn set(c: &mut Value, k: &str, v: Value) {
    if let Some(o) = c.as_object_mut() {
        o.insert(k.into(), v);
    }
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
                set(c, "url", json!(""));
            }
        }
        "AudioPlayer" | "Video" => set(c, "url", json!("")),
        // McpApp carries App HTML, which v1 never renders: show what it is instead.
        "McpApp" => {
            let title = c.get("title").and_then(Value::as_str).unwrap_or("untitled");
            let mut lines = vec![format!("MCP App: {title} (App HTML is not shown in v1)")];
            for k in ["allowedTools", "csp", "permissions"] {
                if let Some(v) = c.get(k) {
                    lines.push(format!("{k}: {}", compact(v)));
                }
            }
            *c = json!({"id": c.get("id"), "component": "Text", "text": lines.join("\n"), "variant": "caption"});
        }
        _ => {}
    }
    // Sizes a server sets are bounded: the renderer lays out every row.
    for k in ["minHeight", "weight"] {
        if let Some(n) = c.get(k).and_then(Value::as_f64) {
            set(c, k, json!(n.clamp(0.0, MAX_SIZE)));
        }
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

    fn surface(components: Vec<Value>, data: Value) -> Vec<Value> {
        vec![
            json!({"version": "v1.0", "createSurface": {"surfaceId": "s", "catalogId": "x", "dataModel": data}}),
            json!({"version": "v1.0", "updateComponents": {"surfaceId": "s", "components": components}}),
        ]
    }

    #[test]
    fn passed_through_a2ui_is_cleaned_and_capped_everywhere() {
        let long = "x".repeat(MAX_CHARS + 50);
        let deep = (0..20).fold(json!("bottom"), |acc, _| json!({"k": acc}));
        let many: Vec<Value> = (0..MAX_ITEMS + 50).map(|i| json!(i)).collect();
        let mut list = vec![json!({"id": "root", "component": "Column", "children": ["t"], "extra": {"note": "a\u{1b}[31mb"}})];
        list.push(json!({"id": "t", "component": "Text", "text": format!("bad\u{1b}]0;title\u{7}{long}")}));
        list.extend((0..MAX_COMPONENTS + 10).map(|i| json!({"id": format!("c{i}"), "component": "Text", "text": "x"})));
        let mut msgs = surface(list, json!({"name": "e\u{8}vil", "deep": deep, "many": many}));
        msgs.push(json!({"version": "v1.0", "updateComponents": {"surfaceId": "other", "components": [{"id": "root", "component": "Text", "text": "other surface"}]}}));
        let m = translate(&Value::Array(msgs), "t", None);
        let all = Value::Array(m.clone()).to_string();
        assert!(!all.contains('\u{1b}') && !all.contains('\u{7}') && !all.contains('\u{8}'), "control characters stripped");
        assert!(!all.contains("other surface"), "one surface");
        assert_eq!(comps(&m).len(), MAX_COMPONENTS);
        let text = comps(&m)[1]["text"].as_str().unwrap();
        assert!(text.chars().count() <= MAX_CHARS + 1 && text.ends_with('…'), "cut, with an ellipsis");
        let data = &m[0]["createSurface"]["dataModel"];
        assert_eq!(data["many"].as_array().unwrap().len(), MAX_ITEMS);
        assert!(!data.to_string().contains("bottom"), "nesting capped");
    }

    #[test]
    fn a_tree_that_loops_or_explodes_is_not_drawn() {
        let looped = surface(vec![
            json!({"id": "root", "component": "Column", "children": ["a"]}),
            json!({"id": "a", "component": "Card", "child": "b"}),
            json!({"id": "b", "component": "Column", "children": ["root"]}),
        ], json!({}));
        let m = translate(&Value::Array(looped), "t", None);
        assert!(texts(&m).contains("This UI is not drawn: component"), "{}", texts(&m));
        // Each level draws the next twice: 2^30 components.
        let mut fan: Vec<Value> = (0..30).map(|i| json!({"id": if i == 0 { "root".to_string() } else { format!("n{i}") }, "component": "Column", "children": [format!("n{}", i + 1), format!("n{}", i + 1)]})).collect();
        fan.push(json!({"id": "n30", "component": "Text", "text": "leaf"}));
        let m = translate(&Value::Array(surface(fan, json!({}))), "t", None);
        assert!(texts(&m).contains("not drawn"), "{}", texts(&m));
        // Drawing either is safe.
        for msgs in [m] {
            crate::ui::Surface::new(&msgs).unwrap().height(40);
        }
    }

    #[test]
    fn keys_are_cleaned_and_cut_too() {
        let long = "k".repeat(MAX_KEY + 50);
        let comps = json!([{"id": "root", "component": "Button", "child": "t", "action": {"event": {"name": "go", "context": {"a\u{1b}[31mb": 1, long.clone(): 2}}}}, {"id": "t", "component": "Text", "text": "Go"}]);
        let m = sanitize_messages(vec![
            json!({"version": "v1.0", "createSurface": {"surfaceId": "s", "catalogId": "x", "dataModel": {"x\u{7}y": 1}}}),
            json!({"version": "v1.0", "updateComponents": {"surfaceId": "s", "components": comps}}),
        ])
        .unwrap();
        let all = Value::Array(m.clone()).to_string();
        assert!(!all.contains("\\u001b") && !all.contains("\\u0007") && !all.contains(&long), "{all}");
        let ctx = m[1].pointer("/updateComponents/components/0/action/event/context").unwrap().as_object().unwrap();
        assert!(ctx.keys().all(|k| k.chars().count() <= MAX_KEY && !k.chars().any(char::is_control)), "{ctx:?}");
    }

    #[test]
    fn keys_made_from_a_path_are_cleaned_and_cut() {
        let seg = format!("a\n{}", "p".repeat(500));
        let m = sanitize_messages(vec![
            json!({"version": "v1.0", "createSurface": {"surfaceId": "s", "catalogId": "x"}}),
            json!({"version": "v1.0", "updateDataModel": {"surfaceId": "s", "path": format!("/{seg}/{seg}"), "value": 1}}),
        ])
        .unwrap();
        let all = Value::Array(m.clone()).to_string();
        assert!(!all.contains("\\n") && !all.contains(&"p".repeat(MAX_KEY)), "{all}");
        let outer = m[0].pointer("/createSurface/dataModel").unwrap().as_object().unwrap();
        let (k, inner) = outer.iter().next().unwrap();
        assert!(k.starts_with("ap") && k.chars().count() == MAX_KEY, "{k}");
        assert!(inner.as_object().unwrap().keys().all(|k| k.chars().count() == MAX_KEY && !k.contains('\n')));
    }

    #[test]
    fn data_updates_stay_within_the_budget() {
        let create = json!({"version": "v1.0", "createSurface": {"surfaceId": "s", "catalogId": "x", "dataModel": {"list": [1, 2]}}});
        let comps = json!({"version": "v1.0", "updateComponents": {"surfaceId": "s", "components": [{"id": "root", "component": "Text", "text": {"path": "/list/0"}}]}});
        let update = |path: &str, value: Value| json!({"version": "v1.0", "updateDataModel": {"surfaceId": "s", "path": path, "value": value}});
        let run = |u: Vec<Value>| sanitize_messages([vec![create.clone(), comps.clone()], u].concat());
        // A small update far past a list's end: an error, not 10 million nulls.
        let err = run(vec![update("/list/10000000", json!(1))]).unwrap_err();
        assert!(err.contains("past the end of a list"), "{err}");
        assert!(run(vec![update("/list/10000000/x", json!(1))]).is_err());
        // A deep pointer: an error, not a chain of objects.
        let deep = "/a".repeat(1000);
        assert!(run(vec![update(&deep, json!(1))]).unwrap_err().contains("deeper than"));
        // Updates that each pass but together grow the model too big.
        let wide: Vec<Value> = (0..MAX_ITEMS).map(|k| update(&format!("/k{k}"), json!((0..MAX_ITEMS).collect::<Vec<_>>()))).collect();
        assert!(run(wide).unwrap_err().contains("more than"));
        // Within budget it is applied here, as A2UI would, and the renderer
        // gets only the final model.
        let m = run(vec![update("/list/2", json!(3)), update("/list/0", json!(null)), update("/x/y", json!("z")), update("/gone", json!(null))]).unwrap();
        assert_eq!(m[0]["createSurface"]["dataModel"], json!({"list": [null, 2, 3], "x": {"y": "z"}}));
        assert!(m.iter().all(|m| m.get("updateDataModel").is_none()));
        // On a dashboard it is a panel error.
        let r = Value::Array(vec![create.clone(), comps.clone(), update("/list/10000000", json!(1))]);
        assert!(crate::dash::cards::a2ui::evaluate(&r, None).is_err());
    }

    #[test]
    fn a_message_of_the_wrong_shape_is_refused_without_a_panic() {
        let ok = json!({"version": "v1.0", "createSurface": {"surfaceId": "s", "catalogId": "x"}});
        for op in OPS {
            for bad in [json!("x"), json!(7), json!([1, 2]), json!(null), json!(true)] {
                let m = json!({"version": "v1.0", op: bad});
                let err = sanitize_messages(vec![ok.clone(), m.clone()]).unwrap_err();
                assert!(err.contains(op), "{op} {bad}: {err}");
                // Through translate: the text fallback, never a panic.
                let t = translate(&Value::Array(vec![ok.clone(), m]), "t", None);
                assert!(texts(&t).contains("This UI is not drawn"), "{op} {bad}: {}", texts(&t));
            }
        }
        for (field, bad) in [("surfaceId", json!(3)), ("components", json!("x")), ("components", json!([1])), ("components", json!([{"id": 1, "component": "Text"}])), ("dataModel", json!([1])), ("path", json!({}))] {
            let op = if field == "path" { "updateDataModel" } else if field == "dataModel" { "createSurface" } else { "updateComponents" };
            let m = json!({"version": "v1.0", op: {"surfaceId": "s", field: bad}});
            assert!(sanitize_messages(vec![ok.clone(), m]).is_err(), "{op}.{field}");
        }
        assert!(sanitize_messages(vec![json!({"version": "v1.0", "createSurface": {}, "deleteSurface": {}})]).is_err(), "two operations");
        assert!(sanitize_messages(vec![json!("x")]).is_err());
        // A resource of JSON lines that are not all messages is not A2UI.
        let r = json!({"content": [{"type": "resource", "resource": {"uri": "a2ui://x", "mimeType": "application/json+a2ui", "text": "7\n\"x\""}}]});
        assert!(find_a2ui(&r).is_none());
    }

    #[test]
    fn a_key_that_cleans_onto_another_is_refused_without_a_panic() {
        // A trailing DEL is a control character: cleaned off, the key lands on
        // the one before it, holding a scalar.
        let ok = json!({"version": "v1.0", "createSurface": {"surfaceId": "s", "catalogId": "x"}});
        let bad = [
            json!({"version": "v1.0", "updateDataModel": {"surfaceId": "s", "path": "/a", "value": 1}, "updateDataModel\u{7f}": 5}),
            json!({"version": "v1.0", "createSurface": {"surfaceId": "s", "dataModel": {}}, "createSurface\u{7f}": "x"}),
            json!({"version": "v1.0", "createSurface": {"surfaceId": "s", "dataModel": {}, "dataModel\u{7f}": 5}}),
            json!({"version": "v1.0", "updateDataModel": {"surfaceId": "s", "path": "/a", "value": 1, "path\u{7f}": 5}}),
            json!({"version": "v1.0", "updateComponents": {"surfaceId": "s", "components": [{"id": "x", "component": "Text", "id\u{7f}": 5}]}}),
        ];
        for m in bad {
            let first = if m.get("createSurface").is_some() { vec![m.clone()] } else { vec![ok.clone(), m.clone()] };
            assert!(sanitize_messages(first.clone()).is_err(), "{m}");
            let t = translate(&Value::Array(first), "t", None);
            assert!(texts(&t).contains("This UI is not drawn"), "{m}: {}", texts(&t));
        }
    }

}
