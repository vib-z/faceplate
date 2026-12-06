//! A compare table: a table with `compare = true` turns its rows into
//! options across and its columns into features down. The first column
//! names the options.

use serde_json::{Value, json};

use crate::dash::mapping::{NumFmt, display, to_number};
use crate::dash::spec::Panel;

#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    /// `true`: ✓.
    Yes,
    /// `false`: —.
    No,
    /// Null, empty or missing: — on screen, null in `--json`.
    Missing,
    Num(f64, String),
    Text(String),
}

impl Cell {
    pub fn text(&self) -> &str {
        match self {
            Cell::Yes => "✓",
            Cell::No | Cell::Missing => "—",
            Cell::Num(_, t) | Cell::Text(t) => t,
        }
    }

    /// What hover says the cell is.
    pub fn words(&self) -> String {
        match self {
            Cell::Yes => "included".into(),
            Cell::No => "not included".into(),
            Cell::Missing => "no value given".into(),
            c => c.text().to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Feature {
    pub name: String,
    pub group: Option<String>,
    /// A cell per option.
    pub cells: Vec<Cell>,
    /// A cell's note, from a `{"value": ..., "note": ...}` cell.
    pub notes: Vec<Option<String>>,
    /// The options with the best number, when the numbers differ.
    pub best: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Compare {
    pub options: Vec<String>,
    pub features: Vec<Feature>,
    pub recommended: Option<usize>,
}

pub fn evaluate(panel: &Panel, rows: &[&Value], skip: usize, recommend: Option<&str>) -> Result<Compare, String> {
    let Some((name, cols)) = panel.columns.split_first() else {
        return Ok(Compare { options: vec![], features: vec![], recommended: None });
    };
    let fmt = NumFmt::default();
    let options: Vec<String> = rows.iter().map(|r| display(&name.expr.at(r, skip), &fmt)).collect();
    let features = cols
        .iter()
        .map(|c| {
            let mut cells = vec![];
            let mut notes = vec![];
            for r in rows {
                let v = c.expr.at(r, skip);
                let (v, note) = match &v {
                    Value::Object(o) if o.contains_key("value") => {
                        (o["value"].clone(), o.get("note").and_then(Value::as_str).map(str::to_string))
                    }
                    _ => (v, None),
                };
                cells.push(match &v {
                    Value::Bool(true) => Cell::Yes,
                    Value::Bool(false) => Cell::No,
                    Value::Null => Cell::Missing,
                    Value::Number(n) => {
                        let n = n.as_f64().unwrap_or(f64::NAN);
                        Cell::Num(n, display(&v, &c.fmt))
                    }
                    Value::String(s) if s.trim().is_empty() => Cell::Missing,
                    // A number written as text ("0") is a number, as it shows.
                    Value::String(_) if to_number(&v).is_some_and(f64::is_finite) => {
                        Cell::Num(to_number(&v).unwrap_or(f64::NAN), display(&v, &c.fmt))
                    }
                    other => Cell::Text(display(other, &c.fmt)),
                });
                notes.push(note.filter(|n| !n.trim().is_empty()));
            }
            let best = best(&cells, c.good_down);
            Feature { name: c.title.clone(), group: c.group.clone(), cells, notes, best }
        })
        .collect();
    // A recommendation names one option: two of that name is the panel's
    // error, not a guess.
    let named: Vec<usize> = recommend.map_or(vec![], |r| (0..options.len()).filter(|&o| options[o] == r).collect());
    if named.len() > 1 {
        return Err(format!("recommend = {:?} names {} options; give each option a name of its own", recommend.unwrap_or(""), named.len()));
    }
    Ok(Compare { options, features, recommended: named.first().copied() })
}

/// The options holding the highest number (lowest when lower is better),
/// when at least two options have numbers and they are not all equal. A
/// row with a word in it ("unlimited") has no best: the word may beat
/// every number.
fn best(cells: &[Cell], low: bool) -> Vec<usize> {
    if cells.iter().any(|c| matches!(c, Cell::Text(_))) {
        return vec![];
    }
    let nums: Vec<(usize, f64)> =
        cells.iter().enumerate().filter_map(|(k, c)| match c { Cell::Num(n, _) if n.is_finite() => Some((k, *n)), _ => None }).collect();
    let Some(top) = nums.iter().map(|x| if low { -x.1 } else { x.1 }).reduce(f64::max) else { return vec![] };
    let at_top: Vec<usize> = nums.iter().filter(|x| (if low { -x.1 } else { x.1 }) == top).map(|x| x.0).collect();
    if nums.len() < 2 || at_top.len() == nums.len() { vec![] } else { at_top }
}

impl Compare {
    pub fn len(&self) -> usize {
        self.options.len() * self.features.len()
    }

    /// Item `k`'s feature and option.
    pub fn at(&self, k: usize) -> (usize, usize) {
        let n = self.options.len().max(1);
        (k / n, k % n)
    }

    /// The option most often best, or the one recommended.
    pub fn leader(&self) -> Option<usize> {
        if self.recommended.is_some() {
            return self.recommended;
        }
        let wins = |o: usize| self.features.iter().filter(|f| f.best.contains(&o)).count();
        (0..self.options.len()).filter(|&o| wins(o) > 0).max_by_key(|&o| (wins(o), std::cmp::Reverse(o)))
    }

    /// Hover: `Pro · Seats · 10 · ▲ best · billed yearly`.
    pub fn caption(&self, k: usize) -> Option<String> {
        let (f, o) = self.at(k);
        let ft = self.features.get(f)?;
        let mut out = format!("{} · {} · {}", self.options.get(o)?, ft.name, ft.cells.get(o)?.words());
        if ft.best.contains(&o) {
            out.push_str(" · ▲ best");
        }
        if let Some(n) = ft.notes.get(o).cloned().flatten() {
            out.push_str(&format!(" · {n}"));
        }
        Some(out)
    }

    /// The one line, whole parts: `3 options · best value Pro · 12 features`.
    pub fn parts(&self) -> Vec<String> {
        let n = self.options.len();
        let mut out = vec![format!("{n} {}", if n == 1 { "option" } else { "options" })];
        match (self.recommended, self.leader()) {
            (Some(r), _) => out.push(format!("★ {}", self.options[r])),
            (None, Some(l)) => out.push(format!("best value {}", self.options[l])),
            _ => {}
        }
        let f = self.features.len();
        out.push(format!("{f} {}", if f == 1 { "feature" } else { "features" }));
        out
    }

    pub fn json(&self) -> Value {
        let cell = |c: &Cell| match c {
            Cell::Yes => json!(true),
            Cell::No => json!(false),
            Cell::Missing => Value::Null,
            Cell::Num(n, _) => json!(n),
            Cell::Text(t) => json!(t),
        };
        json!({
            "options": self.options,
            "recommended": self.recommended.map(|r| &self.options[r]),
            "features": self.features.iter().map(|f| json!({
                "name": f.name,
                "group": f.group,
                "values": f.cells.iter().map(cell).collect::<Vec<_>>(),
                "notes": f.notes,
                "best": f.best.iter().map(|&o| &self.options[o]).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    }
}
