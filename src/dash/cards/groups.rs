//! A grouped table: a table panel with `group_by`. Its rows gather under a
//! header row per group that carries the group's subtotals; a folded group
//! shows its header alone. Grouping happens after the filter and the sort,
//! so rows keep the sort inside their group and groups go by subtotal.

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap};

use serde_json::{Map, Value, json};

use crate::dash::mapping::{Agg, NumFmt, aggregate, display, to_number};
use crate::dash::spec::{Kind, Panel};

/// A header's glyph when its group is open, and when it is folded.
pub const OPEN: &str = "▾ ";
pub const FOLDED: &str = "▸ ";
/// A grouped row's indent under its header.
pub const INDENT: &str = "  ";

pub fn is_grouped(p: &Panel) -> bool {
    p.kind == Kind::Table && p.group_by.is_some()
}

/// A header row: its first cell starts with a fold glyph.
pub fn is_head(cells: &[String]) -> bool {
    cells.first().is_some_and(|c| c.starts_with(OPEN) || c.starts_with(FOLDED))
}

/// The group a header row stands for, as typed: 1 and "1" are two groups,
/// and rows with no value are one group apart from a literal "(none)".
/// Folds go by it.
pub fn key(row: Option<&Value>) -> String {
    row.and_then(|r| r.get("group")).map_or_else(String::new, Value::to_string)
}

/// The row's currency or unit as typed; null or "" is none.
fn unit(row: &Value) -> Option<Value> {
    ["currency", "unit"].iter().find_map(|f| row.get(*f).filter(|v| !v.is_null() && *v != "")).cloned()
}

/// Each unit's name, for the header and the `--json` key, in the order
/// given. No unit is "" (read "(no unit)" in the header). A unit reads as
/// written unless that is empty, reads like another unit (1 and "1") or
/// like "(no unit)": then it reads as its JSON (`{"name":""}`, `"1"`).
/// A name still taken (a unit literally named `"(no unit)"`, quotes
/// and all) gets ` #2`, ` #3`, so no two buckets ever share a name.
fn unit_names(units: &[Option<Value>]) -> Vec<String> {
    let shown: Vec<Option<String>> = units.iter().map(|u| u.as_ref().map(|v| display(v, &NumFmt::default()))).collect();
    let first: Vec<String> = units
        .iter()
        .zip(&shown)
        .map(|(u, s)| match (u, s) {
            (Some(v), Some(s)) if s.trim().is_empty() || s == "(no unit)" || shown.iter().filter(|o| o.as_ref() == Some(s)).count() > 1 => v.to_string(),
            (_, Some(s)) => s.clone(),
            _ => String::new(),
        })
        .collect();
    let mut taken: std::collections::HashSet<String> = first.iter().cloned().collect();
    let mut used = std::collections::HashSet::new();
    first
        .into_iter()
        .map(|n| {
            if used.insert(n.clone()) {
                return n;
            }
            let free = (2..).map(|k| format!("{n} #{k}")).find(|m| !taken.contains(m)).unwrap_or_default();
            taken.insert(free.clone());
            used.insert(free.clone());
            free
        })
        .collect()
}

/// A bucket's name as the header says it: no unit reads "(no unit)".
fn unit_label(u: &str) -> &str {
    if u.is_empty() { "(no unit)" } else { u }
}

/// The group a header row names.
pub fn name(cells: &[String]) -> &str {
    let c = cells.first().map_or("", String::as_str);
    c.strip_prefix(OPEN).or_else(|| c.strip_prefix(FOLDED)).unwrap_or(c)
}

/// A row that waits on someone: a cell that reads blocked, failed or error.
fn needs_owner(cells: &[String]) -> bool {
    cells.iter().any(|c| {
        let c = c.to_lowercase();
        ["blocked", "failed", "error"].iter().any(|w| c.contains(w))
    })
}

/// The columns that get a subtotal: numbers without a sparkline, past the
/// first column, which holds the group's name.
fn summed(p: &Panel, right: &[bool]) -> Vec<usize> {
    (1..p.columns.len()).filter(|&j| right.get(j) == Some(&true) && p.columns[j].spark.is_none()).collect()
}

