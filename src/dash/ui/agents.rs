//! Drawing and input for the collaboration panels (`dash::collab`). Every
//! state is a glyph plus a word and every number is printed, so a `rex
//! capture` of the pane or `--print` carries it all as text.

use super::*;
use crate::dash::collab::{self, Collab, Level, Node, State};
use jiff::tz::TimeZone;
use ratatui::widgets::{Scrollbar, ScrollbarOrientation, ScrollbarState};
use std::collections::HashSet;

/// Per-panel view state the data does not hold. Cells are written while
/// drawing (what fit, where it scrolled), so input can use them next.
#[derive(Debug, Default)]
pub struct View {
    /// First row shown, in rows (a message or a wrapped line can take several).
    top: Cell<usize>,
    /// Scroll the selection into view on the next draw.
    reveal: Cell<bool>,
    /// Log and thread: off the newest line (scrolled or moved up).
    paused: Cell<bool>,
    /// Log and thread: items when the follow paused, for "12 new".
    paused_at: Cell<usize>,
    rows: Cell<usize>,
    height: Cell<usize>,
    /// Checks: cells per grid row, as last drawn.
    cols: Cell<usize>,
    /// The `/` filter, and whether it is being typed.
    pub filter: String,
    pub editing: bool,
    /// Inspect: paths whose open state differs from the default (root open).
    toggled: HashSet<String>,
    /// Log: wrap long lines (`w`), starting from the spec's `wrap`.
    wrap_flipped: bool,
    /// The panel's inner area, as last drawn, for markers on its border.
    inner: Cell<Rect>,
}

type Rows = Vec<(Line<'static>, Option<usize>)>;

/// Cut to `w` characters, ending in … when cut.
pub fn fit(s: &str, w: usize) -> String {
    if s.chars().count() <= w {
        s.to_string()
    } else if w == 0 {
        String::new()
    } else {
        let mut t: String = s.chars().take(w - 1).collect();
        t.push('…');
        t
    }
}

/// Keep the end (a file name), starting with … when cut.
fn fit_left(s: &str, w: usize) -> String {
    let n = s.chars().count();
    if n <= w {
        s.to_string()
    } else if w == 0 {
        String::new()
    } else {
        format!("…{}", s.chars().skip(n - (w - 1)).collect::<String>())
    }
}

fn pad(s: &str, w: usize) -> String {
    format!("{:<w$}", fit(s, w))
}

fn rpad(s: &str, w: usize) -> String {
    format!("{:>w$}", fit(s, w))
}

/// A column `w` wide, then a gap: a cut value keeps its … and its space.
fn cell(s: &str, w: usize) -> String {
    format!("{} ", pad(s, w))
}

/// A right-aligned column after a gap.
fn rcell(s: &str, w: usize) -> String {
    format!(" {}", rpad(s, w))
}

fn width(s: &str) -> usize {
    s.chars().count()
}

/// Greedy word wrap; long words are cut.
pub(super) fn wrap(text: &str, w: usize) -> Vec<String> {
    let w = w.max(1);
    let mut out = vec![];
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let mut word = word.to_string();
            while width(&word) > w {
                if !line.is_empty() {
                    out.push(std::mem::take(&mut line));
                }
                out.push(word.chars().take(w).collect());
                word = word.chars().skip(w).collect();
            }
            if line.is_empty() {
                line = word;
            } else if width(&line) + 1 + width(&word) <= w {
                line.push(' ');
                line.push_str(&word);
            } else {
                out.push(std::mem::replace(&mut line, word));
            }
        }
        out.push(line);
    }
    out
}

fn tz() -> TimeZone {
    collab::local()
}

impl Dash {
    fn view_of(&self, i: usize) -> &View {
        &self.panels[i].collab
    }

    /// A collaboration panel's rows for the wheel: (all, top, view).
    pub(super) fn collab_extent(&self, i: usize) -> (usize, usize, usize) {
        let v = self.view_of(i);
        (v.rows.get(), v.top.get(), v.height.get())
    }

    /// A bar in eighths on a shade track, drawn like the motion kinds' bars.
    fn bar(&self, ratio: f64, w: usize, color: Color) -> [Span<'static>; 2] {
        let (fill, track) = crate::motion::meter_text(ratio, w);
        [Span::styled(fill, self.st(color)), Span::styled(track, self.st(self.palette.line))]
    }

    /// Rex's glyph for a state, from the motion kinds' table so the two agree.
    pub(super) fn collab_glyph(&self, s: State) -> (String, Color) {
        use super::motion::State as M;
        let p = &self.palette;
        let (m, c) = match s {
            State::Working => (M::Working, p.accent),
            State::Idle => (M::Idle, p.idle),
            State::Blocked => (M::Blocked, p.warn),
            State::Error => (M::Error, p.bad),
            State::Done => (M::Done, p.good),
            State::Todo => (M::Idle, p.muted),
            State::Unknown => (M::Unknown, p.muted),
        };
        (m.glyph().into(), c)
    }

    fn level_glyph(&self, l: Level) -> (&'static str, Color) {
        let p = &self.palette;
        match l {
            Level::Critical | Level::Error => ("✕", p.bad),
            Level::Warning => ("▲", p.warn),
            Level::Info => ("●", p.good),
            Level::Debug => ("·", p.muted),
            Level::Ok => ("✓", p.good),
            Level::None => (" ", p.text),
        }
    }

    /// A name's colour, the same every time it appears.
    fn name_color(&self, name: &str) -> Color {
        let h = name
            .bytes()
            .fold(7usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
        self.palette.series(h)
    }

    /// A short note on the panel's top edge, right of the title and left of
    /// the refresh spinner: counts, follow state, the filter.
    fn note(&self, f: &mut Frame, i: usize, inner: Rect, spans: Vec<Span<'static>>) {
        self.note_first(f, i, inner, vec![spans]);
    }

    /// The first of `forms`, richest first, that fits beside the title.
    pub(super) fn note_first(&self, f: &mut Frame, i: usize, inner: Rect, forms: Vec<Vec<Span<'static>>>) {
        let outer_w = inner.width + 2;
        let title_w = width(&self.dash.panels[i].title) as u16 + 4;
        // Left of the corner marks, so neither covers the other; a plain age
        // alone in the corner gives way to a richer form.
        let marks = self.corner_span(i, outer_w, true);
        let mut reserves = vec![if marks == 0 { 5 } else { marks + 1 }];
        if marks > 0 && self.corner_span(i, outer_w, false) == 0 {
            reserves.push(5);
        }
        let Some((spans, reserve)) = forms.into_iter().find_map(|s| {
            let w = Line::from(s.clone()).width() as u16;
            let r = reserves
                .iter()
                .find(|&&r| !s.is_empty() && title_w + w + r + 2 <= outer_w)?;
            Some((s, *r))
        }) else {
            return;
        };
        if inner.y == 0 {
            return;
        }
        let mut all = vec![Span::raw(" ")];
        all.extend(spans);
        all.push(Span::raw(" "));
        let line = Line::from(all);
        let w = line.width() as u16;
        let x = inner.x - 1 + outer_w - reserve - w;
        let y = inner.y - 1;
        if marks > 0 && reserve == 5 {
            // The age gave way: border where it stood.
            let from = x.min(inner.right() + 1 - marks);
            let buf = f.buffer_mut();
            let edge = buf[(from - 1, y)].clone();
            for cx in from..inner.right() {
                buf[(cx, y)] = edge.clone();
            }
        }
        f.render_widget(Paragraph::new(line), Rect::new(x, y, w, 1));
    }

    /// The `/` prompt on the bottom edge while it is typed.
    fn filter_prompt(&self, f: &mut Frame, i: usize, inner: Rect) {
        let v = self.view_of(i);
        if !v.editing {
            return;
        }
        let max = inner.width.saturating_sub(4) as usize;
        let t = format!(" /{}▏ ", fit_left(&v.filter, max.saturating_sub(4)));
        let w = width(&t) as u16;
        f.render_widget(
            Paragraph::new(Span::styled(
                t,
                Style::default()
                    .fg(self.palette.accent)
                    .add_modifier(Modifier::BOLD),
            )),
            Rect::new(inner.x + 1, inner.bottom(), w.min(inner.width), 1),
        );
    }

    pub(super) fn filter_note(&self, i: usize, shown: usize, total: usize) -> Vec<Span<'static>> {
        let v = self.view_of(i);
        if v.filter.is_empty() {
            return vec![];
        }
        vec![Span::styled(
            format!("{shown}/{total} match “{}”", fit(&v.filter, 12)),
            self.st(self.palette.accent),
        )]
    }

    /// Item indexes that pass the filter (and, in a tree, are not folded away).
    fn visible(&self, i: usize, c: &Collab, now: i64) -> Vec<usize> {
        let v = self.view_of(i);
        if let Collab::Inspect(nodes) = c {
            return inspect_visible(nodes, &v.toggled, &v.filter);
        }
        let q = v.filter.to_lowercase();
        let mut vis: Vec<usize> = (0..c.len())
            .filter(|&j| {
                q.is_empty()
                    || c.caption(j, now)
                        .unwrap_or_default()
                        .to_lowercase()
                        .contains(&q)
            })
            .collect();
        // Rows keep the data's order, so an agent finds a row where it was;
        // only approvals are an inbox, waiting oldest first.
        if let Collab::Approvals(a) = c {
            vis.sort_by_key(|&j| (!collab::pending(&a[j].status), a[j].at.unwrap_or(i64::MAX)));
        }
        vis
    }

    /// Rows with their items: scroll (following, or revealing the
    /// selection), highlight, record hits, and a scrollbar on the right edge.
    pub(super) fn collab_rows(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        rows: Rows,
        hovered: Option<usize>,
        follow: bool,
    ) {
        let v = self.view_of(i);
        let (n, h) = (rows.len(), r.height as usize);
        v.rows.set(n);
        v.height.set(h);
        let max_top = n.saturating_sub(h);
        let sel = self.panels[i].selected;
        let focused = self.picked(i);
        let mut top = v.top.get();
        if follow && !v.paused.get() {
            // The newest item from its first line, even when it is taller than the pane.
            let newest = rows.iter().rposition(|(_, it)| it.is_some()).and_then(|k| rows[k].1);
            let head = rows.iter().position(|(_, it)| it.is_some() && *it == newest);
            top = head.map_or(max_top, |h| max_top.min(h));
        } else if v.reveal.replace(false)
            && let Some(first) = rows.iter().position(|(_, it)| *it == Some(sel))
        {
            let last = rows
                .iter()
                .rposition(|(_, it)| *it == Some(sel))
                .unwrap_or(first);
            if first < top {
                top = first;
            } else if last >= top + h {
                top = (last + 1).saturating_sub(h).min(first);
            }
        }
        top = top.min(max_top);
        v.top.set(top);
        // A short chat sits at the bottom, by the newest line, as chats do.
        let r = if self.dash.panels[i].kind == Kind::Thread && n < h {
            Rect::new(r.x, r.y + (h - n) as u16, r.width, n as u16)
        } else {
            r
        };
        let item_ids: Vec<usize> = rows.iter().filter_map(|(_, it)| *it).collect();
        let shown: Vec<usize> = rows.iter().skip(top).take(h).filter_map(|(_, it)| *it).collect();
        let arriving = self.arriving_in_view(i, &shown);
        for (k, (line, item)) in rows.into_iter().skip(top).take(h).enumerate() {
            let row = Rect::new(r.x, r.y + k as u16, r.width, 1);
            if item.is_some_and(|j| arriving.get(j) == Some(&true)) {
                continue;
            }
            let line = match item {
                Some(j) if focused && j == sel => self.selected_line(line, r.width),
                Some(j) if hovered == Some(j) => {
                    line.patch_style(Style::default().add_modifier(Modifier::BOLD))
                }
                _ => line,
            };
            f.render_widget(Paragraph::new(line), row);
            if let Some(j) = item {
                self.hit(row, Hit::Item(i, j));
            }
        }
        self.scrollbar(f, r, n, h, top);
        if n > h {
            let mut items: Vec<usize> = vec![];
            for j in item_ids {
                if items.last() != Some(&j) {
                    items.push(j);
                }
            }
            let pos = items.iter().position(|&j| j == sel).map_or(0, |p| p + 1);
            self.position(f, i, pos, items.len());
        }
    }

    /// `x/y` at the bottom right of the border while the rows overflow,
    /// unless the caption reaches that far.
    fn position(&self, f: &mut Frame, i: usize, pos: usize, total: usize) {
        let v = self.view_of(i);
        let inner = v.inner.get();
        if v.editing || inner.y + inner.height >= f.area().bottom() {
            return;
        }
        let t = format!(" {pos}/{total} ");
        let w = width(&t) as u16;
        let caption = self
            .caption(i, inner.width + 2)
            .map_or(0, |(c, _)| (width(&c) as u16).min(inner.width.saturating_sub(4)) + 2);
        if inner.width < w + 2 || caption + 1 + w + 1 > inner.width {
            return;
        }
        f.render_widget(
            Paragraph::new(Span::styled(t, self.st(self.palette.muted))),
            Rect::new(inner.right() - w - 1, inner.bottom(), w, 1),
        );
    }

