//! A2UI: a panel that draws the UI its source describes. Data that is A2UI
//! messages is drawn as it is; any other data goes through `translate`, the
//! tool result mapping, so any MCP tool result can be a panel. What a server
//! sends is untrusted: `translate::sanitize_messages` cleans and caps it, and
//! a button here only names an action; the board's own `[[action]]` with
//! `on = "<name>"` decides what, if anything, runs.

use serde_json::{Map, Value, json};

use crate::dash::mapping::{Expr, data_root};
use crate::translate::clean;

/// Buttons a panel reads; more are drawn but not pressable.
pub const MAX_BUTTONS: usize = 32;

/// The note over an MCP App's text fallback.
pub const APP_NOTE: &str = "MCP App: its HTML is not drawn here; this is its text.";

#[derive(Debug, Clone, PartialEq)]
pub struct Button {
    /// The component's id: who the button is across a refresh.
    pub id: String,
    /// The A2UI action name an `[[action]]`'s `on` matches.
    pub name: String,
    pub label: String,
    /// What an action's `{fields}` read: `name`, `label`, `button` and the
    /// action's own context, resolved.
    pub row: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ui {
    /// Sanitized A2UI messages for one surface.
    pub messages: Vec<Value>,
    pub buttons: Vec<Button>,
    /// The first heading, else the first text, on one line.
    pub heading: Option<String>,
    /// Components on the surface.
    pub components: usize,
    /// The source is an MCP App: its text fallback is shown, with a note.
    pub app: bool,
}

/// Read a source's result: the data at `path` (else the whole result) as
/// A2UI messages, or translated into them.
pub fn evaluate(result: &Value, path: Option<&Expr>) -> Result<Ui, String> {
    let data = match path {
        Some(e) => match e.at(&data_root(result), 0) {
            Value::Null => return Err(format!("{} matched nothing", e.src)),
            v => v,
        },
        None => result.clone(),
    };
    let app = is_app(result) || is_app(&data);
    let mut messages = crate::translate::translate_untitled(&data)?;
    panel_safe(&mut messages, app);
    let surface = crate::ui::Surface::new(&messages).map_err(|e| format!("{e:#}"))?;
    let (buttons, heading, components) = surface
        .with_model(|comps, data| {
            let mut walk = Walk { comps, data, buttons: vec![], heading: None, text: None, seen: Default::default() };
            walk.node("root", 0);
            (walk.buttons, walk.heading.or(walk.text), comps.len())
        })
        .ok_or("no surface to draw")?;
    Ok(Ui { messages, buttons, heading, components, app })
}

/// A tool result for an MCP App: `_meta.ui.resourceUri`, or a `ui://` resource.
fn is_app(v: &Value) -> bool {
    let ui = |s: Option<&Value>| s.and_then(Value::as_str).is_some_and(|u| u.starts_with("ui://"));
    ui(v.pointer("/_meta/ui/resourceUri"))
        || v.get("content").and_then(Value::as_array).is_some_and(|c| {
            c.iter().any(|b| ui(b.get("uri")) || ui(b.pointer("/resource/uri")))
        })
}

/// What a panel draws that the full screen may not: an image as its words
/// (no terminal image protocol inside a box, no file or URL read), and an
/// App's note on top.
fn panel_safe(messages: &mut [Value], app: bool) {
    for m in messages.iter_mut() {
        let Some(comps) = m.pointer_mut("/updateComponents/components").and_then(Value::as_array_mut) else { continue };
        for c in comps.iter_mut() {
            if c.get("component").and_then(Value::as_str) == Some("Image") {
                let what = c.get("description").and_then(Value::as_str).map(clean).filter(|s| !s.trim().is_empty());
                *c = json!({"id": c["id"], "component": "Text", "text": format!("[image{}]", what.map(|w| format!(": {w}")).unwrap_or_default()), "variant": "caption"});
            }
        }
        if app && let Some(root) = comps.iter_mut().find(|c| c.get("id").and_then(Value::as_str) == Some("root")) {
            root["id"] = json!("faceplate-body");
            comps.push(json!({"id": "faceplate-note", "component": "Text", "text": APP_NOTE, "variant": "caption"}));
            comps.push(json!({"id": "root", "component": "Column", "children": ["faceplate-note", "faceplate-body"]}));
        }
    }
}

/// The tree from the root in drawing order: its buttons and its first
/// heading and text. A template's items are not walked: a button repeated
/// per item cannot be told apart, so it is drawn but not pressable.
struct Walk<'a> {
    comps: &'a a2ui_base::model::components_model::SurfaceComponentsModel,
    data: &'a a2ui_base::model::data_model::DataModel,
    buttons: Vec<Button>,
    heading: Option<String>,
    text: Option<String>,
    seen: std::collections::HashSet<String>,
}

