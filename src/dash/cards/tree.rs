//! A tree: rows read as paths (`src/dash/ui.rs`) or as `id` and `parent`,
//! flattened depth first. A folder's value is its own plus its children's;
//! with `value`, children go largest first.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Value, json};

use crate::dash::collab::{self, State};
use crate::dash::mapping::{Expr, NumFmt, display, fmt_num, to_number};
use crate::dash::spec::Panel;

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub name: String,
    /// The names from the root, joined by `/`, for reading.
    pub path: String,
    /// Who it is across a fetch, for folds, selection and flashes: its path
    /// in a tree of paths, its `id` as typed (1 and "1" differ) in one of
    /// ids, so two nodes of one name stay two.
    pub key: String,
    pub depth: usize,
    /// Its own value plus its descendants'.
    pub value: f64,
    /// The state word as given, if any.
    pub word: Option<String>,
    pub parent: Option<usize>,
    /// One past its last descendant.
    pub end: usize,
    /// Descendants that are blocked or failed.
    pub hides: usize,
    /// Leaves under it, itself if it is one.
    pub leaves: usize,
    pub row: Option<Value>,
}

impl Node {
    pub fn state(&self) -> Option<State> {
        self.word.as_deref().map(collab::state)
    }

    pub fn folder(&self, k: usize) -> bool {
        self.end > k + 1
    }

    /// Blocked or failed: what a fold must not hide quietly.
    pub fn waits(&self) -> bool {
        matches!(self.state(), Some(State::Blocked | State::Error))
    }
}

struct Build {
    name: String,
    key: String,
    own: Option<f64>,
    word: Option<String>,
    row: Option<Value>,
    children: Vec<usize>,
}

pub fn evaluate(panel: &Panel, rows: &[&Value], skip: usize, fields: &BTreeMap<&'static str, Expr>) -> Vec<Node> {
    let plain = NumFmt::default();
    let text = |e: Option<&Expr>, r: &Value| e.map(|e| e.at(r, skip)).filter(|v| !v.is_null()).map(|v| display(&v, &plain));
    let mut b: Vec<Build> = vec![];
    let mut roots: Vec<usize> = vec![];
    let new = |b: &mut Vec<Build>, name: String, key: String| {
        b.push(Build { name, key, own: None, word: None, row: None, children: vec![] });
        b.len() - 1
    };
    let fill = |n: &mut Build, r: &Value| {
        n.own = Some(panel.value.as_ref().map_or(Some(1.0), |e| to_number(&e.at(r, skip))).unwrap_or(0.0) + n.own.unwrap_or(0.0));
        n.word = text(fields.get("state"), r).or(n.word.take());
        n.row = Some(r.clone());
    };
    if let Some(parent) = fields.get("parent") {
        // id and parent: a row whose parent is missing or unknown is a root.
        // An id is its raw value, so 1 and "1" are two nodes; a row without
        // one is known by its name. A parent names an id the same way.
        let raw = |e: Option<&Expr>, r: &Value| e.map(|e| e.at(r, skip)).filter(|v| !v.is_null());
        let mut by_id: BTreeMap<String, usize> = BTreeMap::new();
        let mut parents = vec![];
        for r in rows {
            let name = text(panel.label.as_ref(), r).unwrap_or_default();
            let id = raw(fields.get("id"), r).map_or_else(|| format!("name {name}"), |v| format!("id {v}"));
            let k = *by_id.entry(id.clone()).or_insert_with(|| new(&mut b, name, id));
            fill(&mut b[k], r);
            parents.push((k, raw(Some(parent), r)));
        }
        for (k, p) in parents {
            let up = p.and_then(|p| by_id.get(&format!("id {p}")).or_else(|| by_id.get(&format!("name {}", display(&p, &plain)))).copied());
            match up.filter(|&p| p != k) {
                Some(p) if !b[p].children.contains(&k) => b[p].children.push(k),
                Some(_) => {}
                None => roots.push(k),
            }
        }
    } else {
        // Paths: every prefix is a folder.
        let mut by_path: BTreeMap<String, usize> = BTreeMap::new();
        for r in rows {
            let path = text(panel.label.as_ref(), r).unwrap_or_default();
            let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
            if parts.is_empty() {
                continue;
            }
            let mut up: Option<usize> = None;
            for d in 0..parts.len() {
                let key = parts[..=d].join("/");
                let k = match by_path.get(&key) {
                    Some(&k) => k,
                    None => {
                        let k = new(&mut b, parts[d].to_string(), key.clone());
                        by_path.insert(key, k);
                        match up {
                            Some(u) => b[u].children.push(k),
                            None => roots.push(k),
                        }
                        k
                    }
                };
                up = Some(k);
            }
            fill(&mut b[up.expect("a part")], r);
        }
    }
    // Totals, depth first; a cycle's nodes are reached once.
    let mut total = vec![0.0; b.len()];
    let mut seen = HashSet::new();
    fn sum(k: usize, b: &[Build], total: &mut [f64], seen: &mut HashSet<usize>) -> f64 {
        if !seen.insert(k) {
            return 0.0;
        }
        let t = b[k].own.unwrap_or(0.0) + b[k].children.iter().map(|&c| sum(c, b, total, seen)).sum::<f64>();
        total[k] = t;
        t
    }
    for &r in &roots {
        sum(r, &b, &mut total, &mut seen);
    }
    // Nodes only a cycle reaches become roots.
    for k in 0..b.len() {
        if !seen.contains(&k) {
            roots.push(k);
            sum(k, &b, &mut total, &mut seen);
        }
    }
    let by_size = panel.value.is_some();
    let order = |ks: &mut Vec<usize>| {
        if by_size {
            ks.sort_by(|&x, &y| total[y].total_cmp(&total[x]).then_with(|| b[x].name.cmp(&b[y].name)));
        }
    };
    order(&mut roots);
    let mut out: Vec<Node> = vec![];
    let mut placed = HashSet::new();
    let mut stack: Vec<(usize, usize, Option<usize>, String)> = roots.iter().rev().map(|&r| (r, 0, None, String::new())).collect();
    while let Some((k, depth, parent, up)) = stack.pop() {
        if !placed.insert(k) {
            continue;
        }
        let path = if up.is_empty() { b[k].name.clone() } else { format!("{up}/{}", b[k].name) };
        out.push(Node {
            name: b[k].name.clone(),
            path: path.clone(),
            key: b[k].key.clone(),
            depth,
            value: total[k],
            word: b[k].word.clone(),
            parent,
            end: 0,
            hides: 0,
            leaves: 0,
            row: b[k].row.clone(),
        });
        let me = out.len() - 1;
        let mut kids = b[k].children.clone();
        order(&mut kids);
        for &c in kids.iter().rev() {
            stack.push((c, depth + 1, Some(me), path.clone()));
        }
    }
    // Ends, leaves and what each folder hides, from the bottom up.
    // Parents come first, so one pass backwards carries each up.
    for k in (0..out.len()).rev() {
        out[k].end = out[k].end.max(k + 1);
        if out[k].leaves == 0 {
            out[k].leaves = 1;
        }
        if let Some(p) = out[k].parent {
            let (end, leaves, hides) = (out[k].end, out[k].leaves, out[k].hides + usize::from(out[k].waits()));
            out[p].end = out[p].end.max(end);
            out[p].leaves += leaves;
            out[p].hides += hides;
        }
    }
    out
}