    fn scrollbar(&self, f: &mut Frame, r: Rect, n: usize, h: usize, top: usize) {
        if n <= h || r.height < 3 {
            return;
        }
        let mut state = ScrollbarState::new(n - h)
            .position(top)
            .viewport_content_length(h);
        f.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .track_symbol(None)
                .thumb_symbol("┃")
                .thumb_style(self.st(self.palette.muted)),
            Rect::new(r.x, r.y, r.width + 1, r.height),
            &mut state,
        );
    }

    /// The selection bar: the whole row in reverse video, one colour, so it
    /// reads in any theme.
    fn selected_line(&self, line: Line<'static>, w: u16) -> Line<'static> {
        let style = Style::default()
            .fg(self.palette.text)
            .add_modifier(Modifier::REVERSED | Modifier::BOLD);
        let used = line.width();
        let mut spans: Vec<Span> = line
            .spans
            .into_iter()
            .map(|s| Span::styled(s.content, style))
            .collect();
        if used < w as usize {
            spans.push(Span::styled(" ".repeat(w as usize - used), style));
        }
        Line::from(spans)
    }

    pub(super) fn quiet(&self, f: &mut Frame, r: Rect, msg: &str) {
        f.render_widget(
            Paragraph::new(Span::styled(fit(msg, r.width as usize), self.st(self.palette.muted))),
            r,
        );
    }

    // -----------------------------------------------------------------------
    // Dispatch
    // -----------------------------------------------------------------------

    pub(super) fn collab_height(&self, i: usize) -> u16 {
        let n = self.len(i) as u16;
        let data = self.panels[i].data.as_ref().ok();
        match self.dash.panels[i].kind {
            Kind::Agents | Kind::Approvals => (n + 2).clamp(4, 16),
            Kind::Tasks => (n + 2).clamp(4, 14),
            Kind::JobProgress => (n + 4).clamp(6, 14),
            Kind::Feed => (n + 4).clamp(6, 16),
            Kind::Alert => (n + 2).clamp(3, 6),
            Kind::Clock => {
                let zones = self.dash.panels[i]
                    .collab
                    .as_ref()
                    .map_or(0, |c| c.zones.len());
                6 + (zones as u16).div_ceil(2).min(3)
            }
            Kind::Checks => (n.div_ceil(2) + 2).clamp(4, 12),
            Kind::DiffStat => (n + 3).clamp(5, 14),
            // Per card: its head, the question's lines (up to 8), keys, a gap.
            Kind::Needs => match data {
                Some(PanelData::Collab(Collab::Needs(a))) => {
                    a.iter().map(|x| 3 + x.last.lines().count().clamp(1, 8) as u16).sum::<u16>() + 2
                }
                _ => n * 4 + 2,
            }
            .clamp(4, 20),
            Kind::Calls => (n * 3 + 2).clamp(6, 16),
            Kind::Quota => (n + 2).clamp(3, 10),
            Kind::Diff => (n + 2).clamp(6, 30),
            Kind::Kanban => match data {
                Some(PanelData::Collab(Collab::Kanban { lanes, cards })) => {
                    let most = (0..lanes.len())
                        .map(|l| cards.iter().filter(|c| c.lane == l).count())
                        .max()
                        .unwrap_or(0) as u16;
                    (most * 2 + 4).clamp(7, 16)
                }
                _ => 10,
            },
            _ => 14,
        }
    }

    pub(super) fn draw_collab(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        c: &Collab,
        color: Color,
        hovered: Option<usize>,
    ) {
        let now = crate::views::now();
        self.view_of(i).inner.set(r);
        if r.width < 12 && !matches!(c, Collab::Clock { .. }) {
            return self.draw_tiny(f, r, c, now);
        }
        if r.height == 1 && !matches!(c, Collab::Alert(_) | Collab::Clock { .. }) {
            self.draw_compact(f, i, r, c, now);
            self.filter_prompt(f, i, r);
            return;
        }
        let vis = self.visible(i, c, now);
        match c {
            Collab::Agents(a) => self.draw_agents(f, i, r, a, &vis, hovered, now),
            Collab::Tasks(t) => self.draw_tasks(f, i, r, t, &vis, hovered),
            Collab::Job(s) => self.draw_job(f, i, r, s, &vis, hovered, color, now),
            Collab::Log(l) => self.draw_log(f, i, r, l, &vis, hovered),
            Collab::Feed(e) => self.draw_feed(f, i, r, e, &vis, hovered, now),
            Collab::Kanban { lanes, cards } => {
                self.draw_kanban(f, i, r, lanes, cards, &vis, hovered)
            }
            Collab::Approvals(a) => self.draw_approvals(f, i, r, a, &vis, hovered, now),
            Collab::Alert(a) => self.draw_alert(f, i, r, a, &vis, hovered, now),
            Collab::Clock { until, since } => self.draw_clock(f, i, r, *until, *since, color, now),
            Collab::Checks(x) => self.draw_checks(f, i, r, x, &vis, hovered),
            Collab::Inspect(n) => self.draw_inspect(f, i, r, n, &vis, hovered),
            Collab::Diff(d) => self.draw_diffstat(f, i, r, d, &vis, hovered),
            Collab::Thread(m) => self.draw_thread(f, i, r, m, &vis, hovered),
            Collab::Needs(a) => self.draw_needs(f, i, r, a, &vis, hovered, now),
            Collab::Calls(x) => self.draw_calls(f, i, r, x, &vis, hovered),
            Collab::Quota(m) => self.draw_quota(f, i, r, m, &vis, hovered, color, now),
            Collab::Patch(x) => self.draw_patch(f, i, r, x, &vis, hovered),
        }
        self.filter_prompt(f, i, r);
    }

    /// Under 12 columns: the most urgent glyph and one number.
    fn draw_tiny(&self, f: &mut Frame, r: Rect, c: &Collab, now: i64) {
        let pal = &self.palette;
        let worst = |s: Option<State>| s.map(|s| self.collab_glyph(s));
        let count = |n: usize| n.to_string();
        let (glyph, text) = match c {
            Collab::Agents(a) => {
                let w = a.iter().map(|x| x.state).min();
                let n = a.iter().filter(|x| Some(x.state) == w).count();
                (worst(w), format!("{n} {}", w.map_or("", State::word)))
            }
            Collab::Tasks(t) => (None, format!("{}/{}", t.iter().filter(|x| x.state == State::Done).count(), t.len())),
            Collab::Job(s) => (
                worst(s.iter().map(|x| x.state).min()),
                format!("{:.0}%", collab::job_timing(s, now).ratio * 100.0),
            ),
            Collab::Checks(x) => {
                let up = x.iter().filter(|c| c.state == State::Done).count();
                (worst(x.iter().map(|c| c.state).min()), format!("{up}/{}", x.len()))
            }
            Collab::Approvals(a) => {
                let n = a.iter().filter(|x| collab::pending(&x.status)).count();
                (Some(("?".into(), if n > 0 { pal.warn } else { pal.muted })), format!("{n} wait"))
            }
            Collab::Alert(a) => match a.first() {
                Some(x) => {
                    let (g, col) = self.level_glyph(x.level);
                    (Some((g.into(), col)), x.word.to_uppercase())
                }
                None => (Some(("✓".into(), pal.good)), "clear".into()),
            },
            Collab::Diff(d) => {
                let (a, r) = collab::diff_totals(d);
                (None, format!("+{} −{}", collab::lines(a), collab::lines(r)))
            }
            Collab::Needs(a) => match a.len() {
                0 => (Some(("✓".into(), pal.good)), "clear".into()),
                n => (worst(a.iter().map(|x| x.state).min()), format!("{n} wait")),
            },
            Collab::Calls(x) => (worst(x.iter().map(|c| c.state).min()), count(x.len())),
            Collab::Quota(m) => {
                let top = m.iter().filter_map(|m| m.ratio()).fold(0.0, f64::max);
                (None, format!("{:.0}%", top * 100.0))
            }
            Collab::Patch(x) => {
                let (a, r) = collab::patch_files(x).iter().fold((0, 0), |(a, r), f| (a + f.1, r + f.2));
                (None, format!("+{a} −{r}"))
            }
            other => (None, count(other.len())),
        };
        let mut spans = vec![];
        if let Some((g, col)) = glyph {
            spans.push(Span::styled(format!("{g} "), self.st(col)));
        }
        let room = (r.width as usize).saturating_sub(spans.iter().map(Span::width).sum());
        spans.push(Span::styled(fit(&text, room), self.st(pal.text)));
        f.render_widget(Paragraph::new(Line::from(spans)), Rect::new(r.x, r.y, r.width, 1));
    }

    /// One line at height 1: the panel's summary, led by its most urgent glyph.
    fn draw_compact(&self, f: &mut Frame, _i: usize, r: Rect, c: &Collab, now: i64) {
        f.render_widget(Paragraph::new(Line::from(self.collab_line(c, r.width as usize, now))), r);
    }

    /// The panel in one line: the most urgent glyph, then its summary. Core's
    /// line and compact forms draw this (`compact_line`).
    pub(super) fn collab_line(&self, c: &Collab, w: usize, now: i64) -> Vec<Span<'static>> {
        if let Collab::Calls(x) = c
            && x.iter().any(|c| c.input.is_some())
        {
            return self.tool_calls_line(x, w);
        }
        let worst = match c {
            Collab::Agents(a) => a.iter().map(|x| x.state).min(),
            Collab::Tasks(t) => t.iter().map(|x| x.state).min(),
            Collab::Job(s) => s.iter().map(|x| x.state).min(),
            Collab::Checks(x) => x.iter().map(|x| x.state).min(),
            Collab::Needs(a) => a.iter().map(|x| x.state).min(),
            Collab::Calls(x) => x.iter().map(|x| x.state).min(),
            _ => None,
        };
        let mut spans = vec![];
        if let Some(s) = worst {
            let (g, col) = self.collab_glyph(s);
            spans.push(Span::styled(format!("{g} "), self.st(col)));
        }
        let room = w.saturating_sub(spans.iter().map(Span::width).sum());
        spans.push(Span::styled(fit(&c.summary(now), room), self.st(self.palette.text)));
        spans
    }

    // -----------------------------------------------------------------------
    // agents
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn draw_agents(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        a: &[collab::Agent],
        vis: &[usize],
        hovered: Option<usize>,
        now: i64,
    ) {
        let pal = &self.palette;
        // The counts are the legend: glyph, number, word, attention first.
        // Unknown counts only in the total: its · reads as a separator.
        let parts: Vec<(State, Span<'static>)> = [
            State::Error,
            State::Blocked,
            State::Working,
            State::Idle,
            State::Done,
        ]
        .into_iter()
        .filter_map(|s| {
            let n = a.iter().filter(|x| x.state == s).count();
            let (g, col) = self.collab_glyph(s);
            (n > 0).then(|| (s, Span::styled(format!("{g} {n} {}", s.word()), self.st(col))))
        })
        .collect();
        let sep = || Span::styled(" · ", self.st(pal.muted));
        let total = Span::styled(format!("{} total", a.len()), self.st(pal.muted));
        let worded = |keep: &[&(State, Span<'static>)], with_total: bool| {
            let mut out = vec![];
            for (_, sp) in keep {
                if !out.is_empty() {
                    out.push(sep());
                }
                out.push(sp.clone());
            }
            if with_total {
                if !out.is_empty() {
                    out.push(sep());
                }
                out.push(total.clone());
            }
            out
        };
        let all: Vec<&(State, Span)> = parts.iter().collect();
        let urgent: Vec<&(State, Span)> = parts.iter().filter(|(s, _)| *s <= State::Working).collect();
        let bare: Vec<Span> = urgent
            .iter()
            .enumerate()
            .map(|(k, (s, _))| {
                let (g, col) = self.collab_glyph(*s);
                let n = a.iter().filter(|x| x.state == *s).count();
                Span::styled(format!("{}{g}{n}", if k > 0 { " " } else { "" }), self.st(col))
            })
            .collect();
        // Every state, then those that need someone, then glyph and number.
        let forms = vec![worded(&all, true), worded(&urgent, true), worded(&urgent, false), bare];
        if self.view_of(i).filter.is_empty() {
            self.note_first(f, i, r, forms);
        } else {
            self.note(f, i, r, self.filter_note(i, vis.len(), a.len()));
        }
        if vis.is_empty() {
            return self.quiet(f, r, if a.is_empty() { "no agents" } else { "nothing matches" });
        }
        let order = vis;
        let w = r.width as usize;
        let word_w = order.iter().map(|&j| width(&a[j].word)).max().unwrap_or(4).min(10);
        let has_since = order.iter().any(|&j| a[j].since.is_some());
        let mut state_w = 2 + word_w + 1;
        let mut label_w = order
            .iter()
            .map(|&j| width(&a[j].label))
            .max()
            .unwrap_or(5)
            .clamp(4, 24);
        let mut dur_w = if has_since { 8 } else { 0 };
        if state_w + label_w + dur_w > w {
            dur_w = 0;
        }
        if state_w + label_w > w {
            label_w = w.saturating_sub(state_w).max(4);
        }
        if state_w + label_w > w {
            state_w = 2;
        }
        let used = state_w + label_w + dur_w;
        let last_w = w.saturating_sub(used + 2);
        let rows: Rows = order
            .iter()
            .map(|&j| {
                let x = &a[j];
                let (g, col) = self.collab_glyph(x.state);
                let mut spans = vec![Span::styled(format!("{g} "), self.st(col))];
                if state_w > 2 {
                    spans.push(Span::styled(cell(&x.word, word_w), self.st(col)));
                }
                spans.push(Span::styled(
                    pad(&x.label, label_w),
                    Style::default().fg(pal.text).add_modifier(Modifier::BOLD),
                ));
                if dur_w > 0 {
                    let d = x.since.map(|t| collab::dur(now - t)).unwrap_or_default();
                    spans.push(Span::styled(rpad(&d, dur_w), self.st(pal.muted)));
                }
                if last_w >= 6 {
                    spans.push(Span::raw("  "));
                    spans.push(Span::styled(fit(&x.last, last_w), self.st(pal.muted)));
                }
                (Line::from(spans), Some(j))
            })
            .collect();
        self.collab_rows(f, i, r, rows, hovered, false);
    }

    // -----------------------------------------------------------------------
    // tasks
    // -----------------------------------------------------------------------

    pub(super) fn task_glyph(&self, s: State) -> (&'static str, Color) {
        let p = &self.palette;
        match s {
            State::Done => ("✓", p.good),
            State::Working => ("◐", p.accent),
            State::Blocked => ("▲", p.warn),
            State::Error => ("✕", p.bad),
            _ => ("○", p.muted),
        }
    }

    fn draw_tasks(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        t: &[collab::Task],
        vis: &[usize],
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let done = t.iter().filter(|x| x.state == State::Done).count();
        let mut note = vec![Span::styled(
            format!("{done}/{} done", t.len()),
            Style::default().fg(pal.text).add_modifier(Modifier::BOLD),
        )];
        if !t.is_empty() {
            note.push(Span::raw(" "));
            note.extend(self.bar(done as f64 / t.len() as f64, 10, pal.good));
        }
        if self.view_of(i).filter.is_empty() {
            self.note(f, i, r, note);
        } else {
            self.note(f, i, r, self.filter_note(i, vis.len(), t.len()));
        }
        if vis.is_empty() {
            return self.quiet(f, r, if t.is_empty() { "no tasks" } else { "nothing matches" });
        }
        let w = r.width as usize;
        let owner_w = vis.iter().map(|&j| width(&t[j].owner)).max().unwrap_or(0).min(14);
        let rows: Rows = vis
            .iter()
            .map(|&j| {
                let x = &t[j];
                let (g, col) = self.task_glyph(x.state);
                // Done and to-do read from the box; other states also say so.
                let word = match x.state {
                    State::Done | State::Todo => String::new(),
                    _ => x.word.clone(),
                };
                let right = if owner_w > 0 && w >= 40 { owner_w + 1 } else { 0 };
                let word_w = if word.is_empty() { 0 } else { width(&word) + 2 };
                let title_w = w.saturating_sub(2 + right + word_w);
                let title_style = if x.state == State::Done {
                    self.st(pal.muted)
                } else {
                    self.st(pal.text)
                };
                let mut spans = vec![
                    Span::styled(format!("{g} "), self.st(col)),
                    Span::styled(pad(&x.title, title_w), title_style),
                ];
                if word_w > 0 {
                    spans.push(Span::styled(format!("  {word}"), self.st(col)));
                }
                if right > 0 {
                    spans.push(Span::styled(rpad(&x.owner, right), self.st(pal.muted)));
                }
                (Line::from(spans), Some(j))
            })
            .collect();
        self.collab_rows(f, i, r, rows, hovered, false);
    }

    // -----------------------------------------------------------------------
    // jobprogress
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn draw_job(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        steps: &[collab::Step],
        vis: &[usize],
        hovered: Option<usize>,
        color: Color,
        now: i64,
    ) {
        let pal = &self.palette;
        let w = r.width as usize;
        let t = collab::job_timing(steps, now);
        if let Some(c) = t.current {
            self.note(
                f,
                i,
                r,
                vec![Span::styled(
                    format!("step {} of {}", c + 1, steps.len()),
                    self.st(pal.text),
                )],
            );
        } else if !steps.is_empty() {
            self.note(f, i, r, vec![Span::styled("✓ all done", self.st(pal.good))]);
        }
        if r.height <= 2 {
            // Small: the step that runs now, then how far along.
            let (g, col, name) = match t.current.and_then(|c| steps.get(c)) {
                Some(s) => {
                    let (g, col) = self.collab_glyph(s.state);
                    (g, col, format!("{} ({}/{}) {}", s.name, t.current.unwrap_or(0) + 1, steps.len(), s.word))
                }
                None => ("✓".into(), pal.good, format!("all {} done", collab::count(steps.len(), "step", "steps"))),
            };
            let eta = t.eta.map(|e| format!(" · ETA {}", collab::dur(e))).unwrap_or_default();
            let lines = vec![
                Line::from(vec![
                    Span::styled(format!("{g} "), self.st(col)),
                    Span::styled(fit(&name, w.saturating_sub(2)), Style::default().fg(pal.text).add_modifier(Modifier::BOLD)),
                ]),
                Line::from(Span::styled(fit(&format!("{:.0}%{eta}", t.ratio * 100.0), w), self.st(pal.muted))),
            ];
            f.render_widget(Paragraph::new(lines), r);
            return;
        }
        let foot = match r.height {
            h if h >= 5 => 2,
            _ => 1,
        };
        let list = Rect::new(r.x, r.y, r.width, r.height - foot);
        let name_w = vis.iter().map(|&j| width(&steps[j].name)).max().unwrap_or(4).min(28);
        let word_w = vis.iter().map(|&j| width(&steps[j].word)).max().unwrap_or(4).min(9);
        let rows: Rows = vis
            .iter()
            .map(|&j| {
                let s = &steps[j];
                let (g, col) = self.collab_glyph(s.state);
                let took = collab::step_secs(s, now)
                    .map(|d| collab::dur_precise(d as i64))
                    .unwrap_or_default();
                let show_word = w >= 2 + name_w.min(12) + 9 + 2 + word_w;
                let nw = name_w
                    .min(w.saturating_sub(2 + 9 + if show_word { word_w + 2 } else { 0 }))
                    .max(4);
                let name_style = if Some(j) == t.current {
                    Style::default().fg(pal.text).add_modifier(Modifier::BOLD)
                } else if s.state == State::Done {
                    self.st(pal.muted)
                } else {
                    self.st(pal.text)
                };
                let mut spans = vec![
                    Span::styled(format!("{g} "), self.st(col)),
                    Span::styled(pad(&s.name, nw), name_style),
                    Span::styled(rpad(&took, 9), self.st(pal.muted)),
                ];
                if show_word {
                    spans.push(Span::styled(format!("  {}", s.word), self.st(col)));
                }
                (Line::from(spans), Some(j))
            })
            .collect();
        if list.height > 0 {
            self.collab_rows(f, i, list, rows, hovered, false);
        }
        let pct = format!("{:.0}%", t.ratio * 100.0);
        let mut times = vec![];
        if let Some(e) = t.elapsed {
            times.push(format!("elapsed {}", collab::dur_precise(e)));
        }
        match (t.eta, t.current) {
            (Some(e), _) => times.push(format!("ETA ~{}", collab::dur_precise(e))),
            (None, Some(_)) => times.push("ETA unknown".into()),
            (None, None) => {}
        }
        let times = times.join(" · ");
        let y = r.bottom() - foot;
        if foot == 2 {
            let gw = r.width.saturating_sub(width(&pct) as u16 + 1);
            f.render_widget(
                Paragraph::new(Line::from(
                    // The bar grows from its baseline as the steps arrive.
                    self.bar(t.ratio * super::motion::enter::grown(self.entrance(i)), gw.saturating_sub(1) as usize, color).to_vec(),
                )),
                Rect::new(r.x, y, gw, 1),
            );
            f.render_widget(
                Paragraph::new(Span::styled(pct, Style::default().fg(pal.text).add_modifier(Modifier::BOLD)))
                    .alignment(Alignment::Right),
                Rect::new(r.x, y, r.width, 1),
            );
            f.render_widget(
                Paragraph::new(Span::styled(fit(&times, w), self.st(pal.muted))),
                Rect::new(r.x, y + 1, r.width, 1),
            );
        } else if foot == 1 {
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(pct, Style::default().fg(pal.text).add_modifier(Modifier::BOLD)),
                    Span::styled(fit(&format!(" · {times}"), w.saturating_sub(4)), self.st(pal.muted)),
                ])),
                Rect::new(r.x, y, r.width, 1),
            );
        }
    }

    // -----------------------------------------------------------------------
    // log
    // -----------------------------------------------------------------------

    fn log_wraps(&self, i: usize) -> bool {
        let spec = self.dash.panels[i].collab.as_ref().is_some_and(|c| c.wrap);
        spec != self.view_of(i).wrap_flipped
    }

    fn draw_log(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        l: &[collab::LogLine],
        vis: &[usize],
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let v = self.view_of(i);
        let following = !v.paused.get();
        let mut note = self.filter_note(i, vis.len(), l.len());
        if note.is_empty() {
            note.push(Span::styled(
                collab::count(l.len(), "line", "lines"),
                self.st(pal.muted),
            ));
        }
        let mode = if following {
            Span::styled("following", self.st(pal.good))
        } else {
            let new = l.len().saturating_sub(v.paused_at.get());
            Span::styled(
                if new > 0 { format!("paused · {new} new · End") } else { "paused · End".into() },
                self.st(pal.warn),
            )
        };
        note.push(Span::raw(" · "));
        note.push(mode.clone());
        self.note_first(f, i, r, vec![note, vec![mode]]);
        if vis.is_empty() {
            return self.quiet(f, r, if l.is_empty() { "no lines yet" } else { "nothing matches" });
        }
        let w = r.width as usize;
        let time_w = vis.iter().map(|&j| width(&l[j].time)).max().unwrap_or(0).min(12);
        let level_w = if vis.iter().any(|&j| !l[j].word.is_empty()) { 5 } else { 0 };
        let lead = if time_w > 0 { time_w + 1 } else { 0 } + if level_w > 0 { level_w + 1 } else { 0 };
        let (lead, time_w, level_w) = if lead + 12 > w { (0, 0, 0) } else { (lead, time_w, level_w) };
        let text_w = w.saturating_sub(lead).max(1);
        let wraps = self.log_wraps(i);
        let mut rows: Rows = vec![];
        for &j in vis {
            let x = &l[j];
            let (_, col) = self.level_glyph(x.level);
            let text_style = match x.level {
                Level::Critical | Level::Error => self.st(pal.bad),
                Level::Warning => self.st(pal.warn),
                Level::Debug => self.st(pal.muted),
                _ => self.st(pal.text),
            };
            let mut head = vec![];
            if time_w > 0 {
                head.push(Span::styled(cell(&x.time, time_w), self.st(pal.muted)));
            }
            if level_w > 0 {
                let mut s = Style::default().fg(col);
                if x.level <= Level::Error {
                    s = s.add_modifier(Modifier::BOLD);
                }
                head.push(Span::styled(cell(&x.word, level_w), s));
            }
            if wraps {
                for (k, part) in wrap(&x.text, text_w).into_iter().enumerate() {
                    let mut spans = if k == 0 {
                        head.clone()
                    } else {
                        vec![Span::raw(" ".repeat(lead))]
                    };
                    spans.push(Span::styled(part, text_style));
                    rows.push((Line::from(spans), Some(j)));
                }
            } else {
                head.push(Span::styled(fit(&x.text, text_w), text_style));
                rows.push((Line::from(head), Some(j)));
            }
        }
        self.collab_rows(f, i, r, rows, hovered, true);
    }

    // -----------------------------------------------------------------------
    // feed
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn draw_feed(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        e: &[collab::Event],
        vis: &[usize],
        hovered: Option<usize>,
        now: i64,
    ) {
        let pal = &self.palette;
        let note = self.filter_note(i, vis.len(), e.len());
        let note = if note.is_empty() {
            vec![Span::styled(collab::count(e.len(), "event", "events"), self.st(pal.muted))]
        } else {
            note
        };
        self.note(f, i, r, note);
        if vis.is_empty() {
            return self.quiet(f, r, if e.is_empty() { "no events" } else { "nothing matches" });
        }
        let tz = tz();
        let w = r.width as usize;
        let who_w = vis.iter().map(|&j| width(&e[j].who)).max().unwrap_or(0).min(14);
        let mut rows: Rows = vec![];
        let mut day = None::<String>;
        for &j in vis {
            let x = &e[j];
            if let Some(t) = x.at {
                let d = collab::day_label(t, now, &tz);
                if day.as_ref() != Some(&d) {
                    rows.push((
                        Line::from(Span::styled(
                            d.clone(),
                            Style::default().fg(pal.muted).add_modifier(Modifier::BOLD),
                        )),
                        None,
                    ));
                    day = Some(d);
                }
            }
            let time = match x.at {
                Some(t) => collab::clock_time(t, &tz, false),
                None => fit(&x.when, 5),
            };
            let what_w = w.saturating_sub(2 + 6 + who_w + 1);
            let mut spans = vec![
                Span::raw("  "),
                Span::styled(pad(&time, 6), self.st(pal.muted)),
            ];
            if x.who.trim().is_empty() && x.what.trim().is_empty() {
                // A row with nothing to say (a meeting saved with no title).
                spans.push(Span::styled("untitled", self.st(pal.muted)));
            } else if who_w > 0 && what_w >= 8 {
                spans.push(Span::styled(
                    cell(&x.who, who_w),
                    Style::default().fg(self.name_color(&x.who)).add_modifier(Modifier::BOLD),
                ));
                spans.push(Span::styled(fit(&x.what, what_w), self.st(pal.text)));
            } else {
                let both = collab_join(&x.who, &x.what);
                spans.push(Span::styled(fit(&both, w.saturating_sub(8)), self.st(pal.text)));
            }
            rows.push((Line::from(spans), Some(j)));
        }
        self.collab_rows(f, i, r, rows, hovered, false);
    }

    // -----------------------------------------------------------------------
    // kanban
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn draw_kanban(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        lanes: &[String],
        cards: &[collab::Card],
        vis: &[usize],
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        self.note(f, i, r, self.filter_note(i, vis.len(), cards.len()));
        if lanes.is_empty() {
            return self.quiet(f, r, "no cards");
        }
        let focused = self.picked(i);
        let sel = self.panels[i].selected;
        let n = lanes.len() as u16;
        let lane_w = (r.width + 1) / n.max(1);
        let in_lane = |l: usize| -> Vec<usize> { vis.iter().copied().filter(|&j| cards[j].lane == l).collect() };
        let two = cards.iter().any(|c| !c.owner.is_empty());
        if lane_w >= 14 && r.height >= 4 {
            let card_h: u16 = if two { 2 } else { 1 };
            let fit_n = ((r.height - 2) / card_h) as usize;
            // On first data, cards arrive a row at a time across every lane:
            // a card's turn is its place in that reading order.
            let arriving = self.arriving(i);
            let arrived = arriving.iter().filter(|x| !**x).count();
            let lanes_of: Vec<Vec<usize>> = (0..lanes.len()).map(in_lane).collect();
            let deepest = lanes_of.iter().map(Vec::len).max().unwrap_or(0);
            let mut turn = vec![0; cards.len()];
            let mut n = 0;
            for k in 0..deepest {
                for lane in &lanes_of {
                    if let Some(&j) = lane.get(k) {
                        turn[j] = n;
                        n += 1;
                    }
                }
            }
            for (l, name) in lanes.iter().enumerate() {
                let x = r.x + l as u16 * lane_w;
                let lw = if l + 1 == lanes.len() { r.right() - x } else { lane_w - 1 };
                let mine = in_lane(l);
                let head = format!("{} {}", name, cards.iter().filter(|c| c.lane == l).count());
                f.render_widget(
                    Paragraph::new(Span::styled(
                        fit(&head, lw as usize),
                        Style::default().fg(pal.series(l)).add_modifier(Modifier::BOLD),
                    )),
                    Rect::new(x, r.y, lw, 1),
                );
                f.render_widget(
                    Paragraph::new(Span::styled("─".repeat(lw as usize), self.st(pal.line))),
                    Rect::new(x, r.y + 1, lw, 1),
                );
                let pos = mine.iter().position(|&j| j == sel);
                let top = match pos {
                    Some(p) if p >= fit_n => p + 1 - fit_n,
                    _ => 0,
                };
                let more = mine.len().saturating_sub(top + fit_n);
                for (k, &j) in mine.iter().skip(top).take(fit_n).enumerate() {
                    if !arriving.is_empty() && turn[j] >= arrived {
                        continue;
                    }
                    let y = r.y + 2 + k as u16 * card_h;
                    let c = &cards[j];
                    let last_slot = k + 1 == fit_n && more > 0;
                    let mut l1 = Line::from(Span::styled(
                        fit(&c.title, lw as usize),
                        self.st(pal.text),
                    ));
                    let mut l2 = Line::from(Span::styled(
                        fit(&format!("  {}", c.owner), lw as usize),
                        self.st(pal.muted),
                    ));
                    if last_slot && card_h == 2 {
                        l2 = Line::from(Span::styled(format!("  +{more} more"), self.st(pal.muted)));
                    }
                    if focused && j == sel {
                        l1 = self.selected_line(l1, lw);
                        if !last_slot {
                            l2 = self.selected_line(l2, lw);
                        }
                    } else if hovered == Some(j) {
                        l1 = l1.patch_style(Style::default().add_modifier(Modifier::BOLD));
                    }
                    f.render_widget(Paragraph::new(l1), Rect::new(x, y, lw, 1));
                    if card_h == 2 {
                        f.render_widget(Paragraph::new(l2), Rect::new(x, y + 1, lw, 1));
                    }
                    self.hit(Rect::new(x, y, lw, card_h), Hit::Item(i, j));
                }
                if more > 0 && card_h == 1 {
                    let y = r.bottom() - 1;
                    f.render_widget(
                        Paragraph::new(Span::styled(format!("+{more} more"), self.st(pal.muted)))
                            .alignment(Alignment::Right),
                        Rect::new(x, y, lw, 1),
                    );
                }
            }
            return;
        }
        // Narrow: lane tabs, then the current lane's cards as a list.
        let cur = cards.get(sel).map_or(0, |c| c.lane);
        let mut tabs: Vec<Span> = vec![];
        for (l, name) in lanes.iter().enumerate() {
            let n = cards.iter().filter(|c| c.lane == l).count();
            let t = format!("{name} {n}");
            let s = if l == cur {
                Style::default().fg(pal.series(l)).add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            } else {
                self.st(pal.muted)
            };
            if !tabs.is_empty() {
                tabs.push(Span::styled(" · ", self.st(pal.line)));
            }
            tabs.push(Span::styled(t, s));
        }
        let tabs = Line::from(tabs);
        let tabs = if tabs.width() <= r.width as usize {
            tabs
        } else {
            let n = cards.iter().filter(|c| c.lane == cur).count();
            Line::from(vec![
                Span::styled("◀ ", self.st(pal.muted)),
                Span::styled(
                    fit(&format!("{} {n}", lanes[cur]), (r.width as usize).saturating_sub(10)),
                    Style::default().fg(pal.series(cur)).add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!(" {}/{} ▶", cur + 1, lanes.len()), self.st(pal.muted)),
            ])
        };
        f.render_widget(Paragraph::new(tabs), Rect::new(r.x, r.y, r.width, 1));
        if r.height < 2 {
            return;
        }
        let w = r.width as usize;
        let rows: Rows = in_lane(cur)
            .into_iter()
            .map(|j| {
                let c = &cards[j];
                let ow = if c.owner.is_empty() { 0 } else { width(&c.owner).min(12) + 1 };
                let tw = w.saturating_sub(2 + ow);
                let mut spans = vec![
                    Span::styled("• ", self.st(pal.series(cur))),
                    Span::styled(pad(&c.title, tw), self.st(pal.text)),
                ];
                if ow > 0 && w > 20 {
                    spans.push(Span::styled(rpad(&c.owner, ow), self.st(pal.muted)));
                }
                (Line::from(spans), Some(j))
            })
            .collect();
        self.collab_rows(f, i, Rect::new(r.x, r.y + 1, r.width, r.height - 1), rows, hovered, false);
    }

    // -----------------------------------------------------------------------
    // approvals
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn draw_approvals(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        a: &[collab::Ask],
        vis: &[usize],
        hovered: Option<usize>,
        now: i64,
    ) {
        let pal = &self.palette;
        let waiting = a.iter().filter(|x| collab::pending(&x.status)).count();
        let high = a
            .iter()
            .filter(|x| collab::pending(&x.status) && x.risk <= Level::Error)
            .count();
        let waits = Span::styled(
            format!("{waiting} waiting"),
            Style::default().fg(if waiting > 0 { pal.warn } else { pal.muted }).add_modifier(Modifier::BOLD),
        );
        let forms = if !self.view_of(i).filter.is_empty() {
            vec![self.filter_note(i, vis.len(), a.len())]
        } else if high > 0 {
            vec![
                vec![waits.clone(), Span::styled(format!(" · {high} high risk"), self.st(pal.bad))],
                vec![waits],
            ]
        } else {
            vec![vec![waits]]
        };
        self.note_first(f, i, r, forms);
        if vis.is_empty() {
            return self.quiet(f, r, if a.is_empty() { "nothing waiting" } else { "nothing matches" });
        }
        let order = vis;
        let w = r.width as usize;
        let risk_w = order.iter().map(|&j| width(&a[j].risk_word).max(width(&a[j].status))).max().unwrap_or(3).min(8);
        let who_w = order.iter().map(|&j| width(&a[j].who)).max().unwrap_or(0).min(14);
        let rows: Rows = order
            .iter()
            .map(|&j| {
                let x = &a[j];
                let open = collab::pending(&x.status);
                let (g, col, word) = if open {
                    let (g, col) = self.level_glyph(x.risk);
                    let g = if x.risk == Level::None { "?" } else { g };
                    (g, col, x.risk_word.clone())
                } else {
                    let s = collab::state(&x.status);
                    let (g, col) = if s == State::Done { ("✓", pal.good) } else { ("✕", pal.muted) };
                    (g, col, x.status.clone())
                };
                let age = x.at.map(|t| collab::dur(now - t)).unwrap_or_default();
                let right = if w > 40 { who_w + 1 + 7 } else { 0 };
                let what_w = w.saturating_sub(2 + risk_w + 1 + right);
                let what_style = if open {
                    Style::default().fg(pal.text).add_modifier(Modifier::BOLD)
                } else {
                    self.st(pal.muted)
                };
                let mut spans = vec![
                    Span::styled(format!("{g} "), self.st(col)),
                    Span::styled(cell(&word, risk_w), self.st(col)),
                    Span::styled(pad(&x.what, what_w), what_style),
                ];
                if right > 0 {
                    spans.push(Span::styled(rcell(&x.who, who_w), self.st(pal.muted)));
                    spans.push(Span::styled(rpad(&age, 7), self.st(pal.muted)));
                }
                (Line::from(spans), Some(j))
            })
            .collect();
        self.collab_rows(f, i, r, rows, hovered, false);
    }

    // -----------------------------------------------------------------------
    // alert
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn draw_alert(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        a: &[collab::Condition],
        vis: &[usize],
        hovered: Option<usize>,
        now: i64,
    ) {
        let pal = &self.palette;
        if a.is_empty() {
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled("✓ ", self.st(pal.good)),
                    Span::styled("all clear", self.st(pal.muted)),
                ])),
                Rect::new(r.x, r.y, r.width, 1),
            );
            return;
        }
        let w = r.width as usize;
        let rows: Rows = vis
            .iter()
            .enumerate()
            .map(|(k, &j)| {
                let x = &a[j];
                let (g, col) = self.level_glyph(x.level);
                let word = if x.word.is_empty() { "alert".to_string() } else { x.word.to_uppercase() };
                let mut since = x.since.map(|t| format!(" · for {}", collab::dur(now - t))).unwrap_or_default();
                let mut more = if k == 0 && r.height == 1 && a.len() > 1 {
                    format!("  +{} more", a.len() - 1)
                } else {
                    String::new()
                };
                let head = format!("{g} {word}  ");
                // The message comes first: the age and the count go when it would be cut.
                if width(&head) + width(&x.message) + width(&since) + width(&more) > w {
                    since.clear();
                }
                if width(&head) + width(&x.message) + width(&more) > w && w < 40 {
                    more.clear();
                }
                let msg_w = w.saturating_sub(width(&head) + width(&since) + width(&more));
                let mut st = Style::default().fg(col);
                if k == 0 {
                    st = st.add_modifier(Modifier::BOLD);
                }
                let line = Line::from(vec![
                    Span::styled(head, st),
                    Span::styled(fit(&x.message, msg_w.max(8)), if k == 0 { Style::default().fg(pal.text).add_modifier(Modifier::BOLD) } else { self.st(pal.text) }),
                    Span::styled(since, self.st(pal.muted)),
                    Span::styled(more, self.st(pal.muted)),
                ]);
                (line, Some(j))
            })
            .collect();
        if a.len() > 1 && r.height > 1 {
            self.note(f, i, r, vec![Span::styled(format!("{} active", a.len()), self.st(pal.muted))]);
        }
        self.collab_rows(f, i, r, rows, hovered, false);
    }

    // -----------------------------------------------------------------------
    // clock
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn draw_clock(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        until: Option<i64>,
        since: Option<i64>,
        color: Color,
        now: i64,
    ) {
        let pal = &self.palette;
        let tz = tz();
        let hms = |s: i64| {
            let s = s.abs();
            if s >= 3600 {
                format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
            } else {
                format!("{}:{:02}", s / 60, s % 60)
            }
        };
        let day = |t: i64| {
            jiff::Timestamp::from_second(t)
                .map(|ts| ts.to_zoned_datetime(tz.clone()).strftime("%a %-d %b").to_string())
                .unwrap_or_default()
        };
        // (big digits, plain time, what it counts, the same without the day)
        let (big, small, sub, short, warn) = match (until, since) {
            (Some(u), _) => {
                let left = u - now;
                let at = collab::clock_time(u, &tz, false);
                let (lead, word) = if left >= 0 { ("", "left until") } else { ("+", "past") };
                let t = format!("{lead}{}", hms(left));
                (t.clone(), t, format!("{word} {at} {}", day(u)), format!("{word} {at}"), left < 0)
            }
            (None, Some(s)) => {
                let at = collab::clock_time(s, &tz, false);
                (hms(now - s), hms(now - s), format!("since {at} {}", day(s)), format!("since {at}"), false)
            }
            _ => {
                let full = collab::clock_time(now, &tz, true);
                let short = collab::clock_time(now, &tz, false);
                let fits = super::big_text(&full)[0].chars().count() as u16 <= r.width;
                (if fits { full.clone() } else { short }, full, day(now), day(now), false)
            }
        };
        let zones: Vec<String> = self.dash.panels[i]
            .collab
            .as_ref()
            .map(|c| {
                let today = jiff::Timestamp::from_second(now).ok().map(|t| t.to_zoned_datetime(tz.clone()).date());
                c.zones
                    .iter()
                    .map(|z| {
                        let there = jiff::Timestamp::from_second(now).ok().map(|t| t.to_zoned_datetime(z.tz.clone()));
                        let shift = match (&there, today) {
                            (Some(t), Some(d)) if t.date() > d => " +1d",
                            (Some(t), Some(d)) if t.date() < d => " −1d",
                            _ => "",
                        };
                        format!("{} {}{shift}", z.label, collab::clock_time(now, &z.tz, false))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let digits = super::big_text(&big);
        let dw = digits[0].chars().count() as u16;
        let col = if warn { pal.warn } else { color };
        let big_style = Style::default().fg(col).add_modifier(Modifier::BOLD);
        // Zones go two to a line when they fit.
        let w = r.width as usize;
        let mut zone_lines: Vec<String> = vec![];
        for z in &zones {
            match zone_lines.last_mut() {
                Some(l) if width(l) + 5 + width(z) <= w && !l.contains("  ·  ") => {
                    l.push_str("  ·  ");
                    l.push_str(z);
                }
                _ => zone_lines.push(z.clone()),
            }
        }
        let sub_line = format!("{small} · {sub}");
        let need = 3 + 1 + zone_lines.len() as u16;
        if dw <= r.width && r.height >= 4 {
            let zl = zone_lines.len().min(r.height.saturating_sub(4) as usize);
            let total = 4 + zl as u16;
            let top = r.y + r.height.saturating_sub(total.min(need)) / 2;
            let mut lines: Vec<Line> = digits
                .iter()
                .map(|d| Line::from(Span::styled(d.clone(), big_style)))
                .collect();
            lines.push(Line::from(Span::styled(fit(&sub_line, w), self.st(pal.muted))));
            for z in zone_lines.iter().take(zl) {
                lines.push(Line::from(Span::styled(fit(z, w), self.st(pal.text))));
            }
            f.render_widget(
                Paragraph::new(lines).alignment(Alignment::Center),
                Rect::new(r.x, top, r.width, r.bottom() - top),
            );
        } else {
            let sub = if width(&small) + 3 + width(&sub) > w { short } else { sub };
            let mut parts = vec![Span::styled(small.clone(), big_style), Span::styled(format!(" · {sub}"), self.st(pal.muted))];
            for z in &zones {
                parts.push(Span::styled(format!(" · {z}"), self.st(pal.text)));
            }
            let line = Line::from(parts);
            let lines: Vec<Line> = if r.height >= 2 && line.width() > w {
                let mut l = vec![Line::from(vec![Span::styled(small, big_style), Span::styled(fit(&format!(" · {sub}"), w.saturating_sub(10)), self.st(pal.muted))])];
                l.extend(zone_lines.iter().take(r.height as usize - 1).map(|z| Line::from(Span::styled(fit(z, w), self.st(pal.text)))));
                l
            } else {
                vec![line]
            };
            f.render_widget(Paragraph::new(lines), r);
        }
    }

    // -----------------------------------------------------------------------
    // checks
    // -----------------------------------------------------------------------

    fn check_glyph(&self, s: State) -> (&'static str, Color) {
        let p = &self.palette;
        match s {
            State::Done => ("●", p.good),
            State::Error => ("✕", p.bad),
            State::Blocked => ("▲", p.warn),
            State::Working => ("◐", p.accent),
            _ => ("○", p.muted),
        }
    }

    fn draw_checks(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        x: &[collab::Check],
        vis: &[usize],
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let up = x.iter().filter(|c| c.state == State::Done).count();
        let down = x.iter().filter(|c| c.state == State::Error).count();
        let ups = Span::styled(format!("{up}/{} up", x.len()), self.st(pal.good));
        let downs = Span::styled(format!("✕ {down} down"), self.st(pal.bad));
        let forms = match (down, self.view_of(i).filter.is_empty()) {
            (_, false) => vec![self.filter_note(i, vis.len(), x.len())],
            (0, _) => vec![vec![ups]],
            _ => vec![vec![ups.clone(), Span::styled(" · ", self.st(pal.muted)), downs.clone()], vec![downs]],
        };
        self.note_first(f, i, r, forms);
        if vis.is_empty() {
            return self.quiet(f, r, if x.is_empty() { "no checks" } else { "nothing matches" });
        }

        let name_w = vis.iter().map(|&j| width(&x[j].name)).max().unwrap_or(4).min(20);
        let word_w = vis.iter().map(|&j| width(&x[j].word)).max().unwrap_or(2).min(10);
        let lat_w = vis.iter().map(|&j| width(&x[j].latency)).max().unwrap_or(0).min(8);
        let cell_w = 2 + name_w + 1 + word_w + if lat_w > 0 { 1 + lat_w } else { 0 };
        let w = r.width as usize;
        let cols = ((w + 3) / (cell_w + 3)).max(1).min(vis.len().max(1));
        self.view_of(i).cols.set(cols);
        let cell = |j: usize, cw: usize| -> Line<'static> {
            let c = &x[j];
            let (g, col) = self.check_glyph(c.state);
            let nw = name_w.min(cw.saturating_sub(2 + word_w + 1)).max(3);
            let mut spans = vec![
                Span::styled(format!("{g} "), self.st(col)),
                Span::styled(cell(&c.name, nw), self.st(pal.text)),
                Span::styled(pad(&c.word, word_w), self.st(col)),
            ];
            if lat_w > 0 && cw >= 2 + nw + 1 + word_w + 1 + lat_w {
                spans.push(Span::styled(rcell(&c.latency, lat_w), self.st(pal.muted)));
            }
            Line::from(spans)
        };
        if cols == 1 {
            let rows: Rows = vis.iter().map(|&j| (cell(j, w), Some(j))).collect();
            return self.collab_rows(f, i, r, rows, hovered, false);
        }
        let grid_rows = vis.len().div_ceil(cols);
        let h = r.height as usize;
        let sel = self.panels[i].selected;
        let sel_row = vis.iter().position(|&j| j == sel).map_or(0, |p| p / cols);
        let top = if sel_row >= h { sel_row + 1 - h } else { 0 };
        let focused = self.picked(i);
        let cw = (w + 3) / cols - 3;
        let arriving = self.arriving(i);
        for (k, &j) in vis.iter().enumerate().skip(top * cols).take(h * cols) {
            let (row, col) = (k / cols - top, k % cols);
            let rect = Rect::new(r.x + (col * (cw + 3)) as u16, r.y + row as u16, cw as u16, 1);
            if arriving.get(j) == Some(&true) {
                continue;
            }
            let mut line = cell(j, cw);
            if focused && j == sel {
                line = self.selected_line(line, cw as u16);
            } else if hovered == Some(j) {
                line = line.patch_style(Style::default().add_modifier(Modifier::BOLD));
            }
            f.render_widget(Paragraph::new(line), rect);
            self.hit(rect, Hit::Item(i, j));
        }
        self.scrollbar(f, r, grid_rows, h, top);
    }

    // -----------------------------------------------------------------------
    // inspect
    // -----------------------------------------------------------------------

    fn draw_inspect(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        n: &[Node],
        vis: &[usize],
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let v = self.view_of(i);
        let note = if v.filter.is_empty() {
            vec![Span::styled(
                format!("{}{}", collab::count(n.len(), "node", "nodes"), if n.len() >= 5000 { " (cut)" } else { "" }),
                self.st(pal.muted),
            )]
        } else {
            let q = v.filter.to_lowercase();
            let hits = n.iter().filter(|x| node_matches(x, &q)).count();
            vec![Span::styled(format!("{hits} match “{}”", fit(&v.filter, 12)), self.st(pal.accent))]
        };
        self.note(f, i, r, note);
        if vis.is_empty() {
            return self.quiet(f, r, if n.is_empty() { "empty" } else { "nothing matches" });
        }
        let w = r.width as usize;
        let rows: Rows = vis
            .iter()
            .map(|&j| {
                let x = &n[j];
                let indent = "  ".repeat(x.depth as usize);
                let open = is_open(x, &v.toggled) || !v.filter.is_empty();
                let mut spans = vec![Span::raw(indent.clone())];
                let key = if x.key.is_empty() { "(root)".to_string() } else { x.key.clone() };
                match x.children {
                    Some(c) => {
                        spans.push(Span::styled(if open { "▾ " } else { "▸ " }, self.st(pal.muted)));
                        spans.push(Span::styled(key, Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)));
                        let what = match (x.array, c) {
                            (true, _) => format!(" [{c}]"),
                            (false, 1) => " {1 key}".to_string(),
                            (false, _) => format!(" {{{c} keys}}"),
                        };
                        spans.push(Span::styled(what, self.st(pal.muted)));
                    }
                    None => {
                        spans.push(Span::raw("  "));
                        spans.push(Span::styled(format!("{key}: "), self.st(pal.accent)));
                        let val = collab::scalar(&x.value);
                        let room = w.saturating_sub(width(&indent) + 4 + width(&x.key));
                        let col = match &x.value {
                            Value::String(_) => pal.text,
                            Value::Null => pal.muted,
                            _ => pal.series(1),
                        };
                        spans.push(Span::styled(fit(&val, room.max(4)), self.st(col)));
                    }
                }
                (Line::from(spans), Some(j))
            })
            .collect();
        self.collab_rows(f, i, r, rows, hovered, false);
    }

    // -----------------------------------------------------------------------
    // diffstat
    // -----------------------------------------------------------------------

    fn draw_diffstat(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        d: &[collab::FileStat],
        vis: &[usize],
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let (ta, tr) = collab::diff_totals(d);
        self.note(f, i, r, self.filter_note(i, vis.len(), d.len()));
        if d.is_empty() {
            return self.quiet(f, r, "no changes");
        }
        let foot = if r.height >= 3 { 1 } else { 0 };
        let list = Rect::new(r.x, r.y, r.width, r.height - foot);
        let w = r.width as usize;
        let nums: Vec<(String, String)> = vis
            .iter()
            .map(|&j| match (d[j].added, d[j].removed) {
                (Some(a), Some(b)) => (format!("+{}", collab::lines(a)), format!("−{}", collab::lines(b))),
                _ => ("bin".into(), String::new()),
            })
            .collect();
        let aw = nums.iter().map(|n| width(&n.0)).max().unwrap_or(2);
        let rw = nums.iter().map(|n| width(&n.1)).max().unwrap_or(2);
        let most = vis
            .iter()
            .map(|&j| d[j].added.unwrap_or(0).saturating_add(d[j].removed.unwrap_or(0)))
            .max()
            .unwrap_or(1)
            .max(1);
        let path_w_full = vis.iter().map(|&j| width(&d[j].path)).max().unwrap_or(4);
        let bar_room = w.saturating_sub(path_w_full.min(40) + aw + rw + 4);
        let bar_w = bar_room.clamp(0, 24);
        let path_w = w.saturating_sub(aw + rw + 3 + if bar_w >= 4 { bar_w + 1 } else { 0 }).max(4);
        let rows: Rows = vis
            .iter()
            .zip(&nums)
            .map(|(&j, (a, b))| {
                let x = &d[j];
                let mut spans = vec![
                    Span::styled(format!("{:<path_w$}", fit_left(&x.path, path_w)), self.st(pal.text)),
                    Span::styled(format!(" {a:>aw$}"), self.st(pal.good)),
                    Span::styled(format!(" {b:>rw$}"), self.st(pal.bad)),
                ];
                if bar_w >= 4 {
                    // In u128, so counts near u64::MAX cannot overflow.
                    let (ad, rm) = (u128::from(x.added.unwrap_or(0)), u128::from(x.removed.unwrap_or(0)));
                    let len = ((ad + rm) * bar_w as u128).div_ceil(u128::from(most)).min(bar_w as u128) as usize;
                    let plus = if ad + rm == 0 { 0 } else { ((ad * len as u128 + (ad + rm) / 2) / (ad + rm)) as usize };
                    spans.push(Span::raw("  "));
                    spans.push(Span::styled("+".repeat(plus), self.st(pal.good)));
                    spans.push(Span::styled("−".repeat(len - plus), self.st(pal.bad)));
                }
                (Line::from(spans), Some(j))
            })
            .collect();
        if list.height > 0 {
            self.collab_rows(f, i, list, rows, hovered, false);
        }
        if foot == 1 {
            let n = d.len();
            let line = Line::from(vec![
                Span::styled(
                    format!("{n} file{} changed, ", if n == 1 { "" } else { "s" }),
                    self.st(pal.muted),
                ),
                Span::styled(format!("+{}", collab::lines(ta)), self.st(pal.good)),
                Span::styled(" ", self.st(pal.muted)),
                Span::styled(format!("−{}", collab::lines(tr)), self.st(pal.bad)),
            ]);
            f.render_widget(Paragraph::new(line), Rect::new(r.x, r.bottom() - 1, r.width, 1));
        }
    }

    // -----------------------------------------------------------------------
    // thread
    // -----------------------------------------------------------------------

    fn draw_thread(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        m: &[collab::Message],
        vis: &[usize],
        hovered: Option<usize>,
    ) {
        let pal = &self.palette;
        let v = self.view_of(i);
        let mut note = self.filter_note(i, vis.len(), m.len());
        if note.is_empty() {
            note.push(Span::styled(collab::count(m.len(), "message", "messages"), self.st(pal.muted)));
        }
        if v.paused.get() {
            let new = m.len().saturating_sub(v.paused_at.get());
            note.push(Span::styled(
                if new > 0 { format!(" · {new} new · End") } else { " · paused · End".into() },
                self.st(pal.warn),
            ));
        }
        self.note(f, i, r, note);
        if vis.is_empty() {
            return self.quiet(f, r, if m.is_empty() { "no messages" } else { "nothing matches" });
        }
        let tz = tz();
        let now = crate::views::now();
        let w = r.width as usize;
        let mut rows: Rows = vec![];
        let mut day = None::<String>;
        for &j in vis {
            let x = &m[j];
            if let Some(t) = x.at.filter(|t| *t > 1_000_000_000) {
                let d = collab::day_label(t, now, &tz);
                if day.as_ref() != Some(&d) {
                    let side = w.saturating_sub(width(&d) + 2);
                    let (l, r) = ("─".repeat(side / 2), "─".repeat(side - side / 2));
                    rows.push((
                        Line::from(Span::styled(format!("{l} {d} {r}"), self.st(pal.line))),
                        None,
                    ));
                    day = Some(d);
                }
            }
            let col = if x.me { pal.accent } else { self.name_color(&x.who) };
            let at = x
                .at
                .filter(|t| *t > 1_000_000_000)
                .map(|t| format!(" · {}", collab::clock_time(t, &tz, false)))
                .unwrap_or_default();
            rows.push((
                Line::from(vec![
                    Span::styled(fit(&x.who, w.saturating_sub(8)), Style::default().fg(col).add_modifier(Modifier::BOLD)),
                    Span::styled(at, self.st(pal.muted)),
                ]),
                Some(j),
            ));
            for part in wrap(&crate::translate::clean(&x.text), w.saturating_sub(2)) {
                rows.push((
                    Line::from(vec![
                        Span::styled("│ ", self.st(col)),
                        Span::styled(part, self.st(pal.text)),
                    ]),
                    Some(j),
                ));
            }
        }
        self.collab_rows(f, i, r, rows, hovered, true);
    }

    // -----------------------------------------------------------------------
    // needs: the needs-you card
    // -----------------------------------------------------------------------

    /// This panel's action keys as words: "f Focus pane · m Message".
    fn panel_keys(&self, i: usize) -> String {
        self.dash
            .actions
            .iter()
            .filter(|a| a.panel == Some(i))
            .map(|a| format!("{} {}", a.key, a.label))
            .collect::<Vec<_>>()
            .join(" · ")
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_needs(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        a: &[collab::Agent],
        vis: &[usize],
        hovered: Option<usize>,
        now: i64,
    ) {
        let pal = &self.palette;
        if a.is_empty() {
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled("✓ ", self.st(pal.good)),
                    Span::styled("nobody is waiting on you", self.st(pal.muted)),
                ])),
                Rect::new(r.x, r.y, r.width, 1),
            );
            return;
        }
        let waits = Span::styled(
            format!("{} waiting", a.len()),
            Style::default().fg(pal.warn).add_modifier(Modifier::BOLD),
        );
        let forms = if self.view_of(i).filter.is_empty() {
            vec![vec![waits]]
        } else {
            vec![self.filter_note(i, vis.len(), a.len())]
        };
        self.note_first(f, i, r, forms);
        if vis.is_empty() {
            return self.quiet(f, r, "nothing matches");
        }
        let w = r.width as usize;
        let keys = self.panel_keys(i);
        let mut rows: Rows = vec![];
        for (k, &j) in vis.iter().enumerate() {
            let x = &a[j];
            if k > 0 {
                rows.push((Line::from(""), None));
            }
            let (g, col) = self.collab_glyph(x.state);
            let mut head = vec![
                Span::styled(format!("{g} {} ", x.word), Style::default().fg(col).add_modifier(Modifier::BOLD)),
                Span::styled(x.label.clone(), Style::default().fg(pal.text).add_modifier(Modifier::BOLD)),
            ];
            let mut rest = vec![];
            if !x.place.is_empty() {
                rest.push(x.place.clone());
            }
            if let Some(t) = x.since {
                rest.push(format!("waiting {}", collab::dur(now - t)));
            }
            if !rest.is_empty() {
                let used: usize = head.iter().map(Span::width).sum();
                head.push(Span::styled(
                    fit(&format!(" · {}", rest.join(" · ")), w.saturating_sub(used)),
                    self.st(pal.muted),
                ));
            }
            rows.push((Line::from(head), Some(j)));
            // The question verbatim, wrapped; a very long one shows its start.
            let text = if x.last.is_empty() { "(no message)" } else { x.last.as_str() };
            // Each line wrapped, blank runs kept to one.
            let mut lines: Vec<String> = vec![];
            for l in text.lines() {
                if l.trim().is_empty() {
                    if lines.last().is_some_and(|p| !p.is_empty()) {
                        lines.push(String::new());
                    }
                } else {
                    lines.extend(wrap(l, w.saturating_sub(2)));
                }
            }
            if lines.len() > 8 {
                lines.truncate(8);
                if let Some(l) = lines.last_mut() {
                    *l = fit(&format!("{l} …"), w.saturating_sub(2));
                }
            }
            for l in lines {
                rows.push((
                    Line::from(vec![Span::raw("  "), Span::styled(l, self.st(pal.text))]),
                    Some(j),
                ));
            }
            if !keys.is_empty() {
                rows.push((
                    Line::from(Span::styled(fit(&format!("  {keys}"), w), self.st(pal.accent))),
                    Some(j),
                ));
            }
        }
        self.collab_rows(f, i, r, rows, hovered, false);
    }

    // -----------------------------------------------------------------------
    // calls: what an agent ran
    // -----------------------------------------------------------------------

    fn draw_calls(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        x: &[collab::Call],
        vis: &[usize],
        hovered: Option<usize>,
    ) {
        if x.iter().any(|c| c.input.is_some()) {
            return self.draw_tool_calls(f, i, r, x, vis, hovered);
        }
        let pal = &self.palette;
        let v = self.view_of(i);
        let failed = x.iter().filter(|c| c.state == State::Error).count();
        let mut note = self.filter_note(i, vis.len(), x.len());
        if note.is_empty() {
            note.push(Span::styled(collab::count(x.len(), "call", "calls"), self.st(pal.muted)));
            if failed > 0 {
                note.push(Span::styled(format!(" · ✕ {failed} failed"), self.st(pal.bad)));
            }
        }
        let mode = if v.paused.get() {
            let new = x.len().saturating_sub(v.paused_at.get());
            Span::styled(
                if new > 0 { format!("paused · {new} new · End") } else { "paused · End".into() },
                self.st(pal.warn),
            )
        } else {
            Span::styled("following", self.st(pal.good))
        };
        let mut full = note.clone();
        full.push(Span::raw(" · "));
        full.push(mode.clone());
        self.note_first(f, i, r, vec![full, note, vec![mode]]);
        if vis.is_empty() {
            return self.quiet(f, r, if x.is_empty() { "no calls yet" } else { "nothing matches" });
        }
        let w = r.width as usize;
        let mut rows: Rows = vec![];
        for &j in vis {
            let c = &x[j];
            let (g, col) = self.collab_glyph(c.state);
            let took = c.secs.map(|s| {
                if s < 10.0 { format!("{s:.1}s") } else { collab::dur_precise(s.round() as i64) }
            });
            let lead = format!("{g} {} ", c.verb);
            // The duration goes first, then the command shrinks; the word stays
            // until the command would drop under 10 columns.
            let full = match &took {
                Some(t) => format!("{} · {t}", c.word),
                None => c.word.clone(),
            };
            let right = [full, c.word.clone(), String::new()]
                .into_iter()
                .find(|r| r.is_empty() || w >= width(&lead) + width(&c.call).min(10) + 2 + width(r))
                .unwrap_or_default();
            let room = w.saturating_sub(width(&lead) + if right.is_empty() { 0 } else { width(&right) + 2 });
            let mut head = vec![
                Span::styled(format!("{g} "), self.st(col)),
                Span::styled(format!("{} ", c.verb), Style::default().fg(pal.text).add_modifier(Modifier::BOLD)),
                Span::styled(pad(&c.call, room), self.st(pal.text)),
            ];
            if !right.is_empty() {
                head.push(Span::styled(format!("  {right}"), self.st(col)));
            }
            rows.push((Line::from(head), Some(j)));
            // The last three lines of output under a └ gutter.
            let tail: Vec<&String> = c.output.iter().rev().take(3).rev().collect();
            let hidden = c.output.len().saturating_sub(3);
            let mut gutter = "  └ ";
            if hidden > 0 {
                rows.push((
                    Line::from(Span::styled(format!("{gutter}… +{}", collab::count(hidden, "line", "lines")), self.st(pal.muted))),
                    Some(j),
                ));
                gutter = "    ";
            }
            if tail.is_empty() && c.state != State::Working {
                rows.push((Line::from(Span::styled("  └ (no output)", self.st(pal.muted))), Some(j)));
            }
            for l in tail {
                rows.push((
                    Line::from(Span::styled(fit(&format!("{gutter}{l}"), w), self.st(pal.muted))),
                    Some(j),
                ));
                gutter = "    ";
            }
        }
        self.collab_rows(f, i, r, rows, hovered, true);
    }

    // -----------------------------------------------------------------------
    // quota: context, tokens, spend, rate limits
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn draw_quota(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        m: &[collab::Meter],
        vis: &[usize],
        hovered: Option<usize>,
        color: Color,
        now: i64,
    ) {
        let pal = &self.palette;
        if vis.is_empty() {
            return self.quiet(f, r, if m.is_empty() { "no quotas" } else { "nothing matches" });
        }
        let w = r.width as usize;
        let name_w = vis.iter().map(|&j| width(&m[j].name)).max().unwrap_or(0).min(16);
        let tails: Vec<String> = vis.iter().map(|&j| collab::meter_tail(&m[j], now)).collect();
        let tail_w = tails.iter().map(|t| width(t)).max().unwrap_or(0);
        // name, bar, "100% full", amounts: the bar takes what is left.
        let fixed = name_w + 1 + 10 + 2 + tail_w;
        let bar_w = w.saturating_sub(fixed).min(24);
        let show_tail = w >= name_w + 1 + 10 + 2 + 6;
        let rows: Rows = vis
            .iter()
            .zip(&tails)
            .map(|(&j, tail)| {
                let x = &m[j];
                let mut spans = vec![Span::styled(
                    format!("{:<name_w$} ", fit(&x.name, name_w)),
                    Style::default().fg(pal.text).add_modifier(Modifier::BOLD),
                )];
                if let Some(ratio) = x.ratio() {
                    let word = collab::meter_word(ratio);
                    let col = match word {
                        "full" => pal.bad,
                        "high" => pal.warn,
                        _ => color,
                    };
                    if bar_w >= 4 {
                        spans.extend(self.bar(ratio, bar_w, col));
                        spans.push(Span::raw(" "));
                    }
                    spans.push(Span::styled(
                        format!("{:>4}", format!("{:.0}%", ratio * 100.0)),
                        Style::default().fg(col).add_modifier(Modifier::BOLD),
                    ));
                    spans.push(Span::styled(format!(" {word:<4}"), self.st(col)));
                } else if bar_w >= 4 {
                    spans.push(Span::raw(" ".repeat(bar_w + 1 + 9)));
                }
                if show_tail {
                    let used: usize = spans.iter().map(Span::width).sum();
                    spans.push(Span::styled(fit(&format!("  {tail}"), w.saturating_sub(used)), self.st(pal.muted)));
                }
                (Line::from(spans), Some(j))
            })
            .collect();
        self.collab_rows(f, i, r, rows, hovered, false);
    }

    // -----------------------------------------------------------------------
    // diff: a unified diff with hunks and line numbers
    // -----------------------------------------------------------------------

    fn draw_patch(
        &self,
        f: &mut Frame,
        i: usize,
        r: Rect,
        x: &[collab::PatchLine],
        vis: &[usize],
        hovered: Option<usize>,
    ) {
        use collab::PatchKind as K;
        let pal = &self.palette;
        if x.is_empty() {
            return self.quiet(f, r, "no changes");
        }
        let files = collab::patch_files(x);
        let (ta, tr) = files.iter().fold((0, 0), |(a, r), f| (a + f.1, r + f.2));
        let hunks: Vec<usize> = (0..x.len()).filter(|&j| x[j].kind == K::Hunk).collect();
        let sel = self.panels[i].selected;
        let at = hunks.iter().filter(|&&h| h <= sel).count();
        let totals = vec![
            Span::styled(format!("{} ", collab::count(files.len(), "file", "files")), self.st(pal.muted)),
            Span::styled(format!("+{ta}"), self.st(pal.good)),
            Span::styled(" ", self.st(pal.muted)),
            Span::styled(format!("−{tr}"), self.st(pal.bad)),
        ];
        let where_ = match at {
            0 => format!("{} · ", collab::count(hunks.len(), "hunk", "hunks")),
            n => format!("hunk {n}/{} · ", hunks.len()),
        };
        let mut full = vec![Span::styled(where_, self.st(pal.text))];
        full.extend(totals.clone());
        let forms = if self.view_of(i).filter.is_empty() {
            vec![full, totals]
        } else {
            vec![self.filter_note(i, vis.len(), x.len())]
        };
        self.note_first(f, i, r, forms);
        let w = r.width as usize;
        let most = x.iter().filter_map(|l| l.old.max(l.new)).max().unwrap_or(1);
        let nw = most.to_string().len();
        let gutter = w >= 2 * nw + 2 + 30;
        let num = |n: Option<u32>| n.map_or(" ".repeat(nw), |n| format!("{n:>nw$}"));
        let mut rows: Rows = vec![];
        for &j in vis {
            let l = &x[j];
            let line = match l.kind {
                K::File => {
                    if !rows.is_empty() {
                        rows.push((Line::from(""), None));
                    }
                    let (a, rm) = files.iter().find(|f| f.0 == l.file).map_or((0, 0), |f| (f.1, f.2));
                    let counts = format!("  +{a} −{rm}");
                    Line::from(vec![
                        Span::styled(
                            fit_left(&l.file, w.saturating_sub(width(&counts))),
                            Style::default().fg(pal.text).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(counts, self.st(pal.muted)),
                    ])
                }
                K::Hunk => Line::from(Span::styled(fit(&l.text, w), self.st(pal.accent))),
                K::Meta => Line::from(Span::styled(
                    fit(&l.text, w),
                    Style::default().fg(pal.muted).add_modifier(Modifier::ITALIC),
                )),
                K::Context | K::Add | K::Remove => {
                    let (sign, col) = match l.kind {
                        K::Add => ("+", pal.good),
                        K::Remove => ("-", pal.bad),
                        _ => (" ", pal.text),
                    };
                    let mut spans = vec![];
                    if gutter {
                        spans.push(Span::styled(format!("{} {} ", num(l.old), num(l.new)), self.st(pal.muted)));
                    }
                    let used: usize = spans.iter().map(Span::width).sum();
                    spans.push(Span::styled(format!("{sign} "), self.st(col)));
                    spans.push(Span::styled(fit(&l.text, w.saturating_sub(used + 2)), self.st(col)));
                    Line::from(spans)
                }
            };
            rows.push((line, Some(j)));
        }
        self.collab_rows(f, i, r, rows, hovered, false);
    }

    /// A toast for each row that turned done, error or blocked since the last
    /// fetch, as the motion kinds do; more than three make one toast.
    pub(super) fn collab_toasts(&mut self, i: usize) {
        use super::motion::State as M;
        let (Ok(PanelData::Collab(now)), Some(PanelData::Collab(was))) = (&self.panels[i].data, &self.panels[i].before)
        else {
            return;
        };
        let was = was.states();
        let news: Vec<(State, String)> = now
            .states()
            .into_iter()
            .filter(|(name, st, _)| {
                matches!(st, State::Done | State::Error | State::Blocked)
                    && was.iter().any(|(n, old, _)| n == name && old != st)
            })
            .map(|(name, st, word)| (st, format!("{name} {word}")))
            .collect();
        let m = |s: State| match s {
            State::Done => M::Done,
            State::Error => M::Error,
            _ => M::Blocked,
        };
        let title = self.dash.panels[i].title.clone();
        match news.len() {
            0 => {}
            1..=3 => {
                for (st, text) in news {
                    self.toast(m(st), format!("{title}: {text}"));
                }
            }
            n => {
                let worst = news.iter().map(|x| x.0).min().unwrap_or(State::Done);
                self.toast(m(worst), format!("{title}: {n} changed"));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Input
    // -----------------------------------------------------------------------

    fn follows(&self, i: usize) -> bool {
        matches!(self.dash.panels[i].kind, Kind::Log | Kind::Thread | Kind::Calls)
    }

    /// Keep log and thread selections on the newest line while following.
    pub(super) fn collab_settle(&mut self, i: usize) {
        if self.follows(i) && !self.view_of(i).paused.get() {
            let n = self.len(i);
            self.panels[i].selected = n.saturating_sub(1);
        }
    }

    fn pause(&mut self, i: usize, paused: bool) {
        if !self.follows(i) {
            return;
        }
        let v = self.view_of(i);
        if paused && !v.paused.get() {
            v.paused_at.set(self.len(i));
        }
        v.paused.set(paused);
        if !paused {
            self.collab_settle(i);
        }
    }

    /// Keys the focused collaboration panel takes before the dashboard's
    /// own: movement, `/` filter, Enter to fold a tree, `w` to wrap a log.
    /// `Some(effect)` means the key was used.
    pub(super) fn collab_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        let kind = self.dash.panels.get(i)?.kind;
        if !kind.is_collab() {
            return None;
        }
        let action_key = |c: char| self.dash.actions.iter().any(|a| a.key == c);
        if self.panels[i].collab.editing {
            let v = &mut self.panels[i].collab;
            match k.code {
                KeyCode::Char(c) => v.filter.push(c),
                KeyCode::Backspace => {
                    v.filter.pop();
                }
                KeyCode::Enter => v.editing = false,
                KeyCode::Esc => {
                    v.editing = false;
                    v.filter.clear();
                }
                _ => {}
            }
            self.keep_visible(i);
            return Some(None);
        }
        // A key an action claims is the action's.
        if let KeyCode::Char(c) = k.code
            && action_key(c)
        {
            return None;
        }
        let now = crate::views::now();
        let (vis, extra) = match &self.panels[i].data {
            Ok(PanelData::Collab(c)) => {
                let vis = self.visible(i, c, now);
                let extra = match c {
                    Collab::Kanban { cards, .. } => Extra::Lanes(cards.iter().map(|c| c.lane).collect()),
                    Collab::Inspect(n) => Extra::Tree(n.clone()),
                    Collab::Patch(x) => Extra::Hunks(
                        (0..x.len()).filter(|&j| x[j].kind == collab::PatchKind::Hunk).collect(),
                    ),
                    _ => Extra::None,
                };
                (vis, extra)
            }
            _ => return None,
        };
        let sel = self.panels[i].selected;
        let pos = vis.iter().position(|&j| j == sel);
        let page = self.view_of(i).height.get().max(1);
        let step = |d: i64| -> Option<usize> {
            if vis.is_empty() {
                return None;
            }
            let p = pos.map_or(0, |p| p as i64 + d);
            Some(vis[p.clamp(0, vis.len() as i64 - 1) as usize])
        };
        let mut to: Option<usize> = None;
        let code = k.code;
        match (code, &extra) {
            (KeyCode::Char('/'), _) if kind != Kind::Clock => {
                self.panels[i].collab.editing = true;
                return Some(None);
            }
            (KeyCode::Esc, _) if !self.panels[i].collab.filter.is_empty() => {
                self.panels[i].collab.filter.clear();
                self.keep_visible(i);
                return Some(None);
            }
            (KeyCode::Char('w'), _) if kind == Kind::Log => {
                let v = &mut self.panels[i].collab;
                v.wrap_flipped = !v.wrap_flipped;
                return Some(None);
            }
            (KeyCode::Char('f'), _) if self.follows(i) => {
                let paused = self.view_of(i).paused.get();
                self.pause(i, !paused);
                if paused {
                    to = vis.last().copied();
                }
            }
            (KeyCode::Left | KeyCode::Char('h') | KeyCode::Right | KeyCode::Char('l'), Extra::Lanes(lanes)) => {
                let right = matches!(code, KeyCode::Right | KeyCode::Char('l'));
                let cur = lanes.get(sel).copied().unwrap_or(0);
                let row = vis.iter().filter(|&&j| lanes[j] == cur).position(|&j| j == sel).unwrap_or(0);
                let n_lanes = lanes.iter().max().map_or(0, |m| m + 1);
                let mut l = cur as i64;
                loop {
                    l += if right { 1 } else { -1 };
                    if l < 0 || l >= n_lanes as i64 {
                        break;
                    }
                    let mine: Vec<usize> = vis.iter().copied().filter(|&j| lanes[j] == l as usize).collect();
                    if !mine.is_empty() {
                        to = Some(mine[row.min(mine.len() - 1)]);
                        break;
                    }
                }
            }
            (KeyCode::Up | KeyCode::Char('k') | KeyCode::Down | KeyCode::Char('j'), Extra::Lanes(lanes)) => {
                let down = matches!(code, KeyCode::Down | KeyCode::Char('j'));
                let cur = lanes.get(sel).copied().unwrap_or(0);
                let mine: Vec<usize> = vis.iter().copied().filter(|&j| lanes[j] == cur).collect();
                let p = mine.iter().position(|&j| j == sel).unwrap_or(0) as i64 + if down { 1 } else { -1 };
                if !mine.is_empty() {
                    to = Some(mine[p.clamp(0, mine.len() as i64 - 1) as usize]);
                }
            }
            (KeyCode::Char(']' | 'n'), Extra::Hunks(h)) => to = h.iter().copied().find(|&j| j > sel),
            (KeyCode::Char('[' | 'p'), Extra::Hunks(h)) => {
                to = h.iter().copied().rev().find(|&j| j < sel);
            }
            (KeyCode::Right | KeyCode::Char('l'), Extra::Tree(n)) => {
                if n.get(sel).is_some_and(|x| x.children.is_some() && !is_open(x, &self.panels[i].collab.toggled)) {
                    self.toggle(i, &n[sel].path);
                } else {
                    to = step(1);
                }
            }
            (KeyCode::Left | KeyCode::Char('h'), Extra::Tree(n)) => match n.get(sel) {
                Some(x) if x.children.is_some() && is_open(x, &self.panels[i].collab.toggled) && x.depth > 0 => {
                    self.toggle(i, &x.path.clone())
                }
                Some(x) => to = (0..sel).rev().find(|&p| n[p].depth < x.depth),
                None => {}
            },
            (KeyCode::Up | KeyCode::Char('k') | KeyCode::Left | KeyCode::Char('h'), _) => {
                let d = if kind == Kind::Checks && matches!(code, KeyCode::Up | KeyCode::Char('k')) {
                    self.view_of(i).cols.get().max(1) as i64
                } else {
                    1
                };
                to = step(-d);
                self.pause(i, true);
            }
            (KeyCode::Down | KeyCode::Char('j') | KeyCode::Right | KeyCode::Char('l'), _) => {
                let d = if kind == Kind::Checks && matches!(code, KeyCode::Down | KeyCode::Char('j')) {
                    self.view_of(i).cols.get().max(1) as i64
                } else {
                    1
                };
                to = step(d);
                if self.follows(i) && to == vis.last().copied() {
                    self.pause(i, false);
                }
            }
            (KeyCode::PageUp, _) => {
                to = step(-(page as i64));
                self.pause(i, true);
            }
            (KeyCode::PageDown, _) => to = step(page as i64),
            (KeyCode::Home | KeyCode::Char('g'), _) => {
                to = vis.first().copied();
                self.pause(i, true);
            }
            (KeyCode::End | KeyCode::Char('G'), _) => {
                to = vis.last().copied();
                self.pause(i, false);
            }
            _ => return None,
        }
        if let Some(t) = to {
            self.panels[i].selected = t;
            self.panels[i].unpicked = false;
            self.view_of(i).reveal.set(true);
        }
        Some(None)
    }

    /// The focused panel's own keys for `?`, leaving out any an action takes.
    pub(super) fn collab_help(&self) -> Vec<String> {
        let Some(p) = self.dash.panels.get(self.focus).filter(|p| p.kind.is_collab()) else {
            return vec![];
        };
        let mut keys: Vec<(&str, &str)> = vec![];
        if p.kind != Kind::Clock {
            keys.push(("/", "filter this panel (Enter keeps it, Esc clears)"));
            keys.push(("Home End  g G", "first, last"));
        }
        match p.kind {
            Kind::Log | Kind::Thread | Kind::Calls => {
                keys.push(("f", "pause or follow the newest line (End follows too)"))
            }
            Kind::Inspect => keys.push(("← → Enter", "fold and unfold")),
            Kind::Kanban => keys.push(("← →", "the next lane")),
            Kind::Diff => keys.push(("[ ]  p n", "the previous or next hunk")),
            Kind::Checks => keys.push(("↑ ↓", "a row of the grid")),
            _ => {}
        }
        if p.kind == Kind::Log {
            keys.push(("w", "wrap or cut long lines"));
        }
        let taken = |k: &str| {
            k.chars().count() == 1 && self.dash.actions.iter().any(|a| k.starts_with(a.key))
        };
        let mut out = vec![format!("in {}:", p.title)];
        for (k, what) in keys {
            let k: String = k.split("  ").filter(|k| !taken(k)).collect::<Vec<_>>().join("  ");
            if !k.trim().is_empty() {
                out.push(format!("{k:<20}{what}"));
            }
        }
        out
    }

    /// After the filter changes, the selection stays on something shown.
    fn keep_visible(&mut self, i: usize) {
        let now = crate::views::now();
        let vis = match &self.panels[i].data {
            Ok(PanelData::Collab(c)) => self.visible(i, c, now),
            _ => return,
        };
        let sel = self.panels[i].selected;
        if !vis.contains(&sel)
            && let Some(&first) = if self.follows(i) { vis.last() } else { vis.first() }
        {
            self.panels[i].selected = first;
        }
        self.view_of(i).reveal.set(true);
    }

    fn toggle(&mut self, i: usize, path: &str) {
        let t = &mut self.panels[i].collab.toggled;
        if !t.remove(path) {
            t.insert(path.to_string());
        }
    }

    /// Enter or a double-click: a tree folds or unfolds; other kinds open
    /// the detail popup (false).
    pub(super) fn collab_enter(&mut self, i: usize) -> bool {
        let path = match &self.panels[i].data {
            Ok(PanelData::Collab(Collab::Inspect(n))) => n
                .get(self.panels[i].selected)
                .filter(|x| x.children.is_some() && x.depth > 0)
                .map(|x| x.path.clone()),
            _ => None,
        };
        match path {
            Some(p) => {
                self.toggle(i, &p);
                true
            }
            None => false,
        }
    }

    /// The wheel: move what is shown; on a log, scrolling up pauses the
    /// follow and scrolling back to the end resumes it.
    pub(super) fn collab_scroll(&mut self, i: usize, d: i64) {
        let v = self.view_of(i);
        let max = v.rows.get().saturating_sub(v.height.get());
        let top = (v.top.get() as i64 + d).clamp(0, max as i64) as usize;
        v.top.set(top);
        if self.follows(i) {
            self.pause(i, top < max);
        }
    }
}

enum Extra {
    None,
    Lanes(Vec<usize>),
    Tree(Vec<Node>),
    /// A diff's hunk header lines, for [ and ].
    Hunks(Vec<usize>),
}

fn collab_join(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_string(),
        (_, true) => a.to_string(),
        _ => format!("{a}: {b}"),
    }
}

fn is_open(n: &Node, toggled: &HashSet<String>) -> bool {
    (n.depth == 0) != toggled.contains(&n.path)
}

fn node_matches(n: &Node, q: &str) -> bool {
    n.key.to_lowercase().contains(q)
        || (n.children.is_none() && collab::scalar(&n.value).to_lowercase().contains(q))
}

/// Nodes shown: unfolded ones, or with a filter, matches and their ancestors.
fn inspect_visible(nodes: &[Node], toggled: &HashSet<String>, filter: &str) -> Vec<usize> {
    if filter.is_empty() {
        let mut out = vec![];
        let mut j = 0;
        while j < nodes.len() {
            out.push(j);
            let n = &nodes[j];
            j = if n.children.is_some() && !is_open(n, toggled) {
                n.end
            } else {
                j + 1
            };
        }
        return out;
    }
    let q = filter.to_lowercase();
    let mut parent = vec![None; nodes.len()];
    let mut stack: Vec<usize> = vec![];
    for (j, n) in nodes.iter().enumerate() {
        while stack.last().is_some_and(|&p| nodes[p].depth >= n.depth) {
            stack.pop();
        }
        parent[j] = stack.last().copied();
        stack.push(j);
    }
    let mut keep = vec![false; nodes.len()];
    for (j, n) in nodes.iter().enumerate() {
        if node_matches(n, &q) {
            let mut at = Some(j);
            while let Some(p) = at {
                if keep[p] {
                    break;
                }
                keep[p] = true;
                at = parent[p];
            }
        }
    }
    (0..nodes.len()).filter(|&j| keep[j]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Preset;
    use crossterm::event::{KeyEventKind, KeyEventState};
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;

    const GALLERY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/gallery/agents.toml");

    fn gallery() -> Dashboard {
        let text = std::fs::read_to_string(GALLERY).unwrap();
        Dashboard::parse(&text).unwrap()
    }

    /// A dashboard of the gallery's panels `keep`, fed from its files the way
    /// a file source wraps them.
    fn dash(keep: &[usize]) -> Dash {
        // The gallery's events and sessions carry fixed times on 5 and 6 Dec
        // 2026, so the clock is pinned just after the last of them: Today and
        // Yesterday then mean the same on every run, on any date.
        crate::views::FROZEN_NOW.with(|c| c.set(Some(1_796_590_800))); // Sun 6 Dec 2026 21:00 UTC
        let mut spec = gallery();
        let all = std::mem::take(&mut spec.panels);
        spec.panels = keep.iter().map(|&k| all[k].clone()).collect();
        let dir = std::path::Path::new(GALLERY).parent().unwrap();
        let files: Vec<Option<String>> = spec
            .sources
            .iter()
            .map(|s| match &s.fetch {
                crate::dash::spec::Fetch::File(p) => std::fs::read_to_string(dir.join(p)).ok(),
                _ => None,
            })
            .collect();
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        for (k, text) in files.into_iter().enumerate() {
            let text = text.expect("gallery data file");
            d.set_fetched(
                k,
                Fetched {
                    at: crate::views::now(),
                    result: json!({"content": [{"type": "text", "text": text}]}),
                },
            );
        }
        // At rest, past the first data's cascade.
        d.panels.iter_mut().for_each(|p| p.changed = None);
        // One kind in its box, as on a board of several.
        d.keep_box = true;
        d
    }

    fn render(d: &Dash, w: u16, h: u16) -> (Terminal<TestBackend>, String) {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let text = crate::dash::print_buffer(t.backend().buffer());
        (t, text)
    }

    fn find(t: &Terminal<TestBackend>, needle: &str) -> (u16, u16) {
        let buf = t.backend().buffer();
        for y in 0..buf.area.height {
            let cells: Vec<String> = (0..buf.area.width).map(|x| buf[(x, y)].symbol().to_string()).collect();
            if let Some(byte) = cells.concat().find(needle) {
                let (mut x, mut acc) = (0, 0);
                while acc < byte {
                    acc += cells[x].len();
                    x += 1;
                }
                return (x as u16, y);
            }
        }
        panic!("{needle:?} not on screen:\n{}", crate::dash::print_buffer(buf));
    }

    /// Review A6: a feed row whose who and what are both empty (a meeting
    /// saved with no title) says "untitled" in the muted role, not a bare
    /// time; so does the one-line summary.
    #[test]
    fn an_empty_feed_row_says_untitled() {
        let spec = Dashboard::parse(
            r#"
title = "t"
[[source]]
id = "s"
file = "x.json"
[[panel]]
title = "Meetings"
source = "s"
kind = "feed"
items = "meetings"
fields = { at = "start", what = "title" }
"#,
        )
        .unwrap();
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        let rows = json!({"meetings": [
            {"start": "2026-12-05T17:51:00Z", "title": "Catch up"},
            {"start": "2026-12-04T14:15:00Z", "title": ""},
        ]});
        d.set_fetched(
            0,
            Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": rows.to_string()}]}) },
        );
        d.panels.iter_mut().for_each(|p| p.changed = None);
        let (t, text) = render(&d, 60, 10);
        // The second row: the first is selected, and selection restyles it.
        let (x, y) = find(&t, "untitled");
        assert_eq!(t.backend().buffer()[(x, y)].fg, d.palette.muted, "{text}");
        assert!(text.contains("Catch up"), "{text}");
        // The summary names the newest; with it untitled, it says so.
        let PanelData::Collab(c) = d.panels[0].data.as_ref().unwrap() else { panic!("a feed") };
        assert_eq!(c.summary(0), "2 events · latest: Catch up");
        let rows = json!({"meetings": [{"start": "2026-12-05T17:51:00Z", "title": ""}]});
        d.set_fetched(
            0,
            Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": rows.to_string()}]}) },
        );
        let PanelData::Collab(c) = d.panels[0].data.as_ref().unwrap() else { panic!("a feed") };
        assert_eq!(c.summary(0), "1 event · latest: untitled");
    }

    fn key(d: &mut Dash, c: KeyCode) -> Option<Effect> {
        d.key(KeyEvent {
            code: c,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        })
    }

    fn mouse(d: &mut Dash, kind: MouseEventKind, (x, y): (u16, u16)) -> Option<Effect> {
        d.mouse(MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        })
    }

    fn title_index(title: &str) -> usize {
        gallery().panels.iter().position(|p| p.title == title).unwrap()
    }

    #[test]
    fn every_kind_renders_at_three_sizes_in_the_terminal_theme() {
        // (panel, text at 30x6, at 60x20, at 160x40)
        let want = [
            ("Alert", "CRITICAL", "disk 97% full", "queue depth 812"),
            ("Agents", "✕1 ▲1 ◐3", "▲ blocked motion", "✕ 1 error · ▲ 1 blocked · ◐ 3 working · ○ 1 idle · ✓ 1 done · 7 total"),
            ("Approvals", "high", "Deploy web to production", "3 waiting · 1 high risk"),
            ("Plan", "Read the", "2/7 done", "Reduced motion switch"),
            ("Deploy web", "migrate database (4/6)", "ETA", "elapsed"),
            ("Health", "✕ 1 down", "6/8 up · ✕ 1 down", "cache  degraded"),
            ("App log", "fetched 14", "rolled back", "12 lines · following"),
            ("Activity", "Today", "merged core part 1", "Yesterday"),
            ("Board", "todo 3", "Agent board", "review 1"),
            ("Clock", ":", "UTC", "New York"),
            ("Changes", "+412", "7 files changed", "src/dash/ui/agents.rs"),
            ("Countdown", "07:30", "07:30", "07:30"),
            ("Thread", "lead", "needs-you card", "5 messages"),
            ("Config", "(root)", "title: \"Night shift\"", "lanes [6]"),
            ("Waiting on you", "▲ blocked motion", "Which easing should the comet use:", "o Jump to pane"),
            ("Calls", "◐ Ran cargo test a…  running", "exit 101", "5 calls · ✕ 1 failed · following"),
            ("Usage", "context", "86% high", "124k of 200k tokens"),
            ("Diff", "+5 −3", "@@ -12,7 +12,8 @@", "13    -     let frame = FRAMES[step as usize % 8];"),
        ];
        for (title, small, medium, large) in want {
            let mut d = dash(&[title_index(title)]);
            for (w, h, text) in [(30, 6, small), (60, 20, medium), (160, 40, large)] {
                let (t, screen) = render(&d, w, h);
                assert!(screen.contains(text), "{title} at {w}x{h}: {text:?} missing:\n{screen}");
                for cell in t.backend().buffer().content.iter() {
                    assert_eq!(cell.bg, Color::Reset, "{title} at {w}x{h}: {:?}", cell.symbol());
                    assert!(!matches!(cell.fg, Color::Rgb(..)), "{title} at {w}x{h}");
                }
            }
            // The smallest terminals: 20x3, and a panel under 12 columns
            // (the tiny form). Each still says something.
            for (w, h) in [(20, 3), (13, 6)] {
                let (t, s) = render(&d, w, h);
                assert!(t.backend().buffer().content.iter().all(|c| c.bg == Color::Reset), "{title} at {w}x{h}");
                // The panel's rows: not the header above or the key footer below.
                let lines: Vec<&str> = s.lines().collect();
                let panel = &lines[1..lines.len() - 1];
                let inside: String = panel.iter().flat_map(|l| l.chars()).filter(|c| c.is_alphanumeric()).collect();
                assert!(!inside.is_empty(), "{title} at {w}x{h} shows nothing:\n{s}");
            }
            // A one-row panel says what it holds in one line.
            d.dash.panels[0].height = Some(3);
            let (_, one) = render(&d, 40, 5);
            assert!(one.lines().nth(2).is_some_and(|l| l.trim().len() > 4), "{title} in one row:\n{one}");
        }
        let all: Vec<usize> = (0..gallery().panels.len()).collect();
        let d = dash(&all);
        let (t, _) = render(&d, 160, 60);
        assert!(t.backend().buffer().content.iter().all(|c| c.bg == Color::Reset));
    }

    /// The gallery's data cut to one of everything: every list keeps its
    /// first item, a log or numstat its first line, a plan its first task.
    fn one_each(d: &mut Dash) {
        fn first(v: Value) -> Value {
            match v {
                Value::Array(a) => Value::Array(a.into_iter().take(1).map(first).collect()),
                Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k, first(v))).collect()),
                other => other,
            }
        }
        let dir = std::path::Path::new(GALLERY).parent().unwrap();
        for k in 0..d.dash.sources.len() {
            let crate::dash::spec::Fetch::File(p) = &d.dash.sources[k].fetch else { continue };
            let text = std::fs::read_to_string(dir.join(p)).unwrap();
            let one = match serde_json::from_str::<Value>(&text) {
                Ok(v) => first(v).to_string(),
                Err(_) if p.ends_with(".md") => {
                    let mut tasks = 0;
                    text.lines()
                        .filter(|l| !l.starts_with("- [") || { tasks += 1; tasks == 1 })
                        .collect::<Vec<_>>()
                        .join("\n")
                }
                Err(_) => text.lines().next().unwrap_or_default().to_string(),
            };
            let result = json!({"content": [{"type": "text", "text": one}]});
            d.set_fetched(k, Fetched { at: crate::views::now(), result });
        }
    }

    #[test]
    fn one_of_anything_is_counted_in_the_singular() {
        let all: Vec<usize> = (0..gallery().panels.len()).collect();
        let mut d = dash(&all);
        one_each(&mut d);
        let (_, mut s) = render(&d, 120, 200);
        for p in &d.panels {
            if let Ok(PanelData::Collab(c)) = &p.data {
                s += &format!("\n{}", c.summary(crate::views::now()));
            }
        }
        for noun in [
            "events", "lines", "errors", "messages", "calls", "files", "hunks", "steps", "nodes", "keys",
            "items", "tasks", "agents", "checks", "cards", "waiting on yous",
        ] {
            let one = format!("1 {noun}");
            for (at, _) in s.match_indices(&one) {
                let before = s[..at].chars().last().unwrap_or(' ');
                assert!(before.is_ascii_digit() || before == ',' || before == '/', "{one:?}:\n{s}");
            }
        }
        for want in ["1 event", "1 line", "1 message", "1 call", "1 file"] {
            assert!(s.contains(want), "{want:?} missing:\n{s}");
        }
    }

    #[test]
    fn a_cut_check_name_keeps_its_ellipsis_and_a_space() {
        let mut d = dash(&[title_index("Health")]);
        let rows = json!({
            "Check Dependencies": "success",
            "Check Pull Requests": "startup_failure",
            "Continuous Integration / build and test": "timed_out",
            "Deploy preview": "cancelled",
            "Lint": "action_required",
        });
        let k = d.dash.panels[0].source.unwrap();
        d.set_fetched(k, Fetched {
            at: crate::views::now(),
            result: json!({"content": [{"type": "text", "text": rows.to_string()}]}),
        });
        let (_, s) = render(&d, 80, 10);
        assert!(s.contains("✕ Continuous Integrat… timed out"), "a gap after the cut:\n{s}");
        assert!(s.contains("✕ Check Pull Requests  startup f…"), "GitHub's words, spaced:\n{s}");
        assert!(s.contains("○ Deploy preview") && s.contains("▲ Lint"), "{s}");
        assert!(s.contains("1/5 up · ✕ 2 down"), "startup_failure and timed_out are down:\n{s}");
    }

    /// Every popup the dashboard can open, over the agents gallery plus a
    /// tool action.
    fn every_popup() -> (Dash, Vec<Popup>) {
        let extra = Dashboard::parse(
            "title = \"t\"\n[[action]]\nkey = \"x\"\nlabel = \"Call\"\ncommand = [\"server\"]\ntool = \"ping\"\nargs = { to = \"a long value that wraps across lines\" }\n",
        )
        .unwrap();
        let all: Vec<usize> = (0..gallery().panels.len()).collect();
        let mut d = dash(&all);
        d.dash.actions.extend(extra.actions);
        d.interactive = true;
        let exec = d.dash.actions.iter().position(|a| a.via == Via::Exec && a.input.is_some()).unwrap();
        let tool = d.dash.actions.len() - 1;
        let mut out = vec![];
        d.request_action(exec);
        out.push(d.popup.take().unwrap());
        for (a, input) in [(exec, Some("hello".to_string())), (tool, None)] {
            let row = d.dash.actions[a].panel.and_then(|p| d.selected_row(p));
            d.confirm_action(a, input, row);
            out.push(d.popup.take().expect("a confirm"));
        }
        out.extend([
            Popup::Detail { title: "row".into(), lines: vec!["a: 1".into(); 30], scroll: 3, panel: Some(1) },
            Popup::Detail { title: "toasts".into(), lines: vec!["toast".into(); 30], scroll: 0, panel: None },
            Popup::Result { title: "ran".into(), lines: vec!["ok".into(); 30], error: false, scroll: 2 },
            Popup::ReadOnly { tools: vec!["gmail.search".into()], commands: vec![], servers: vec![], sessions: false, scroll: 0, review: Default::default() },
            Popup::Help { scroll: Default::default() },
            Popup::Commands { query: "re".into(), selected: 0 },
        ]);
        (d, out)
    }

    #[test]
    fn a_confirm_runs_only_what_the_owner_has_seen() {
        let (mut d, _) = every_popup();
        let a = d.dash.actions.iter().position(|a| a.via == Via::Exec && a.input.is_some()).unwrap();
        d.request_action(a);
        let typed = format!("a\tb {}END", "x".repeat(511));
        for c in typed.chars() {
            key(&mut d, if c == '\t' { KeyCode::Tab } else { KeyCode::Char(c) });
        }
        if let Some(Popup::Input { text, .. }) = &mut d.popup {
            *text = typed.clone();
        }
        key(&mut d, KeyCode::Enter);
        let Some(Popup::Confirm { command: Some(shown), .. }) = d.popup.clone() else { panic!("{:?}", d.popup) };
        assert_eq!(shown.args.last(), Some(&typed), "the argument as typed, tab and all");
        assert!(std::path::Path::new(&shown.program).is_absolute());
        for (w, h) in [(20, 3), (40, 6), (1, 1)] {
            render(&d, w, h);
            assert_eq!(key(&mut d, KeyCode::Char('y')), None, "{w}x{h} cannot show it all");
            assert!(d.popup.is_some(), "the confirm stays open");
        }
        let (_, mut all) = render(&d, 60, 12);
        assert!(!all.contains("xEND\"") && all.contains("read to the end"), "the end is below:\n{all}");
        assert_eq!(key(&mut d, KeyCode::Char('y')), None);
        for _ in 0..40 {
            key(&mut d, KeyCode::Down);
            all += &render(&d, 60, 12).1;
        }
        assert!(all.contains("xEND\""), "scrolling reaches the end");
        assert!(all.contains("\"a\\tb xxxx"), "a tab shows as \\t, not as a space:\n{all}");
        d.a_moment_later();
        let Some(Effect::Run { command, .. }) = key(&mut d, KeyCode::Char('y')) else { panic!("{:?}", d.status) };
        assert_eq!(command, Some(shown), "what runs is what was shown");
    }

    /// A dashboard in its own folder with a stub that prints the argv it
    /// gets, NUL-separated, and a Send action wired to it like the shipped
    /// one.
    fn stub_dash(exec: &str, block: &str) -> (Dash, std::path::PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("faceplate-stub-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let stub = dir.join("stub");
        std::fs::write(&stub, "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\0' \"$a\"; done\n").unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut spec = Dashboard::parse(&format!(
            "title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"rows.json\"\n[[panel]]\nid = \"agents\"\ntitle = \"Agents\"\nsource = \"s\"\nkind = \"agents\"\n[[action]]\nkey = \"m\"\nlabel = \"Send\"\npanel = \"agents\"\ninput = \"Message\"\nexec = {exec}\n"
        ))
        .unwrap();
        spec.dir = dir.clone();
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        d.interactive = true;
        let rows = json!([{"label": "lead", "state": "blocked", "block_id": block}]).to_string();
        d.set_fetched(0, Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": rows}]}) });
        (d, dir)
    }

    fn answer(d: &mut Dash, text: &str) {
        d.request_action(0);
        if let Some(Popup::Input { text: t, .. }) = &mut d.popup {
            *t = text.into();
        }
        key(d, KeyCode::Enter);
    }

    /// Verify finding 1: a row or typed value is checked as it lands in the
    /// action, before the y/N: it never names a secret, and never makes an
    /// exec action say a write word its spec does not. Codex's rows.
    #[test]
    fn a_filled_action_is_checked_before_its_confirm_opens() {
        let board = |exec: &str, tool: &str| {
            let spec = Dashboard::parse(&format!(
                "title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"rows.json\"\n[[panel]]\nid = \"rows\"\ntitle = \"Rows\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [\"rows[].name\"]\n[[action]]\nkey = \"m\"\nlabel = \"Note\"\npanel = \"rows\"\ninput = \"Note\"\n{exec}\n{tool}"
            ))
            .unwrap();
            let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
            d.interactive = true;
            let rows = json!({"rows": [{"name": "delete"}, {"name": "token-fixture-only"}, {"name": "plain"}, {"name": "keyed", "meta": {"token-fixture-only": 1}}]}).to_string();
            d.set_fetched(0, Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": rows}]}) });
            d
        };
        let opened = |d: &mut Dash, row: usize, typed: &str| {
            d.panels[0].selected = row;
            d.status = None;
            d.popup = None;
            answer(d, typed);
            (matches!(d.popup, Some(Popup::Confirm { .. })), d.status.clone().map(|(m, _)| m).unwrap_or_default())
        };
        // From the row.
        let mut d = board(r#"exec = ["/bin/echo", "note", "{name}", "--", "{input}"]"#, "");
        let (open, why) = opened(&mut d, 0, "hi");
        assert!(!open && why.contains("\"delete\"") && why.contains("writes"), "{why}");
        let (open, why) = opened(&mut d, 1, "hi");
        assert!(!open && why.contains("secret"), "{why}");
        // Re-verify 3: the footer names where, never the value.
        assert!(!why.contains("token") && why.contains("argument 3"), "{why}");
        assert!(opened(&mut d, 2, "hi").0, "a plain row opens the confirm");
        // From the typed input, and split across the spec and the value.
        let (open, why) = opened(&mut d, 2, "delete");
        assert!(!open && why.contains("writes"), "{why}");
        let mut d = board(r#"exec = ["/bin/echo", "note", "tok{input}"]"#, "");
        let (open, why) = opened(&mut d, 2, "en");
        assert!(!open && why.contains("secret") && !why.contains("token"), "{why}");
        // Re-verify 1: a write verb attached to a short option, or after
        // a long option's =, is a write too. Codex's echo fixture.
        for exec in [r#"["/bin/echo", "note", "-X{input}"]"#, r#"["/bin/echo", "note", "--method={input}"]"#] {
            let mut d = board(&format!("exec = {exec}"), "");
            let (open, why) = opened(&mut d, 2, "POST");
            assert!(!open && why.contains("writes"), "{exec}: {why}");
            assert!(opened(&mut d, 2, "GET").0, "{exec}: {:?}", d.status);
        }
        // Last: in a group of short flags, an option that takes a value
        // takes the rest of the group, and a value after a space too.
        let mut d = board(r#"exec = ["/bin/echo", "note", "-s{input}"]"#, "");
        for typed in ["XPOST", "X POST"] {
            let (open, why) = opened(&mut d, 2, typed);
            assert!(!open && why.contains("writes"), "-s{typed}: {why}");
        }
        assert!(opened(&mut d, 2, "XGET").0, "{:?}", d.status);
        // A write word the spec says itself is the action's own: it opens.
        let mut d = board(r#"exec = ["/bin/echo", "delete", "{name}"]"#, "");
        assert!(opened(&mut d, 2, "hi").0, "{:?}", d.status);
        // A tool action's filled args never carry a secret.
        let mut d = board(r#"command = ["server"]"#, "tool = \"note\"\nargs = { text = \"{name}\" }");
        let (open, why) = opened(&mut d, 1, "hi");
        assert!(!open && why.contains("secret"), "{why}");
        assert!(opened(&mut d, 2, "hi").0, "{:?}", d.status);
        // Last: a secret in a filled object's key is refused without the
        // footer echoing the key.
        let mut d = board(r#"command = ["server"]"#, "tool = \"note\"\nargs = { meta = \"{meta}\" }");
        let (open, why) = opened(&mut d, 3, "hi");
        assert!(!open && why.contains("secret") && why.contains("meta") && !why.contains("token"), "{why}");
    }

    #[test]
    fn a_value_never_becomes_a_flag_and_the_child_gets_the_argv_shown() {
        let send = r#"["./stub", "send", "--submit", "-b", "{block_id}", "--", "{input}"]"#;
        for typed in ["--help", "two\nlines", "-b block:other"] {
            let (mut d, dir) = stub_dash(send, "block:a3");
            answer(&mut d, typed);
            let (_, s) = render(&d, 100, 40);
            d.a_moment_later();
            let Some(Effect::Run { command: Some(c), .. }) = key(&mut d, KeyCode::Char('y')) else {
                panic!("{typed:?}: {:?}\n{s}", d.status)
            };
            assert_eq!(c.args, ["send", "--submit", "-b", "block:a3", "--", typed]);
            for a in &c.args {
                assert!(s.contains(&format!("{a:?}")), "the preview shows {a:?}:\n{s}");
            }
            let rt = tokio::runtime::Runtime::new().unwrap();
            let out = rt.block_on(crate::dash::run_command(&c, &c.program)).unwrap();
            let got: Vec<&str> = out["content"][0]["text"].as_str().unwrap().split_terminator('\0').collect();
            assert_eq!(got, c.args, "the child's argv is the preview's");
            std::fs::remove_dir_all(dir).ok();
        }
        // No `--` before the value: one that starts with - is refused.
        let (mut d, dir) = stub_dash(r#"["./stub", "send", "{input}"]"#, "block:a3");
        answer(&mut d, "--help");
        assert!(!matches!(d.popup, Some(Popup::Confirm { .. })));
        assert!(d.status.as_ref().is_some_and(|(m, err)| *err && m.contains("could act as an option")), "{:?}", d.status);
        std::fs::remove_dir_all(dir).ok();
        // A block ID from data must be one.
        for bad in ["--help", "lead", "block:", "block:a3 x"] {
            let (mut d, dir) = stub_dash(send, bad);
            answer(&mut d, "hi");
            assert!(d.status.as_ref().is_some_and(|(m, _)| m.contains("not a Rex block ID")), "{bad}: {:?}", d.status);
            std::fs::remove_dir_all(dir).ok();
        }
        // The program is the spec's, never a row's.
        let e = Dashboard::parse("title = \"t\"\n[[action]]\nkey = \"x\"\nlabel = \"X\"\nexec = [\"{tool}\", \"a\"]\n").unwrap_err();
        assert!(format!("{e:#}").contains("program cannot be a {template}"), "{e:#}");
    }

    #[test]
    fn an_answer_goes_to_the_row_it_was_typed_for() {
        let send = r#"["./stub", "send", "--submit", "-b", "{block_id}", "--", "{input}"]"#;
        let feed = |d: &mut Dash, rows: Value| {
            let result = json!({"content": [{"type": "text", "text": rows.to_string()}]});
            d.set_fetched(0, Fetched { at: crate::views::now(), result });
        };
        let a = json!({"label": "lead", "state": "blocked", "block_id": "block:a3"});
        let b = json!({"label": "core", "state": "blocked", "block_id": "block:b7"});
        for (after, kept) in [(json!([b, a]), true), (json!([b]), false)] {
            let (mut d, dir) = stub_dash(send, "block:a3");
            d.request_action(0);
            let (_, s) = render(&d, 100, 30);
            assert!(
                s.contains(r#"for  "lead \u{b7} blocked" | "block_id": "block:a3""#),
                "the popup names its target:\n{s}"
            );
            for c in "yes".chars() {
                key(&mut d, KeyCode::Char(c));
            }
            feed(&mut d, after);
            // The selection follows lead; with lead gone and no row it
            // could follow, nothing is picked.
            let now = d.selected_row(0).map(|r| r["block_id"].clone());
            assert_eq!(now, kept.then(|| json!("block:a3")));
            key(&mut d, KeyCode::Enter);
            match &d.popup {
                Some(Popup::Confirm { command: Some(c), .. }) => {
                    assert!(kept);
                    assert_eq!(c.args[3], "block:a3", "still lead's pane");
                }
                other => {
                    assert!(!kept, "{other:?}");
                    let (m, err) = d.status.clone().unwrap();
                    assert!(err && m.contains("block_id \"block:a3\" is gone") && m.contains("nothing was sent"), "{m}");
                }
            }
            std::fs::remove_dir_all(dir).ok();
        }
    }

    #[test]
    fn no_popup_panics_however_small_the_terminal() {
        let (mut d, popups) = every_popup();
        for p in popups {
            for (w, h) in [(0, 0), (1, 1), (20, 3), (1, 30), (90, 1), (12, 5)] {
                d.popup = Some(p.clone());
                let _ = render(&d, w, h);
            }
        }
    }

    #[test]
    fn a_count_and_the_age_share_the_corner_without_covering_each_other() {
        let mut d = dash(&[title_index("Activity"), title_index("App log")]);
        for s in &mut d.sources {
            if let Some(n) = s.now.as_mut() {
                n.at -= 180;
            }
        }
        for w in [60, 100, 160] {
            let (_, text) = render(&d, w, 40);
            for title in ["Activity", "App log"] {
                let top = text
                    .lines()
                    .find(|l| l.contains(&format!("╭ {title} ")))
                    .unwrap();
                assert!(top.contains(" 3m"), "{w}: {top}");
                assert!(
                    !top.contains("events 3m") && !top.contains("events ago"),
                    "{w}: {top}"
                );
                if let Some(at) = top.find(" events ") {
                    assert!(top[at..].starts_with(" events ─"), "{w}: {top}");
                }
            }
        }
        let (_, text) = render(&d, 160, 40);
        assert!(text.contains(" events ─ "), "{text}");
        // No room for both: the counts stay and the age leaves no piece behind.
        let d = dash(&[title_index("Agents")]);
        let (_, text) = render(&d, 30, 6);
        let top = text.lines().find(|l| l.contains("╭ Agents ")).unwrap();
        assert!(top.contains(" ✕1 ▲1 ◐3 ─"), "{top}");
        assert!(top.contains(" just now ╮") || !top.contains("now"), "{top}");
    }

    #[test]
    fn folded_into_one_line_each_kind_says_its_summary() {
        let all: Vec<usize> = (0..gallery().panels.len()).collect();
        let d = dash(&all);
        let (t, s) = render(&d, 40, 12);
        assert!(t.backend().buffer().content.iter().all(|c| c.bg == Color::Reset));
        assert!(s.contains("  Agents      ✕ 1 error · 1 blocked"), "the most urgent first:\n{s}");
        let (t, s) = render(&d, 80, 24);
        assert!(t.backend().buffer().content.iter().all(|c| c.bg == Color::Reset));
        for want in [
            "Plan            ▲ 2/7 done · 1 blocked",
            "Deploy web      ◐ step 4 of 6: migrate database · 66%",
            "Health          ✕ 6/8 up · down: search",
            "Countdown       ",
            "Waiting on you  ✕ 2 waiting on you · longest: motion",
            "Diff            2 files · +5 −3 · 3 hunks",
        ] {
            assert!(s.contains(want), "{want:?} missing:\n{s}");
        }
        assert!(!s.contains("0 items"), "a clock shows its time:\n{s}");
    }

    #[test]
    fn the_job_board_reads_a_made_up_job_folder() {
        let root = env!("CARGO_MANIFEST_DIR");
        let job = format!("{root}/tests/fixtures/job");
        let out = std::process::Command::new("python3")
            .args([format!("{root}/gallery/job.py"), job.clone(), "--panes".into(), format!("{job}/panes.json")])
            .output()
            .expect("python3");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let lanes = v["lanes"].as_array().unwrap();
        let get = |k: &str| lanes.iter().map(|l| l[k].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
        assert_eq!(get("lane"), ["alpha", "beta", "delta", "gamma"], "bin has no BRIEF.md");
        assert_eq!(get("state"), ["done", "blocked", "blocked", "working"]);
        assert_eq!(get("pane"), ["none", "idle", "blocked", "working"], "gamma-preview is not gamma's pane");
        assert_eq!(get("report"), ["yes", "no", "no", "no"]);
        assert_eq!(get("asking"), ["no", "yes", "no", "no"], "an answered question is closed");
        let asked = std::fs::read_to_string(format!("{job}/beta/QUESTION.md")).unwrap();
        assert_eq!(lanes[1]["question"].as_str(), Some(asked.trim()), "verbatim");
        assert_eq!(lanes[2]["question"], "Run the migration now?", "a blocked pane's message");
        let head = std::process::Command::new("git").args(["-C", root, "rev-parse", "--short", "HEAD"]).output();
        if let Some(h) = head.ok().filter(|h| h.status.success()) {
            let sha = String::from_utf8_lossy(&h.stdout).trim().to_string();
            assert!(get("commit")[0].starts_with(&sha), "alpha names this repo as its worktree");
        }
        assert_eq!(get("commit")[3], "", "gamma's worktree does not exist");

        let (_, spec) = crate::dash::load(&format!("{root}/gallery/job.toml")).unwrap();
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        let text = String::from_utf8(out.stdout).unwrap();
        d.set_fetched(0, Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": text}]}) });
        d.panels.iter_mut().for_each(|p| p.changed = None);
        let (_, s) = render(&d, 100, 40);
        for want in [
            "▲ blocked beta · QUESTION.md",
            "  Should the widget sort by date or by name?",
            "  Date matches the old screen; name is easier to scan.",
            "▲ blocked delta",
            "  Run the migration now?",
            "✓ done    alpha",
            "◐ working gamma",
            "f Jump to pane",
        ] {
            assert!(s.contains(want), "{want:?} missing:\n{s}");
        }
    }

    #[test]
    fn an_agent_that_turns_blocked_or_done_raises_a_toast() {
        let mut d = dash(&[title_index("Agents")]);
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/gallery/agents/fleet.json")).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
        v["blocks"][1]["state"] = json!("blocked");
        v["blocks"][3]["state"] = json!("done");
        v["blocks"][6]["state"] = json!("working");
        let src = d.dash.panels[0].source.unwrap();
        d.set_fetched(src, Fetched { at: 0, result: json!({"content": [{"type": "text", "text": v.to_string()}]}) });
        let toasts: Vec<&str> = d.toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(toasts, ["Agents: core blocked", "Agents: charts done"], "idle to working is not news");
    }

    #[test]
    fn a_log_follows_until_you_move_up_and_end_resumes() {
        let mut d = dash(&[title_index("App log")]);
        assert_eq!(d.panels[0].selected, 11, "selects the newest line");
        render(&d, 80, 12);
        key(&mut d, KeyCode::Up);
        assert_eq!(d.panels[0].selected, 10);
        let (_, s) = render(&d, 80, 12);
        assert!(s.contains("paused · End"), "{s}");
        let more = json!({"content": [{"type": "text", "text": format!("{}\n02:59:00 ERROR new failure", std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/gallery/agents/app.log")).unwrap())}]});
        let src = d.dash.panels[0].source.unwrap();
        d.set_fetched(src, Fetched { at: 0, result: more });
        assert_eq!(d.panels[0].selected, 10, "paused: new lines do not move it");
        let (_, s) = render(&d, 80, 12);
        assert!(s.contains("1 new"), "{s}");
        key(&mut d, KeyCode::End);
        assert_eq!(d.panels[0].selected, 12);
        let (t, s) = render(&d, 80, 12);
        assert!(s.contains("new failure") && s.contains("following"), "{s}");
        let at = find(&t, "new failure");
        mouse(&mut d, MouseEventKind::ScrollUp, at);
        let (_, s) = render(&d, 80, 12);
        assert!(s.contains("paused"), "the wheel up pauses:\n{s}");
        key(&mut d, KeyCode::Char('w'));
        let (_, s) = render(&d, 60, 30);
        assert!(s.contains("attempt 2 of 5"), "w wraps long lines:\n{s}");
    }

    #[test]
    fn slash_filters_and_esc_clears() {
        let mut d = dash(&[title_index("App log")]);
        key(&mut d, KeyCode::Char('/'));
        for c in "error".chars() {
            key(&mut d, KeyCode::Char(c));
        }
        let (_, s) = render(&d, 80, 14);
        assert!(s.contains("/error▏"), "the prompt shows while typing:\n{s}");
        key(&mut d, KeyCode::Enter);
        let (_, s) = render(&d, 80, 14);
        assert!(s.contains("2/12 match “error”"), "{s}");
        assert!(!s.contains("server listening"), "{s}");
        assert_eq!(key(&mut d, KeyCode::Char('q')), Some(Effect::Quit), "typing ended");
        key(&mut d, KeyCode::Esc);
        let (_, s) = render(&d, 80, 14);
        assert!(s.contains("server listening") || s.contains("following"), "{s}");
        assert!(d.panels[0].collab.filter.is_empty());
        assert_eq!(key(&mut d, KeyCode::Esc), None, "Esc never quits, even once the filter is clear");
    }

    #[test]
    fn kanban_arrows_cross_lanes_and_clicks_select_cards() {
        let mut d = dash(&[title_index("Board")]);
        let lane_of = |d: &Dash| match &d.panels[0].data {
            Ok(PanelData::Collab(Collab::Kanban { cards, .. })) => cards[d.panels[0].selected].lane,
            _ => panic!(),
        };
        assert_eq!(lane_of(&d), 0);
        key(&mut d, KeyCode::Down);
        key(&mut d, KeyCode::Right);
        assert_eq!(lane_of(&d), 1);
        let (t, s) = render(&d, 120, 16);
        assert!(s.contains("Approval queue"), "{s}");
        assert!(d.panels[0].data.as_ref().unwrap().caption(d.panels[0].selected, &NumFmt::default()).unwrap().contains("Approval queue"));
        key(&mut d, KeyCode::Right);
        assert_eq!(lane_of(&d), 2, "review has one card: the row clamps");
        let at = find(&t, "rex-status");
        mouse(&mut d, MouseEventKind::Down(MouseButton::Left), at);
        assert_eq!(lane_of(&d), 3);
        let (_, narrow) = render(&d, 40, 12);
        assert!(narrow.contains("done 3") && narrow.contains("rex-status"), "{narrow}");
    }

    #[test]
    fn inspect_folds_with_enter_and_arrows_and_searches() {
        let mut d = dash(&[title_index("Config")]);
        let (_, s) = render(&d, 60, 16);
        assert!(s.contains("▸ lanes [6]") && !s.contains("[0]"), "one level open:\n{s}");
        key(&mut d, KeyCode::Down);
        key(&mut d, KeyCode::Down);
        key(&mut d, KeyCode::Enter);
        let (_, s) = render(&d, 60, 16);
        assert!(s.contains("▾ lanes [6]") && s.contains("[0]: \"research\""), "{s}");
        key(&mut d, KeyCode::Left);
        let (_, s) = render(&d, 60, 16);
        assert!(!s.contains("[0]"), "Left folds:\n{s}");
        key(&mut d, KeyCode::Char('/'));
        for c in "wakes".chars() {
            key(&mut d, KeyCode::Char(c));
        }
        key(&mut d, KeyCode::Enter);
        let (_, s) = render(&d, 60, 16);
        assert!(s.contains("owner {2 keys}") && s.contains("wakes: \"07:30\"") && !s.contains("lanes"), "{s}");
    }

    #[test]
    fn an_input_action_asks_then_confirms_the_exact_command() {
        let mut d = dash(&[title_index("Agents")]);
        d.dash.actions.retain(|a| a.key == 'm');
        d.dash.actions[0].panel = Some(0);
        d.interactive = true;
        render(&d, 100, 14);
        key(&mut d, KeyCode::Down);
        key(&mut d, KeyCode::Down);
        assert_eq!(key(&mut d, KeyCode::Char('m')), None);
        assert!(matches!(d.popup, Some(Popup::Input { .. })), "m asks for the message first");
        key(&mut d, KeyCode::Enter);
        assert!(matches!(d.popup, Some(Popup::Input { .. })), "an empty message is not sent");
        for c in "use stepped, it's calmer".chars() {
            key(&mut d, KeyCode::Char(c));
        }
        let (_, s) = render(&d, 100, 14);
        assert!(s.contains("› use stepped, it's calmer▏"), "{s}");
        key(&mut d, KeyCode::Enter);
        let (_, s) = render(&d, 100, 14);
        // The folder and the program as the action resolves them on this machine.
        let here = std::env::current_dir().expect("current dir");
        let want = crate::dash::command::Command::resolve(&["echo".into()], &here).expect("echo on PATH").lines();
        assert!(
            s.contains(&want[0])
                && s.contains(&want[1])
                && s.contains("1        \"would send to motion:\"")
                && s.contains("2        \"use stepped, it\\'s calmer\""),
            "the confirm shows the exact command, each argument quoted:\n{s}"
        );
        d.a_moment_later();
        let Some(Effect::Run { command: Some(c), .. }) = key(&mut d, KeyCode::Char('y')) else {
            panic!("y runs it")
        };
        assert_eq!(c.args, ["would send to motion:", "use stepped, it's calmer"]);
        key(&mut d, KeyCode::Char('m'));
        key(&mut d, KeyCode::Char('x'));
        key(&mut d, KeyCode::Esc);
        assert!(d.popup.is_none(), "Esc cancels");
    }

    #[test]
    fn exec_actions_are_checked_when_the_spec_loads() {
        let base = "title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"x.json\"\n[[panel]]\nid = \"p\"\ntitle = \"P\"\nsource = \"s\"\nkind = \"kanban\"\n";
        let err = |action: &str| {
            Dashboard::parse(&format!("{base}[[action]]\nkey = \"x\"\nlabel = \"X\"\n{action}"))
                .err()
                .map(|e| format!("{e:#}"))
                .unwrap_or_default()
        };
        assert!(err("exec = [\"echo\", \"{input}\"]").contains("{input} needs input"));
        assert!(err("exec = [\"echo\"]\ntool = \"t\"\nconnector = \"c\"").contains("exec runs a command"));
        assert!(err("exec = []").contains("exec needs a program"));
        assert!(err("connector = \"c\"").contains("give a tool, or exec"));
        assert!(err("exec = [\"echo\", \"{id}\"]").contains("name the panel"));
        assert_eq!(err("exec = [\"echo\", \"{lane_next}\"]\npanel = \"p\""), "");
        assert_eq!(err("exec = [\"echo\", \"{input}\"]\ninput = \"Say\""), "", "input alone needs no panel");
    }

    #[test]
    fn diff_brackets_jump_between_hunks() {
        let mut d = dash(&[title_index("Diff")]);
        render(&d, 100, 30);
        let hunks = |d: &Dash| match &d.panels[0].data {
            Ok(PanelData::Collab(Collab::Patch(x))) => x[d.panels[0].selected].kind,
            _ => panic!(),
        };
        key(&mut d, KeyCode::Char(']'));
        assert_eq!(hunks(&d), collab::PatchKind::Hunk);
        let first = d.panels[0].selected;
        key(&mut d, KeyCode::Char('n'));
        let second = d.panels[0].selected;
        assert!(second > first && hunks(&d) == collab::PatchKind::Hunk);
        let (_, s) = render(&d, 100, 30);
        assert!(s.contains("hunk 2/3"), "{s}");
        key(&mut d, KeyCode::Char('['));
        assert_eq!(d.panels[0].selected, first);
        let (_, s) = render(&d, 30, 8);
        assert!(!s.contains("12 12"), "narrow drops the line numbers, keeps the signs:\n{s}");
    }

    #[test]
    fn checks_put_failures_first_and_move_by_rows() {
        let mut d = dash(&[title_index("Health")]);
        let (_, s) = render(&d, 80, 10);
        let lines: Vec<&str> = s.lines().collect();
        assert!(lines[2].starts_with("│● api"), "the data's order:\n{s}");
        assert!(s.contains("6/8 up · ✕ 1 down") && s.contains("search down"), "{s}");
        let start = d.panels[0].selected;
        key(&mut d, KeyCode::Home);
        let home = d.panels[0].selected;
        key(&mut d, KeyCode::Down);
        let cols = d.panels[0].collab.cols.get();
        assert!(cols >= 2, "a grid at 80 columns");
        let vis = match &d.panels[0].data {
            Ok(PanelData::Collab(c)) => d.visible(0, c, 0),
            _ => panic!(),
        };
        assert_eq!(vis.iter().position(|&j| j == d.panels[0].selected), Some(cols), "Down moves one grid row");
        assert_ne!(start, usize::MAX);
        assert_eq!(vis[0], home);
    }

    #[test]
    fn a_single_click_clears_the_pick_on_an_agent_row() {
        let mut d = dash(&[title_index("Agents")]);
        let (t, _) = render(&d, 120, 14);
        let at = find(&t, "motion");
        mouse(&mut d, MouseEventKind::Down(MouseButton::Left), at);
        let (t, _) = render(&d, 120, 14);
        assert!(t.backend().buffer()[at].modifier.contains(Modifier::REVERSED));

        d.last_click.as_mut().unwrap().0 = std::time::Instant::now() - std::time::Duration::from_secs(1);
        mouse(&mut d, MouseEventKind::Down(MouseButton::Left), at);
        let (t, _) = render(&d, 120, 14);
        assert!(!t.backend().buffer()[at].modifier.contains(Modifier::REVERSED));
        assert_eq!(d.panels[0].selected, 2);
    }

    #[test]
    fn agents_click_selects_and_double_click_shows_the_pane() {
        let mut d = dash(&[title_index("Agents")]);
        let (t, s) = render(&d, 120, 14);
        let lines: Vec<&str> = s.lines().collect();
        assert!(lines[2].contains("◐ working lead"), "the data's order:\n{s}");
        assert!(lines[1].contains("✕ 1 error · ▲ 1 blocked · ◐ 3 working"), "the counts lead:\n{s}");
        let at = find(&t, "motion");
        mouse(&mut d, MouseEventKind::Moved, at);
        let (_, s) = render(&d, 120, 14);
        assert!(s.contains("motion · blocked for"), "hover puts the exact state in the caption:\n{s}");
        mouse(&mut d, MouseEventKind::Down(MouseButton::Left), at);
        mouse(&mut d, MouseEventKind::Down(MouseButton::Left), at);
        assert!(
            matches!(&d.popup, Some(Popup::Detail { lines, .. }) if lines.contains(&"block_id: block:a3".to_string())),
            "{:?}",
            d.popup
        );
        let j = d.panels[0].data.as_ref().unwrap().json(&NumFmt::default());
        assert_eq!(j["kind"], "agents");
        assert_eq!(j["items"][2]["state"], "blocked");
        assert!(j["summary"].as_str().unwrap().contains("1 blocked"));
        assert!(j["text"][2].as_str().unwrap().contains("Which easing"));
    }
}