impl Walk<'_> {
    fn node(&mut self, id: &str, depth: usize) {
        // Sanitize already refused loops; this keeps the walk finite anyway.
        if depth > 64 || !self.seen.insert(id.to_string()) {
            return;
        }
        let Some(c) = self.comps.get(id) else { return };
        let p = &c.properties;
        match c.component_type.as_str() {
            "Text" => {
                if let Some(t) = self.string(p.get("text")).and_then(|t| first_line(&t)) {
                    let heading = p.get("variant").and_then(Value::as_str).is_some_and(|v| v.starts_with('h'));
                    if heading && self.heading.is_none() {
                        self.heading = Some(t.clone());
                    }
                    self.text.get_or_insert(t);
                }
            }
            "Button" if self.buttons.len() < MAX_BUTTONS => {
                if let Some(event) = p.get("action").and_then(|a| a.get("event")).and_then(Value::as_object)
                    && let Some(name) = event.get("name").and_then(Value::as_str).map(clean).filter(|n| !n.trim().is_empty())
                {
                    let label = p.get("child").and_then(Value::as_str).and_then(|k| self.label(k, 0)).unwrap_or_else(|| name.clone());
                    let mut row = Map::new();
                    if let Some(ctx) = event.get("context").and_then(Value::as_object) {
                        for (k, v) in ctx {
                            row.insert(k.clone(), self.value(v));
                        }
                    }
                    row.insert("name".into(), json!(name));
                    row.insert("label".into(), json!(label));
                    row.insert("button".into(), json!(id));
                    self.buttons.push(Button { id: id.to_string(), name, label, row: Value::Object(row) });
                }
            }
            _ => {}
        }
        let mut kids: Vec<String> = ["child", "trigger"].iter().filter_map(|k| p.get(*k)?.as_str().map(str::to_string)).collect();
        if let Some(Value::Array(a)) = p.get("children") {
            kids.extend(a.iter().filter_map(|x| x.as_str().map(str::to_string)));
        }
        if let Some(tabs) = p.get("tabs").and_then(Value::as_array) {
            kids.extend(tabs.iter().filter_map(|t| t.get("child")?.as_str().map(str::to_string)));
        }
        for k in kids {
            self.node(&k, depth + 1);
        }
    }

    /// A button's words: the first text under it.
    fn label(&self, id: &str, depth: usize) -> Option<String> {
        let c = self.comps.get(id).filter(|_| depth < 8)?;
        if c.component_type == "Text" {
            return self.string(c.properties.get("text")).and_then(|t| first_line(&t));
        }
        let p = &c.properties;
        let kids = p.get("child").into_iter().chain(p.get("children").and_then(Value::as_array).into_iter().flatten());
        kids.filter_map(Value::as_str).find_map(|k| self.label(k, depth + 1))
    }

    /// A dynamic value: a literal, or what an absolute path holds now.
    fn value(&self, v: &Value) -> Value {
        match v {
            Value::Object(o) => match o.get("path").and_then(Value::as_str) {
                Some(path) if path.starts_with('/') => self.data.get(path).cloned().unwrap_or(Value::Null),
                _ => Value::Null,
            },
            other => other.clone(),
        }
    }

    fn string(&self, v: Option<&Value>) -> Option<String> {
        match self.value(v?) {
            Value::String(s) => Some(s),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }
}

/// The first non-empty line, cleaned and cut to 120 characters.
fn first_line(s: &str) -> Option<String> {
    let line = clean(s).lines().map(str::trim).find(|l| !l.is_empty())?.to_string();
    Some(if line.chars().count() > 120 { line.chars().take(119).chain(['…']).collect() } else { line })
}

impl Ui {
    /// What the panel says folded and in `--json`: the first heading or
    /// text, else how many components it holds.
    pub fn summary(&self) -> String {
        self.heading.clone().unwrap_or_else(|| match self.components {
            1 => "1 item".into(),
            n => format!("{n} items"),
        })
    }

    pub fn caption(&self, k: usize) -> Option<String> {
        let b = self.buttons.get(k)?;
        Some(if b.label == b.name { format!("button {}", b.label) } else { format!("button {} · {}", b.label, b.name) })
    }

    pub fn json(&self) -> Value {
        json!({
            "summary": self.summary(),
            "app": self.app,
            "components": self.components,
            "buttons": self.buttons.iter().map(|b| json!({"name": b.name, "label": b.label, "row": b.row})).collect::<Vec<_>>(),
            "messages": self.messages,
        })
    }
}
