//! The reader: a `.md` file drawn whole over the body, like a zoomed panel,
//! wrapped once a width. Its links are found as the board's are.

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph, Widget, Wrap},
};

use super::links::find;
use super::{Dash, Hit, Popup, markdown};

/// The reader's text drawn at one width: every screen row, wrapped once,
/// the notes each row draws whole, and the row each source line starts on
/// (one more for the end).
#[derive(Debug, PartialEq)]
pub struct Drawn {
    width: u16,
    rows: Vec<Line<'static>>,
    notes: Vec<Vec<String>>,
    first_rows: Vec<usize>,
}

impl Drawn {
    /// Renders and wraps `text` at width `w`, a source line at a time.
    fn new(text: &str, pal: &crate::theme::Palette, w: u16) -> Drawn {
        let mut d = Drawn { width: w, rows: vec![], notes: vec![], first_rows: vec![0] };
        for (mut lines, mut noted) in markdown::render_by_line(text, pal, w) {
            // A line that fits is its own row, and draws its notes there.
            if lines.len() == 1 && lines[0].width() <= w as usize {
                noted.dedup();
                d.rows.extend(lines.pop());
                d.notes.push(noted);
                d.first_rows.push(d.rows.len());
                continue;
            }
            // A table's delimiter row may draw nothing.
            if lines.is_empty() {
                d.first_rows.push(d.rows.len());
                continue;
            }
            // Wrapped, or a table row's lines: the notes are found in them.
            let wr = wrap(lines, w, false);
            let base = d.rows.len();
            d.notes.extend(wr.rows.iter().map(|_| vec![]));
            d.rows.extend(wr.rows);
            if noted.is_empty() {
                d.first_rows.push(d.rows.len());
                continue;
            }
            noted.sort();
            noted.dedup();
            for l in find(&wr.buf, &noted, &[(wr.area, wr.area)]) {
                let row = &mut d.notes[base + wr.first[l.area.y as usize]];
                if !row.contains(&l.target) {
                    row.push(l.target);
                }
            }
            d.first_rows.push(d.rows.len());
        }
        d
    }
}

/// `lines` wrapped at width `w`: the scratch buffer they were drawn into,
/// their area in it, and the rows, none wider than `w`.
pub(super) struct Wrapped {
    pub buf: Buffer,
    pub area: Rect,
    pub rows: Vec<Line<'static>>,
    /// The first of `rows` each row of `area` became.
    pub first: Vec<usize>,
    /// The text had more rows than a Buffer holds, and the rest are left out.
    pub cut: bool,
}

/// Wraps `lines` at width `w`, as a wrapped `Paragraph` would, into rows
/// that each fit in `w`. Every wrapped Paragraph is drawn through this.
///
/// ponytail: works around ratatui-widgets 0.3.2's `WordWrapper`
/// (`reflow.rs:129`), which can end a row wider than its area and so write
/// past it: a lost letter, or a panic at the frame's edge. The text is drawn
/// into a buffer wider by the widest letter, and cells past `w` become a
/// row of their own after their row. Fixed upstream in ratatui#2680: delete
/// this, and wrap with `Paragraph` again, once a release has that fix.
pub(super) fn wrap(lines: Vec<Line<'_>>, w: u16, trim: bool) -> Wrapped {
    use ratatui::buffer::CellWidth;
    // The wrap leaves out a letter wider than `w`.
    // A cell never drawn holds `unset`, so it takes no colour and the
    // background shows through. Unused by the text, so a colour the text
    // sets, the terminal's default among them, is kept.
    let used: Vec<_> = lines.iter().flat_map(|l| l.spans.iter().map(|s| s.style).chain([l.style])).flat_map(|s| [s.fg, s.bg, s.underline_color]).flatten().collect();
    let unset = (0..=u8::MAX).map(|n| Color::Rgb(1, 2, n)).find(|c| !used.contains(c)).unwrap_or(Color::Reset);
    let over = lines.iter().flat_map(|l| l.styled_graphemes(Style::default())).map(|g| g.symbol.cell_width()).filter(|&c| c <= w).max().unwrap_or(0);
    let p = Paragraph::new(lines).wrap(Wrap { trim });
    // ponytail: a text past 65,535 rows (1 MB under 16 columns) is cut
    // there, as a Buffer's height is a u16.
    let all = p.line_count(w);
    let h = all.min(u16::MAX as usize) as u16;
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(Rect::new(0, 0, w.saturating_add(over), h));
    buf.set_style(buf.area, Style::new().fg(unset).bg(unset).underline_color(unset));
    p.render(area, &mut buf);
    let (mut rows, mut first) = (vec![], vec![]);
    for y in 0..h {
        first.push(rows.len());
        rows_of(&buf, w, y, unset, &mut rows);
    }
    Wrapped { buf, area, rows, first, cut: all > h as usize }
}

