//! The body of the screen: the layout plan drawn as the number strip, the
//! rows of panels (scrolling only when even one-line summaries do not fit),
//! and the "more" line naming folded panels. A zoomed panel takes it all.

use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::Paragraph,
};
use serde_json::Value;

use super::{Dash, Hit, markdown};
use crate::dash::layout::{Mode, Need, Plan};
use crate::dash::mapping::{NumFmt, display};
use crate::dash::spec::Kind;

#[cfg(test)]
thread_local! {
    /// How many times a panel's need was measured, for the split's test.
    pub static MEASURED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The most rows of text a box is measured to: `--print` draws a text this
/// long whole, and a board of them still adds up in a `u16`.
const MOST_ROWS: usize = 1000;

impl Dash {
    /// Every panel's need, by panel number, each at the width its box gets
    /// on a board `w` columns wide; a panel the board does not place (a
    /// group's in `--print`) at `w`.
    pub(super) fn needs(&self, w: u16, mode: Mode) -> Vec<Need> {
        let ids = self.places(self.board_order());
        let mut widths = vec![w; self.dash.panels.len()];
        for (i, pw) in ids.iter().zip(self.widths(&ids, w, mode)) {
            widths[*i] = pw;
        }
        widths.iter().enumerate().map(|(i, &pw)| self.need(i, pw)).collect()
    }

    /// The needs of `ids` laid out in that order on a board `w` wide.
    pub(super) fn needs_of(&self, ids: &[usize], w: u16, mode: Mode) -> Vec<Need> {
        ids.iter().zip(self.widths(ids, w, mode)).map(|(&i, pw)| self.need(i, pw)).collect()
    }

    /// Each box's width when `ids` are all boxes. ponytail: a number moved
    /// to the strip or a panel folded widens its row's others, which are
    /// then measured a little narrow; that only happens when room is short.
    fn widths(&self, ids: &[usize], w: u16, mode: Mode) -> Vec<u16> {
        let shapes: Vec<_> = ids.iter().map(|&i| (self.dash.panels[i].size, self.is_number(i))).collect();
        crate::dash::layout::widths(&shapes, w, mode)
    }

    /// Panel `i`'s need in a box `w` columns wide.
    pub(super) fn need(&self, i: usize, w: u16) -> Need {
        #[cfg(test)]
        MEASURED.with(|n| n.set(n.get() + 1));
        if let Some(need) = self.tab_group_need(i, w) {
            return need;
        }
        let natural = self.natural_height(i);
        let mut need = Need {
            size: self.dash.panels[i].size,
            priority: self.dash.panels[i].priority,
            number: self.is_number(i),
            natural,
            min: self.min_height(i),
            max: self.max_height(i).max(natural),
            whole: self.whole_height(i),
        };
        let p = &self.dash.panels[i];
        if matches!(p.kind, Kind::Text | Kind::Typewriter)
            && let Some(rows) = self.text_rows(i, w.saturating_sub(2))
        {
            // The rows the text draws and its border; under three is a line.
            let rows = (rows.min(MOST_ROWS) as u16 + 2).max(3);
            need.whole = rows;
            if p.height.is_none() {
                // Live, the board first asks whether every panel fits at its
                // natural height, and a long text would push the others to
                // their least: it starts at no more than 8 rows and grows
                // into what is left. `--print` has no bottom.
                need.natural = if self.print { rows } else { rows.min(8) };
                need.max = rows.clamp(5, 60).max(need.natural);
            }
        }
        need
    }

    fn mode(&self, w: u16, h: u16) -> Mode {
        if self.print {
            return Mode::of_width(w);
        }
        let mode = Mode::settle(self.last_mode.get(), w, h);
        self.last_mode.set(Some(mode));
        mode
    }

    /// Panels out of sight (folded, or cut from the strip) in the last frame.
    pub(super) fn hidden(&self) -> Vec<usize> {
        self.hidden.borrow().clone()
    }

    /// The folded panel after the focused one, wrapping: `m` walks them.
    pub(super) fn next_hidden(&self) -> Option<usize> {
        let hidden = self.hidden.borrow();
        hidden
            .iter()
            .find(|&&i| i > self.focus)
            .or(hidden.first())
            .copied()
    }

    pub(super) fn draw_body(&self, f: &mut Frame, body: Rect) {
        if body.height == 0 || self.dash.panels.is_empty() {
            self.hidden.borrow_mut().clear();
            return;
        }
        let body = self.draw_rail(f, body);
        let body = self.draw_chips(f, body);
        self.wheel.board.set((Rect::default(), 0));
        if self.zoom {
            self.more_below.set(false);
            self.draw_panel(f, self.slot(self.focus), body);
            self.after_panel(f, self.slot(self.focus), body);
            return;
        }
        if self.draw_bento(f, body) {
            return;
        }
        let mode = self.mode(body.width, body.height);
        let tabs = self.tabs_for(body.width, body.height, mode);
        let paged = !tabs.is_empty() && body.height >= 2;
        // A sidebar board names its pages in the rail or the header.
        let tab_row = paged && self.dash.nav == crate::dash::blocks::Nav::Tabs;
        let mut body = body;
        if tab_row {
            body.y += 1;
            body.height -= 1;
        }
        let pages: Vec<Vec<usize>> = if paged {
            // A focus that just moved takes its page along.
            self.current_tab(&tabs);
            tabs.iter().map(|t| t.panels.clone()).collect()
        } else {
            vec![self.places(self.board_order())]
        };
        let plans: Vec<Plan> = pages.iter().map(|ids| self.plan_of(ids, body.width, body.height, mode)).collect();
        let t = self.draw_pages(f, &plans, body);
        if paged {
            self.tab.set(t);
            if tab_row {
                self.draw_tabs(f, &tabs, t, Rect::new(body.x, body.y - 1, body.width, 1));
            }
        }
        *self.tabs.borrow_mut() = tabs;
    }

    /// One page's plan in `r`, at least as tall as the plan: the number
    /// strip, its rows, and the more line at the bottom. Returns the page's
    /// panels out of sight.
    fn draw_page(&self, f: &mut Frame, plan: &Plan, r: Rect) -> Vec<usize> {
        let mut top = r.y;
        let mut bottom = r.bottom();
        let mut hidden = vec![];
        if !plan.strip.is_empty() {
            hidden = self.draw_strip(f, &plan.strip, Rect::new(r.x, top, r.width, 1));
            top += 1;
        }
        hidden.extend(&plan.folded);
        hidden.sort_unstable();
        if !plan.folded.is_empty() && bottom > top + 1 {
            bottom -= 1;
            self.draw_more(f, &hidden, Rect::new(r.x, bottom, r.width, 1));
        }
        let title_w = plan
            .rows
            .iter()
            .filter(|r| r.height == 1)
            .flat_map(|r| &r.panels)
            .map(|(i, _)| self.dash.panels[*i].title.chars().count())
            .max()
            .unwrap_or(0);
        self.line_title_w.set(title_w as u16);
        let mut y = top;
        for row in &plan.rows {
            if y >= bottom {
                break;
            }
            let h = row.height.min(bottom - y);
            let total: u32 = row.panels.iter().map(|(_, s)| u32::from(*s)).sum();
            let mut acc = 0;
            for (i, span) in &row.panels {
                let x0 = r.x + (u32::from(r.width) * acc / total) as u16;
                acc += u32::from(*span);
                let x1 = r.x + (u32::from(r.width) * acc / total) as u16;
                self.draw_panel(f, *i, Rect::new(x0, y, x1 - x0, h));
                self.after_panel(f, *i, Rect::new(x0, y, x1 - x0, h));
            }
            y += h;
        }
        hidden
    }

    /// The first number's label, shortened so its value always shows.
    fn strip_label(&self, i: usize, room: usize) -> String {
        let label = self.strip_pair(i).0;
        match room {
            _ if label.chars().count() <= room => label,
            0..=3 => String::new(),
            _ => label.chars().take(room - 1).chain(['…']).collect(),
        }
    }

    /// How many of the strip's numbers fit in `width` columns.
    pub(super) fn strip_cut(&self, panels: &[usize], width: u16) -> usize {
        let mut x = 1;
        for (k, &i) in panels.iter().enumerate() {
            let vw: u16 = self.strip_pair(i).1.iter().map(|s| s.width() as u16).sum();
            let label = if k == 0 {
                self.strip_label(i, width.saturating_sub(x + vw + 1) as usize)
            } else {
                self.strip_pair(i).0
            };
            let w = label.chars().count() as u16 + 1 + vw;
            let rest = (panels.len() - k) as u16;
            let more = if rest > 1 {
                4 + rest.to_string().len() as u16
            } else {
                0
            };
            if k > 0 && x + 3 + w + more > width {
                return k;
            }
            x += w + if k > 0 { 3 } else { 0 };
        }
        panels.len()
    }

    /// `label value` pairs on one line; returns the panels that did not fit.
    fn draw_strip(&self, f: &mut Frame, panels: &[usize], r: Rect) -> Vec<usize> {
        let pal = &self.palette;
        let keep = self.strip_cut(panels, r.width);
        let mut x = r.x + 1;
        let mut spans = vec![Span::raw(" ")];
        let mut hidden = vec![];
        for (k, &i) in panels.iter().enumerate() {
            let (label, value) = self.strip_pair(i);
            let vw: u16 = value.iter().map(|s| s.width() as u16).sum();
            let label = if k == 0 {
                self.strip_label(i, r.right().saturating_sub(x + vw + 1) as usize)
            } else {
                label
            };
            let w = label.chars().count() as u16 + 1 + vw;
            if k == keep {
                let rest = panels.len() - k;
                hidden.extend(&panels[k..]);
                spans.push(Span::styled(format!("  +{rest}"), self.st(pal.muted)));
                self.hit(
                    Rect::new(x, r.y, r.right().saturating_sub(x), 1),
                    Hit::More(panels[k]),
                );
                break;
            }
            if k > 0 {
                spans.push(Span::styled(" │ ", self.st(pal.line)));
                x += 3;
            }
            let mut ls = self.st(if self.picked(i) {
                pal.accent
            } else {
                pal.muted
            });
            if self.picked(i) {
                ls = ls.add_modifier(Modifier::REVERSED);
            }
            if self.hover == Some(Hit::Strip(i)) {
                ls = ls.add_modifier(Modifier::UNDERLINED);
            }
            spans.push(Span::styled(label, ls));
            spans.push(Span::raw(" "));
            spans.extend(value);
            self.hit(Rect::new(x, r.y, w, 1), Hit::Strip(i));
            x += w;
        }
        f.render_widget(Paragraph::new(Line::from(spans)), r);
        hidden
    }

    /// "▾ 3 more  Latest deploys · Meetings  m": the folded panels by name.
    fn draw_more(&self, f: &mut Frame, panels: &[usize], r: Rect) {
        let pal = &self.palette;
        let cells = |s: &str| Span::raw(s).width() as u16;
        let head = format!(" ▾ {} more  ", panels.len());
        let key = "  m opens";
        let end = r.right().saturating_sub(cells(key));
        let names: Vec<String> = panels
            .iter()
            .map(|&i| {
                display(
                    &Value::String(self.dash.panels[i].title.clone()),
                    &NumFmt::default(),
                )
            })
            .collect();
        // Whole titles that fit, in order, with room left for "· +N" after.
        let mut named: Vec<usize> = vec![];
        let mut x = r.x + cells(&head);
        for (k, name) in names.iter().enumerate() {
            let sep = if named.is_empty() { 0 } else { 3 };
            let rest = panels.len() - named.len() - 1;
            let plus = if rest > 0 {
                3 + cells(&format!("+{rest}"))
            } else {
                0
            };
            if x + sep + cells(name) + plus <= end {
                named.push(k);
                x += sep + cells(name);
            }
        }
        self.hit(Rect::new(r.x, r.y, cells(&head), 1), Hit::More(panels[0]));
        let mut x = r.x + cells(&head);
        let mut spans = vec![Span::styled(head, self.st(pal.muted))];
        for (n, &k) in named.iter().enumerate() {
            if n > 0 {
                spans.push(Span::styled(" · ", self.st(pal.line)));
                x += 3;
            }
            let mut st = self.st(pal.text);
            if self.hover == Some(Hit::More(panels[k])) {
                st = st.add_modifier(Modifier::UNDERLINED);
            }
            let w = cells(&names[k]);
            self.hit(Rect::new(x, r.y, w, 1), Hit::More(panels[k]));
            spans.push(Span::styled(names[k].clone(), st));
            x += w;
        }
        // The head already counts them: "+N" only follows a name.
        if let Some(first) = (0..panels.len()).find(|k| !named.contains(k))
            && !named.is_empty()
        {
            let s = format!(" · +{}", panels.len() - named.len());
            self.hit(Rect::new(x, r.y, cells(&s), 1), Hit::More(panels[first]));
            x += cells(&s);
            spans.push(Span::styled(s, self.st(pal.muted)));
        }
        if x + cells(key) <= r.right() {
            spans.push(Span::styled(key, self.st(pal.muted)));
        }
        f.render_widget(Paragraph::new(Line::from(spans)), r);
    }

    /// The board: every page stacked as one document, each at least a
    /// screen tall, drawn from its first row on show (`page`, in terminal
    /// rows). The wheel moves it a row at a time; keys and clicks that move
    /// the focus bring its page and row into view. Plans never change with
    /// the scroll, so nothing reflows, and a page cut by an edge shows the
    /// part in view. Returns the page in view: the one at mid-screen.
    fn draw_pages(&self, f: &mut Frame, plans: &[Plan], area: Rect) -> usize {
        let view = area.height as usize;
        let heights: Vec<usize> = plans.iter().map(|p| (p.height() as usize).max(view)).collect();
        let starts: Vec<usize> = heights.iter().scan(0, |y, h| Some(std::mem::replace(y, *y + h))).collect();
        let total: usize = heights.iter().sum();
        let max = total.saturating_sub(view);
        let in_view = |top: usize| starts.iter().rposition(|&s| s <= top + view / 2).unwrap_or(0);
        let mut top = self.page.get().min(max);
        if self.follow_focus.replace(false) {
            let focus = self.slot(self.focus);
            let on = |p: &Plan| p.strip.contains(&focus) || p.folded.contains(&focus) || p.rows.iter().any(|r| r.panels.iter().any(|(i, _)| *i == focus));
            // The page asked for (a digit, a tab) when the focus is on it too.
            let asked = self.tab.get().min(plans.len() - 1);
            let k = if on(&plans[asked]) { Some(asked) } else { plans.iter().position(on) };
            if let Some(k) = k {
                if in_view(top) != k {
                    top = starts[k];
                }
                let plan = &plans[k];
                if let Some(r) = plan.rows.iter().position(|r| r.panels.iter().any(|(i, _)| *i == focus)) {
                    let y0 = starts[k] + usize::from(!plan.strip.is_empty()) + plan.rows[..r].iter().map(|r| r.height as usize).sum::<usize>();
                    let y1 = y0 + plan.rows[r].height as usize;
                    if y0 < top || y1 - y0 > view {
                        top = y0;
                    } else if y1 > top + view {
                        top = y1 - view;
                    }
                }
                top = top.min(max);
            }
        }
        self.page.set(top);
        self.wheel.board.set((area, total));
        let t = in_view(top);
        for (k, plan) in plans.iter().enumerate() {
            let (a, b) = (starts[k], starts[k] + heights[k]);
            if b <= top || a >= top + view {
                continue;
            }
            let y = i32::from(area.y) + a as i32 - top as i32;
            let hidden = self.draw_cut(f, area, y, heights[k] as u16, |f, r| self.draw_page(f, plan, r));
            if k == t {
                *self.hidden.borrow_mut() = hidden;
            }
        }
        self.more_below.set(top < max);
        t
    }

    /// `draw` into a box `h` rows tall at `y` (above the area when
    /// negative). A box that runs past an edge of `area` is drawn whole off
    /// screen and the part in view copied in, its hits and links cut with
    /// it and its chrome hidden there: a panel cut by an edge shows what is
    /// in view, never a blank.
    fn draw_cut<T>(&self, f: &mut Frame, area: Rect, y: i32, h: u16, draw: impl FnOnce(&mut Frame, Rect) -> T) -> T {
        if y >= i32::from(area.y) && y + i32::from(h) <= i32::from(area.bottom()) {
            return draw(f, Rect::new(area.x, y as u16, area.width, h));
        }
        let mut off = ratatui::Terminal::new(ratatui::backend::TestBackend::new(area.right(), h))
            .expect("a test backend never fails");
        let mark = self.hits.borrow().len();
        let box_mark = self.link_boxes.borrow().len();
        let chrome = self.chrome_mark();
        let links = markdown::link_mark();
        let mut frame = off.get_frame();
        // The board's background, not the terminal's, under the page.
        let all = frame.area();
        self.clear(&mut frame, all);
        let out = draw(&mut frame, Rect::new(area.x, 0, area.width, h));
        self.chrome_since(&mut frame, chrome);
        let top = y.max(i32::from(area.top()));
        let bottom = (y + i32::from(h)).min(i32::from(area.bottom()));
        let source = Rect::new(area.x, (top - y) as u16, area.width, (bottom - top) as u16);
        let dest = Rect::new(area.x, top as u16, source.width, source.height);
        let copy_rect = |r: Rect| {
            let mut r = r.intersection(source);
            if !r.is_empty() {
                r.y = dest.y + (r.y - source.y);
            }
            r
        };
        let mut hits = self.hits.borrow_mut();
        let moved: Vec<_> = hits
            .drain(mark..)
            .map(|(r, hit)| (copy_rect(r), hit))
            .filter(|(r, _)| !r.is_empty())
            .collect();
        hits.extend(moved);
        // Keep the indexes stable even for boxes wholly outside the copy.
        for r in &mut self.link_boxes.borrow_mut()[box_mark..] {
            *r = copy_rect(*r);
        }
        markdown::copy_links(links, source, dest.as_position());
        let src = off.current_buffer_mut();
        let buf = f.buffer_mut();
        for (oy, sy) in (source.top()..source.bottom()).zip(dest.top()..dest.bottom()) {
            for x in dest.left()..dest.right() {
                buf[(x, sy)] = src[(x, oy)].clone();
            }
        }
        out
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::Fetched;
    use super::*;
    use crate::theme::{Palette, Preset};
    use ratatui::{Terminal, backend::TestBackend, style::Color};
    use serde_json::json;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");

    /// The made-up fourteen-panel board, fetched a minute and a half ago.
    pub(in crate::dash::ui) fn board() -> Dash {
        board_aged(90)
    }

    /// The board, fetched `secs` ago (its source refreshes every minute).
    pub(in crate::dash::ui) fn board_aged(secs: i64) -> Dash {
        let (_, dash) = crate::dash::load(&format!("{DIR}dash_board.toml")).unwrap();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        let text = std::fs::read_to_string(format!("{DIR}local/board.json")).unwrap();
        d.set_fetched(
            0,
            Fetched {
                at: crate::views::now() - secs,
                result: json!({"content": [{"type": "text", "text": text}]}),
            },
        );
        d
    }

    /// Draws `d` at `w` by `h` and returns the screen as text, as an agent
    /// reads it with `rex capture --trim`.
    pub(in crate::dash::ui) fn screen(d: &Dash, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let buf = t.backend().buffer();
        for cell in &buf.content {
            assert_eq!(cell.bg, Color::Reset, "{w}x{h}: {:?}", cell.symbol());
            assert!(!matches!(cell.fg, Color::Rgb(..)), "{w}x{h}");
        }
        (0..h)
            .map(|y| {
                let line: String = (0..w).map(|x| buf[(x, y)].symbol()).collect();
                line.trim_end().to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn mouse(d: &mut Dash, s: &str, needle: &str) {
        let (x, y) = s
            .lines()
            .enumerate()
            .find_map(|(y, l)| l.find(needle).map(|b| (l[..b].chars().count(), y)))
            .unwrap_or_else(|| panic!("{needle:?} not on screen:\n{s}"));
        d.mouse(crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: x as u16,
            row: y as u16,
            modifiers: crossterm::event::KeyModifiers::NONE,
        });
    }

    fn press(d: &mut Dash, c: crossterm::event::KeyCode) {
        d.key(crossterm::event::KeyEvent::from(c));
    }

    /// Every panel on the page in view is named on screen; the page's
    /// folded panels are counted on the more line, and other pages on the
    /// tab row.
    fn accounted(d: &Dash, s: &str) {
        let hidden = d.hidden();
        let tabs = d.tabs();
        if !tabs.is_empty() {
            let tab_row = s.lines().nth(1).unwrap_or_default();
            assert!(
                tab_row.starts_with(" 1 ") || tab_row.starts_with("← +"),
                "{s}"
            );
            assert!(s.contains(&format!("1-{} pages", tabs.len())), "{s}");
        }
        for (i, p) in d.dash.panels.iter().enumerate() {
            let name: String = p.title.chars().take(10).collect();
            let here = tabs.is_empty() || tabs[d.tab.get()].panels.contains(&i);
            if here && !hidden.contains(&i) {
                assert!(s.contains(&name), "{name:?} is in view but not named:\n{s}");
            }
        }
        match hidden.len() {
            0 => assert!(!s.contains("▾"), "{s}"),
            n => assert!(s.contains(&format!("▾ {n} more")), "{s}"),
        }
    }

    #[test]
    fn every_size_names_or_counts_every_panel() {
        let d = board();
        for (w, h) in [
            (30, 6),
            (40, 12),
            (60, 20),
            (80, 24),
            (120, 40),
            (160, 40),
            (200, 60),
        ] {
            accounted(&d, &screen(&d, w, h));
        }
        // Three rows: the numbers strip alone, and the keys to get out.
        let s = screen(&d, 20, 3);
        assert!(
            s.lines().nth(1).unwrap().starts_with(" Deploys today 12"),
            "{s}"
        );
        assert!(s.ends_with("q quit"), "{s}");
    }

    #[test]
    fn a_tiny_pane_is_a_numbers_strip_and_one_line_summaries() {
        let d = board();
        let s = screen(&d, 30, 6);
        let lines: Vec<&str> = s.lines().collect();
        assert!(lines[1].starts_with(" Deploys today 12"), "{s}");
        // A spare row gives the summary a second line and its whole title.
        assert_eq!(lines[2], "  Visits per day", "{s}");
        assert!(lines[3].contains("1,860"), "{s}");
        assert!(lines[4].starts_with(" ▾ 12 more"), "{s}");
        assert!(lines[5].ends_with("q quit"), "{s}");
    }

    #[test]
    fn a_standard_terminal_keeps_charts_boxed_and_folds_priority_3() {
        let d = board();
        let s = screen(&d, 80, 24);
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(
            lines[1],
            " Deploys today 12 │ Visitors 18,342 │ Signups 412 │ Revenue $12.9k"
        );
        assert!(lines[2].starts_with("╭ Deploy states") && lines[2].contains("╭ Targets"));
        assert!(
            s.contains("  Events                   view 48% · click 31%"),
            "{s}"
        );
        assert!(
            s.contains(" ▾ 2 more  Branches · Meeting kinds  m opens"),
            "{s}"
        );
    }

    #[test]
    fn a_full_screen_boxes_every_panel_and_grows_into_the_spare_rows() {
        let d = board();
        for (w, h) in [(120, 40), (200, 60)] {
            let s = screen(&d, w, h);
            assert_eq!(s.matches('╭').count(), 14, "{w}x{h}:\n{s}");
            assert!(!s.contains("▾"));
        }
        let s = screen(&d, 200, 60);
        assert!(s.contains("│sales"), "bars get room for every row");
        assert!(s.contains("Mon 23 Nov"));
    }

    #[test]
    fn zoom_fills_the_pane_and_esc_or_z_goes_back() {
        use crossterm::event::KeyCode;
        let mut d = board();
        d.focus = 7;
        press(&mut d, KeyCode::Char('z'));
        let s = screen(&d, 80, 24);
        assert!(
            s.lines().nth(1).unwrap().starts_with("╭ Visits per day"),
            "{s}"
        );
        assert!(s.contains("zoom · Esc to go back"));
        assert!(!s.contains("Deploy states"));
        press(&mut d, KeyCode::Esc);
        assert!(!d.zoom, "Esc leaves zoom before it quits");
        assert!(screen(&d, 80, 24).contains("Deploy states"));
        // Double-click on a title zooms; z goes back.
        let s = screen(&d, 80, 24);
        mouse(&mut d, &s, "Targets");
        mouse(&mut d, &s, "Targets");
        assert!(d.zoom && d.focus == 5);
        press(&mut d, KeyCode::Char('z'));
        assert!(!d.zoom);
    }

    #[test]
    fn folded_panels_open_from_the_more_line_by_key_or_click() {
        use crossterm::event::KeyCode;
        let mut d = board();
        // One pinned frame and wall clock, past the first data's entrance:
        // the board drawn twice is the same however long the presses took.
        d.panels.iter_mut().for_each(|p| p.changed = None);
        d.clock.set(super::super::motion::Clock { pinned: Some(1_000), now: Some(crate::views::now()), ..Default::default() });
        let s = screen(&d, 80, 24);
        press(&mut d, KeyCode::Char('m'));
        assert!(d.zoom && d.focus == 6, "m opens the first folded panel");
        screen(&d, 80, 24);
        press(&mut d, KeyCode::Char('m'));
        assert_eq!(d.focus, 11, "and the next");
        d.set_zoom(false);
        d.focus = 0;
        let s2 = screen(&d, 80, 24);
        assert_eq!(s2, s);
        mouse(&mut d, &s, "Meeting kinds");
        assert!(d.zoom && d.focus == 11);
        d.set_zoom(false);
        d.focus = 0;
        screen(&d, 80, 24);
        mouse(&mut d, &s, "Revenue $12.9k");
        assert_eq!(d.focus, 3, "a strip number is a panel too");
        assert!(!d.zoom);
    }

    #[test]
    fn tab_skips_folded_panels() {
        use crossterm::event::KeyCode;
        let mut d = board();
        d.focus = 5;
        screen(&d, 80, 24);
        press(&mut d, KeyCode::Tab);
        assert_eq!(d.focus, 7, "6 is folded");
        d.focus = 10;
        press(&mut d, KeyCode::Tab);
        assert_eq!(d.focus, 12, "11 is folded");
    }

    fn typed(d: &mut Dash, text: &str) {
        for c in text.chars() {
            press(d, crossterm::event::KeyCode::Char(c));
        }
    }

    #[test]
    fn the_palette_finds_panels_actions_and_keys_by_name() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut d = board();
        screen(&d, 80, 24);
        press(&mut d, KeyCode::Char(':'));
        typed(&mut d, "visits");
        let s = screen(&d, 80, 24);
        assert!(s.contains("commands") && s.contains("› visits"), "{s}");
        assert!(s.contains("▸ panel  Visits per day"), "{s}");
        press(&mut d, KeyCode::Enter);
        assert!(d.popup.is_none() && d.focus == 7 && !d.zoom);

        // A folded panel opens zoomed; letters are typed, not run.
        screen(&d, 80, 24);
        d.key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL));
        typed(&mut d, "brnch");
        press(&mut d, KeyCode::Enter);
        assert!(
            d.zoom && d.focus == 6,
            "z, q and the rest went into the query"
        );

        // A key runs as if pressed.
        press(&mut d, KeyCode::Char(':'));
        typed(&mut d, "refresh every");
        assert_eq!(
            d.key(KeyEvent::from(KeyCode::Enter)),
            Some(super::super::Effect::Refresh(vec![0]))
        );

        // A click runs the match under it.
        d.set_zoom(false);
        screen(&d, 80, 24);
        press(&mut d, KeyCode::Char(':'));
        typed(&mut d, "meet");
        let s = screen(&d, 80, 24);
        mouse(&mut d, &s, "Meeting minutes by team");
        assert_eq!(d.focus, 13);
        assert!(d.popup.is_none());

        press(&mut d, KeyCode::Char(':'));
        typed(&mut d, "xqzv");
        assert!(screen(&d, 80, 24).contains("nothing matches"));
        press(&mut d, KeyCode::Esc);
        assert!(d.popup.is_none(), "Esc closes the palette, not the board");
    }

    #[test]
    fn help_reaches_local_keys_in_a_small_terminal() {
        use crossterm::event::KeyCode;
        let mut d = board();
        d.focus = 12;
        press(&mut d, KeyCode::Char('?'));
        let first = screen(&d, 54, 14);
        press(&mut d, KeyCode::PageDown);
        let next = screen(&d, 54, 14);
        assert_ne!(first, next, "Page Down must reveal hidden shortcuts");
        press(&mut d, KeyCode::End);
        let last = screen(&d, 54, 14);
        assert!(last.contains("the selected row, every field"), "{last}");
        press(&mut d, KeyCode::Home);
        assert_eq!(screen(&d, 54, 14), first);
        press(&mut d, KeyCode::Esc);
        assert!(d.popup.is_none());
        assert_eq!(d.focus, 12);
    }

    #[test]
    fn help_clamps_after_resize_and_reopens_at_the_top() {
        use crossterm::event::KeyCode::*;
        let mut d = board();
        d.focus = 12;
        press(&mut d, Char('?'));
        let first = screen(&d, 36, 13);
        assert!(first.contains("scroll") && first.contains("Esc close"), "{first}");
        for (down, up) in [(Down, Up), (Char('j'), Char('k')), (PageDown, PageUp)] {
            press(&mut d, down);
            assert_ne!(screen(&d, 36, 13), first);
            press(&mut d, up);
            assert_eq!(screen(&d, 36, 13), first);
        }
        press(&mut d, End);
        let last = screen(&d, 54, 14);
        assert!(last.contains("the selected row, every field"), "{last}");
        for _ in 0..20 {
            press(&mut d, Down);
        }
        assert_eq!(screen(&d, 54, 14), last);
        press(&mut d, Up);
        assert_ne!(screen(&d, 54, 14), last);
        press(&mut d, Char('?'));
        assert!(d.popup.is_none());
        let closed = screen(&d, 36, 13);
        mouse(&mut d, &closed, "? help");
        assert_eq!(screen(&d, 36, 13), first);
    }

    #[test]
    fn help_keeps_action_keys_in_the_list() {
        use crossterm::event::{KeyCode, KeyEvent};
        let mut d = super::super::tests::sample();
        press(&mut d, KeyCode::Char('?'));
        screen(&d, 54, 14);
        press(&mut d, KeyCode::End);
        let last = screen(&d, 54, 14);
        assert!(last.contains("Actions (each asks first)"), "{last}");
        for c in ['e', 'y', 'r', ':'] {
            assert!(d.key(KeyEvent::from(KeyCode::Char(c))).is_none());
            assert_eq!(screen(&d, 54, 14), last);
        }
        press(&mut d, KeyCode::Enter);
        assert!(d.popup.is_none());
    }

    #[test]
    fn help_lists_every_key_and_the_focused_panels_own() {
        use crossterm::event::KeyCode;
        let mut d = board();
        d.focus = 12;
        press(&mut d, KeyCode::Char('?'));
        let s = screen(&d, 140, 40);
        for b in super::super::keys::BINDINGS {
            assert!(s.contains(b.keys), "{} missing:\n{s}", b.keys);
        }
        assert!(s.contains("In Latest deploys") && s.contains("the selected row, every field"));
    }

    /// A popup floats: a blank cell on each side of its border, never a
    /// sliver of panel border. A narrow help list wraps each description
    /// under its own column.
    #[test]
    fn popups_float_clear_and_help_wraps_under_its_descriptions() {
        use crossterm::event::KeyCode;
        for key in ['?', ':'] {
            let mut d = board();
            press(&mut d, KeyCode::Char(key));
            let s = screen(&d, 72, 30);
            let rows: Vec<Vec<char>> = s.lines().map(|l| l.chars().collect()).collect();
            let top = rows.iter().position(|r| r.iter().filter(|c| **c == '╭').count() == 1 && r.contains(&'✕')).unwrap();
            let left = rows[top].iter().position(|c| *c == '╭').unwrap();
            let right = rows[top].iter().rposition(|c| *c == '╮').unwrap();
            for r in &rows[top..] {
                if r.get(left).is_some_and(|c| matches!(c, '│' | '╰')) {
                    assert_eq!(r[left - 1], ' ', "{key}: a gap left of the popup\n{s}");
                    assert_eq!(r.get(right + 1).copied().unwrap_or(' '), ' ', "{key}: and right of it\n{s}");
                }
            }
            if key == '?' {
                let z = s.lines().position(|l| l.contains("z                   zoom")).unwrap();
                let next = s.lines().nth(z + 1).unwrap();
                assert!(next.contains(&format!("│ {}double-click", " ".repeat(20))), "{next}\n{s}");
            }
        }
    }

    #[test]
    fn the_footer_drops_hints_by_rank_and_the_header_keeps_its_button() {
        use crossterm::event::KeyCode;
        let mut d = board();
        let foot = |d: &Dash, w| screen(d, w, 24).lines().last().unwrap().to_string();
        assert!(foot(&d, 80).ends_with("m more  : commands  ? help  q quit"));
        assert!(
            foot(&d, 34).ends_with("  m more  ? help  q quit"),
            "{}",
            foot(&d, 34)
        );
        assert_eq!(foot(&d, 20).trim(), "? help  q quit");
        d.focus = 7;
        press(&mut d, KeyCode::Char('z'));
        assert!(foot(&d, 30).ends_with("Esc back  ? help  q quit"));

        let head = |w| screen(&board(), w, 24).lines().next().unwrap().to_string();
        assert!(
            head(120).ends_with("● live · 1m  updated 1m ago   ⟳ refresh"),
            "{}",
            head(120)
        );
        assert!(
            head(60).starts_with(" ◆ Acme pulse: de…"),
            "the title shortens first"
        );
        assert!(
            head(60).ends_with("updated 1m ago   ⟳ refresh"),
            "{}",
            head(60)
        );
        assert!(
            head(50).starts_with(" ◆ Acme pulse: deploys"),
            "then the age"
        );
        assert!(head(50).ends_with("● 1m ago   ⟳ refresh"), "{}", head(50));
        assert!(
            head(30).ends_with("⟳ refresh"),
            "the button never goes: {}",
            head(30)
        );
        assert!(head(30).starts_with(" ◆ Acme pulse"), "{}", head(30));
        for w in 10..=20 {
            let h = head(w);
            assert!(h.ends_with("⟳ refresh") || h.ends_with(" ⟳"), "{w}: {h:?}");
        }
    }

    /// The cells of the first panel box whose title holds `title`.
    fn dimmed(d: &Dash, w: u16, h: u16, title: &str) -> bool {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let buf = t.backend().buffer();
        let s = screen(d, w, h);
        let (y, line) = s
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains(title))
            .unwrap();
        let x = line[..line.find(title).unwrap()].chars().count() as u16;
        buf[(x, y as u16 + 2)]
            .modifier
            .contains(ratatui::style::Modifier::DIM)
    }

    #[test]
    fn every_panel_says_how_fresh_it_is_and_stale_values_dim() {
        let s = screen(&board_aged(90), 120, 40);
        assert!(
            // The header dates the board's one source: the panel says it once.
            s.contains("╭ Deploy states ─") && s.contains("updated 1m ago") && !s.contains(" 1m ago ╮"),
            "{s}"
        );
        assert!(!dimmed(&board_aged(90), 120, 40, "Deploy states"));

        // Twice the one-minute interval: stale, in words, values dimmed.
        let d = board_aged(150);
        let s = screen(&d, 120, 40);
        assert!(s.contains(" stale 2m ╮"), "{s}");
        assert!(dimmed(&d, 120, 40, "Deploy states"));
        // Five times: stale in the bad role, still drawn.
        let s = screen(&board_aged(330), 120, 40);
        assert!(s.contains(" ✕ stale 5m ╮") && s.contains("● ready"), "{s}");
        // One-line forms carry the short word.
        let s = screen(&board_aged(150), 60, 20);
        let events = s.lines().find(|l| l.contains("Events")).unwrap();
        assert!(events.ends_with(" stale"), "{s}");
    }

    #[test]
    fn a_fast_source_says_how_many_seconds_stale_it_is() {
        // "stale 6s" (or 7s, should the clock tick while drawing).
        let seconds = |s: &str, mark: &str| {
            s.split(mark).skip(1).all(|rest| {
                let n = rest.chars().take_while(char::is_ascii_digit).count();
                n > 0 && rest[n..].starts_with("s ╮")
            }) && s.contains(mark)
        };
        let mut d = board_aged(7);
        d.dash.sources[0].every = Some(1);
        let s = screen(&d, 120, 40);
        assert!(seconds(&s, " ✕ stale ") && !s.contains("just now ╮"), "{s}");
        let mut d = board_aged(3);
        d.dash.sources[0].every = Some(1);
        let s = screen(&d, 120, 40);
        assert!(seconds(&s, "─ stale "), "{s}");
    }

    #[test]
    fn a_long_caption_is_cut_at_a_word_with_an_ellipsis() {
        let msg = "the server closed the connection before it sent any reply at all";
        let full = format!("✕ refresh failed: {msg}");
        let mut d = board();
        d.set_failed(0, msg.into());
        for (w, h) in [(80, 24), (120, 40), (200, 60)] {
            let s = screen(&d, w, h);
            let line = s.lines().find(|l| l.contains("✕ refresh failed")).unwrap();
            let shown = line[line.find("✕ refresh").unwrap()..]
                .split(" ─")
                .next()
                .unwrap();
            if shown != full {
                let text = shown
                    .strip_suffix('…')
                    .unwrap_or_else(|| panic!("{w}x{h}: {line}"));
                assert!(full.starts_with(text), "{w}x{h}: {line}");
                assert_eq!(
                    full[text.len()..].chars().next(),
                    Some(' '),
                    "{w}x{h}: {line}"
                );
            }
        }
    }

    #[test]
    fn a_kpi_draws_big_digits_where_they_fit_and_says_its_value_once() {
        let d = board();
        for (w, h) in [(40, 12), (60, 20), (80, 24), (120, 40), (200, 50)] {
            let s = screen(&d, w, h);
            assert!(s.matches("$12,873.50").count() <= 1, "{w}x{h}:\n{s}");
        }
        // Four KPI boxes with three rows inside: big digits, not "12" alone,
        // and the exact value on the border when the digits are short.
        let (_, mut dash) = crate::dash::load(&format!("{DIR}dash_board.toml")).unwrap();
        dash.panels
            .retain(|p| p.kind == crate::dash::spec::Kind::Kpi);
        dash.actions.clear();
        let mut kpis = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        kpis.sources[0] = d.sources[0].clone();
        kpis.recompute(None);
        let s = screen(&kpis, 120, 12);
        let rows: Vec<&str> = s.lines().collect();
        assert!(
            rows[2].contains("▀█  ▀▀█") && !rows[2].contains(" 12 "),
            "{s}"
        );
        let border = rows.iter().find(|r| r.starts_with('╰')).unwrap();
        assert!(border.contains("╰ $12,873.50 "), "{s}");
    }

    #[test]
    fn the_live_dot_fills_only_after_a_fetch_that_worked() {
        let head = |d: &Dash| screen(d, 120, 40).lines().next().unwrap().to_string();
        let mut d = board();
        assert!(
            head(&d).contains(" ● live · "),
            "data just landed: {}",
            head(&d)
        );
        // Seconds later a fetch fails: the dot stays hollow.
        d.sources[0].ok_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        d.set_failed(0, "timed out".into());
        assert!(head(&d).contains(" ○ live · "), "{}", head(&d));
    }

    #[test]
    fn the_more_line_names_whole_titles_that_fit_then_counts_the_rest() {
        let d = board();
        let line = |panels: &[usize], w: u16| {
            let mut t = Terminal::new(TestBackend::new(w, 1)).unwrap();
            t.draw(|f| d.draw_more(f, panels, Rect::new(0, 0, w, 1)))
                .unwrap();
            let buf = t.backend().buffer();
            (0..w)
                .map(|x| buf[(x, 0)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        };
        // 13 is "Meeting minutes by team", too long here; 4 and 5 are short.
        let three = [13, 4, 5];
        assert_eq!(line(&three, 40), " ▾ 3 more  Deploy states · +2  m opens");
        assert_eq!(
            line(&three, 60),
            " ▾ 3 more  Meeting minutes by team · Targets · +1  m opens"
        );
        assert_eq!(
            line(&three, 80),
            " ▾ 3 more  Meeting minutes by team · Deploy states · Targets  m opens"
        );
        // Not one whole title fits: the head's count says it all.
        assert_eq!(line(&[13], 30), " ▾ 1 more    m opens");
    }

    #[test]
    fn a_failed_or_running_fetch_keeps_the_data_on_screen() {
        let mut d = board();
        d.set_failed(0, "board.json: gone".into());
        let s = screen(&d, 120, 40);
        assert!(
            s.contains(" ✕ failed · R retries ╮") && s.contains("● ready"),
            "{s}"
        );
        assert!(dimmed(&d, 120, 40, "Deploy states"));

        let mut d = board();
        d.start_refresh(&[0]);
        let s = screen(&d, 120, 40);
        assert!(s.contains(" refreshing ╮") && s.contains("● ready"), "{s}");
    }

    fn text_board(panels: &str) -> Dash {
        let dash = crate::dash::spec::Dashboard::parse(&format!("title = \"Text\"\n{panels}")).unwrap();
        let d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        d.hold_still();
        d
    }

    /// `faceplate --print` of `d`, `w` wide.
    fn print(d: &mut Dash, w: u16) -> String {
        d.print = true;
        let s = crate::dash::print(d, w);
        d.print = false;
        s
    }

    /// The rows of panel `title`'s box in `s`, borders included.
    fn box_rows(s: &str, title: &str) -> usize {
        let lines: Vec<&str> = s.lines().collect();
        let top = lines.iter().position(|l| l.contains(&format!("╭ {title} "))).expect(title);
        let x = lines[top].chars().position(|c| c == '╭').unwrap();
        lines[top + 1..].iter().position(|l| l.chars().nth(x) == Some('╰')).expect("bottom") + 2
    }

    /// The owner's repro: a table whose cells wrap was cut after eight rows
    /// in `--print`, whatever its length.
    const TABLE_REPRO: &str = r#"
[[panel]]
title = "Notes"
kind = "text"
size = "full"
text = """
## Plan
| Day | What | Owner |
|:----|:----:|------:|
| Tue 15 | X thread at 9:00 ET, then [Reddit](https://reddit.com/r/ClaudeCode) | me |
| Wed 16 | Show HN, a much longer cell that has to wrap somewhere in a narrow pane | agent |
"""
"#;

    #[test]
    fn print_shows_a_wrapped_table_whole() {
        let mut d = text_board(TABLE_REPRO);
        for w in [70, 100, 160] {
            let s = print(&mut d, w);
            let lines: Vec<&str> = s.lines().collect();
            let end = lines.iter().position(|l| l.contains('└')).unwrap_or_else(|| panic!("{w}:\n{s}"));
            assert!(lines[end - 1].contains("narrow pane") || lines[end - 2].contains("narrow pane"), "{w}:\n{s}");
            // The board's only panel draws no box: under its last row are
            // the box's bottom row, blank, and the footer. No blank rows.
            assert_eq!(lines.len() - end, 3, "{w}:\n{s}");
        }
    }

    const LONG: &str = "Every word of this paragraph should show in a half-width panel when the \
        window has the room for it, because a text panel is as tall as the rows it draws once \
        wrapped, and not as tall as its one source line. The words go on for a while so that \
        the paragraph wraps to many more rows than the eight a text panel used to start at, \
        and the last word is the one the test looks for, past all of them: ZZEND";

    /// A typewriter at rest draws its text as a text panel does.
    #[test]
    fn print_shows_a_typewriter_whole() {
        let long = [LONG; 3].join(" ").replacen("ZZEND", "", 2);
        let mut d = text_board(&format!("[[panel]]\ntitle = \"Tw\"\nkind = \"typewriter\"\ntext = \"{long}\"\n"));
        let s = print(&mut d, 100);
        assert!(s.contains("ZZEND"), "{s}");
    }

    #[test]
    fn a_long_paragraph_shows_whole_live_when_there_is_room() {
        let d = text_board(&format!(
            "[[panel]]\ntitle = \"Para\"\nkind = \"text\"\nsize = \"large\"\ntext = \"{LONG}\"\n\
             [[panel]]\ntitle = \"Side\"\nkind = \"text\"\nsize = \"large\"\ntext = \"short\"\n"
        ));
        let s = screen(&d, 120, 40);
        assert!(s.contains("ZZEND"), "{s}");
    }

    #[test]
    fn an_explicit_height_still_wins() {
        let long = [LONG; 3].join(" ").replacen("ZZEND", "", 2);
        let mut d = text_board(&format!(
            "[[panel]]\ntitle = \"Fixed\"\nkind = \"text\"\nsize = \"large\"\nheight = 4\ntext = \"{LONG}\"\n\
             [[panel]]\ntitle = \"Free\"\nkind = \"text\"\nsize = \"full\"\ntext = \"{long}\"\n"
        ));
        let s = print(&mut d, 120);
        assert_eq!(box_rows(&s, "Fixed"), 4, "{s}");
        // Its neighbour, with no height, draws whole.
        assert!(s.lines().skip_while(|l| !l.contains("╭ Free")).any(|l| l.contains("ZZEND")), "{s}");
        let live = screen(&d, 120, 40);
        assert_eq!(box_rows(&live, "Fixed"), 4, "{live}");
    }

    #[test]
    fn a_text_taller_than_the_window_fills_it_and_scrolls() {
        let long = [LONG; 6].join(" ").replacen("ZZEND", "", 5);
        let mut d = text_board(&format!("[[panel]]\ntitle = \"Para\"\nkind = \"text\"\ntext = \"{long}\"\n"));
        let s = screen(&d, 80, 20);
        // The box takes the body: the header, its title row, 16 rows of
        // text, its bottom row and the footer.
        assert!(s.lines().nth(17).is_some_and(|l| l.len() > 40), "{s}");
        assert!(!s.contains("ZZEND"), "{s}");
        d.scroll(0, 1000);
        let s = screen(&d, 80, 20);
        assert!(s.contains("ZZEND"), "{s}");
    }

    /// Measuring at layout time wraps each text once per width and data,
    /// never again per frame: six texts of 400 lines each draw ten frames
    /// with no wrap but the first frame's.
    #[test]
    fn a_frame_measures_texts_without_wrapping_them_again() {
        use crate::dash::ui::TEXT_WRAPS;
        use crate::dash::ui::links::tests::cpu_now;
        let para = LONG.replace("ZZEND", "");
        let text: String = (0..400)
            .map(|k| if k % 5 == 0 { format!("| a {k} | {para} |\n|--|--|\n| x | y |\n") } else { format!("{para}\n") })
            .collect();
        let panels: String = (0..6)
            .map(|k| format!("[[panel]]\ntitle = \"T{k}\"\nkind = \"text\"\nsize = \"large\"\ntext = '''\n{text}'''\n"))
            .collect();
        let d = text_board(&panels);
        let wraps = || TEXT_WRAPS.with(|n| n.get());
        let (w0, t0) = (wraps(), cpu_now());
        screen(&d, 160, 50);
        let (first, t1) = (wraps() - w0, cpu_now());
        for _ in 0..10 {
            screen(&d, 160, 50);
        }
        let (rest, t2) = (wraps() - w0 - first, cpu_now());
        println!("first frame {:?}, {first} wraps; ten more {:?}, {rest} wraps", t1 - t0, t2 - t1);
        assert!(first > 0 && first <= 12, "{first}");
        assert_eq!(rest, 0);
    }

    /// A sourced text whose length swings between refreshes keeps the
    /// tallest box it has had at that width, so the panels under it stay put.
    #[test]
    fn a_sourced_text_box_only_grows() {
        let mut d = text_board(
            "[[source]]\nid = \"s\"\nexec = [\"true\"]\n\
             [[panel]]\ntitle = \"Feed\"\nkind = \"text\"\nsize = \"full\"\nsource = \"s\"\n\
             [[panel]]\ntitle = \"Below\"\nkind = \"text\"\nsize = \"full\"\ntext = \"under it\"\n",
        );
        let feed = |d: &mut Dash, lines: usize| {
            let text = (0..lines).map(|k| format!("line {k}")).collect::<Vec<_>>().join("\n");
            d.set_fetched(0, Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": text}]}) });
        };
        let top = |s: &str| s.lines().position(|l| l.contains("Below")).unwrap();
        feed(&mut d, 30);
        let long = top(&screen(&d, 100, 30));
        feed(&mut d, 2);
        assert_eq!(top(&screen(&d, 100, 30)), long);
        feed(&mut d, 3);
        assert_eq!(top(&screen(&d, 100, 30)), long);
    }
}