/// Gather filtered, sorted rows under their groups. Groups go by the sort
/// column's subtotal when it has one, else by the first subtotal, high to
/// low, else by their size; ties by name. With each row out, the index of
/// the row in it came from, None for a header.
pub fn group(
    p: &Panel,
    right: &[bool],
    cells: Vec<Vec<String>>,
    rows: Vec<Value>,
    folded: &BTreeSet<String>,
    sort: Option<(usize, bool)>,
) -> (Vec<Vec<String>>, Vec<Value>, Vec<Option<usize>>) {
    let Some(by) = &p.group_by else {
        let from = (0..rows.len()).map(Some).collect();
        return (cells, rows, from);
    };
    let skip = p.rows.as_ref().map_or(0, Vec::len);
    // Each group by its value as typed; no value (missing, null or empty)
    // is one group of its own. Its name is the value as shown, with a
    // string in quotes where another group shows the same.
    // Indexed by the value's JSON text, so 10,000 groups take one pass.
    let mut typed: Vec<(Value, Vec<usize>)> = vec![];
    let mut at: HashMap<String, usize> = HashMap::new();
    for (k, r) in rows.iter().enumerate() {
        let v = Some(by.at(r, skip)).filter(|v| v != "").unwrap_or(Value::Null);
        match at.entry(v.to_string()) {
            Entry::Occupied(e) => typed[*e.get()].1.push(k),
            Entry::Vacant(e) => {
                e.insert(typed.len());
                typed.push((v, vec![k]));
            }
        }
    }
    let shown = |v: &Value| if v.is_null() { "(none)".to_string() } else { display(v, &NumFmt::default()) };
    let names: Vec<String> = typed.iter().map(|(v, _)| shown(v)).collect();
    let mut reads: HashMap<&str, usize> = HashMap::new();
    for n in &names {
        *reads.entry(n.as_str()).or_default() += 1;
    }
    let mut groups: Vec<(String, Vec<usize>, Value)> = typed
        .iter()
        .zip(&names)
        .map(|((v, ks), name)| {
            let name = match v {
                Value::String(s) if reads[name.as_str()] > 1 => Value::String(s.clone()).to_string(),
                _ => name.clone(),
            };
            (name, ks.clone(), v.clone())
        })
        .collect();
    let sums = summed(p, right);
    let agg = p.agg.unwrap_or(Agg::Sum);
    // A subtotal of one unit, or one per unit when the rows mix them
    // (`currency` or `unit` on the row): never one sum across them.
    let total = |ks: &[usize], j: usize| {
        let vals: Vec<(Option<Value>, Value)> =
            ks.iter().map(|&k| (unit(&rows[k]), p.columns[j].expr.at(&rows[k], skip))).filter(|(_, v)| !v.is_null()).collect();
        let mut units: Vec<Option<Value>> = vec![];
        for (u, v) in &vals {
            if to_number(v).is_some() && !units.contains(u) {
                units.push(u.clone());
            }
        }
        if units.len() < 2 || matches!(agg, Agg::Count | Agg::First | Agg::Last) {
            return aggregate(agg, &vals.into_iter().map(|(_, v)| v).collect::<Vec<_>>());
        }
        // Buckets by the unit as typed; each named apart (unit_names).
        let by: Map<String, Value> = units
            .iter()
            .zip(unit_names(&units))
            .filter_map(|(u, name)| {
                let these: Vec<Value> = vals.iter().filter(|(x, _)| x == u).map(|(_, v)| v.clone()).collect();
                Some((name, aggregate(agg, &these)?))
            })
            .collect();
        Some(Value::Object(by))
    };
    let num = |v: Option<Value>| v.as_ref().and_then(Value::as_f64).unwrap_or(f64::NEG_INFINITY);
    let by_col = match sort {
        Some((j, desc)) if sums.contains(&j) => Some((j, desc)),
        _ => sums.first().map(|&j| (j, true)),
    };
    match (sort, by_col) {
        // Sorted by the first column: groups by name the same way.
        (Some((0, desc)), _) => {
            groups.sort_by(|a, b| if desc { b.0.cmp(&a.0) } else { a.0.cmp(&b.0) });
        }
        (_, Some((j, desc))) => {
            let key: Vec<f64> = groups.iter().map(|g| num(total(&g.1, j))).collect();
            let mut order: Vec<usize> = (0..groups.len()).collect();
            order.sort_by(|&a, &b| {
                let o = key[a].total_cmp(&key[b]);
                (if desc { o.reverse() } else { o }).then_with(|| groups[a].0.cmp(&groups[b].0))
            });
            let mut slots: Vec<Option<(String, Vec<usize>, Value)>> = groups.into_iter().map(Some).collect();
            groups = order.into_iter().filter_map(|k| slots[k].take()).collect();
        }
        _ => groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0))),
    }
    let mut out_cells = vec![];
    let mut out_rows = vec![];
    let mut from = vec![];
    for (g, ks, v) in &groups {
        let shut = folded.contains(&v.to_string());
        let mut head = vec![String::new(); p.columns.len()];
        head[0] = format!("{}{g}", if shut { FOLDED } else { OPEN });
        let mut subtotals = Map::new();
        for &j in &sums {
            let Some(v) = total(ks, j) else { continue };
            let c = &p.columns[j];
            head[j] = match &v {
                // Mixed units: each said with its own, in plain numbers.
                Value::Object(by) => by.iter().map(|(u, x)| format!("{} {}", display(x, &NumFmt::default()), unit_label(u))).collect::<Vec<_>>().join(" · "),
                _ if c.delta => super::delta_text(&v, &c.fmt),
                _ => display(&v, &c.fmt),
            };
            subtotals.insert(c.title.clone(), v);
        }
        let waiting = ks.iter().filter(|&&k| needs_owner(&cells[k])).count();
        let mut value = json!({"group": v, "rows": ks.len(), "folded": shut, "subtotals": subtotals});
        if waiting > 0 {
            value["waiting"] = json!(waiting);
        }
        out_cells.push(head);
        out_rows.push(value);
        from.push(None);
        if !shut {
            for &k in ks {
                let mut c = cells[k].clone();
                if let Some(first) = c.first_mut() {
                    first.insert_str(0, INDENT);
                }
                out_cells.push(c);
                out_rows.push(rows[k].clone());
                from.push(Some(k));
            }
        }
    }
    (out_cells, out_rows, from)
}