/// Row `y` of `b` as lines of spans, cut into pieces no wider than `w`:
/// a wide letter's second cell left out, the blank cells at each piece's
/// end dropped, a piece past the first only if it draws something, and no
/// colour where the cell holds `unset`, so the background shows through.
fn rows_of(b: &Buffer, w: u16, y: u16, unset: Color, out: &mut Vec<Line<'static>>) {
    use ratatui::buffer::CellWidth;
    let some = |c: Color| (c != unset).then_some(c);
    let mut pieces: Vec<Vec<(&str, Style)>> = vec![vec![]];
    let (mut x, mut used) = (b.area.left(), 0);
    while x < b.area.right() {
        let c = &b[(x, y)];
        let cw = c.cell_width().max(1);
        if used > 0 && used + cw > w {
            pieces.push(vec![]);
            used = 0;
        }
        pieces.last_mut().unwrap().push((c.symbol(), Style { fg: some(c.fg), bg: some(c.bg), underline_color: some(c.underline_color), add_modifier: c.modifier, sub_modifier: Modifier::empty() }));
        used += cw;
        x = x.saturating_add(cw);
    }
    for (n, mut cells) in pieces.into_iter().enumerate() {
        if n > 0 && cells.iter().all(|&(s, _)| s == " ") {
            continue;
        }
        while cells.last().is_some_and(|&(s, st)| s == " " && st == Style::default()) {
            cells.pop();
        }
        let mut spans: Vec<Span<'static>> = vec![];
        for (sym, st) in cells {
            match spans.last_mut() {
                Some(sp) if sp.style == st => sp.content.to_mut().push_str(sym),
                _ => spans.push(Span::styled(sym.to_string(), st)),
            }
        }
        out.push(Line::from(spans));
    }
}

impl Dash {
    /// Opens the reader on `path`: from the spec's folder, or from the
    /// folder of the file the reader shows. Only a path drawn nowhere but in
    /// the spec's own text may lead anywhere; one drawn anywhere else, or
    /// from a shown file, stays inside the board's folder. A path missing or refused says
    /// why on the footer instead.
    pub(super) fn open_reader(&mut self, path: &str) {
        let shown = match &self.popup {
            Some(Popup::Reader { path, .. }) => Some(path.parent().map_or_else(|| self.dash.dir.clone(), |p| p.to_path_buf())),
            _ => None,
        };
        // The inspector only ever shows data.
        let own = shown.is_none() && !matches!(self.popup, Some(Popup::Detail { .. })) && self.readable.borrow().iter().any(|(p, own)| p == path && *own);
        let dir = shown.unwrap_or_else(|| self.dash.dir.clone());
        let root = (!own).then_some(self.dash.dir.as_path());
        match crate::dash::read_markdown(&dir, path, root) {
            Ok((path, text)) => {
                let title = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
                // Cleaned once here, whole: the reader shows every line.
                let text = crate::translate::strip(&text);
                self.popup = Some(Popup::Reader { title, path, text, scroll: Default::default(), drawn: Default::default() });
                self.status = None;
            }
            Err(e) => self.status = Some((format!("{e:#}"), true)),
        }
    }

    /// The reader's keys: ↑ ↓ PgUp PgDn Home End, and Esc (or q) back.
    pub(super) fn reader_key(&mut self, code: crossterm::event::KeyCode) {
        use crossterm::event::KeyCode;
        let (rows, _, view) = self.wheel.popup.get();
        let max = rows.saturating_sub(view);
        let Some(Popup::Reader { scroll, .. }) = &self.popup else { return };
        let at = scroll.get().min(max);
        let to = match code {
            KeyCode::Down | KeyCode::Char('j') => at + 1,
            KeyCode::Up | KeyCode::Char('k') => at.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => at + view.max(1),
            KeyCode::PageUp => at.saturating_sub(view.max(1)),
            KeyCode::Home | KeyCode::Char('g') => 0,
            KeyCode::End | KeyCode::Char('G') => max,
            KeyCode::Esc | KeyCode::Char('q') => {
                self.popup = None;
                return;
            }
            _ => at,
        };
        scroll.set(to.min(max));
    }

