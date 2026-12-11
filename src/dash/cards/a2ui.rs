//! A2UI: a panel that draws the UI its source describes. Data that is A2UI
//! messages is drawn as it is; any other data goes through `translate`, the
//! tool result mapping, so any MCP tool result can be a panel. What a server
//! sends is untrusted: `translate::sanitize_messages` cleans and caps it, and
//! a button here only names an action; the board's own `[[action]]` with
//! `on = "<name>"` decides what, if anything, runs.

use serde_json::{Value, json};

use crate::dash::mapping::{Expr, data_root};
use crate::translate::clean;

/// Buttons a panel reads; more are drawn but not pressable.
pub const MAX_BUTTONS: usize = 32;

/// What one button's resolved context may hold, and all buttons' together,
/// in serialized bytes: a context path may name the whole data model.
pub const BUTTON_BYTES: usize = 4 * 1024;
pub const ALL_BUTTON_BYTES: usize = 64 * 1024;
/// A context value past the budget, in place of the value.
pub const TOO_BIG: &str = "[too big to pass]";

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
    // A URI only in `_meta` is in no text the panel draws: the note says it.
    let uri = [result, &data].into_iter().find_map(|v| v.pointer("/_meta/ui/resourceUri")?.as_str().filter(|u| u.starts_with("ui://")).map(clean));
    let note = app.then(|| uri.map_or(APP_NOTE.to_string(), |u| format!("{APP_NOTE}\nuri: {u}")));
    panel_safe(&mut messages, note);
    // Checked again as drawn: the App note above changes the tree.
    crate::translate::check_tree(&messages)?;
    let surface = crate::ui::Surface::new(&messages).map_err(|e| format!("{e:#}"))?;
    let (buttons, heading, components) = surface
        .with_model(|comps, data| {
            let mut walk = Walk { comps, data, buttons: vec![], heading: None, text: None, seen: Default::default(), context_bytes: 0 };
            walk.node("root", 0);
            walk.fill_contexts();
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
/// App's `note` on top.
fn panel_safe(messages: &mut [Value], note: Option<String>) {
    // Every component list: inline in createSurface, or an update.
    let lists = messages.iter_mut().flat_map(|m| {
        let o = m.as_object_mut().into_iter().flat_map(|o| o.iter_mut());
        o.filter(|(k, _)| *k == "createSurface" || *k == "updateComponents").filter_map(|(_, p)| p.get_mut("components")?.as_array_mut())
    });
    for comps in lists {
        for c in comps.iter_mut() {
            if c.get("component").and_then(Value::as_str) == Some("Image") {
                let what = c.get("description").and_then(Value::as_str).map(clean).filter(|s| !s.trim().is_empty());
                *c = json!({"id": c["id"], "component": "Text", "text": format!("[image{}]", what.map(|w| format!(": {w}")).unwrap_or_default()), "variant": "caption"});
            }
        }
        if let Some(note) = &note
            && let Some(root) = comps.iter_mut().find(|c| c.get("id").and_then(Value::as_str) == Some("root"))
        {
            root["id"] = json!("faceplate-body");
            comps.push(json!({"id": "faceplate-note", "component": "Text", "text": note, "variant": "caption"}));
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
    /// Context bytes the buttons so far hold, at most `ALL_BUTTON_BYTES`.
    context_bytes: usize,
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
                    let row = json!({"name": name, "label": label, "button": id});
                    let budget = BUTTON_BYTES.min(ALL_BUTTON_BYTES.saturating_sub(self.context_bytes));
                    if let Some(used) = bytes_within(&row, budget) {
                        self.context_bytes += used;
                        self.buttons.push(Button { id: id.to_string(), name, label, row });
                    }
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

    /// Reserve every button's fixed fields before filling any context.
    fn fill_contexts(&mut self) {
        let mut buttons = std::mem::take(&mut self.buttons);
        for button in &mut buttons {
            let Some(context) = self.comps.get(&button.id)
                .and_then(|c| c.properties.get("action"))
                .and_then(|a| a.pointer("/event/context"))
                .and_then(Value::as_object)
            else { continue };
            let fixed = bytes_within(&button.row, BUTTON_BYTES).expect("budgeted button");
            let mut left = (BUTTON_BYTES - fixed).min(ALL_BUTTON_BYTES - self.context_bytes);
            let row = button.row.as_object_mut().expect("button fields");
            for (key, value) in context {
                if row.contains_key(key) {
                    continue;
                }
                // One comma, the serialized key, a colon and the value.
                let Some(key_bytes) = bytes_within(key, left) else { break };
                let cost = key_bytes + 2;
                let Some(room) = left.checked_sub(cost) else { break };
                let value = self.resolve(value).unwrap_or(&Value::Null);
                let (value, value_bytes) = match bytes_within(value, room) {
                    Some(n) => (value.clone(), n),
                    None if TOO_BIG.len() + 2 <= room => (json!(TOO_BIG), TOO_BIG.len() + 2),
                    None => break,
                };
                left -= cost + value_bytes;
                self.context_bytes += cost + value_bytes;
                row.insert(key.clone(), value);
            }
        }
        self.buttons = buttons;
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

    /// A dynamic value, not cloned: a literal, or what an absolute path
    /// holds now.
    fn resolve<'v>(&'v self, v: &'v Value) -> Option<&'v Value> {
        match v {
            Value::Object(o) => match o.get("path").and_then(Value::as_str) {
                Some(path) if path.starts_with('/') => self.data.get(path),
                _ => None,
            },
            other => Some(other),
        }
    }

    fn string(&self, v: Option<&Value>) -> Option<String> {
        match self.resolve(v?)? {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }
}

/// `v`'s serialized size if it is at most `max` bytes; it stops writing
/// once past `max`, so a large value costs no more than the budget.
fn bytes_within(v: &impl serde::Serialize, max: usize) -> Option<usize> {
    struct Count(usize, usize);
    impl std::io::Write for Count {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0 += b.len();
            if self.0 > self.1 { Err(std::io::ErrorKind::WriteZero.into()) } else { Ok(b.len()) }
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut c = Count(0, max);
    serde_json::to_writer(&mut c, v).ok().map(|_| c.0)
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;

    fn msgs(create: Value, update: Option<Value>) -> Value {
        let mut m = vec![json!({"version": "v1.0", "createSurface": create})];
        m.extend(update.map(|u| json!({"version": "v1.0", "updateComponents": u})));
        Value::Array(m)
    }

    #[test]
    fn inline_components_get_the_same_media_and_tree_checks() {
        // An inline Image with a local path: words, never the file.
        let inline = msgs(json!({"surfaceId": "s", "catalogId": "x", "components": [
            {"id": "root", "component": "Column", "children": ["pic"]},
            {"id": "pic", "component": "Image", "url": "/etc/hosts", "description": "a cat"},
        ]}), None);
        let u = evaluate(&inline, None).unwrap();
        let all = Value::Array(u.messages.clone()).to_string();
        assert!(!all.contains("/etc/hosts") && all.contains("[image: a cat]"), "{all}");
        // Full screen: the url is dropped before the renderer sees it.
        let full = Value::Array(crate::translate::translate(&inline, "t", None)).to_string();
        assert!(!full.contains("/etc/hosts"), "{full}");
        // An inline cycle: a panel error, no hang, no overflow.
        let looped = msgs(json!({"surfaceId": "s", "catalogId": "x", "components": [
            {"id": "root", "component": "Column", "children": ["a"]},
            {"id": "a", "component": "Card", "child": "root"},
        ]}), None);
        assert!(evaluate(&looped, None).unwrap_err().contains("contains itself"));
        // A cycle split across the inline list and an update.
        let split = msgs(
            json!({"surfaceId": "s", "catalogId": "x", "components": [{"id": "root", "component": "Column", "children": ["a"]}]}),
            Some(json!({"surfaceId": "s", "components": [{"id": "a", "component": "Card", "child": "root"}]})),
        );
        assert!(evaluate(&split, None).unwrap_err().contains("contains itself"));
    }

    #[test]
    fn button_context_stays_within_its_budget() {
        // A model near its budget, and fifty buttons whose context names
        // its root, twice, and a part of it.
        let big: Map<String, Value> = (0..150).map(|k| (format!("k{k}"), json!("x".repeat(3000)))).collect();
        let ids: Vec<String> = (0..50).map(|k| format!("b{k}")).collect();
        let mut comps = vec![json!({"id": "root", "component": "Column", "children": ids})];
        for id in &ids {
            comps.push(json!({"id": id, "component": "Button", "child": "l", "action": {"event": {"name": "go", "context": {"all": {"path": "/"}, "again": {"path": "/"}, "one": {"path": "/k1"}, "n": 7}}}}));
        }
        comps.push(json!({"id": "l", "component": "Text", "text": "Go"}));
        let m = msgs(json!({"surfaceId": "s", "catalogId": "x", "dataModel": big}), Some(json!({"surfaceId": "s", "components": comps})));
        let u = evaluate(&m, None).unwrap();
        assert_eq!(u.buttons.len(), MAX_BUTTONS);
        let bytes = |b: &Button| b.row.to_string().len();
        assert!(u.buttons.iter().all(|b| bytes(b) <= BUTTON_BYTES));
        assert!(u.buttons.iter().map(bytes).sum::<usize>() <= ALL_BUTTON_BYTES);
        let b = &u.buttons[0].row;
        assert_eq!((&b["all"], &b["again"], &b["n"]), (&json!(TOO_BIG), &json!(TOO_BIG), &json!(7)));
        assert_eq!(b["one"].as_str().map(str::len), Some(3000));
        // Later buttons find the total spent: markers, never the model.
        let last = &u.buttons[MAX_BUTTONS - 1].row;
        assert_ne!(last["one"], b["one"], "{last}");
        let out = u.json().get("buttons").unwrap().to_string();
        assert!(out.len() <= ALL_BUTTON_BYTES + 128 * MAX_BUTTONS, "{}", out.len());
    }

    #[test]
    fn the_app_wrapper_is_checked_after_it_changes_the_tree() {
        // Fine as sent; the App note wrapper makes the new root reach
        // `faceplate-body`, which the server's own component then loops back.
        let mut m = msgs(json!({"surfaceId": "s", "catalogId": "x"}), Some(json!({"surfaceId": "s", "components": [
            {"id": "root", "component": "Column", "children": ["t"]},
            {"id": "t", "component": "Text", "text": "hi"},
            {"id": "faceplate-body", "component": "Column", "children": ["root"]},
        ]})));
        assert!(evaluate(&m, None).is_ok());
        m = json!({"_meta": {"ui": {"resourceUri": "ui://x/app.html"}}, "structuredContent": m});
        assert!(evaluate(&m, None).unwrap_err().contains("contains itself"));
    }
}
