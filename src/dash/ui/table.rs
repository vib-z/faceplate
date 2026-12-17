//! Tables: sort by a column, hide columns by priority when narrow, inline
//! meters, and `/` to filter a table or list. The header stays put while the
//! rows scroll.

use super::{Dash, Hit};
use crate::dash::cards::groups;
use crate::dash::mapping::to_number;
use crate::dash::model::{PanelData, evaluate};
use crate::dash::spec::{Kind, Panel};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::HashMap;

const GAP: usize = 2;
/// A meter column's bar at its widest.
const METER: usize = 8;
/// A spark column's sparkline: its last eight points.
const SPARK: usize = 8;
/// A range column's `├─●─┤`.
const RANGE: usize = 5;

/// Where `pos` (0 to 1) sits between two ends, `w` cells wide: `├─●─┤`.
pub fn range_text(pos: f64, w: usize) -> (String, String, String) {
    let inner = w.saturating_sub(2).max(1);
    let at = (pos.clamp(0.0, 1.0) * (inner - 1) as f64).round() as usize;
    (format!("├{}", "─".repeat(at)), "●".into(), format!("{}┤", "─".repeat(inner - 1 - at)))
}

/// How the user arranged one panel's rows.
#[derive(Debug, Default, Clone)]
pub struct Arrange {
    /// The sort column, and whether it runs high to low.
    pub sort: Option<(usize, bool)>,
    pub filter: String,
    /// Rows before the filter.
    pub total: usize,
    /// Each meter column's largest value before the filter, so bars keep
    /// their length while the user types.
    pub tops: Vec<Option<f64>>,
    /// A data table's facet filter: a column and the value its rows hold,
    /// as typed, so a refresh that adds a look-alike (1 beside "1") never
    /// moves it; its chip's text is worked out again on each arrange.
    pub facet: Option<(usize, Value)>,
    /// Each facet column's values as typed, with their chip text and
    /// counts, most first, from the rows the text filter keeps.
    pub counts: Vec<(usize, Vec<(Value, String, usize)>)>,
    /// The counts before the last arrange: a chip whose count changed on
    /// an update goes bold for a moment.
    pub was: Vec<(usize, Vec<(Value, String, usize)>)>,
    /// Ticked rows, by their record ids (`record_ids`).
    pub ticked: std::collections::BTreeSet<String>,
    /// A table that selects: each record the filters keep, folded ones
    /// included, as its id and cells; and each shown row's record id,
    /// None for a group's header.
    pub records: Vec<(String, Vec<String>)>,
    pub ids: Vec<Option<String>>,
    /// Columns the owner hid with the checklist.
    pub hidden: std::collections::BTreeSet<usize>,
    /// The column checklist's cursor while it is open.
    pub checklist: Option<usize>,
    /// A grouped table's folded groups, and the group last opened with the
    /// frame it opened on: its rows cascade in.
    pub folded: std::collections::BTreeSet<String>,
    pub opened: Option<(String, u64)>,
}

/// Each row's identity for ticks: its `id` (or `key`, `uuid`) as typed, so
/// 1 and "1" differ, else the whole row; with how many rows before it share
/// that, so equal rows stay apart. Rows that draw the same are still two.
/// A row with an id keeps its tick when its other fields change; one
/// without is known by all of them, so a change makes it a new row and
/// its tick goes.
pub fn record_ids(rows: &[Value]) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    rows.iter()
        .map(|r| {
            let base = match ["id", "key", "uuid"].iter().find_map(|f| r.get(*f).filter(|v| !v.is_null())) {
                Some(id) => format!("id {id}"),
                None => format!("row {r}"),
            };
            let n = seen.entry(base.clone()).or_default();
            *n += 1;
            format!("{base} #{n}")
        })
        .collect()
}

/// Each row's key for an update's flash: its `id` (or `key`, `uuid`) as
/// typed, else its first cell, with how many rows before it share that,
/// so two rows of one name each find their own old row.
fn flash_keys(cells: &[Vec<String>], rows: &[Value]) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    cells
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let r = rows.get(k).unwrap_or(&Value::Null);
            let base = match ["id", "key", "uuid"].iter().find_map(|f| r.get(*f).filter(|v| !v.is_null())) {
                Some(id) => format!("id {id}"),
                None => format!("cell {}", c.first().map_or("", |s| s.trim())),
            };
            let n = seen.entry(base.clone()).or_default();
            *n += 1;
            format!("{base} #{n}")
        })
        .collect()
}

/// A cell's facet text: its text without the glyph the renderer puts
/// before a state word (`✓ done` is done). A sign stays: −5 is not 5.
pub fn facet_value(cell: &str) -> String {
    let t = cell.trim();
    let mut cs = t.chars();
    match (cs.next(), cs.next()) {
        (Some(g), Some(' ')) if !g.is_ascii() && !g.is_alphanumeric() => cs.as_str().trim().to_string(),
        _ => t.to_string(),
    }
}

/// A number to sort by: an integer exactly (9007199254740993 is not
/// 9007199254740992), else a finite float.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Num {
    Int(i128),
    Float(f64),
}

impl Num {
    fn of(v: &Value) -> Option<Num> {
        match v {
            Value::Number(n) => n.as_i64().map(|i| Num::Int(i.into())).or_else(|| n.as_u64().map(|u| Num::Int(u.into()))).or_else(|| n.as_f64().map(Num::Float)),
            Value::String(s) => {
                let f = to_number(v).filter(|f| f.is_finite())?;
                let t = super::super::mapping::number_text(s)?;
                Some(t.parse::<i128>().map_or(Num::Float(f), Num::Int))
            }
            _ => None,
        }
    }

    fn cmp(self, other: Num) -> Ordering {
        // An integer against a float: by the float's whole part, then its
        // fraction, so neither is rounded to the other.
        let mixed = |i: i128, f: f64| {
            let w = f.floor();
            if w >= 1.7e38 {
                return Ordering::Less;
            }
            if w < -1.7e38 {
                return Ordering::Greater;
            }
            i.cmp(&(w as i128)).then(if f > w { Ordering::Less } else { Ordering::Equal })
        };
        match (self, other) {
            (Num::Int(x), Num::Int(y)) => x.cmp(&y),
            (Num::Float(x), Num::Float(y)) => x.total_cmp(&y),
            (Num::Int(x), Num::Float(y)) => mixed(x, y),
            (Num::Float(x), Num::Int(y)) => mixed(y, x).reverse(),
        }
    }
}