    /// The reader fills the body, like a zoomed panel. The text is drawn
    /// once a width, and each frame paints and notes only the lines in view.
    pub(super) fn draw_reader(
        &self,
        f: &mut Frame,
        r: Rect,
        title: &str,
        text: &str,
        scroll: &std::cell::Cell<usize>,
        drawn: &std::cell::RefCell<Option<std::rc::Rc<Drawn>>>,
    ) {
        let pal = &self.palette;
        self.clear(f, r);
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(self.st(pal.accent))
            .title(Line::from(Span::styled(
                format!(" {title} "),
                Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
            )))
            .title_bottom(Line::from(Span::styled(" ↑ ↓ PgUp PgDn Home End · Esc back ", self.st(pal.muted))));
        let inner = block.inner(r);
        f.render_widget(block, r);
        self.hit(r, Hit::Popup);
        let w = inner.width;
        let cached = drawn.borrow().clone();
        let d = match cached {
            Some(d) if d.width == w => d,
            old => {
                let d = std::rc::Rc::new(Drawn::new(text, pal, w));
                // A new width keeps the same source line at the top, and
                // about as far into it. Empty text has no line to keep.
                if let Some(old) = old.filter(|_| !d.rows.is_empty()) {
                    let top = scroll.get().min(old.rows.len().saturating_sub(inner.height as usize));
                    let line = old.first_rows.partition_point(|&s| s <= top).saturating_sub(1).min(d.first_rows.len() - 2);
                    let into = (top - old.first_rows[line]) * old.width as usize / w.max(1) as usize;
                    scroll.set(d.first_rows[line] + into.min((d.first_rows[line + 1] - d.first_rows[line]).saturating_sub(1)));
                }
                *drawn.borrow_mut() = Some(d.clone());
                d
            }
        };
        let (all, view) = (d.rows.len(), inner.height as usize);
        let top = scroll.get().min(all.saturating_sub(view));
        self.wheel.popup.set((all, top, view));
        let end = (top + view).min(all);
        for n in &d.notes[top..end] {
            markdown::note_again(n);
        }
        f.render_widget(Paragraph::new(d.rows[top..end].to_vec()), inner);
    }
}