/// `src/dash/ui · 1,520 · 31% of src · working`.
pub fn caption(nodes: &[Node], k: usize, fmt: &NumFmt) -> Option<String> {
    let n = nodes.get(k)?;
    let mut parts = vec![n.path.clone(), fmt_num(n.value, fmt)];
    let root = (0..=k).rev().find(|&j| nodes[j].depth == 0 && nodes[j].end > k)?;
    if root != k && nodes[root].value > 0.0 {
        parts.push(format!("{} of {}", super::cohort::pct(n.value / nodes[root].value * 100.0), nodes[root].name));
    }
    if let Some(w) = &n.word {
        parts.push(collab::state(w).word().to_string());
    }
    if n.hides > 0 {
        parts.push(format!("{} blocked or failed inside", n.hides));
    }
    Some(parts.join(" · "))
}

/// `src · 42 items · largest dash/ui 31%`.
pub fn summary(nodes: &[Node], fmt: &NumFmt) -> String {
    let Some(root) = nodes.first() else { return "empty".into() };
    let roots = nodes.iter().filter(|n| n.depth == 0).count();
    let leaves: usize = nodes.iter().filter(|n| n.depth == 0).map(|n| n.leaves).sum();
    let head = if roots == 1 { format!("{} {}", root.name, fmt_num(root.value, fmt)) } else { format!("{roots} roots") };
    let mut parts = vec![head, format!("{leaves} {}", if leaves == 1 { "item" } else { "items" })];
    let largest = if roots == 1 { nodes.iter().skip(1).find(|n| n.depth == 1) } else { None };
    if let Some(l) = largest.filter(|_| root.value > 0.0) {
        parts.push(format!("largest {} {}", l.name, super::cohort::pct(l.value / root.value * 100.0)));
    }
    parts.join(" · ")
}

/// `--json`: the nodes nested, each with its value, state and children.
pub fn json(nodes: &[Node]) -> Value {
    fn one(nodes: &[Node], k: usize) -> Value {
        let n = &nodes[k];
        let mut v = json!({"name": n.name, "path": n.path, "value": n.value});
        if let Some(w) = &n.word {
            v["state"] = json!(collab::state(w).word());
        }
        if n.folder(k) {
            let kids: Vec<Value> = (k + 1..n.end).filter(|&j| nodes[j].parent == Some(k)).map(|j| one(nodes, j)).collect();
            v["children"] = json!(kids);
        }
        v
    }
    json!({"tree": (0..nodes.len()).filter(|&k| nodes[k].depth == 0).map(|k| one(nodes, k)).collect::<Vec<_>>()})
}