/// A cell's sort key: a number, else its text without a leading glyph
/// (`▲ blocked` sorts as blocked); an empty cell sorts last whichever way
/// the column runs. Text that only looks numeric ("2,5", "NaN") is text.
fn key(p: &Panel, j: usize, skip: usize, row: &Value, cell: &str) -> Option<Result<Num, String>> {
    let v = p.columns.get(j).map_or(Value::Null, |c| c.expr.at(row, skip));
    if v.is_null() || cell.is_empty() {
        return None;
    }
    Some(Num::of(&v).ok_or_else(|| cell.trim_start_matches(|c: char| !c.is_alphanumeric()).to_lowercase()))
}

fn compare(a: &Option<Result<Num, String>>, b: &Option<Result<Num, String>>, desc: bool) -> Ordering {
    let o = match (a, b) {
        (None, None) => return Ordering::Equal,
        (None, _) => return Ordering::Greater,
        (_, None) => return Ordering::Less,
        // A word among numbers ("n/a") is not the largest: it goes after
        // the numbers whichever way the column runs.
        (Some(Ok(_)), Some(Err(_))) => return Ordering::Less,
        (Some(Err(_)), Some(Ok(_))) => return Ordering::Greater,
        (Some(Ok(x)), Some(Ok(y))) => x.cmp(*y),
        (Some(Err(x)), Some(Err(y))) => natural(x, y),
    };
    if desc { o.reverse() } else { o }
}