#[cfg(test)]
mod tests {
    use super::super::links::tests::*;
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers, MouseEvent, MouseEventKind};

    /// Over cells that already hold a colour, the helper's rows paint what a
    /// wrapped `Paragraph` painted, the terminal's default colour included.
    #[test]
    fn wrapped_rows_paint_the_default_colour_over_a_coloured_cell() {
        use crate::theme::{Palette, Preset};
        use ratatui::style::Color;
        let pal = Palette::preset(Preset::Terminal);
        let text = "# Title\n\nSome **bold** words and `code` and [a link](x.md), wrapped.\n\n- one\n- two";
        for w in [12, 20, 40] {
            let lines = super::super::markdown::render(text, &pal, w);
            let area = Rect::new(0, 0, w, 20);
            let under = |b: &mut Buffer| b.set_style(area, Style::new().fg(Color::Red).bg(Color::Blue).underline_color(Color::Green));
            let mut base = Buffer::empty(area);
            under(&mut base);
            Paragraph::new(lines.clone()).wrap(Wrap { trim: false }).render(area, &mut base);
            let mut head = Buffer::empty(area);
            under(&mut head);
            Paragraph::new(wrap(lines, w, false).rows).render(area, &mut head);
            assert_eq!(head, base, "width {w}");
        }
    }

    #[test]
    fn the_palette_opens_the_reader_which_scrolls_and_goes_back() {
        let dir = scratch("palette");
        let long: String = (1..=60).map(|n| format!("line {n}\n")).collect();
        std::fs::write(dir.join("guide.md"), format!("# Guide\n{long}")).unwrap();
        let mut d = board(&dir);
        draw(&d);
        press(&mut d, KeyCode::Char(':'));
        for c in "read guide".chars() {
            press(&mut d, KeyCode::Char(c));
        }
        draw(&d);
        press(&mut d, KeyCode::Enter);
        let (rows, _) = draw(&d);
        let screen = rows.join("\n");
        assert!(screen.contains("guide.md") && screen.contains("line 1 "), "{screen}");
        let top = |d: &Dash| match &d.popup {
            Some(Popup::Reader { scroll, .. }) => scroll.get(),
            p => panic!("{p:?}"),
        };
        press(&mut d, KeyCode::Down);
        assert_eq!(top(&d), 1);
        press(&mut d, KeyCode::PageDown);
        assert!(top(&d) > 10);
        press(&mut d, KeyCode::End);
        let (rows, _) = draw(&d);
        assert!(rows.join("\n").contains("line 60"));
        press(&mut d, KeyCode::Home);
        assert_eq!(top(&d), 0);
        press(&mut d, KeyCode::PageUp);
        assert_eq!(top(&d), 0);
        // The wheel scrolls it too.
        let (x, y) = at(&rows, "line 60");
        d.mouse(MouseEvent { kind: MouseEventKind::ScrollDown, column: x, row: y, modifiers: KeyModifiers::NONE });
        assert!(top(&d) > 0);
        press(&mut d, KeyCode::Esc);
        assert!(d.popup.is_none());
    }

    #[test]
    fn the_reader_shows_a_long_file_to_its_last_line() {
        let dir = scratch("long");
        let long: String = (1..=2000).map(|n| format!("line {n} of the file\n")).collect();
        assert!(long.len() > 40_000);
        std::fs::write(dir.join("guide.md"), long).unwrap();
        let mut d = board(&dir);
        d.open_reader("guide.md");
        draw(&d);
        press(&mut d, KeyCode::End);
        let (rows, _) = draw(&d);
        let screen = rows.join("\n");
        assert!(screen.contains("line 2000 of the file") && !screen.contains('…'), "{screen}");
    }

    #[test]
    fn the_reader_on_a_1_mb_file_of_links_draws_quickly() {
        // About 1x its first 100 lines.
        const K: u128 = 5;
        let dir = scratch("big");
        let big: String = (0..20_000).map(|n| format!("line {n} with https://x.dev/{n} and doc{n}.md\n")).collect();
        std::fs::write(dir.join("big.md"), &big[..big.len().min((1 << 20) - 1)]).unwrap();
        let lines: String = big.lines().take(100).map(|l| format!("{l}\n")).collect();
        std::fs::write(dir.join("screen.md"), lines).unwrap();
        let mut s = board(&dir);
        s.open_reader("screen.md");
        draw(&s);
        let screen = ms(|| drop(draw(&s)));
        let mut d = board(&dir);
        d.open_reader("big.md");
        assert!(d.status.is_none(), "{:?}", d.status);
        draw(&d);
        let mut rows = vec![];
        let t = ms(|| rows = draw(&d).0);
        // As a frame of its first 100 lines: the rest is not drawn again.
        assert!(t <= K * screen + 50, "a frame of the reader on 1 MB took {t} ms, on its first 100 lines {screen} ms");
        let (x, y) = at(&rows, "https://x.dev/1 ");
        assert!(d.links.borrow().iter().any(|l| l.target == "https://x.dev/1" && l.area.x == x && l.area.y == y));
        let (x, y) = at(&rows, "doc1.md");
        assert_eq!(d.md_at(x, y).as_deref(), Some("doc1.md"));
    }

    /// Review 2: a 1 MB file that is one line was wrapped whole every frame,
    /// 280 ms a frame (debug).
    #[test]
    fn the_reader_on_a_1_mb_file_of_one_line_draws_quickly() {
        // About 1x its first 10 KB; review 2: 280 ms, 70x.
        const K: u128 = 5;
        let dir = scratch("oneline");
        let big: String = (0..40_000).map(|n| format!("word https://x.dev/{n} and doc{n}.md ")).collect();
        std::fs::write(dir.join("big.md"), &big[..big.len().min((1 << 20) - 1)]).unwrap();
        std::fs::write(dir.join("screen.md"), &big[..big[..10_000].rfind(' ').unwrap()]).unwrap();
        let mut s = board(&dir);
        s.open_reader("screen.md");
        draw(&s);
        let screen = ms(|| drop(draw(&s)));
        let mut d = board(&dir);
        d.open_reader("big.md");
        assert!(d.status.is_none(), "{:?}", d.status);
        draw(&d);
        let mut rows = vec![];
        let t = ms(|| rows = draw(&d).0);
        // As a frame of its first 10 KB: the line is not wrapped whole again.
        assert!(t <= K * screen + 50, "a frame of the reader on one 1 MB line took {t} ms, on its first 10 KB {screen} ms");
        let (x, y) = at(&rows, "https://x.dev/1 ");
        assert!(d.links.borrow().iter().any(|l| l.target == "https://x.dev/1" && l.area.x == x && l.area.y == y));
        let (x, y) = at(&rows, "doc1.md");
        assert_eq!(d.md_at(x, y).as_deref(), Some("doc1.md"));
        // Further down, the links are still found.
        press(&mut d, KeyCode::PageDown);
        let (rows, _) = draw(&d);
        let word = rows.iter().find_map(|r| r.split(' ').find(|w| w.starts_with("doc") && w.ends_with(".md")).map(str::to_string)).unwrap();
        let (x, y) = at(&rows, &format!("{word} "));
        assert_eq!(d.md_at(x, y), Some(word));
    }

    /// The source line at the top of the reader.
    fn top_line(rows: &[String]) -> usize {
        rows.iter()
            .find_map(|r| r.split("line ").nth(1).and_then(|t| t.split(' ').next()?.parse().ok()))
            .unwrap_or_else(|| panic!("{}", rows.join("\n")))
    }

    #[test]
    fn the_reader_stays_near_its_line_across_a_resize() {
        let dir = scratch("resize");
        let long: String = (1..=2000).map(|n| format!("line {n} of the file, with words enough to wrap at forty columns\n")).collect();
        std::fs::write(dir.join("guide.md"), long).unwrap();
        let mut d = board(&dir);
        d.open_reader("guide.md");
        draw(&d);
        for _ in 0..50 {
            press(&mut d, KeyCode::PageDown);
        }
        let wide = top_line(&draw(&d).0);
        assert!(wide > 500, "{wide}");
        draw_at(&d, 40, 24);
        let narrow = top_line(&draw_at(&d, 40, 24).0);
        assert!(narrow.abs_diff(wide) <= 1, "line {wide} at 150 columns, line {narrow} at 40");
        draw(&d);
        let back = top_line(&draw(&d).0);
        assert!(back.abs_diff(wide) <= 1, "line {wide} at 150 columns, line {back} back at 150");
    }

    /// Review 3: an empty file has no rows, and a resize then took one from
    /// zero and crashed the board.
    #[test]
    fn the_reader_on_an_empty_file_survives_a_resize() {
        let dir = scratch("empty");
        for (name, text) in [("empty.md", ""), ("cr.md", "\r")] {
            std::fs::write(dir.join(name), text).unwrap();
            let mut d = board(&dir);
            d.open_reader(name);
            assert!(d.status.is_none(), "{:?}", d.status);
            draw_at(&d, 170, 30);
            let (rows, _) = draw_at(&d, 150, 30);
            assert!(rows.join("\n").contains(name), "{name}");
            press(&mut d, KeyCode::End);
            draw_at(&d, 170, 30);
        }
    }

    const TABLE: &str = "| Day | What | Owner |\n\
        |:----|:----:|------:|\n\
        | Tue 15 | X thread, then [Reddit](https://x.dev/r) | me |\n\
        | Wed 16 | Show HN, read plan.md first, a much longer cell to wrap | [the agent](https://x.dev/agent) |\n";

    /// A board whose one text panel, with no source, is `text`.
    fn text_board(dir: &std::path::Path, text: &str) -> Dash {
        let spec = format!("title = \"T\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\nsize = \"full\"\ntext = '''\n{text}'''\n");
        let mut dash = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        dash.dir = dir.to_path_buf();
        let d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        d.hold_still();
        d
    }

    /// Every link found, at any width, covers only text of its own cell:
    /// its label and address, never the header or another cell's text.
    fn links_stay_in_their_cells(d: &Dash, w: u16) {
        let (rows, _) = draw_at(d, w, 30);
        let screen = rows.join("\n");
        for l in d.links.borrow().iter() {
            let row: Vec<char> = rows[l.area.y as usize].chars().collect();
            let drawn: String = row[l.area.x as usize..l.area.right() as usize].iter().collect();
            let ok = match l.target.as_str() {
                "https://x.dev/r" => ["https://x.dev/r", "Reddit"].contains(&drawn.as_str()),
                "https://x.dev/agent" => ["https://x.dev/agent", "the agent", "the", "agent"].contains(&drawn.as_str()),
                "plan.md" => drawn == "plan.md",
                t => panic!("{w}: {t} found:\n{screen}"),
            };
            assert!(ok, "{w}: {} tied to {drawn:?}:\n{screen}", l.target);
        }
    }

    #[test]
    fn a_link_in_a_table_cell_opens_at_every_width() {
        let dir = scratch("table-links");
        std::fs::write(dir.join("plan.md"), "# The plan").unwrap();
        let mut d = text_board(&dir, TABLE);
        let (rows, _) = draw_at(&d, 150, 30);
        assert!(rows.join("\n").contains("│ Tue 15 │"), "{}", rows.join("\n"));
        for (word, target) in [("https://x.dev/r", "https://x.dev/r"), ("Reddit", "https://x.dev/r"), ("https://x.dev/agent", "https://x.dev/agent")] {
            let (x, y) = at(&rows, word);
            assert!(d.links.borrow().iter().any(|l| l.target == target && l.area.x == x && l.area.y == y), "{word}:\n{}", rows.join("\n"));
        }
        // A table in a sourceless text panel is the spec's own: it opens.
        click(&mut d, at(&rows, "plan.md"));
        assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "plan.md"), "{:?} {:?}", d.popup, d.status);
        let d = text_board(&dir, TABLE);
        for w in (16..=150).step_by(3) {
            links_stay_in_their_cells(&d, w);
        }
    }

    #[test]
    fn an_emoji_table_draws_at_every_width_in_a_panel_and_the_reader() {
        let dir = scratch("emoji-table");
        std::fs::write(dir.join("t.md"), super::super::markdown::tests::EMOJI).unwrap();
        let panel = text_board(&dir, super::super::markdown::tests::EMOJI);
        let mut reader = board(&dir);
        reader.open_reader("t.md");
        for w in 16..=200 {
            draw_at(&panel, w, 30);
            draw_at(&reader, w, 30);
        }
    }

    #[test]
    fn a_table_in_the_reader_links_and_keeps_its_line_across_a_resize() {
        let dir = scratch("table-reader");
        std::fs::write(dir.join("plan.md"), "# The plan").unwrap();
        let prose: String = (1..=300).map(|n| format!("line {n} of the file, with words enough to wrap at forty columns\n")).collect();
        let rows: String = (301..=900).map(|n| format!("| line {n} | words enough to wrap in a narrow column | x |\n")).collect();
        std::fs::write(dir.join("guide.md"), format!("{TABLE}\n{prose}| A | B | C |\n|---|---|---|\n{rows}")).unwrap();
        let mut d = board(&dir);
        d.open_reader("guide.md");
        let (rows, _) = draw(&d);
        // The shown file's own: its links open, the .md one in the reader.
        let (x, y) = at(&rows, "https://x.dev/r");
        assert!(d.links.borrow().iter().any(|l| l.target == "https://x.dev/r" && l.area.x == x && l.area.y == y), "{}", rows.join("\n"));
        assert_eq!(d.md_at(at(&rows, "plan.md").0, at(&rows, "plan.md").1).as_deref(), Some("plan.md"));
        for w in (20..=150).step_by(7) {
            let (rows, _) = draw_at(&d, w, 30);
            let screen = rows.join("\n");
            for l in d.links.borrow().iter() {
                let drawn: String = rows[l.area.y as usize].chars().skip(l.area.x as usize).take(l.area.width as usize).collect();
                assert!(l.target.ends_with(drawn.as_str()) || ["Reddit", "the agent", "the", "agent"].contains(&drawn.as_str()), "{w}: {} tied to {drawn:?}:\n{screen}", l.target);
            }
        }
        for _ in 0..80 {
            press(&mut d, KeyCode::PageDown);
        }
        let (rows, _) = draw(&d);
        let wide = top_line(&rows);
        assert!(wide > 400 && rows.join("\n").contains("│ line "), "{wide}:\n{}", rows.join("\n"));
        draw_at(&d, 40, 24);
        let (rows, _) = draw_at(&d, 40, 24);
        let narrow = top_line(&rows);
        assert!(narrow.abs_diff(wide) <= 1, "line {wide} at 150 columns, line {narrow} at 40");
        assert!(rows.iter().all(|r| !r.contains("| line")), "drawn as a grid at 40:\n{}", rows.join("\n"));
        draw(&d);
        let back = top_line(&draw(&d).0);
        assert!(back.abs_diff(wide) <= 1, "line {wide} at 150 columns, line {back} back at 150");
    }

    /// Review 12: a wide letter after a narrow one (`a日b`), or Devanagari,
    /// made ratatui's wrap write a cell past the reader's buffer at a window
    /// 4 or 5 columns wide, and the board crashed.
    #[test]
    fn the_reader_draws_wide_letters_in_a_tiny_window() {
        let dir = scratch("tiny");
        let pal = Palette::preset(Preset::Terminal);
        for (n, t) in ["a日b本c", "a⚠️b", "क्षत्रिय नमस्ते"].into_iter().enumerate() {
            for w in 1..=12 {
                let d = Drawn::new(t, &pal, w);
                assert!(d.rows.iter().all(|r| r.width() <= w as usize), "{t:?} at {w}: {:?}", d.rows);
            }
            let name = format!("t{n}.md");
            std::fs::write(dir.join(&name), t).unwrap();
            let mut reader = board(&dir);
            reader.open_reader(&name);
            assert!(reader.status.is_none(), "{:?}", reader.status);
            let panel = text_board(&dir, t);
            for w in 1..=12 {
                draw_at(&reader, w, 30);
                draw_at(&panel, w, 30);
            }
        }
    }

    /// The reader opened on `text` as `name`, and the CPU time of its
    /// first frame at each width in turn, the base a hostile file of the
    /// same size is timed against: a slow machine slows both alike.
    fn reader_frames_ms(dir: &std::path::Path, name: &str, text: &str, ws: &[u16]) -> (Dash, Vec<u128>) {
        std::fs::write(dir.join(name), text).unwrap();
        let mut d = board(dir);
        d.open_reader(name);
        assert!(d.status.is_none(), "{:?}", d.status);
        let t = ws.iter().map(|&w| ms(|| drop(draw_at(&d, w, 30)))).collect();
        (d, t)
    }

    /// Plain lines of the same size as `text`, with no table in them.
    fn plain_like(text: &str) -> String {
        "ab\n".repeat(text.len() / 3)
    }

    /// Review 12: a header of one long word is never in a grid, and its
    /// `Header: value` lines drew the header again for every row: a 49 KB
    /// file drew 224,000 rows in 14.7 s (dev). Each first frame is timed
    /// against plain lines of the file's size.
    #[test]
    fn a_table_with_a_long_header_and_many_rows_draws_quickly() {
        // 14x plain on the 49 KB file, 2x on 1 MB; before the fix, 449x.
        const K: u128 = 40;
        let dir = scratch("hostile");
        let file = |rows: usize| format!("| {} |\n|---|\n{}", "h".repeat(1000), "|a\n".repeat(rows));
        let small = file(16_000);
        assert!((48_000..50_000).contains(&small.len()));
        let big = file(((1 << 20) - 1100) / 3);
        assert!(big.len() < 1 << 20);
        for (name, text) in [("small.md", small), ("big.md", big)] {
            let lines = text.lines().count();
            let (_, plain) = reader_frames_ms(&dir, &format!("plain-{name}"), &plain_like(&text), &[150, 40]);
            std::fs::write(dir.join(name), text).unwrap();
            let mut d = board(&dir);
            d.open_reader(name);
            assert!(d.status.is_none(), "{:?}", d.status);
            for (w, plain) in [150, 40].into_iter().zip(plain) {
                let mut rows = vec![];
                let t = ms(|| rows = draw_at(&d, w, 30).0);
                assert!(t <= K * plain + 50, "{name} at {w}: the first frame took {t} ms, plain lines of its size {plain} ms");
                let screen = rows.join("\n");
                assert!(screen.contains("h…: a") && !screen.contains(&"h".repeat(40)), "{name} at {w}:\n{screen}");
                let Some(Popup::Reader { drawn, .. }) = &d.popup else { panic!() };
                let all = drawn.borrow().as_ref().unwrap().rows.len();
                // At most 10,000 drawn as a table, the rest a row a line.
                assert!(all < lines + 12_000, "{name} at {w}: {all} rows for {lines} lines");
            }
            press(&mut d, KeyCode::End);
            let (rows, _) = draw_at(&d, 40, 30);
            assert!(rows.iter().any(|r| r.contains("│|a")), "{name}: the last rows drawn as they are:\n{}", rows.join("\n"));
        }
    }

    /// Review 13: a word longer than a text panel, holding a letter ratatui
    /// counts as 4 cells or more, made the wrap write two cells past the
    /// panel: at the window's right edge the board crashed.
    #[test]
    fn a_text_panel_at_the_window_edge_never_writes_past_it() {
        let dir = scratch("edge");
        let chain = |n: usize| format!("क{}", "\u{94d}क".repeat(n - 1));
        for c in [chain(4), chain(5), chain(8), "त्स्न्य".to_string()] {
            for p in ["a ", "- ", "> ", ""] {
                let text = format!("{p}{c}bcdefghijklmnopqrstuvwxyz{c}{c}end");
                let panel = text_board(&dir, &text);
                for w in 3..=40 {
                    draw_at(&panel, w, 16);
                }
            }
        }
    }

    /// Review 13: a Chinese bullet longer than the window lost a letter at
    /// every odd width, the one ratatui's wrap put past the edge.
    #[test]
    fn a_wrapped_chinese_line_keeps_every_letter() {
        const CJK: &str = "天地玄黄宇宙洪荒日月盈昃辰宿列张寒来暑往秋收冬藏闰余成岁律吕调阳云腾致雨露结为霜金生丽水玉出昆冈";
        let dir = scratch("cjk");
        for p in ["", "- ", "> ", "- [ ] ", "a ", "1. "] {
            let text = format!("{p}{CJK}\n");
            std::fs::write(dir.join("t.md"), &text).unwrap();
            let mut reader = board(&dir);
            reader.open_reader("t.md");
            // Tall enough for the line at any width: a letter below the
            // panel's last row is scrolled to, not lost.
            let spec = format!("title = \"T\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\nsize = \"full\"\nheight = 110\ntext = '''\n{text}'''\n");
            let mut dash = crate::dash::spec::Dashboard::parse(&spec).unwrap();
            dash.dir = dir.to_path_buf();
            let panel = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
            panel.hold_still();
            for w in 4..=120 {
                let screen = draw_at(&reader, w, 120).0.join("\n");
                let lost: String = CJK.chars().filter(|&c| !screen.contains(c)).collect();
                assert!(lost.is_empty(), "the reader on {p:?} at {w} lost {lost}:\n{screen}");
                // Under 12 columns the board folds the panel to one line.
                if w < 12 {
                    continue;
                }
                let screen = draw_at(&panel, w, 120).0.join("\n");
                let lost: String = CJK.chars().filter(|&c| !screen.contains(c)).collect();
                assert!(lost.is_empty(), "a text panel on {p:?} at {w} lost {lost}:\n{screen}");
            }
        }
    }

    /// Review 13: past the 10,000-line cap the rest of a table went back to
    /// be read again, and rows of `|-|-` start a new table there each time:
    /// 1 MB of them took 22 s (dev) for the first frame.
    #[test]
    fn rows_past_the_cap_are_not_read_again_as_a_table() {
        // 2.7x plain at most; before the fix, 39x.
        const K: u128 = 8;
        let dir = scratch("recap");
        let mb = (1usize << 20) - 1100;
        let row30 = format!("{}\n", "|-".repeat(30));
        let files = [
            ("thirty.md", row30.repeat(mb / row30.len()), &[150, 40][..]),
            // Wider, one column is a grid, drawn whole.
            ("one.md", format!("|h\n|-\n{}", "|-\n".repeat(mb / 3)), &[8][..]),
        ];
        for (name, text, ws) in files {
            let plain = plain_like(&text);
            for &w in ws {
                let (_, base) = reader_frames_ms(&dir, &format!("plain-{name}"), &plain, &[w]);
                let (mut d, t) = reader_frames_ms(&dir, name, &text, &[w]);
                let (t, base) = (t[0], base[0]);
                assert!(t <= K * base + 50, "{name} at {w}: the first frame took {t} ms, plain lines of its size {base} ms");
                press(&mut d, KeyCode::End);
                let (rows, _) = draw_at(&d, w, 30);
                assert!(rows.iter().any(|r| r.contains("│|-")), "{name} at {w}: the last rows drawn as they are:\n{}", rows.join("\n"));
            }
        }
    }
}
