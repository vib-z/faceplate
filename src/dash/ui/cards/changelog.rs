//! A changelog: a rail of entries newest first, each a header with its age,
//! its title, its notes in Markdown (the first lines; Enter opens it all),
//! and an incident's stages.

use std::{collections::HashMap, rc::Rc};

use a2ui_tui::wrap::web::{Layout, LogicalAddress};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use super::super::motion::State;
use super::super::motion::enter;
use super::super::{Dash, Hit, Popup, markdown};
use super::cells as width;
use crate::dash::cards::Card;
use crate::dash::cards::changelog::{Entry, STAGES};
use crate::dash::model::PanelData;

/// Note lines an entry shows in the list.
const NOTES: usize = 3;

#[cfg(test)]
thread_local! {
    static ADDRESS_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static ADDRESS_PROJECTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A rendered line in lines of at most `w` cells, broken between words, a
/// bullet's text hanging under its first word. A word longer than a line
/// is cut.
fn wrap(l: Line<'static>, w: usize) -> Vec<Line<'static>> {
    let cells: Vec<(char, Style)> = l.spans.iter().flat_map(|s| s.content.chars().map(move |c| (c, s.style))).collect();
    if cells.len() <= w {
        return vec![l];
    }
    let lead = cells.iter().take_while(|c| c.0 == ' ').count();
    let marker = cells[lead..].iter().take_while(|c| c.0 != ' ').count();
    let hang = if marker <= 3 { lead + marker + 1 } else { lead };
    let hang = if hang * 2 > w { 0 } else { hang };
    let pad = || vec![(' ', Style::default()); hang];
    let mut out = vec![];
    let mut line = vec![];
    let mut k = 0;
    while k < cells.len() {
        let mut end = k;
        while end < cells.len() && cells[end].0 == ' ' {
            end += 1;
        }
        while end < cells.len() && cells[end].0 != ' ' {
            end += 1;
        }
        let word = &cells[k..end];
        if line.len() > hang && line.len() + word.len() > w {
            out.push(std::mem::replace(&mut line, pad()));
            line.extend(word.iter().skip_while(|c| c.0 == ' '));
        } else {
            line.extend_from_slice(word);
        }
        while line.len() > w {
            let rest = line.split_off(w);
            out.push(std::mem::replace(&mut line, pad()));
            line.extend(rest);
        }
        k = end;
    }
    if line.len() > hang {
        out.push(line);
    }
    out.into_iter()
        .map(|cs| {
            let mut spans: Vec<Span<'static>> = vec![];
            for (c, st) in cs {
                match spans.last_mut() {
                    Some(s) if s.style == st => s.content.to_mut().push(c),
                    _ => spans.push(Span::styled(c.to_string(), st)),
                }
            }
            Line::from(spans)
        })
        .collect()
}

/// A drawn row: its spans after the rail, the entry it belongs to, and
/// whether it is the entry's header.
struct Row {
    spans: Vec<Span<'static>>,
    entry: usize,
    head: bool,
}

#[derive(Default)]
pub(in crate::dash::ui) struct LayoutCache {
    // One width for measurement, one for painting, per panel.
    panels: HashMap<(usize, bool), CachedLayout>,
}

struct CachedLayout {
    rev: u64,
    width: u16,
    layout: Rc<ChangelogLayout>,
}

#[derive(Default)]
struct ChangelogLayout {
    rows: Vec<Row>,
    addresses: Vec<LogicalAddress>,
    notes: Vec<Vec<String>>,
}

impl Dash {
    fn changelog(&self, i: usize) -> Option<&Vec<Entry>> {
        match &self.panels[i].data {
            Ok(PanelData::Card(Card::Changelog(e))) => Some(e),
            _ => None,
        }
    }

    fn changelog_before(&self, i: usize) -> Option<&Vec<Entry>> {
        match &self.panels[i].before {
            Some(PanelData::Card(Card::Changelog(e))) => Some(e),
            _ => None,
        }
    }

    /// An incident's stages: those reached in text, the current one bold,
    /// those to come muted; narrow, the current one and how far along.
    fn stages(&self, e: &Entry, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let Some(at) = e.stage() else {
            return e.status.iter().map(|s| Span::styled(s.clone(), self.st(pal.muted))).collect();
        };
        let full = STAGES.join(" → ");
        if width(&full) > w {
            let tone = if e.open() { pal.warn } else { pal.good };
            return vec![Span::styled(STAGES[at].to_string(), self.st(tone).add_modifier(Modifier::BOLD)), Span::styled(format!(" {}/{}", at + 1, STAGES.len()), self.st(pal.muted))];
        }
        let mut out = vec![];
        for (k, s) in STAGES.iter().enumerate() {
            if k > 0 {
                out.push(Span::styled(" → ", self.st(if k <= at { pal.line } else { pal.muted })));
            }
            let st = match k.cmp(&at) {
                std::cmp::Ordering::Less => self.st(pal.text),
                std::cmp::Ordering::Equal => self.st(if e.open() { pal.warn } else { pal.good }).add_modifier(Modifier::BOLD),
                std::cmp::Ordering::Greater => self.st(pal.muted),
            };
            out.push(Span::styled(s.to_string(), st));
        }
        out
    }

    fn changelog_head(&self, x: &Entry, w: usize, color: Color) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let now = self.wall();
        // The header drops its age, then its tag, then its day.
        let parts = x.head_parts(now);
        let age = x.at.map(|t| crate::views::ago(now - t)).unwrap_or_default();
        let tagged = x.tag.is_some();
        let mut forms = vec![];
        for n in (1..=parts.len()).rev() {
            forms.push((n, true));
            forms.push((n, false));
        }
        let fits = |&(n, aged): &(usize, bool)| {
            let head = width(&parts[..n].join(" · "));
            if aged {
                !age.is_empty() && head + 2 + width(&age) <= w
            } else {
                head <= w
            }
        };
        let (n, aged) = forms.iter().copied().find(fits).unwrap_or((1, false));
        let mut spans = vec![];
        for (j, p) in parts[..n].iter().enumerate() {
            if j > 0 {
                spans.push(Span::styled(" · ", self.st(pal.line)));
            }
            let st = match j {
                0 => self.st(pal.text).add_modifier(Modifier::BOLD),
                _ if tagged && j + 1 == parts.len() => self.st(color).add_modifier(Modifier::BOLD),
                _ => self.st(pal.muted),
            };
            spans.push(Span::styled(
                if n == 1 {
                    super::super::charts::trunc(p, w)
                } else {
                    p.clone()
                },
                st,
            ));
        }
        if aged {
            let gap = w - spans.iter().map(Span::width).sum::<usize>() - width(&age);
            spans.push(Span::styled(
                format!("{}{age}", " ".repeat(gap)),
                self.st(pal.muted),
            ));
        }
        spans
    }

    /// The rows of every entry, rail excluded: `notes` lines of each one's
    /// notes at most. Headers get their current age when painted.
    fn changelog_rows(
        &self,
        e: &[Entry],
        inner_width: u16,
        notes: usize,
        collect_web: bool,
    ) -> ChangelogLayout {
        let w = usize::from(inner_width);
        let pal = &self.palette;
        let mut result = ChangelogLayout::default();
        let out = &mut result.rows;
        for (k, x) in e.iter().enumerate() {
            out.push(Row {
                spans: vec![],
                entry: k,
                head: true,
            });
            if x.version.is_some()
                && let Some(t) = &x.title
            {
                out.push(Row {
                    spans: vec![Span::styled(
                        super::super::charts::trunc(t, w),
                        self.st(pal.text),
                    )],
                    entry: k,
                    head: false,
                });
            }
            if x.stage().is_some() || x.status.is_some() {
                out.push(Row {
                    spans: self.stages(x, w),
                    entry: k,
                    head: false,
                });
            }
            // Notes wrap; their blank lines are for the whole entry.
            let mut layout = if collect_web {
                Layout::default()
            } else {
                Layout::untracked()
            };
            let (lines, noted) = markdown::capture_notes(|| {
                markdown::render_for_layout(&x.body, pal, inner_width, &mut layout)
            });
            result.notes.push(noted);
            let mut lines: Vec<_> = lines
                .into_iter()
                .filter(|l| l.width() > 0 && !l.spans.iter().all(|s| s.content.trim().is_empty()))
                .flat_map(|l| wrap(l, w))
                .collect();
            let laid_out = layout.finish_logical(&mut lines);
            #[cfg(test)]
            ADDRESS_BUILDS.set(ADDRESS_BUILDS.get() + laid_out.len());
            let n = lines.len();
            let shown = if n > notes {
                notes.saturating_sub(1)
            } else {
                notes
            };
            for mut address in laid_out {
                address.parts.retain_mut(|part| {
                    if part.y >= shown {
                        address.complete = false;
                        return false;
                    }
                    part.y += out.len();
                    true
                });
                if !address.parts.is_empty() {
                    result.addresses.push(address);
                }
            }
            for line in lines.into_iter().take(shown) {
                out.push(Row {
                    spans: line.spans,
                    entry: k,
                    head: false,
                });
            }
            if n > notes {
                let more = n - notes.saturating_sub(1);
                out.push(Row {
                    spans: vec![Span::styled(
                        format!("… {more} more {}", if more == 1 { "line" } else { "lines" }),
                        self.st(pal.muted),
                    )],
                    entry: k,
                    head: false,
                });
            }
            if k + 1 < e.len() {
                out.push(Row {
                    spans: vec![],
                    entry: k,
                    head: false,
                });
            }
        }
        result
    }

    fn changelog_layout(
        &self,
        i: usize,
        e: &[Entry],
        width: u16,
        collect_web: bool,
    ) -> Rc<ChangelogLayout> {
        let rev = self.panels[i].rev;
        let key = (i, collect_web);
        let mut cache = self.changelog_layouts.borrow_mut();
        if let Some(cached) = cache.panels.get(&key)
            && cached.rev == rev
            && cached.width == width
        {
            return cached.layout.clone();
        }
        let layout = Rc::new(self.changelog_rows(e, width, NOTES, collect_web));
        cache.panels.insert(
            key,
            CachedLayout {
                rev,
                width,
                layout: layout.clone(),
            },
        );
        layout
    }

    pub(in crate::dash::ui) fn changelog_height(&self, i: usize, e: &[Entry]) -> u16 {
        self.changelog_layout(i, e, 60, false)
            .rows
            .len()
            .saturating_add(2)
            .clamp(5, 24) as u16
    }

    pub(in crate::dash::ui) fn draw_changelog(&self, f: &mut Frame, i: usize, r: Rect, e: &[Entry], color: Color, hovered: Option<usize>) {
        let pal = &self.palette;
        let ps = &self.panels[i];
        let (w, h) = (r.width as usize, r.height as usize);
        if e.is_empty() || h == 0 || w < 4 {
            return self.quiet(f, r, "no entries yet");
        }
        let sel = ps.selected.min(e.len() - 1);
        let mut printed;
        let cached;
        let layout = if self.print {
            // Printed: the newest entries in full, then a count of the rest.
            printed = self.changelog_rows(e, r.width - 2, usize::MAX, false);
            let rows = &mut printed.rows;
            if rows.len() > h {
                // Entries whose every row fits above the count line.
                let fit = (0..e.len())
                    .take_while(|&k| {
                        rows.iter()
                            .rposition(|r| r.entry == k && (r.head || !r.spans.is_empty()))
                            .is_some_and(|last| last < h - 1)
                    })
                    .count()
                    .max(1);
                let rest = e.len().saturating_sub(fit);
                rows.retain(|r| r.entry < fit);
                rows.truncate(h - usize::from(rest > 0));
                if rows.last().is_some_and(|r| !r.head && r.spans.is_empty()) {
                    rows.pop();
                }
                if rest > 0 {
                    rows.push(Row {
                        spans: vec![Span::styled(format!("+{rest} older"), self.st(pal.muted))],
                        entry: e.len(),
                        head: false,
                    });
                }
            }
            &printed
        } else {
            cached = self.changelog_layout(i, e, r.width - 2, true);
            &cached
        };
        let rows = &layout.rows;
        let addresses = &layout.addresses;
        // The rows from the selected entry's when it would end below.
        let first = rows.iter().position(|r| r.entry == sel).unwrap_or(0);
        let last = rows.iter().rposition(|r| r.entry == sel).unwrap_or(0);
        let top = if last < h { 0 } else { first.min(rows.len().saturating_sub(h)) };
        // In: the rail traces down and the entries arrive along it. An
        // update: a new entry opens at the top, two rows a frame.
        let reach = match self.entrance(i) {
            Some(u) => (enter::grown(Some(u)) * h as f64).ceil() as usize,
            None => usize::MAX,
        };
        // Notes are laid out in row order. Keep records that straddle
        // either edge so their painted parts still reserve their cells.
        let bottom = top + h.min(reach);
        let first_visible = addresses.partition_point(|a| a.parts.last().unwrap().y < top);
        let addresses = &addresses[first_visible..];
        let addresses = &addresses[..addresses.partition_point(|a| a.parts[0].y < bottom)];
        let tick = self.tick();
        let since = self.since(i, tick);
        let before = self.changelog_before(i);
        let fresh = |x: &Entry| before.is_some_and(|b| !b.iter().any(|o| o.key() == x.key()));
        let new_rows = rows.iter().filter(|r| r.entry < e.len() && fresh(&e[r.entry])).count();
        let opened = match since {
            Some(s) if new_rows > 0 && (s as usize + 1) * 2 < new_rows => {
                self.moving();
                (s as usize + 1) * 2
            }
            _ => usize::MAX,
        };
        let mut seen_new = 0;
        let mut noted_entry = None;
        let buf = f.buffer_mut();
        let mut y = r.y;
        let mut painted = if addresses.is_empty() {
            vec![]
        } else {
            vec![None; h]
        };
        for (dy, row) in rows.iter().enumerate().skip(top).take(h) {
            if dy - top >= reach {
                break;
            }
            let x = row.entry.min(e.len() - 1);
            if row.entry < e.len() && fresh(&e[x]) {
                seen_new += 1;
                if seen_new > opened {
                    continue;
                }
            }
            // The rail: a dot at each header, a line between them.
            if row.entry < e.len() {
                let (g, st) = if row.head {
                    let entry = &e[x];
                    // A newly opened incident pulses once: bold, hollow,
                    // then steady, 0.4 s a step.
                    let pulse = since.filter(|&s| fresh(entry) && entry.open() && s < 8);
                    match (entry.open(), entry.stage()) {
                        (true, _) if pulse.is_some() => {
                            self.moving();
                            if pulse < Some(4) { ("▲", self.st(pal.warn).add_modifier(Modifier::BOLD)) } else { ("△", self.st(pal.warn)) }
                        }
                        (true, _) => ("▲", self.st(pal.warn)),
                        (false, Some(_)) => ("✓", self.st(pal.good)),
                        _ => ("●", self.st(color)),
                    }
                } else if x + 1 < e.len() {
                    ("│", self.st(pal.line))
                } else {
                    (" ", Style::default())
                };
                buf.set_string(r.x, y, g, st);
            }
            let mut line = Line::from(if row.head {
                self.changelog_head(&e[x], w - 2, color)
            } else {
                row.spans.clone()
            });
            if row.head && self.picked(i) && x == sel {
                line = line.patch_style(Style::default().add_modifier(Modifier::REVERSED));
            } else if row.head && hovered == Some(x) {
                line = line.patch_style(Style::default().add_modifier(Modifier::BOLD));
            }
            buf.set_line(r.x + 2, y, &line, r.width - 2);
            if row.entry < e.len() {
                if noted_entry != Some(x) && !row.head && !row.spans.is_empty() {
                    markdown::note_again(&layout.notes[x]);
                    noted_entry = Some(x);
                }
                if let Some(painted_row) = painted.get_mut(dy - top) {
                    *painted_row = Some(y);
                }
                self.hit(Rect::new(r.x, y, r.width, 1), Hit::Item(i, x));
            }
            y += 1;
        }
        let owner = self.link_box();
        for address in addresses {
            #[cfg(test)]
            ADDRESS_PROJECTIONS.set(ADDRESS_PROJECTIONS.get() + 1);
            let projected = address.project(|part| {
                let y = (*painted.get(part.y.checked_sub(top)?)?)?;
                let remaining = usize::from(r.width - 2).checked_sub(part.x)?;
                let width = part.width.min(remaining);
                (width > 0).then(|| {
                    Rect::new(
                        r.x.saturating_add(2).saturating_add(part.x as u16),
                        y,
                        width as u16,
                        1,
                    )
                })
            });
            if let Some(address) = projected {
                markdown::note_web(owner, address);
            }
        }
    }

    /// Enter: the whole entry, its notes as written.
    pub(in crate::dash::ui) fn changelog_enter(&mut self, i: usize) -> bool {
        let Some(e) = self.changelog(i) else { return false };
        let Some(x) = e.get(self.panels[i].selected) else { return false };
        let mut lines = vec![];
        if let Some(d) = x.date() {
            lines.push(d);
        }
        if x.version.is_some()
            && let Some(t) = &x.title
        {
            lines.push(t.clone());
        }
        if let Some(s) = &x.status {
            lines.push(format!("status: {s}"));
        }
        lines.push(String::new());
        lines.extend(x.body.lines().map(|l| crate::translate::clean(l).to_string()));
        let title = x.head(self.wall());
        self.popup = Some(Popup::Detail { title, lines, scroll: 0, panel: Some(i) });
        true
    }

    /// Hover: `v4.2 · Sat 5 Dec 2026 · 6 changes · 1d ago`.
    pub(in crate::dash::ui) fn changelog_caption(&self, e: &[Entry], k: usize) -> Option<String> {
        let c = crate::dash::cards::changelog::caption(e, k)?;
        Some(match e.get(k)?.at {
            Some(t) => format!("{c} · {}", crate::views::ago(self.wall() - t)),
            None => c,
        })
    }

    /// One line: `v4.2 · 5 Dec · 6 changes · 1d ago`, or an open incident
    /// first. Whole parts only.
    pub(in crate::dash::ui) fn changelog_line(&self, e: &[Entry], w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let Some(x) = e.iter().find(|x| x.open()).or(e.first()) else {
            return vec![Span::styled("no entries yet", self.st(pal.muted))];
        };
        let now = self.wall();
        let mut parts = vec![x.name()];
        parts.extend(x.day(now));
        parts.push(match &x.status {
            Some(s) => s.clone(),
            None => crate::dash::collab::count(x.changes(), "change", "changes"),
        });
        parts.extend(x.at.map(|t| crate::views::ago(now - t)));
        let lead = if x.open() { "▲ " } else { "" };
        while parts.len() > 1 && width(lead) + width(&parts.join(" · ")) > w {
            parts.pop();
        }
        let mut out = vec![];
        if x.open() {
            out.push(Span::styled(lead, self.st(pal.warn)));
        }
        for (k, p) in parts.into_iter().enumerate() {
            if k > 0 {
                out.push(Span::styled(" · ", self.st(pal.line)));
            }
            out.push(Span::styled(p, if k == 0 { self.st(pal.text).add_modifier(Modifier::BOLD) } else { self.st(pal.muted) }));
        }
        out
    }

    /// A newly opened incident toasts once.
    pub(in crate::dash::ui) fn changelog_toasts(&mut self, i: usize) {
        let (Some(e), Some(b)) = (self.changelog(i), self.changelog_before(i)) else { return };
        let title = self.dash.panels[i].title.clone();
        let news: Vec<String> = e
            .iter()
            .filter(|x| x.open() && !b.iter().any(|o| o.open() && o.key() == x.key()))
            .map(|x| format!("{title}: {} {}", x.name(), x.status.clone().unwrap_or_default()))
            .collect();
        for text in news.into_iter().take(2) {
            self.toast(State::Blocked, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, fed, feed, panel, style_at, styled};
    use crate::dash::cards::Card;
    use crate::dash::cards::changelog::{Entry, caption, summary};
    use crate::dash::model::PanelData;
    use crate::dash::ui::{Dash, Popup};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::style::Modifier;
    use serde_json::{Value, json};

    const SPEC: &str = "[[panel]]\ntitle = \"Releases\"\nsource = \"s\"\nkind = \"changelog\"\n";

    #[test]
    fn a_changelog_projects_only_visible_address_records() {
        use crate::dash::ui::links::tests::draw_at;

        let data = (0..100)
            .map(|i| json!({"title": "Entry", "body": format!("[Guide](https://x.test/{i:03})")}))
            .collect::<Vec<_>>();
        let d = fed(SPEC, json!(data), 100);
        d.hold_still();
        super::ADDRESS_PROJECTIONS.set(0);
        let (rows, _) = draw_at(&d, 60, 14);
        let visible = rows
            .iter()
            .filter(|row| row.contains("Guide ‹https://x.test/"))
            .count();
        assert_eq!(visible, 3, "{rows:?}");
        assert_eq!(super::ADDRESS_PROJECTIONS.get(), visible);
    }

    #[test]
    fn a_changelog_redraw_reuses_address_layout() {
        use crate::dash::ui::links::tests::draw_at;

        let data = (0..100)
            .map(|i| json!({"title": "Entry", "body": format!("[Guide](https://x.test/{i:03})")}))
            .collect::<Vec<_>>();
        let d = fed(SPEC, json!(data), 100);
        d.hold_still();
        let (first, _) = draw_at(&d, 60, 14);
        super::ADDRESS_BUILDS.set(0);
        super::ADDRESS_PROJECTIONS.set(0);
        let (second, _) = draw_at(&d, 60, 14);
        assert_eq!(first, second);
        assert_eq!(
            (
                super::ADDRESS_BUILDS.get(),
                super::ADDRESS_PROJECTIONS.get()
            ),
            (0, 3),
            "logical records built and visited on the second draw"
        );
    }

    /// A made-up product's releases, oldest first as a feed might send
    /// them, and an incident at `incident`'s stage.
    fn log(incident: Option<&str>) -> Value {
        let mut e = vec![
            json!({"version": "v4.1", "date": "2026-11-18T12:00:00Z", "tag": "Improved", "title": "Month grids",
                   "body": "1. A grid\n2. Week totals\n3. Today marked"}),
            json!({"version": "v4.2", "date": "2026-12-04T19:46:40Z", "tag": "New", "title": "Saved views",
                   "body": "- **Saved views** keep a filter\n- Faster boards\n- CSV export\n- Keyboard help\n- Fewer redraws\n- Smaller binary"}),
            json!({"title": "Webhooks delayed", "date": "2026-12-01T09:00:00Z", "status": "resolved",
                   "body": "Late by up to 12 minutes.\n\n- A worker stalled"}),
        ];
        if let Some(s) = incident {
            e.push(json!({"title": "Search slow", "date": "2026-12-05T19:00:00Z", "status": s, "body": "Search takes up to 8 s."}));
        }
        json!({"changes": e})
    }

    fn entries(d: &Dash) -> Vec<Entry> {
        match &d.panels[0].data {
            Ok(PanelData::Card(Card::Changelog(e))) => e.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn rows(d: &Dash, w: u16, h: u16) -> Vec<String> {
        panel(d, w, h)
            .lines()
            .filter(|l| l.starts_with('│'))
            .map(|l| l.chars().skip(1).collect::<String>().strip_suffix('│').unwrap_or_default().trim_end().to_string())
            .collect()
    }

    fn key(d: &mut Dash, code: KeyCode) {
        d.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn a_changelog_puts_entries_newest_first_and_counts_their_changes() {
        let d = fed(SPEC, log(Some("Identified")), 100);
        let e = entries(&d);
        let now = 1_796_500_000;
        assert_eq!(e.iter().map(Entry::name).collect::<Vec<_>>(), ["Search slow", "v4.2", "Webhooks delayed", "v4.1"]);
        assert_eq!((e[0].status.as_deref(), e[0].stage(), e[0].open()), (Some("identified"), Some(1), true));
        assert_eq!((e[2].stage(), e[2].open()), (Some(3), false));
        // Bullets and numbered items count; a paragraph alone is one.
        assert_eq!(e.iter().map(Entry::changes).collect::<Vec<_>>(), [1, 6, 1, 3]);
        assert_eq!(e[1].head(now), "v4.2 · 4 Dec · [New]");
        assert_eq!(caption(&e, 1).unwrap(), "v4.2 · Fri 4 Dec 2026 · 6 changes");
        assert_eq!(caption(&e, 0).unwrap(), "Search slow · Sat 5 Dec 2026 · identified");
        assert_eq!(summary(&e), "4 entries, the newest Search slow");
        let j = d.panels[0].data.as_ref().unwrap().json(&Default::default());
        assert_eq!(j["entries"][1], json!({"version": "v4.2", "date": "2026-12-04", "at_ms": 1796413600000i64, "tag": "New", "title": "Saved views",
            "body": "- **Saved views** keep a filter\n- Faster boards\n- CSV export\n- Keyboard help\n- Fewer redraws\n- Smaller binary",
            "status": null, "changes": 6}));
        // Another year names its year; an entry without a date goes last.
        let d = fed(SPEC, json!({"changes": [{"version": "v1"}, {"version": "v0.9", "date": "2025-12-04"}, {"version": "v2", "date": 1796400000}]}), 100);
        let e = entries(&d);
        assert_eq!(e.iter().map(|x| x.head(now)).collect::<Vec<_>>(), ["v2 · 4 Dec", "v0.9 · 4 Dec 2025", "v1"]);
    }

    /// Review finding 4: two entries in one second, sent oldest first.
    #[test]
    fn entries_in_one_second_go_by_their_milliseconds() {
        let d = fed(SPEC, json!({"changes": [
            {"title": "Search slow", "date": "2026-12-05T05:00:00.100Z", "status": "investigating"},
            {"title": "Search slow", "date": "2026-12-05T05:00:00.900Z", "status": "identified"},
        ]}), 100);
        assert_eq!(entries(&d).iter().map(|e| e.status.clone().unwrap()).collect::<Vec<_>>(), ["identified", "investigating"]);
        // Verify round, finding 4: --json tells the two apart too.
        let j = crate::dash::cards::changelog::json(&entries(&d));
        assert_eq!((j["entries"][0]["at_ms"].clone(), j["entries"][1]["at_ms"].clone()), (json!(1796446800900i64), json!(1796446800100i64)));
    }

    #[test]
    fn a_changelog_draws_a_rail_of_entries_and_fits_any_size() {
        let mut d = fed(SPEC, log(Some("identified")), 100);
        d.touch();
        d.hold_still();
        let r = rows(&d, 60, 20);
        assert_eq!(r[..9], [
            "▲ Search slow · 5 Dec                              46m ago",
            "│ investigating → identified → monitoring → resolved",
            "│ Search takes up to 8 s.",
            "│",
            "● v4.2 · 4 Dec · [New]                              1d ago",
            "│ Saved views",
            "│ • Saved views keep a filter",
            "│ • Faster boards",
            "│ … 4 more lines",
        ]);
        assert!(r.contains(&"✓ Webhooks delayed · 1 Dec                          4d ago".to_string()), "{r:#?}");
        // Narrow: the header drops its age, the stages shorten to one.
        assert_eq!(rows(&d, 30, 6), ["▲ Search slow · 5 Dec", "│ identified 2/4", "│ Search takes up to 8 s.", "│"]);
        let wide = rows(&d, 160, 40);
        assert!(wide.iter().any(|l| l == "  3. Today marked"), "the last entry has no rail below it:\n{wide:#?}");
        // The selected header is reversed; the tag in the panel's colour.
        let t = styled(&d, 60, 20);
        assert!(style_at(&t, "Search slow").unwrap().add_modifier.contains(Modifier::REVERSED));
        assert_eq!(style_at(&t, "[New]").unwrap().fg, d.st(d.panel_color(0)).fg);
        // One line: an open incident first, else the newest entry.
        assert_eq!(d.compact_line(0, 80).to_string(), "▲ Search slow · 5 Dec · identified · 46m ago");
        assert_eq!(d.compact_line(0, 30).to_string(), "▲ Search slow · 5 Dec");
        let calm = fed(SPEC, log(None), 100);
        assert_eq!(calm.compact_line(0, 80).to_string(), "v4.2 · 4 Dec · 6 changes · 1d ago");
        // Printed: the newest entries in full, a count of the rest.
        let mut p = fed(SPEC, log(Some("identified")), 100);
        p.print = true;
        let r = rows(&p, 60, 16);
        assert_eq!(r[11..13], ["│ • Smaller binary", "  +2 older"], "{r:#?}");
    }

    #[test]
    fn arrows_pick_an_entry_hover_shows_its_date_and_age_and_enter_opens_it() {
        let mut d = fed(SPEC, log(Some("identified")), 100);
        d.hold_still();
        key(&mut d, KeyCode::Down);
        assert_eq!(d.panels[0].selected, 1);
        let data = d.panels[0].data.clone().unwrap();
        assert_eq!(d.data_caption(0, &data, 1).unwrap(), "v4.2 · Fri 4 Dec 2026 · 6 changes · 1d ago");
        key(&mut d, KeyCode::Enter);
        match &d.popup {
            Some(Popup::Detail { title, lines, .. }) => {
                assert_eq!(title, "v4.2 · 4 Dec · [New]");
                assert_eq!(lines[..4], ["Fri 4 Dec 2026", "Saved views", "", "- **Saved views** keep a filter"]);
                assert_eq!(lines.last().unwrap(), "- Smaller binary");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_large_changelog_prints_without_overflow() {
        let mut entries = vec![json!({"title": "Entry", "body": "x\n".repeat(660)}); 98];
        entries.push(json!({"title": "Entry", "body": "x\n".repeat(656)}));
        let last = json!({"title": "Entry", "body": "x\nhttps://x.test/a"});
        entries.push(last.clone());

        let spec = crate::dash::spec::Dashboard::parse(
            r#"title = "Changelog"
[[source]]
id = "docs"
file = "notes.json"
[[panel]]
title = "Entries"
kind = "changelog"
source = "docs"
"#,
        )
        .unwrap();
        let palette = crate::theme::Palette::preset(crate::theme::Preset::Terminal);
        let mut board = Dash::new(spec, palette, vec![]);
        feed(&mut board, Value::Array(entries));
        board.print = true;
        let printed = crate::dash::print(&board, 60);
        assert!(printed.contains("+99 older"), "{printed}");

        feed(&mut board, json!([last]));
        let printed = crate::dash::print(&board, 60);
        assert!(printed.contains("https://x.test/a"), "{printed}");

        feed(
            &mut board,
            json!([{"title": "Entry", "body": "x\n[Guide](https://x.test/a)"}]),
        );
        let printed = crate::dash::print(&board, 60);
        assert!(printed.contains("Guide ‹https://x.test/a›"), "{printed}");
    }

    #[test]
    fn odd_changelogs_draw_without_a_panic() {
        let long = "x".repeat(300);
        for data in [
            json!({"changes": []}),
            json!({"changes": "a release"}),
            json!({"changes": [{}, {"version": 3, "date": 1796400000, "body": 42, "status": "degraded"}]}),
            json!({"changes": [{"title": long, "date": "not a date", "body": format!("- {long}\n```\ncode\n```\n# Head")}]}),
            json!({"changes": [{"version": "v1", "date": "2026-12-01"}, {"version": "v1", "date": "2026-12-01"}]}),
        ] {
            let mut d = fed(SPEC, data.clone(), 100);
            for f in [100, 102, 200] {
                at(&d, f);
                for (w, h) in [(1, 1), (3, 3), (4, 5), (20, 3), (30, 6), (60, 20), (160, 40)] {
                    panel(&d, w, h);
                    d.compact_line(0, w);
                }
            }
            d.print = true;
            panel(&d, 30, 6);
        }
        let d = fed(SPEC, json!({"changes": []}), 100);
        assert_eq!(rows(&d, 30, 5)[0].trim(), "no entries yet");
        let d = fed(SPEC, json!({"changes": [{}, {"version": 3, "date": 1796400000, "body": 42, "status": "degraded"}]}), 100);
        d.hold_still();
        // A status outside the four stages shows as written and is not open.
        assert_eq!(rows(&d, 40, 8)[..2], ["● 3 · 4 Dec                     1d ago", "│ degraded"]);
    }

    #[test]
    fn the_rail_traces_in_a_new_incident_opens_at_the_top_pulses_once_and_toasts() {
        let mut d = fed(SPEC, log(None), 100);
        at(&d, 100);
        let first = rows(&d, 60, 20);
        let rest = {
            at(&d, 110);
            rows(&d, 60, 20)
        };
        let shown = first.iter().filter(|l| !l.is_empty()).count();
        assert!(first[0].starts_with("● v4.2") && shown < rest.iter().filter(|l| !l.is_empty()).count(), "the rail traces down:\n{first:#?}");
        assert_eq!(first[..shown], rest[..shown], "entries arrive in place along it");
        // An incident opens after a quiet spell: two rows a frame at the
        // top, the title pings, the glyph pulses once, a toast says so.
        at(&d, 300);
        feed(&mut d, log(Some("investigating")));
        let r = rows(&d, 60, 20);
        assert!(r[0].starts_with("▲ Search slow") && r[1].contains("investigating") && r[2].starts_with("● v4.2"), "{r:#?}");
        assert_eq!(d.panels[0].selected, 1, "the selection stays on v4.2");
        assert!(d.ping(0).is_some());
        assert!(d.toasts.iter().any(|t| t.text == "Releases: Search slow investigating"), "{:?}", d.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
        assert!(style_at(&styled(&d, 60, 20), "▲ Search").unwrap().add_modifier.contains(Modifier::BOLD));
        at(&d, 301);
        assert!(rows(&d, 60, 20)[2].starts_with("│ Search takes"));
        at(&d, 305);
        assert!(rows(&d, 60, 20)[0].starts_with("△ Search slow"));
        at(&d, 309);
        assert!(rows(&d, 60, 20)[0].starts_with("▲ Search slow"));
        assert!(!style_at(&styled(&d, 60, 20), "▲ Search").unwrap().add_modifier.contains(Modifier::BOLD));
        // A stage moves: the entry stays put and does not toast again.
        let toasts = d.toasts.len();
        at(&d, 320);
        feed(&mut d, log(Some("resolved")));
        assert!(rows(&d, 60, 20)[0].starts_with("✓ Search slow"));
        assert_eq!(d.toasts.len(), toasts);
        // At rest, everything at once.
        let mut d = fed(SPEC, log(None), 100);
        d.hold_still();
        feed(&mut d, log(Some("investigating")));
        assert!(rows(&d, 60, 20)[2].starts_with("│ Search takes") && rows(&d, 60, 20)[0].starts_with("▲"));
    }
}