/// A header row's count of rows, and how many of them wait on someone.
pub fn counts(row: Option<&Value>) -> (usize, usize) {
    let n = |k: &str| row.and_then(|r| r.get(k)).and_then(Value::as_u64).unwrap_or(0) as usize;
    (n("rows"), n("waiting"))
}

/// A header row's hover: `Engineering · 12 rows · Amount: $48.2k`.
pub fn caption(headers: &[String], cells: &[String], row: Option<&Value>) -> String {
    let (n, waiting) = counts(row);
    let mut parts = vec![name(cells).to_string(), format!("{n} {}", if n == 1 { "row" } else { "rows" })];
    parts.extend(headers.iter().zip(cells).skip(1).filter(|(_, v)| !v.is_empty()).map(|(h, v)| format!("{h}: {v}")));
    if waiting > 0 {
        parts.push(format!("{waiting} blocked or failed"));
    }
    parts.join(" · ")
}

/// `--json`: the data rows alone, and each group with its subtotals and
/// its rows.
pub fn json(cells: &[Vec<String>], rows: &[Value]) -> Map<String, Value> {
    let plain = |c: &Vec<String>| {
        let mut c = c.clone();
        if let Some(f) = c.first_mut() {
            *f = f.strip_prefix(INDENT).unwrap_or(f).to_string();
        }
        c
    };
    let mut groups: Vec<Value> = vec![];
    let mut all = vec![];
    for (c, r) in cells.iter().zip(rows) {
        if is_head(c) {
            let mut g = r.clone();
            g["items"] = json!([]);
            groups.push(g);
        } else {
            all.push(plain(c));
            if let Some(g) = groups.last_mut()
                && let Some(items) = g["items"].as_array_mut()
            {
                items.push(json!(plain(c)));
            }
        }
    }
    let mut out = Map::new();
    out.insert("rows".into(), json!(all));
    out.insert("groups".into(), json!(groups));
    out
}
