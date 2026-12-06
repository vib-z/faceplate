//! A grouped table: a table panel with `group_by`. Its rows gather under a
//! header row per group that carries the group's subtotals; a folded group
//! shows its header alone. Grouping happens after the filter and the sort,
//! so rows keep the sort inside their group and groups go by subtotal.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use crate::dash::mapping::{Agg, NumFmt, aggregate, display};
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
/// low, else by their size; ties by name.
pub fn group(
    p: &Panel,
    right: &[bool],
    cells: Vec<Vec<String>>,
    rows: Vec<Value>,
    folded: &BTreeSet<String>,
    sort: Option<(usize, bool)>,
) -> (Vec<Vec<String>>, Vec<Value>) {
    let Some(by) = &p.group_by else { return (cells, rows) };
    let skip = p.rows.as_ref().map_or(0, Vec::len);
    let mut groups: Vec<(String, Vec<usize>)> = vec![];
    for (k, r) in rows.iter().enumerate() {
        let v = by.at(r, skip);
        let g = if v.is_null() || v == "" { "(none)".to_string() } else { display(&v, &NumFmt::default()) };
        match groups.iter_mut().find(|x| x.0 == g) {
            Some(x) => x.1.push(k),
            None => groups.push((g, vec![k])),
        }
    }
    let sums = summed(p, right);
    let agg = p.agg.unwrap_or(Agg::Sum);
    let total = |ks: &[usize], j: usize| {
        let vals: Vec<Value> = ks.iter().map(|&k| p.columns[j].expr.at(&rows[k], skip)).filter(|v| !v.is_null()).collect();
        aggregate(agg, &vals)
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
            let mut slots: Vec<Option<(String, Vec<usize>)>> = groups.into_iter().map(Some).collect();
            groups = order.into_iter().filter_map(|k| slots[k].take()).collect();
        }
        _ => groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0))),
    }
    let mut out_cells = vec![];
    let mut out_rows = vec![];
    for (g, ks) in &groups {
        let shut = folded.contains(g);
        let mut head = vec![String::new(); p.columns.len()];
        head[0] = format!("{}{g}", if shut { FOLDED } else { OPEN });
        let mut subtotals = Map::new();
        for &j in &sums {
            let Some(v) = total(ks, j) else { continue };
            let c = &p.columns[j];
            head[j] = if c.delta { super::delta_text(&v, &c.fmt) } else { display(&v, &c.fmt) };
            subtotals.insert(c.title.clone(), v);
        }
        let waiting = ks.iter().filter(|&&k| needs_owner(&cells[k])).count();
        let mut value = json!({"group": g, "rows": ks.len(), "folded": shut, "subtotals": subtotals});
        if waiting > 0 {
            value["waiting"] = json!(waiting);
        }
        out_cells.push(head);
        out_rows.push(value);
        if !shut {
            for &k in ks {
                let mut c = cells[k].clone();
                if let Some(first) = c.first_mut() {
                    first.insert_str(0, INDENT);
                }
                out_cells.push(c);
                out_rows.push(rows[k].clone());
            }
        }
    }
    (out_cells, out_rows)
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