/// Text order with digit runs compared as numbers: web-2 before web-10.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let run = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.next_if(char::is_ascii_digit) {
                        s.push(c);
                    }
                    s.trim_start_matches('0').to_string()
                };
                let (n, m) = (run(&mut x), run(&mut y));
                let o = n.len().cmp(&m.len()).then_with(|| n.cmp(&m));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                if c != d {
                    return c.cmp(&d);
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Sort and filter a fresh table or list the way the user arranged it.
pub(super) fn arrange(all: &mut HashMap<usize, Arrange>, i: usize, p: &Panel, data: PanelData) -> PanelData {
    // A data table always keeps its state: facet counts come from here.
    let a = if !p.facets.is_empty() || p.select || groups::is_grouped(p) {
        Some(all.entry(i).or_default())
    } else {
        all.get_mut(&i)
    };
    let Some(a) = a else {
        return data;
    };
    let needle = a.filter.to_lowercase();
    let hit = |s: &str| needle.is_empty() || s.to_lowercase().contains(&needle);
    match data {
        PanelData::Table { headers, right, cells, rows } => {
            a.total = rows.len();
            // Ids before the filter, so a row's id never depends on it.
            let ids = if p.select { record_ids(&rows) } else { vec![String::new(); rows.len()] };
            let skip = p.rows.as_ref().map_or(0, Vec::len);
            a.tops = p
                .columns
                .iter()
                .map(|c| {
                    c.meter.then(|| rows.iter().filter_map(|r| to_number(&c.expr.at(r, skip))).fold(0.0, f64::max))
                })
                .collect();
            let mut both: Vec<(Vec<String>, Value, String)> =
                cells.into_iter().zip(rows).zip(ids).map(|((c, r), id)| (c, r, id)).filter(|(c, _, _)| c.iter().any(|s| hit(s))).collect();
            a.was = std::mem::take(&mut a.counts);
            // Each facet column's values as typed, each with its chip's
            // text from its cell; where two values read the same (1 and
            // "1"), each chip shows its value as written.
            let raw = |j: usize, r: &Value| p.columns.get(j).map_or(Value::Null, |c| c.expr.at(r, skip));
            let named: Vec<(usize, Vec<(Value, String, usize)>)> = p
                .facets
                .iter()
                .map(|&j| {
                    // Indexed by the value's JSON text: one pass, however
                    // many values.
                    let mut n: Vec<(Value, String, usize)> = vec![];
                    let mut at: HashMap<String, usize> = HashMap::new();
                    for (c, r, _) in &both {
                        let t = facet_value(c.get(j).map_or("", String::as_str));
                        if t.is_empty() {
                            continue;
                        }
                        let v = raw(j, r);
                        match at.get(&v.to_string()) {
                            Some(&x) => n[x].2 += 1,
                            None => {
                                at.insert(v.to_string(), n.len());
                                n.push((v, t, 1));
                            }
                        }
                    }
                    let mut reads: HashMap<String, usize> = HashMap::new();
                    for x in &n {
                        *reads.entry(x.1.clone()).or_default() += 1;
                    }
                    for x in n.iter_mut() {
                        if reads[&x.1] > 1 {
                            x.1 = x.0.to_string();
                        }
                    }
                    (j, n)
                })
                .collect();
            a.counts = named
                .iter()
                .map(|(j, n)| {
                    let mut n = n.clone();
                    n.sort_by(|x, y| y.2.cmp(&x.2).then_with(|| natural(&x.1, &y.1)));
                    (*j, n)
                })
                .collect();
            if let Some((j, v)) = &a.facet {
                both.retain(|(_, r, _)| raw(*j, r) == *v);
            }
            if let Some((j, desc)) = a.sort.filter(|(j, _)| *j < headers.len()) {
                let keys: Vec<_> = both.iter().map(|(c, r, _)| key(p, j, skip, r, &c[j])).collect();
                let mut order: Vec<usize> = (0..both.len()).collect();
                order.sort_by(|&x, &y| compare(&keys[x], &keys[y], desc));
                let mut slots: Vec<Option<(Vec<String>, Value, String)>> = both.into_iter().map(Some).collect();
                both = order.into_iter().filter_map(|k| slots[k].take()).collect();
            }
            a.records = if p.select { both.iter().map(|(c, _, id)| (id.clone(), c.clone())).collect() } else { vec![] };
            let (cells, rows): (Vec<_>, Vec<_>) = both.into_iter().map(|(c, r, _)| (c, r)).unzip();
            let (cells, rows, from) = groups::group(p, &right, cells, rows, &a.folded, a.sort);
            a.ids = from.into_iter().map(|k| k.and_then(|k| a.records.get(k)).map(|r| r.0.clone())).collect();
            PanelData::Table { headers, right, cells, rows }
        }
        PanelData::List(items) => {
            a.total = items.len();
            PanelData::List(items.into_iter().filter(|(l, d, _)| hit(l) || hit(d)).collect())
        }
        other => other,
    }
}

impl Dash {
    pub(super) fn stock_inbox(&self, i: usize) -> bool {
        self.dash.panels.get(i).and_then(|p| p.id.as_deref()) == Some("inbox")
            && crate::agents::stock(&self.dash)
    }

    pub(super) fn inbox_title(&self, i: usize, room: usize) -> Option<String> {
        // The filter bar already gives matches and the original total.
        if self.print || !self.stock_inbox(i) || self.has_filter(i) || self.charts.typing == Some(i) {
            return None;
        }
        let Ok(PanelData::Table { rows, .. }) = &self.panels[i].data else { return None };
        let short = format!("{} · {} total", self.dash.panels[i].title, rows.len());
        if Span::raw(&short).width() > room {
            return None;
        }
        let needs = rows.iter().filter(|row| row["priority"] == "needs_you").count();
        let verb = if needs == 1 { "needs" } else { "need" };
        let full = format!("{short} · {needs} {verb} you");
        Some(if Span::raw(&full).width() <= room { full } else { short })
    }

    /// Evaluate one panel again after its sort or filter changed, keeping the
    /// selected row selected when it is still shown.
    pub(super) fn rearrange(&mut self, i: usize) {
        let p = &self.dash.panels[i];
        let now = p.source.and_then(|s| self.sources[s].now.as_ref()).map(|f| &f.result);
        let ps = &mut self.panels[i];
        let keep = ps.data.as_ref().ok().and_then(|d| d.row(ps.selected));
        ps.data = evaluate(p, now).map(|d| arrange(&mut self.charts.arrange, i, p, d));
        ps.rev = super::next_rev();
        let Ok(d) = &ps.data else { return };
        let len = d.len();
        ps.selected = keep.and_then(|v| (0..len).find(|&k| d.row(k).as_ref() == Some(&v))).unwrap_or(0);
        let view = self.visible.borrow()[i].max(1);
        ps.offset = ps.offset.min(ps.selected).max((ps.selected + 1).saturating_sub(view));
    }

    fn filters(&self, i: usize) -> bool {
        // A compare table's features are few and fixed: nothing to filter.
        self.dash.panels.get(i).is_some_and(|p| matches!(p.kind, Kind::Table | Kind::List | Kind::Tree) && !crate::dash::cards::is_versus(p))
    }

    /// `/`: start typing a filter for the focused table or list.
    pub(super) fn start_filter(&mut self, i: usize) {
        if !self.filters(i) {
            self.status = Some(("nothing to filter in this panel".into(), false));
            return;
        }
        self.charts.arrange.entry(i).or_default();
        self.charts.typing = Some(i);
    }

    /// A key while typing a filter. False hands the key on, typing done.
    pub(super) fn filter_key(&mut self, i: usize, k: KeyEvent) -> bool {
        let a = self.charts.arrange.entry(i).or_default();
        match k.code {
            KeyCode::Esc => {
                a.filter.clear();
                self.charts.typing = None;
            }
            KeyCode::Enter => self.charts.typing = None,
            KeyCode::Backspace => {
                a.filter.pop();
            }
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => a.filter.push(c),
            _ => {
                self.charts.typing = None;
                return false;
            }
        }
        self.rearrange(i);
        true
    }

    /// Whether Esc should clear this panel's filter rather than quit.
    pub(super) fn has_filter(&self, i: usize) -> bool {
        self.charts.arrange.get(&i).is_some_and(|a| !a.filter.is_empty())
    }

    pub(super) fn clear_filter(&mut self, i: usize) {
        if let Some(a) = self.charts.arrange.get_mut(&i) {
            a.filter.clear();
        }
        self.rearrange(i);
    }

    /// Numbers sort high to low first, text A to Z.
    fn numeric(&self, i: usize, j: usize) -> bool {
        matches!(&self.panels[i].data, Ok(PanelData::Table { right, .. }) if right.get(j) == Some(&true))
    }

    fn sort_to(&mut self, i: usize, sort: Option<(usize, bool)>) {
        self.charts.arrange.entry(i).or_default().sort = sort;
        self.rearrange(i);
        let p = &self.dash.panels[i];
        let msg = match sort {
            Some((j, desc)) => {
                let title = p.columns.get(j).map_or("", |c| c.title.as_str());
                let way = match (self.numeric(i, j), desc) {
                    (true, true) => "high to low",
                    (true, false) => "low to high",
                    (false, true) => "Z to A",
                    (false, false) => "A to Z",
                };
                format!("sorted by {title} {} ({way})", if desc { "▼" } else { "▲" })
            }
            None => "unsorted: the source's order".into(),
        };
        self.status = Some((msg, false));
    }

    /// A header click: sort by that column, turn it around, then clear it.
    pub(super) fn sort_column(&mut self, i: usize, j: usize) {
        let cur = self.charts.arrange.get(&i).and_then(|a| a.sort);
        let first = self.numeric(i, j);
        let next = match cur {
            Some((c, d)) if c == j && d == first => Some((j, !d)),
            Some((c, _)) if c == j => None,
            _ => Some((j, first)),
        };
        self.sort_to(i, next);
    }

    /// `s`: each column one way, then the other, then the next column;
    /// after the last, the source's order.
    pub(super) fn sort_next(&mut self, i: usize) {
        if self.dash.panels.get(i).map(|p| p.kind) != Some(Kind::Table) {
            return;
        }
        let n = self.dash.panels[i].columns.len();
        let next = match self.charts.arrange.get(&i).and_then(|a| a.sort) {
            None => Some((0, self.numeric(i, 0))),
            Some((j, d)) if d == self.numeric(i, j) => Some((j, !d)),
            Some((j, _)) if j + 1 < n => Some((j + 1, self.numeric(i, j + 1))),
            Some(_) => None,
        };
        self.sort_to(i, next);
    }

    /// The filter line at the bottom of a table or list; returns the rest.
    pub(super) fn filter_bar(&self, f: &mut Frame, i: usize, r: Rect) -> Rect {
        let typing = self.charts.typing == Some(i);
        let Some(a) = self.charts.arrange.get(&i).filter(|a| typing || !a.filter.is_empty()) else {
            return r;
        };
        if r.height < 2 {
            return r;
        }
        let pal = &self.palette;
        let (shown, total) = self
            .tree_matches(i)
            .unwrap_or((self.panels[i].data.as_ref().map_or(0, PanelData::len), a.total));
        let mut spans = vec![
            Span::styled("/ ", self.st(pal.accent)),
            Span::styled(a.filter.clone(), self.st(pal.text)),
        ];
        if typing {
            spans.push(Span::styled("▏", self.st(pal.accent)));
        }
        spans.push(Span::styled(format!("  {shown} of {total}"), self.st(pal.muted)));
        let hint = if typing { "  Enter keeps · Esc clears" } else { "  Esc clears" };
        if Line::from(spans.clone()).width() + super::charts::cells(&hint) <= r.width as usize {
            spans.push(Span::styled(hint, self.st(pal.muted)));
        }
        f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, r.bottom() - 1, r.width, 1));
        Rect { height: r.height - 1, ..r }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_table(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        headers: &[String],
        right: &[bool],
        cells: &[Vec<String>],
        rows: &[Value],
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let ps = &self.panels[i];
        let n = headers.len();
        if n == 0 {
            return;
        }
        // Grouped: folded groups that hide a blocked or failed row say so
        // in the title.
        let grouped = groups::is_grouped(p);
        if grouped {
            let hidden = self.hidden_waiting(cells, rows);
            self.note_first(f, i, r, self.group_note(&hidden));
        }
        // A data table: its toolbar and footer, and a tick box per row.
        let r = self.data_frame(f, i, r, cells);
        if r.height == 0 {
            return;
        }
        let ticks = self.dash.panels[i].select && r.width > 8;
        let gutter = Rect::new(r.x, r.y, 2 * u16::from(ticks), r.height);
        let r = Rect::new(r.x + gutter.width, r.y, r.width - gutter.width, r.height);
        // The header needs a row under it; without one, rows only.
        let head = r.height >= 3;
        let view = (r.height - u16::from(head)) as usize;
        self.visible.borrow_mut()[i] = view.max(1);
        let offset = ps.offset.min(cells.len().saturating_sub(view));
        let skip = p.rows.as_ref().map_or(0, Vec::len);
        let meter = |j: usize| p.columns.get(j).is_some_and(|c| c.meter);
        let col = |j: usize| p.columns.get(j);
        // Cells after the number: a sparkline, a range, or both.
        let trail = |j: usize| {
            col(j).map_or(0, |c| if c.spark.is_some() { 1 + SPARK } else { 0 } + if c.range { 1 + RANGE } else { 0 })
        };
        let numeric = |j: usize| col(j).is_some_and(|c| c.meter || c.range || c.delta);
        let sort = self.charts.arrange.get(&i).and_then(|a| a.sort);
        let arrow = |j: usize| match sort {
            Some((c, d)) if c == j => if d { " ▼" } else { " ▲" },
            _ => "",
        };
        let chars = super::charts::cells;
        // Meter numbers, each meter's top and each column's widest text: from
        // the data alone, so made once per revision, not per frame or row.
        let prep = self.memo(i, Rect::default(), || {
            let values: Vec<Vec<Option<f64>>> = (0..n)
                .map(|j| {
                    if !numeric(j) {
                        return vec![];
                    }
                    rows.iter().map(|row| to_number(&p.columns[j].expr.at(row, skip)).filter(|v| v.is_finite())).collect()
                })
                .collect();
            let tops: Vec<f64> = values.iter().map(|vs| vs.iter().flatten().fold(0.0f64, |m, v| m.max(*v))).collect();
            let sparks: Vec<Vec<Vec<Option<f64>>>> = (0..n)
                .map(|j| match col(j).and_then(|c| c.spark.as_ref()) {
                    Some(e) => rows.iter().map(|row| crate::dash::cards::series(&e.at(row, skip))).collect(),
                    None => vec![],
                })
                .collect();
            // A range sits on its row's series, else on the column's low to high.
            let ranges: Vec<Vec<Option<f64>>> = (0..n)
                .map(|j| {
                    if !col(j).is_some_and(|c| c.range) {
                        return vec![];
                    }
                    // The column's low and high once, not once a row.
                    let (alo, ahi) = values[j].iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
                    let span = |xs: &[f64], v: f64| {
                        let lo = xs.iter().copied().fold(v, f64::min);
                        let hi = xs.iter().copied().fold(v, f64::max);
                        if hi > lo { (v - lo) / (hi - lo) } else { 0.5 }
                    };
                    let on_all = |v: f64| if ahi > alo { (v - alo) / (ahi - alo) } else { 0.5 };
                    (0..rows.len())
                        .map(|k| {
                            let v = values[j][k]?;
                            let s: Vec<f64> = sparks[j].get(k).map_or(vec![], |s| s[s.len().saturating_sub(SPARK)..].iter().flatten().copied().collect());
                            Some(match Some(s).filter(|s| !s.is_empty()) {
                                Some(s) => span(&s, v),
                                None => on_all(v),
                            })
                        })
                        .collect()
                })
                .collect();
            let spark_text: Vec<Vec<String>> = sparks.iter().map(|rs| rs.iter().map(|s| super::compact::spark_gaps(s, SPARK)).collect()).collect();
            let text_w: Vec<usize> = (0..n)
                .map(|j| cells.iter().map(|c| chars(&c[j])).chain([chars(&headers[j]) + chars(arrow(j))]).max().unwrap_or(1))
                .collect();
            // Each row's old row for an update's flash, and each group's
            // header row: per revision, so a frame looks up, never scans.
            let was_at: Vec<Option<usize>> = match &ps.before {
                Some(PanelData::Table { cells: was, rows: was_rows, .. }) => {
                    let old: HashMap<String, usize> = flash_keys(was, was_rows).into_iter().enumerate().map(|(k, s)| (s, k)).collect();
                    flash_keys(cells, rows).iter().map(|s| old.get(s).copied()).collect()
                }
                _ => vec![],
            };
            let heads: HashMap<String, usize> = match grouped {
                true => (0..cells.len()).filter(|&k| groups::is_head(&cells[k])).map(|k| (groups::key(rows.get(k)), k)).collect(),
                false => HashMap::new(),
            };
            (values, tops, text_w, ranges, spark_text, was_at, heads)
        });
        let (values, tops, text_w, ranges, spark_text) = (&prep.0, &prep.1, &prep.2, &prep.3, &prep.4);
        let (was_at, heads) = (&prep.5, &prep.6);
        // A spark or a range is extra: it shows when the column has room for
        // it, and a narrow table drops it before it drops the column.
        let plain = |j: usize| if meter(j) { text_w[j] + 1 + METER } else if right[j] { text_w[j] } else { text_w[j].min(40) };
        let natural = |j: usize| plain(j) + trail(j);
        let least = |j: usize| if meter(j) { text_w[j] + 2 } else if right[j] { text_w[j] } else { text_w[j].min(8) };
        // Wide enough to read: a column that cannot have this goes, by priority.
        let comfy = |j: usize| if meter(j) || right[j] { plain(j) } else { text_w[j].min(16) };
        // Narrow: columns go by priority, highest number first, then from the right.
        let rank = |j: usize| (p.columns.get(j).map_or(j + 1, |c| c.priority.unwrap_or(j + 1)), j);
        let width = r.width as usize;
        let mut shown: Vec<usize> = (0..n).filter(|&j| !self.column_hidden(i, j)).collect();
        if shown.is_empty() {
            shown.push(0);
        }
        // The wheel sideways skips columns from the left.
        let pan = self.wheel.pan(i).min(shown.len() - 1);
        shown.drain(..pan);
        let could = shown.len() + pan;
        let more = |shown: &[usize]| if shown.len() < n { format!(" +{}", n - shown.len()) } else { String::new() };
        let need = |shown: &[usize], each: &dyn Fn(usize) -> usize| {
            shown.iter().map(|&j| each(j)).sum::<usize>() + GAP * (shown.len() - 1) + chars(&more(shown))
        };
        while shown.len() > 1 && need(&shown, &comfy) > width {
            let drop = *shown.iter().max_by_key(|&&j| rank(j)).expect("more than one");
            shown.retain(|&j| j != drop);
        }
        self.wheel.cols.borrow_mut().insert(i, (could, shown.len()));
        let more = more(&shown);
        let mut w: Vec<usize> = shown.iter().map(|&j| least(j)).collect();
        let mut spare = width.saturating_sub(need(&shown, &least));
        // Every column to a readable width, then to its own; meters first.
        let mut grow: Vec<usize> = (0..shown.len()).collect();
        grow.sort_by_key(|&k| !meter(shown[k]));
        for stage in [&comfy as &dyn Fn(usize) -> usize, &natural] {
            for &k in &grow {
                let add = stage(shown[k]).saturating_sub(w[k]).min(spare);
                w[k] += add;
                spare -= add;
            }
        }
        // What is left goes to the text columns, by their width, so the
        // table spans the panel and numbers line up at the right edge.
        let text: Vec<usize> = (0..shown.len()).filter(|&k| !right[shown[k]] && !meter(shown[k])).collect();
        let weight: usize = text.iter().map(|&k| w[k]).sum();
        if weight > 0 {
            let adds: Vec<usize> = text.iter().map(|&k| spare * w[k] / weight).collect();
            let mut left = spare - adds.iter().sum::<usize>();
            for (&k, add) in text.iter().zip(adds) {
                let one = usize::from(left > 0);
                w[k] += add + one;
                left -= one;
            }
        }
        if shown.len() == 1 {
            w[0] = w[0].min(width);
        }
        let xs: Vec<u16> = w
            .iter()
            .scan(r.x as usize, |x, cw| {
                let at = *x;
                *x += cw + GAP;
                Some(at as u16)
            })
            .collect();
        // The cells a shown column has after its number, and which extras
        // fit there: (width, spark, range); the spark goes in first.
        let extra = |k: usize, j: usize| {
            let room = w[k].saturating_sub(plain(j));
            let c = col(j);
            let spark = c.is_some_and(|c| c.spark.is_some()) && room > SPARK;
            let range = c.is_some_and(|c| c.range) && room >= usize::from(spark) * (1 + SPARK) + 1 + RANGE;
            (usize::from(spark) * (1 + SPARK) + usize::from(range) * (1 + RANGE), spark, range)
        };
        let buf = f.buffer_mut();
        let fit = |s: &str, cw: usize, right: bool| {
            let s = super::charts::trunc(s, cw);
            let pad = " ".repeat(cw.saturating_sub(chars(&s)));
            if right { pad + &s } else { s + &pad }
        };
        if head {
            for (k, &j) in shown.iter().enumerate() {
                let sorted = sort.is_some_and(|(c, _)| c == j);
                let style = self.st(if sorted { pal.accent } else { pal.muted }).add_modifier(Modifier::BOLD);
                let title = format!("{}{}", headers[j], arrow(j));
                // Over the number, not over its spark or range.
                let hw = w[k] - extra(k, j).0;
                buf.set_stringn(xs[k], r.y, fit(&title, hw, right[j]), w[k], style);
                self.hit(Rect::new(xs[k], r.y, w[k] as u16, 1), Hit::Column(i, j));
            }
            if !more.is_empty() {
                let x = r.right().saturating_sub(chars(&more) as u16);
                buf.set_string(x, r.y, &more, self.st(pal.muted));
            }
        }
        let top = r.y + u16::from(head);
        if cells.is_empty() {
            let filter = self.charts.arrange.get(&i).map_or("", |a| a.filter.as_str());
            let msg = if filter.is_empty() { "no rows".to_string() } else { format!("no rows match {filter:?}") };
            buf.set_stringn(r.x, top, msg, width, self.st(pal.muted));
            return;
        }
        let focused = self.picked(i);
        let color = self.panel_color(i);
        // New rows cascade in: those not yet arrived stay blank. The first
        // data enters top down the same way, each spark tracing left to right.
        let arriving = self.arriving(i);
        // On the board's shared entrance clock (motion/enter.rs).
        let entering = self.entrance(i);
        let traced = super::motion::enter::grown(entering);
        let landed = entering.map_or(usize::MAX, |_| super::motion::enter::arrived(view.min(cells.len() - offset), entering));
        // Grouped: a header row, and the order rows arrive in: headers
        // first, then the open groups' rows.
        let head = |k: usize| grouped && groups::is_head(&cells[k]);
        let end = (offset + view).min(cells.len());
        let heads_in = (offset..end).filter(|&k| head(k)).count();
        let order = |k: usize| match grouped {
            false => k - offset,
            true if head(k) => (offset..k).filter(|&x| head(x)).count(),
            true => heads_in + (offset..k).filter(|&x| !head(x)).count(),
        };
        // A group just opened: its rows cascade in, one a frame.
        let tick = self.tick();
        // The opened group's header, its row count and the frames since.
        let opened = self
            .charts
            .arrange
            .get(&i)
            .and_then(|a| a.opened.clone())
            .filter(|_| grouped && !tick.still)
            .and_then(|(g, t0)| {
                let h = *heads.get(&g)?;
                Some((h, groups::counts(rows.get(h)).0, tick.frame.saturating_sub(t0) as usize))
            });
        let unopened = |k: usize| opened.is_some_and(|(h, n, s)| k > h && k <= h + n && k - h - 1 >= s);
        if opened.is_some_and(|(_, n, s)| s < n) {
            self.moving();
        }
        // An update: a changed cell goes bold from its first changed character.
        let was_cells: &[Vec<String>] = match (&ps.before, self.updating(i, self.tick())) {
            (Some(PanelData::Table { cells: was, .. }), Some(_)) => was,
            _ => &[],
        };
        for (k, c) in cells.iter().enumerate().skip(offset).take(view) {
            if arriving.get(k) == Some(&true) || order(k) >= landed || unopened(k) {
                continue;
            }
            let y = top + (k - offset) as u16;
            if ticks && let Some(b) = self.tick_box(i, k) {
                let on = b.starts_with('☑');
                buf.set_stringn(gutter.x, y, b, 2, self.st(if on { pal.text } else { pal.muted }));
                self.hit(Rect::new(gutter.x, y, 2, 1), Hit::Item(i, k));
            }
            let mut row = self.st(pal.text);
            if focused && ps.selected == k {
                row = row.add_modifier(Modifier::REVERSED);
                buf.set_string(r.x, y, " ".repeat(width), row);
            } else if hovered == Some(k) {
                row = row.add_modifier(Modifier::BOLD);
            }
            let reversed = row.add_modifier.contains(Modifier::REVERSED);
            let is_head = head(k);
            if is_head {
                row = row.add_modifier(Modifier::BOLD);
            }
            for (s, &j) in shown.iter().enumerate() {
                // A header: its glyph, its name and its size across the
                // empty cells after it, then its subtotals.
                if is_head && s == 0 {
                    let end = (1..shown.len()).find(|&s2| !c[shown[s2]].is_empty()).map_or(r.right(), |s2| xs[s2].saturating_sub(GAP as u16));
                    let (n, waiting) = groups::counts(rows.get(k));
                    let shut = c[0].starts_with(groups::FOLDED);
                    let glyph_st = if reversed { row } else if shut && waiting > 0 { self.st(pal.bad) } else { self.st(color) };
                    let room = end.saturating_sub(xs[0]) as usize;
                    let glyph = if shut { groups::FOLDED } else { groups::OPEN };
                    let x1 = buf.set_stringn(xs[0], y, glyph, room, glyph_st).0;
                    let room = room.saturating_sub((x1 - xs[0]) as usize);
                    let x2 = buf.set_stringn(x1, y, super::charts::trunc(groups::name(c), room), room, row).0;
                    let size = format!("  {n} {}", if n == 1 { "row" } else { "rows" });
                    let left = room.saturating_sub((x2 - x1) as usize);
                    if chars(&size) <= left {
                        buf.set_stringn(x2, y, size, left, if reversed { row } else { self.st(pal.muted) });
                    }
                    continue;
                }
                if is_head && c[j].is_empty() {
                    continue;
                }
                let (tw, has_spark, has_range) = extra(s, j);
                let (x, cw) = (xs[s], w[s] - tw);
                // A change takes its tone: up good, down bad, none muted.
                let row = match values[j].get(k).copied().flatten().filter(|_| col(j).is_some_and(|c| c.delta)) {
                    Some(v) if !reversed => self.st(if v > 0.0 { pal.good } else if v < 0.0 { pal.bad } else { pal.muted }).patch(Style::default().add_modifier(row.add_modifier)),
                    _ => row,
                };
                let num_w = match values[j].get(k).copied().flatten().filter(|_| meter(j)) {
                    Some(_) => cw - cw.saturating_sub(text_w[j] + 1).min(METER) - usize::from(cw.saturating_sub(text_w[j] + 1).min(METER) > 0),
                    None => cw,
                };
                let num_x = x + (cw - num_w) as u16;
                match values[j].get(k).copied().flatten().filter(|_| meter(j)) {
                    Some(v) => {
                        let top_v = self.charts.arrange.get(&i).and_then(|a| a.tops.get(j).copied().flatten()).unwrap_or(tops[j]);
                        let bar = cw.saturating_sub(text_w[j] + 1).min(METER);
                        let (fill, track) = crate::motion::meter_text(if top_v > 0.0 { v / top_v } else { 0.0 }, bar);
                        let num = fit(&c[j], cw - bar - usize::from(bar > 0), true);
                        let (fill_st, track_st) = if row.add_modifier.contains(Modifier::REVERSED) {
                            (row, row)
                        } else {
                            (self.st(color), self.st(pal.line))
                        };
                        let x2 = buf.set_stringn(x, y, &fill, bar, fill_st).0;
                        buf.set_stringn(x2, y, &track, bar.saturating_sub((x2 - x) as usize), track_st);
                        buf.set_stringn(x + bar as u16 + u16::from(bar > 0), y, num, cw, row);
                    }
                    None => {
                        buf.set_stringn(x, y, fit(&c[j], cw, right[j]), cw, row);
                    }
                }
                // Numbers go through the shared gate, which counts them and
                // holds them all still when most changed at once. Words, and
                // a group's subtotals (the news), flash as they change.
                let was = was_at.get(k).copied().flatten().and_then(|o| was_cells.get(o)).and_then(|o| o.get(j));
                let text = super::charts::trunc(&c[j], num_w);
                let same = match was {
                    Some(was) if right[j] && !is_head => self.flash_from(i, Some(was.as_str()), &c[j]),
                    Some(was) => (*was != c[j]).then(|| was.chars().zip(text.chars()).take_while(|(a, b)| a == b).count()),
                    None => None,
                };
                if let Some(same) = same {
                    let head: String = text.chars().take(same).collect();
                    let tail: String = text.chars().skip(same).collect();
                    let start = if right[j] { num_x as usize + num_w - chars(&text) } else { num_x as usize };
                    // A header is bold already: its subtotal flashes in the
                    // panel's colour too.
                    let st = if is_head && !reversed { self.st(color).add_modifier(Modifier::BOLD) } else { row.add_modifier(Modifier::BOLD) };
                    buf.set_stringn((start + chars(&head)) as u16, y, &tail, num_w, st);
                }
                // After the number: the row's sparkline, its last point marked,
                // then where the number sits in its range.
                let mut tx = x + cw as u16;
                if let Some(sp) = spark_text[j].get(k).filter(|t| !t.is_empty() && has_spark) {
                    let n = sp.chars().count();
                    let shown_n = ((n as f64 * traced).ceil() as usize).min(n);
                    let head: String = sp.chars().take(shown_n.min(n - 1)).collect();
                    let (st_head, st_last) =
                        if reversed { (row, row) } else { (self.st(pal.muted), self.st(color).add_modifier(Modifier::BOLD)) };
                    let pad = SPARK - n;
                    let x2 = buf.set_stringn(tx + 1 + pad as u16, y, &head, SPARK, st_head).0;
                    if shown_n == n {
                        buf.set_stringn(x2, y, sp.chars().last().map(String::from).unwrap_or_default(), 1, st_last);
                    }
                }
                if has_spark {
                    tx += 1 + SPARK as u16;
                }
                if let Some(pos) = ranges[j].get(k).copied().flatten().filter(|_| has_range && entering.is_none()) {
                    let (a, dot, b) = range_text(pos, RANGE);
                    let (line, mark) = if reversed { (row, row) } else { (self.st(pal.line), self.st(color)) };
                    let x2 = buf.set_stringn(tx + 1, y, &a, RANGE, line).0;
                    let x3 = buf.set_stringn(x2, y, &dot, 1, mark).0;
                    buf.set_stringn(x3, y, &b, RANGE, line);
                }
            }
            self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, k));
        }
    }
}

impl Dash {
    /// The sparklines of a table row, for its one-line form: " ▁▃▅█".
    pub(super) fn row_sparks(&self, i: usize, row: Option<&Value>) -> Vec<Span<'static>> {
        let p = &self.dash.panels[i];
        let skip = p.rows.as_ref().map_or(0, Vec::len);
        let Some(row) = row else { return vec![] };
        p.columns
            .iter()
            .filter_map(|c| c.spark.as_ref())
            .map(|e| crate::dash::cards::series(&e.at(row, skip)))
            .filter(|s| s.iter().any(Option::is_some))
            .map(|s| Span::styled(format!(" {}", super::compact::spark_gaps(&s, SPARK)), self.st(self.palette.muted)))
            .collect()
    }

    /// A spark table row's hover: each series' first, low, high and last.
    pub(super) fn spark_caption(&self, i: usize, d: &PanelData, item: usize) -> Option<String> {
        let PanelData::Table { rows, .. } = d else { return None };
        let p = &self.dash.panels[i];
        let skip = p.rows.as_ref().map_or(0, Vec::len);
        let parts: Vec<String> = p
            .columns
            .iter()
            .filter_map(|c| {
                let all = crate::dash::cards::series(&c.spark.as_ref()?.at(rows.get(item)?, skip));
                let s: Vec<f64> = all.iter().flatten().copied().collect();
                let (first, last) = (*s.first()?, *s.last()?);
                let lo = s.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = s.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let f = |v: f64| crate::dash::mapping::fmt_num(v, &c.fmt);
                let gaps = all.len() - s.len();
                let gaps = match gaps {
                    0 => String::new(),
                    1 => " · 1 gap".into(),
                    n => format!(" · {n} gaps"),
                };
                Some(format!("{} trend first {} · low {} · high {} · last {}{gaps}", c.title, f(first), f(lo), f(hi), f(last)))
            })
            .collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::spec::Dashboard;
    use crate::dash::ui::{Effect, Fetched};
    use crate::theme::{Palette, Preset};
    use crossterm::event::{KeyEventKind, KeyEventState, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::{Terminal, backend::TestBackend};

    const SPEC: &str = r#"
title = "t"
[[source]]
id = "hosts"
file = "hosts.json"
[[panel]]
title = "hosts"
source = "hosts"
kind = "table"
columns = [
  { path = "hosts[].name", title = "Host" },
  { path = "hosts[].cpu", title = "CPU", format = "number", suffix = "%", meter = true },
  { path = "hosts[].note", title = "Note", priority = 9 },
  { path = "hosts[].region", title = "Region" },
]
"#;

    fn dash() -> Dash {
        let data = serde_json::json!({"hosts": [
            {"name": "web-10", "cpu": 12, "note": "steady", "region": "eu"},
            {"name": "web-2", "cpu": 88, "note": "hot after the deploy", "region": "us"},
            {"name": "db-1", "note": "no reading", "region": "us"},
            {"name": "api-1", "cpu": 40, "note": "steady", "region": "eu"},
        ]});
        let mut d = Dash::new(Dashboard::parse(SPEC).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        let result = serde_json::json!({"content": [{"type": "text", "text": data.to_string()}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
        // At rest: these tests read rows, not the rows' entrance.
        d.hold_still();
        d
    }

    fn draw(d: &Dash, w: u16, h: u16) -> (Terminal<TestBackend>, String) {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw_panel(f, 0, f.area())).unwrap();
        let buf = t.backend().buffer().clone();
        let s = (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>()).collect::<Vec<_>>().join("\n");
        (t, s)
    }

    fn press(d: &mut Dash, code: KeyCode) -> Option<Effect> {
        d.key(KeyEvent { code, modifiers: KeyModifiers::NONE, kind: KeyEventKind::Press, state: KeyEventState::NONE })
    }

    #[test]
    fn inbox_title_counts_all_priorities_before_scrolling() {
        let mut board = crate::agents::board(None, true).unwrap();
        let inbox = Dashboard::parse(include_str!("../../agents-inbox.toml")).unwrap();
        board.panels = inbox.panels;
        let mut d = Dash::new(board, Palette::preset(Preset::Terminal), vec![]);
        let data = serde_json::json!({"coverage": {"scanned": 9}, "inbox": [
            {"id":"a", "display":"alpha", "priority":"waiting", "label":"Waiting"},
            {"id":"b", "display":"bravo", "priority":"possible"},
            {"id":"c", "display":"charlie", "priority":"needs_you"}
        ]});
        let result = serde_json::json!({"content": [{"type": "text", "text": data.to_string()}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
        d.hold_still();
        let (_, s) = draw(&d, 36, 4);
        assert!(s.starts_with("╭ Inbox · 3 total · 1 needs you "), "{s}");
        assert!(!s.contains("charlie"));
        let (_, s) = draw(&d, 24, 6);
        assert!(s.starts_with("╭ Inbox · 3 total ─"), "{s}");
        d.dash.panels[0].title = "Redacted inbox".into();
        assert!(draw(&d, 36, 6).1.starts_with("╭ Redacted inbox · 3 total ─"));
        for code in [KeyCode::Char('/'), KeyCode::Char('b'), KeyCode::Enter] {
            press(&mut d, code);
        }
        let (_, s) = draw(&d, 54, 8);
        assert!(s.contains("1 of 3") && !s.contains("total"), "{s}");
        press(&mut d, KeyCode::Esc);
        assert!(draw(&d, 54, 8).1.contains("3 total · 1 needs you"));
        d.print = true;
        assert!(!draw(&d, 54, 8).1.contains("total"));
        d.print = false;
        d.dash.spec = "custom.toml".into();
        assert!(!draw(&d, 54, 8).1.contains("total"));
    }

    fn first_cells(d: &Dash) -> Vec<String> {
        let Ok(PanelData::Table { cells, .. }) = &d.panels[0].data else { panic!("a table") };
        cells.iter().map(|c| c[0].clone()).collect()
    }

    #[test]
    fn sorts_numbers_and_names_and_keeps_empty_cells_last() {
        assert_eq!(natural("web-2", "web-10"), Ordering::Less);
        assert_eq!(natural("a01", "a1"), Ordering::Equal);
        let mut d = dash();
        d.sort_column(0, 1);
        assert_eq!(first_cells(&d), ["web-2", "api-1", "web-10", "db-1"]);
        assert_eq!(d.status.as_ref().unwrap().0, "sorted by CPU ▼ (high to low)");
        d.sort_column(0, 1);
        assert_eq!(first_cells(&d), ["web-10", "api-1", "web-2", "db-1"]);
        d.sort_column(0, 0);
        assert_eq!(first_cells(&d), ["api-1", "db-1", "web-2", "web-10"]);
        let p = &d.dash.panels[0];
        let skip = p.rows.as_ref().map_or(0, Vec::len);
        let Ok(PanelData::Table { rows, .. }) = &d.panels[0].data else { panic!() };
        assert_eq!(key(p, 0, skip, &rows[0], "▲ Api-1"), Some(Err("api-1".into())), "a leading glyph is not sorted on");
        assert_eq!(key(p, 1, skip, &rows[0], "40%"), Some(Ok(Num::Int(40))));
        assert_eq!(key(p, 1, skip, &rows[3], ""), None);
    }

    /// Review finding 13: a decimal comma, NaN and integers past 2^53.
    #[test]
    fn numbers_sort_exactly_and_malformed_ones_sort_as_text() {
        let spec = "title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[panel]]\ntitle = \"Pay\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [{ path = \"r[].name\", title = \"Name\" }, { path = \"r[].amount\", title = \"Amount\" }]\n";
        let mut d = Dash::new(Dashboard::parse(spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        let data = r#"{"r": [{"name": "big3", "amount": 9007199254740993}, {"name": "big2", "amount": 9007199254740992},
            {"name": "ten", "amount": 10}, {"name": "comma", "amount": "2,5"}, {"name": "nan", "amount": "NaN"},
            {"name": "thousands", "amount": "1,204.5"}]}"#;
        let result = serde_json::json!({"content": [{"type": "text", "text": data}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
        d.hold_still();
        d.sort_column(0, 1);
        assert_eq!(first_cells(&d), ["big3", "big2", "thousands", "ten", "nan", "comma"], "high to low, words after");
        d.sort_column(0, 1);
        assert_eq!(first_cells(&d), ["ten", "thousands", "big2", "big3", "comma", "nan"], "low to high, words after");
        assert_eq!(crate::dash::mapping::to_number(&serde_json::json!("2,5")), None);
        assert_eq!(crate::dash::mapping::to_number(&serde_json::json!("1,234,567.5")), Some(1234567.5));
    }

    #[test]
    fn s_walks_the_columns_and_back_to_the_source_order() {
        let mut d = dash();
        let mut seen = vec![];
        for _ in 0..9 {
            press(&mut d, KeyCode::Char('s'));
            seen.push(d.charts.arrange[&0].sort);
        }
        assert_eq!(&seen[..3], [Some((0, false)), Some((0, true)), Some((1, true))]);
        assert_eq!(seen[8], None);
        assert_eq!(first_cells(&d), ["web-10", "web-2", "db-1", "api-1"]);
    }

    #[test]
    fn slash_filters_rows_and_esc_clears_but_never_quits() {
        let mut d = dash();
        d.select(0, 3);
        press(&mut d, KeyCode::Char('/'));
        for c in "STEADY".chars() {
            press(&mut d, KeyCode::Char(c));
        }
        assert_eq!(first_cells(&d), ["web-10", "api-1"]);
        assert_eq!(d.panels[0].selected, 1, "the selected row stays selected");
        assert_eq!(d.charts.arrange[&0].tops[1], Some(88.0), "meters keep the unfiltered scale");
        let (_, s) = draw(&d, 60, 12);
        assert!(s.contains("/ STEADY▏  2 of 4  Enter keeps"), "{s}");
        press(&mut d, KeyCode::Enter);
        assert!(draw(&d, 60, 12).1.contains("/ STEADY  2 of 4  Esc clears"));
        assert!(press(&mut d, KeyCode::Esc).is_none(), "the first Esc clears the filter");
        assert_eq!(first_cells(&d).len(), 4);
        assert!(press(&mut d, KeyCode::Esc).is_none(), "a second Esc never quits");
        press(&mut d, KeyCode::Char('/'));
        press(&mut d, KeyCode::Char('z'));
        assert!(draw(&d, 60, 12).1.contains("no rows match \"z\""));
    }

    #[test]
    fn three_header_clicks_sort_reverse_and_restore_source_order() {
        let mut d = dash();
        let source = first_cells(&d);
        for (arrow, order) in [
            ("CPU ▼", ["web-2", "api-1", "web-10", "db-1"]),
            ("CPU ▲", ["web-10", "api-1", "web-2", "db-1"]),
        ] {
            let (t, _) = draw(&d, 60, 12);
            let at = super::super::tests::board_hit(&d, &t, Hit::Column(0, 1));
            d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: at.0, row: at.1, modifiers: KeyModifiers::NONE });
            assert!(draw(&d, 60, 12).1.contains(arrow));
            assert_eq!(first_cells(&d), order);
        }
        let (t, _) = draw(&d, 60, 12);
        let (column, row) = super::super::tests::board_hit(&d, &t, Hit::Column(0, 1));
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column, row, modifiers: KeyModifiers::NONE });
        assert_eq!(first_cells(&d), source, "the third click restores source order");
        assert_eq!(d.charts.arrange[&0].sort, None);
    }

    #[test]
    fn header_clicks_sort_and_narrow_tables_hide_low_priority_columns() {
        let mut d = dash();
        let (t, s) = draw(&d, 60, 12);
        assert!(s.contains("Host") && s.contains("Note") && s.contains("Region"), "{s}");
        assert!(s.contains("88%") && s.contains('█'), "meters keep the number: {s}");
        let buf = t.backend().buffer();
        let y = (0..12).find(|&y| (0..60).map(|x| buf[(x, y)].symbol()).collect::<String>().contains("CPU")).unwrap();
        let x = (0..60).find(|&x| buf[(x, y)].symbol() == "C").unwrap();
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
        assert_eq!(first_cells(&d)[0], "web-2");
        assert!(draw(&d, 60, 12).1.contains("CPU ▼"));
        // 30 wide: Note (priority 9) goes first, and the header says so.
        let (_, s) = draw(&d, 30, 8);
        assert!(!s.contains("Note") && s.contains("Host") && s.contains("+"), "{s}");
        for (w, h) in [(30, 6), (60, 20), (160, 40), (8, 4)] {
            let (_, s) = draw(&d, w, h);
            assert!(w < 20 || s.contains("web-2"), "{w}x{h}:\n{s}");
        }
        // Three rows: core's compact line, the row count and the selected row.
        assert!(draw(&d, 20, 3).1.contains("4 rows"));
    }
}
