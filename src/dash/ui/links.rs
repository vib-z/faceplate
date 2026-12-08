//! Links. Each frame finds on screen the web addresses and `.md` paths it
//! drew (the Markdown renderer notes them; so do table and tasks cells).
//! A web address, and a link's label before it, becomes an OSC 8 hyperlink
//! on a terminal; a `.md` path is underlined and opens the reader.
//!
//! OSC 8 goes inside the cells' symbols after the frame is drawn, each cell
//! wrapped on its own with its width forced, so ratatui's diff never counts
//! the escape as columns and no link stays open past its cell.

use std::num::NonZeroU16;

use ratatui::{
    Frame,
    buffer::{Buffer, CellDiffOption},
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph, Widget, Wrap},
};
use serde_json::Value;

use super::{Dash, Hit, Popup, markdown};
use crate::dash::spec::Kind;

/// The reader's text drawn at one width: every screen row, wrapped once,
/// the notes each row draws whole, and the row each source line starts on
/// (one more for the end).
#[derive(Debug, PartialEq)]
pub struct Drawn {
    width: u16,
    rows: Vec<Line<'static>>,
    notes: Vec<Vec<(String, bool)>>,
    first_rows: Vec<usize>,
}

impl Drawn {
    /// Renders and wraps `text` at width `w`, a source line at a time.
    fn new(text: &str, pal: &crate::theme::Palette, w: u16) -> Drawn {
        let (lines, noted) = markdown::render_by_line(text, pal, w);
        let mut d = Drawn { width: w, rows: vec![], notes: vec![], first_rows: vec![0] };
        for (line, mut noted) in lines.into_iter().zip(noted) {
            // A line that fits is its own row, and draws its notes there.
            if line.width() <= w as usize {
                noted.dedup();
                d.rows.push(line);
                d.notes.push(noted);
                d.first_rows.push(d.rows.len());
                continue;
            }
            let p = Paragraph::new(line).wrap(Wrap { trim: false });
            // ponytail: a line past 65,535 rows (1 MB under 16 columns) is
            // cut there, as a Buffer's height is a u16.
            let h = p.line_count(w).clamp(1, u16::MAX as usize) as u16;
            let mut b = Buffer::empty(Rect::new(0, 0, w, h));
            p.render(b.area, &mut b);
            let base = d.rows.len();
            d.rows.extend((0..h).map(|y| row_line(&b, y)));
            d.notes.extend((0..h).map(|_| vec![]));
            if noted.is_empty() {
                d.first_rows.push(d.rows.len());
                continue;
            }
            let mut own: std::collections::HashMap<&str, bool> = Default::default();
            for (t, o) in &noted {
                *own.entry(t.as_str()).or_default() |= *o;
            }
            let targets: Vec<String> = own.keys().map(|t| t.to_string()).collect();
            for l in find(&b, &targets) {
                let row = &mut d.notes[base + l.area.y as usize];
                if !row.iter().any(|(t, _)| *t == l.target) {
                    let o = own[l.target.as_str()];
                    row.push((l.target, o));
                }
            }
            d.first_rows.push(d.rows.len());
        }
        d
    }
}

/// Row `y` of `b` as a line of spans: a wide letter's second cell left out,
/// the blank cells at its end dropped, and no colour where the cell had
/// none, so the reader's background shows through.
fn row_line(b: &Buffer, y: u16) -> Line<'static> {
    use ratatui::style::Color;
    let some = |c: Color| (c != Color::Reset).then_some(c);
    let mut cells: Vec<(&str, Style)> = vec![];
    let mut x = b.area.left();
    while x < b.area.right() {
        let c = &b[(x, y)];
        cells.push((c.symbol(), Style { fg: some(c.fg), bg: some(c.bg), underline_color: some(c.underline_color), add_modifier: c.modifier, sub_modifier: Modifier::empty() }));
        x += Span::raw(c.symbol()).width().max(1) as u16;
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
    Line::from(spans)
}

/// What a link on screen points to, and where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub target: String,
    pub area: Rect,
}

/// An `http` or `https` address safe to put in an escape: printable ASCII only.
pub fn is_web(t: &str) -> bool {
    ["http://", "https://"].iter().any(|s| t.len() > s.len() && t.starts_with(s))
        && t.chars().all(|c| c.is_ascii_graphic())
}

/// A path ending in `.md`, and nothing else such as an address.
pub fn is_md(t: &str) -> bool {
    t.len() > 3
        && t.to_ascii_lowercase().ends_with(".md")
        && t.trim() == t
        && !t.contains("://")
        && !t.chars().any(char::is_control)
}

/// OSC 8 is written unless `FACEPLATE_LINKS=0`.
pub fn links_on() -> bool {
    std::env::var_os("FACEPLATE_LINKS").is_none_or(|v| v != "0")
}

/// Where a link may start in `row`: after nothing, a space or an opening
/// mark. `_` and `*` open one only at the start of a word, so `report.md`
/// never links the tail of `weekly_report.md`.
fn link_starts(row: &[&str]) -> Vec<bool> {
    let mut out: Vec<bool> = Vec::with_capacity(row.len());
    for s in 0..row.len() {
        out.push(match s.checked_sub(1).map(|i| row[i]) {
            None => true,
            Some("*" | "_") => out[s - 1],
            Some(p) => p.trim().is_empty() || ["‹", "<", "(", "[", "\"", "'", "`", "│", "|"].contains(&p),
        });
    }
    out
}

/// Text after a link: nothing, a space or a border, after any closing marks
/// and punctuation. A mark with more of the word after it (`_bar`, `)x`)
/// means a longer word, so the link is not drawn whole there.
fn closes(rest: &[&str]) -> bool {
    for &s in rest {
        if s.trim().is_empty() || ["│", "|"].contains(&s) {
            return true;
        }
        if !["›", ">", ")", "]", "\"", "'", "`", "*", "_", ".", ",", ";", ":", "!", "?"].contains(&s) {
            return false;
        }
    }
    true
}

/// One step of the FNV-1a hash over a character's UTF-8 bytes.
fn fnv(h: u64, c: char) -> u64 {
    c.encode_utf8(&mut [0; 4]).bytes().fold(h, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

const FNV: u64 = 0xcbf29ce484222325;

/// Where each of `targets` is drawn whole in `buf`, and the underlined label
/// drawn before a `label ‹target›`. A word on screen is hashed as it grows,
/// never past the longest target word, and looked up by that hash; the text
/// is compared only on a hit. A target with a space in it is keyed by its
/// first word, and only a word that is one goes on hashing past the space.
/// A word starts only at a cell some target starts with. So the cost
/// follows the screen, not the number of targets.
pub fn find(buf: &Buffer, targets: &[String]) -> Vec<Link> {
    let mut whole: std::collections::HashMap<u64, Vec<Vec<char>>> = Default::default();
    let mut spaced: std::collections::HashMap<u64, usize> = Default::default();
    let mut longest = 0;
    let firsts: std::collections::HashSet<char> = targets.iter().filter_map(|t| t.chars().next()).collect();
    for t in targets {
        let chars: Vec<char> = t.chars().collect();
        let k = chars.iter().position(|c| c.is_whitespace()).unwrap_or(chars.len());
        longest = longest.max(k);
        if k < chars.len() {
            let most = spaced.entry(chars[..k].iter().fold(FNV, |h, &c| fnv(h, c))).or_default();
            *most = (*most).max(chars.len());
        }
        whole.entry(chars.iter().fold(FNV, |h, &c| fnv(h, c))).or_default().push(chars);
    }
    let a = buf.area;
    let mut found = vec![];
    let mut addresses: Vec<Rect> = vec![];
    for y in a.top()..a.bottom() {
        let row: Vec<&str> = (a.left()..a.right()).map(|x| buf[(x, y)].symbol()).collect();
        let chars: Vec<Option<char>> = row
            .iter()
            .map(|s| {
                let mut c = s.chars();
                c.next().filter(|_| c.next().is_none())
            })
            .collect();
        let mut here: Vec<(usize, usize, String)> = vec![];
        let mut hit = |s: usize, e: usize, h: u64| {
            for t in whole.get(&h).into_iter().flatten().filter(|t| t.len() == e - s) {
                if t.iter().zip(&chars[s..e]).all(|(w, c)| Some(*w) == *c) && closes(&row[e..]) {
                    here.push((s, t.len(), t.iter().collect()));
                }
            }
        };
        let open = link_starts(&row);
        for s in 0..row.len() {
            if !open[s] || !chars[s].is_some_and(|c| firsts.contains(&c)) {
                continue;
            }
            let (mut h, mut e) = (FNV, s);
            while e < row.len().min(s + longest) {
                match chars[e] {
                    Some(c) if !c.is_whitespace() => h = fnv(h, c),
                    _ => break,
                }
                e += 1;
                hit(s, e, h);
            }
            // A whole word that starts a target with a space: on past it.
            if e > s && chars.get(e).is_some_and(|c| c.is_some_and(char::is_whitespace)) {
                let Some(&most) = spaced.get(&h) else { continue };
                while e < row.len().min(s + most) {
                    let Some(c) = chars[e] else { break };
                    h = fnv(h, c);
                    e += 1;
                    hit(s, e, h);
                }
            }
        }
        addresses.extend(here.iter().map(|&(s, n, _)| Rect::new(a.left() + s as u16, y, n as u16, 1)));
        for (s, n, t) in here {
            found.push(Link { target: t.clone(), area: Rect::new(a.left() + s as u16, y, n as u16, 1) });
            if s >= 1 && row[s - 1] == "‹" {
                // A label never covers a link found on its row or above.
                let labels = label(buf, y, s - 1, s + n).into_iter().filter(|r| !addresses.iter().any(|l| l.intersects(*r)));
                found.extend(labels.map(|area| Link { target: t.clone(), area }));
            }
        }
    }
    found
}

/// The underlined label of the `label ‹address›` whose `‹` is at column
/// `mark` of row `y`, the address ending before `end`: on the same row,
/// or, when the address wrapped to start its row, at the end of the row
/// above, and on up while the label itself wrapped. A row above counts only
/// if what starts the row below could not have fit after it, so a heading
/// over an address at the start of a line is no label. The edges of a row
/// are the buffer's or a `│`.
fn label(buf: &Buffer, y: u16, mark: usize, end: usize) -> Vec<Rect> {
    let a = buf.area;
    let cell = |x: usize, y: u16| &buf[(a.left() + x as u16, y)];
    let blank = |x: usize, y: u16| cell(x, y).symbol().trim().is_empty();
    let under = |x: usize, y: u16| cell(x, y).modifier.contains(Modifier::UNDERLINED);
    // Nothing but blanks from `x` back to the row's left edge.
    let starts_row = |x: usize, y: u16| (0..x).rev().take_while(|&i| cell(i, y).symbol() != "│").all(|i| blank(i, y));
    let right = (end..a.width as usize).find(|&i| cell(i, y).symbol() == "│").unwrap_or(a.width as usize);
    let word = |x: usize, y: u16| (x..right).take_while(|&i| !blank(i, y)).count();
    let rect = |from: usize, to: usize, y: u16| Rect::new(a.left() + from as u16, y, (to - from) as u16, 1);
    let mut out = vec![];
    // On the row and its left: `label ‹address›`.
    let (mut left, mut need, mut y) = (mark, word(mark, y) + 1, y);
    if mark >= 1 && cell(mark - 1, y).symbol() == " " {
        let start = (0..mark - 1).rev().take_while(|&i| under(i, y)).last().unwrap_or(mark - 1);
        if start < mark - 1 {
            out.push(rect(start, mark - 1, y));
            (left, need) = (start, word(start, y));
        }
    }
    // The row above, while what starts this row would not have fit on it.
    while starts_row(left, y) && y > a.top() {
        y -= 1;
        let mut e = right;
        while e > left && blank(e - 1, y) && !under(e - 1, y) {
            e -= 1;
        }
        let mut start = e;
        while start > left && under(start - 1, y) {
            start -= 1;
        }
        if right - e >= need || start == e {
            break;
        }
        out.push(rect(start, e, y));
        if start > left {
            break;
        }
        need = word(left, y);
    }
    out
}

/// Wraps each cell of every web link in `buf` in its own OSC 8 hyperlink.
pub fn hyperlink(buf: &mut Buffer, links: &[Link]) {
    for l in links.iter().filter(|l| is_web(&l.target)) {
        // One id per address: a terminal lights the whole link on hover.
        let id = l.target.chars().fold(FNV, fnv);
        let mut x = l.area.x;
        while x < l.area.right() {
            let cell = &mut buf[(x, l.area.y)];
            // Wrapped already, by the same address listed twice.
            if let CellDiffOption::ForcedWidth(w) = cell.diff_option {
                x += w.get();
                continue;
            }
            let sym = cell.symbol().to_string();
            let w = Span::raw(sym.as_str()).width().max(1) as u16;
            cell.set_symbol(&format!("\x1b]8;id={id:x};{}\x1b\\{sym}\x1b]8;;\x1b\\", l.target));
            cell.set_diff_option(CellDiffOption::ForcedWidth(NonZeroU16::new(w).expect("at least 1")));
            x += w;
        }
    }
}

impl Dash {
    /// The `.md` paths held as cell values by the table and tasks rows this
    /// frame drew. A value with a space in it is a sentence, not a path.
    fn md_cells(&self) -> Vec<String> {
        let drawn: std::collections::HashSet<(usize, usize)> = self
            .hits
            .borrow()
            .iter()
            .filter_map(|(_, h)| match *h {
                Hit::Item(i, j) if matches!(self.dash.panels[i].kind, Kind::Table | Kind::Tasks) => Some((i, j)),
                _ => None,
            })
            .collect();
        let mut out = vec![];
        for (i, j) in drawn {
            let Ok(d) = &self.panels[i].data else { continue };
            if let Some(Value::Object(m)) = d.row(j) {
                out.extend(m.values().filter_map(Value::as_str)
                    .filter(|s| is_md(s) && !s.contains(char::is_whitespace))
                    .map(str::to_string));
            }
        }
        out
    }

    /// After a frame: find its links, underline its `.md` paths, and keep
    /// the paths for the palette.
    pub(super) fn frame_links(&self, buf: &mut Buffer) {
        let mut noted = markdown::take();
        let mut cells = self.md_cells();
        cells.sort();
        noted.extend(cells.into_iter().map(|c| (c, false)));
        // A path is the spec's own only if nothing but the spec's text names it.
        let mut own = std::collections::HashMap::new();
        let mut readable: Vec<(String, bool)> = vec![];
        for (t, o) in noted.iter().filter(|(t, _)| is_md(t)) {
            own.entry(t.as_str()).and_modify(|was: &mut bool| *was &= *o).or_insert_with(|| {
                readable.push((t.clone(), false));
                *o
            });
        }
        for (t, o) in &mut readable {
            *o = own[t.as_str()];
        }
        let mut targets: Vec<String> = noted.into_iter().map(|(t, _)| t).collect();
        targets.sort();
        targets.dedup();
        let mut links = find(buf, &targets);
        // The reader's own title, in its top border, is no link.
        if matches!(self.popup, Some(Popup::Reader { .. })) {
            let tops: Vec<u16> = self.hits.borrow().iter().filter(|(_, h)| *h == Hit::Popup).map(|(r, _)| r.y).collect();
            links.retain(|l| !tops.contains(&l.area.y));
        }
        // The palette lists only what is on screen, not a text panel's
        // scrolled-off lines.
        let shown: std::collections::HashSet<&str> = links.iter().map(|l| l.target.as_str()).collect();
        readable.retain(|(t, _)| shown.contains(t.as_str()));
        for l in links.iter().filter(|l| is_md(&l.target)) {
            for x in l.area.left()..l.area.right() {
                buf[(x, l.area.y)].modifier.insert(Modifier::UNDERLINED);
            }
        }
        *self.links.borrow_mut() = links;
        // The palette's box covers part of the board: while it is open it
        // lists what the board showed when it opened.
        if !matches!(self.popup, Some(Popup::Commands { .. })) {
            *self.readable.borrow_mut() = readable;
        }
    }

    /// The last frame's web links as OSC 8, for a terminal.
    pub fn hyperlink(&self, buf: &mut Buffer) {
        hyperlink(buf, &self.links.borrow());
    }

    /// The `.md` path drawn at a cell in the last frame.
    pub(super) fn md_at(&self, x: u16, y: u16) -> Option<String> {
        let pos = ratatui::layout::Position { x, y };
        self.links
            .borrow()
            .iter()
            .find(|l| is_md(&l.target) && l.area.contains(pos))
            .map(|l| l.target.clone())
    }

    /// Opens the reader on `path`: from the spec's folder, or from the
    /// folder of the file the reader shows. Only a path the spec's own text
    /// names may lead anywhere; one from a source's data or from a shown
    /// file stays inside the board's folder. A path missing or refused says
    /// why on the footer instead.
    pub(super) fn open_reader(&mut self, path: &str) {
        let shown = match &self.popup {
            Some(Popup::Reader { path, .. }) => Some(path.parent().map_or_else(|| self.dash.dir.clone(), |p| p.to_path_buf())),
            _ => None,
        };
        let own = shown.is_none() && self.readable.borrow().iter().any(|(p, own)| p == path && *own);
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
    use super::*;

    fn buf(rows: &[&str]) -> Buffer {
        let w = rows.iter().map(|r| r.chars().count()).max().unwrap() as u16;
        let mut b = Buffer::empty(Rect::new(0, 0, w, rows.len() as u16));
        for (y, r) in rows.iter().enumerate() {
            b.set_string(0, y as u16, r, Style::default());
        }
        b
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_http_and_https_addresses_are_links() {
        assert!(is_web("https://x.dev/a?b=1"));
        assert!(is_web("http://x.dev"));
        for no in ["https://", "ftp://x.dev", "javascript:alert(1)", "file:///etc/hosts", "https://x.dev/\x1b]8;;", "https://x.dev/ä"] {
            assert!(!is_web(no), "{no:?}");
        }
        assert!(is_md("docs/plan.md") && is_md("~/notes/A.MD") && is_md("/tmp/x.md"));
        for no in [".md", "plan.mdx", "https://x.dev/a.md", " a.md", "a\x1b.md"] {
            assert!(!is_md(no), "{no:?}");
        }
    }

    #[test]
    fn a_link_is_found_whole_with_its_label_and_never_as_part_of_a_longer_word() {
        let mut b = buf(&["see the runbook ‹https://x.dev/run›.", "https://x.dev/runner and docs/plan.md, xdocs/plan.md"]);
        for x in 4..15 {
            b[(x, 0)].modifier.insert(Modifier::UNDERLINED);
        }
        let found = find(&b, &strs(&["https://x.dev/run", "docs/plan.md"]));
        let at: Vec<(&str, Rect)> = found.iter().map(|l| (l.target.as_str(), l.area)).collect();
        assert_eq!(
            at,
            [
                ("https://x.dev/run", Rect::new(17, 0, 17, 1)),
                ("https://x.dev/run", Rect::new(4, 0, 11, 1)),
                ("docs/plan.md", Rect::new(25, 1, 12, 1)),
            ]
        );
    }

    #[test]
    fn each_linked_cell_carries_its_own_osc8_and_keeps_its_width() {
        let mut b = buf(&["go https://x.dev now"]);
        let links = find(&b, &strs(&["https://x.dev"]));
        hyperlink(&mut b, &links);
        let c = &b[(3, 0)];
        assert!(c.symbol().starts_with("\x1b]8;id=") && c.symbol().ends_with("h\x1b]8;;\x1b\\"), "{:?}", c.symbol());
        assert_eq!(c.diff_option, CellDiffOption::ForcedWidth(NonZeroU16::new(1).unwrap()));
        assert_eq!(b[(2, 0)].symbol(), " ");
        assert_eq!(b[(16, 0)].symbol(), " ");
    }

    #[test]
    fn an_address_that_continues_another_links_only_where_it_is_drawn_whole() {
        let row = "see https://x.dev/foo_bar and https://x.dev/foo ok, https://x.dev/Foo_(bar) and https://x.dev/Foo.";
        let mut b = buf(&[row]);
        let all = strs(&["https://x.dev/foo", "https://x.dev/foo_bar", "https://x.dev/Foo", "https://x.dev/Foo_(bar)"]);
        let mut at: Vec<(String, u16)> = find(&b, &all).into_iter().map(|l| (l.target, l.area.x)).collect();
        at.sort_by_key(|a| a.1);
        let x = |t: &str| row.find(t).unwrap() as u16;
        assert_eq!(
            at,
            [
                ("https://x.dev/foo_bar".into(), x("https://x.dev/foo_bar")),
                ("https://x.dev/foo".into(), x("https://x.dev/foo ")),
                ("https://x.dev/Foo_(bar)".into(), x("https://x.dev/Foo_(bar)")),
                ("https://x.dev/Foo".into(), x("https://x.dev/Foo.")),
            ]
        );
        // Only the short address noted: it never links the start of the long one.
        let short = find(&b, &strs(&["https://x.dev/foo"]));
        assert_eq!(short.iter().map(|l| l.area.x).collect::<Vec<_>>(), [x("https://x.dev/foo ")]);
        // Each cell is wrapped once and keeps its own width, even if a link is
        // listed twice.
        let mut twice = find(&b, &all);
        twice.extend(twice.clone());
        hyperlink(&mut b, &twice);
        for c in b.content() {
            assert!(c.symbol().matches("\x1b]8;id=").count() <= 1, "{:?}", c.symbol());
            assert!(matches!(c.diff_option, CellDiffOption::None) || c.diff_option == CellDiffOption::ForcedWidth(NonZeroU16::new(1).unwrap()));
        }
    }

    use crate::theme::{Palette, Preset};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::{Terminal, backend::TestBackend};

    /// A test's own empty folder, removed when the test ends, failed or not.
    struct Scratch(std::path::PathBuf);

    impl std::ops::Deref for Scratch {
        type Target = std::path::Path;
        fn deref(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(name: &str) -> Scratch {
        let d = std::env::temp_dir().join(format!("faceplate-links-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Scratch(d)
    }

    /// A board in `dir`: a text panel with a web link, a `.md` link and a
    /// bare `.md` path, and a table whose cells name `.md` files.
    fn board(dir: &std::path::Path) -> Dash {
        let spec = r#"
title = "Links"
[[source]]
id = "docs"
file = "docs.json"
[[panel]]
title = "Notes"
kind = "text"
text = """
See [the runbook](https://x.dev/run) and [the plan](plan.md).
Also notes/later.md, and https://x.dev/bare here.
"""
[[panel]]
title = "Docs"
kind = "table"
source = "docs"
columns = ["[].name", "[].path"]
"#;
        let mut dash = crate::dash::spec::Dashboard::parse(spec).unwrap();
        dash.dir = dir.to_path_buf();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        let rows = r#"[{"name": "Guide", "path": "guide.md"}]"#;
        let result = serde_json::json!({"content": [{"type": "text", "text": rows}]});
        d.set_fetched(0, super::super::Fetched { at: 1, result });
        d
    }

    fn draw(d: &Dash) -> (Vec<String>, Buffer) {
        draw_at(d, 150, 24)
    }

    fn draw_at(d: &Dash, w: u16, h: u16) -> (Vec<String>, Buffer) {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let b = t.backend().buffer().clone();
        let rows = (0..b.area.height).map(|y| (0..b.area.width).map(|x| b[(x, y)].symbol()).collect()).collect();
        (rows, b)
    }

    fn at(rows: &[String], word: &str) -> (u16, u16) {
        rows.iter()
            .enumerate()
            .find_map(|(y, r)| r.find(word).map(|b| (r[..b].chars().count() as u16, y as u16)))
            .unwrap_or_else(|| panic!("{word} not drawn:\n{}", rows.join("\n")))
    }

    fn click(d: &mut Dash, (x, y): (u16, u16)) {
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
    }

    fn press(d: &mut Dash, k: KeyCode) {
        d.key(KeyEvent::from(k));
    }

    #[test]
    fn a_tests_scratch_folder_goes_when_the_test_ends() {
        let path = {
            let dir = scratch("gone");
            std::fs::write(dir.join("a.md"), "# A").unwrap();
            dir.to_path_buf()
        };
        assert!(!path.exists(), "{} is left behind", path.display());
    }

    #[test]
    fn links_keep_their_text_and_md_paths_are_underlined_and_clickable() {
        let dir = scratch("click");
        std::fs::write(dir.join("plan.md"), "# The plan\n\nStep one.\n").unwrap();
        let mut d = board(&dir);
        let (rows, b) = draw(&d);
        let all = rows.join("\n");
        assert!(all.contains("See the runbook ‹https://x.dev/run› and the plan ‹plan.md›."), "{all}");
        assert!(all.contains("Also notes/later.md, and https://x.dev/bare here."), "{all}");
        assert!(!all.contains('\x1b'), "a drawn frame holds no escape; only the terminal writer adds OSC 8");
        for word in ["plan.md›", "notes/later.md", "guide.md"] {
            let (x, y) = at(&rows, word);
            assert!(b[(x, y)].modifier.contains(Modifier::UNDERLINED), "{word}");
            assert!(d.md_at(x, y).is_some(), "{word}");
        }
        let mut webs: Vec<String> = d.links.borrow().iter().filter(|l| is_web(&l.target)).map(|l| l.target.clone()).collect();
        webs.sort();
        assert_eq!(webs, ["https://x.dev/bare", "https://x.dev/run", "https://x.dev/run"], "bare, address and label");
        let readable: Vec<(String, bool)> = d.readable.borrow().clone();
        let readable: Vec<(&str, bool)> = readable.iter().map(|(p, o)| (p.as_str(), *o)).collect();
        assert_eq!(readable, [("plan.md", true), ("notes/later.md", true), ("guide.md", false)]);

        // The label opens it too.
        click(&mut d, at(&rows, "the plan"));
        let Some(Popup::Reader { title, .. }) = &d.popup else { panic!("{:?}", d.popup) };
        assert_eq!(title, "plan.md");
        let (rows, _) = draw(&d);
        assert!(rows.join("\n").contains("The plan") && rows.join("\n").contains("Step one."));
        press(&mut d, KeyCode::Esc);
        assert!(d.popup.is_none());

        // A path that is missing says so in one line.
        let (rows, _) = draw(&d);
        click(&mut d, at(&rows, "notes/later.md"));
        assert!(d.popup.is_none());
        let (msg, err) = d.status.clone().unwrap();
        assert!(err && msg.contains("notes/later.md") && !msg.contains('\n'), "{msg}");
    }

    /// Review 3: with minimal chrome hidden, a press only revealed it, so the
    /// first click on a link on an idle board looked dead.
    #[test]
    fn a_click_on_a_md_link_opens_the_reader_while_minimal_chrome_hides() {
        let dir = scratch("minimal");
        std::fs::write(dir.join("plan.md"), "# The plan").unwrap();
        let mut d = board(&dir);
        d.dash.chrome = crate::dash::spec::Chrome::Minimal;
        let frame = |d: &Dash, f: u64| d.clock.set(super::super::motion::Clock { pinned: Some(f), ..d.clock.get() });
        frame(&d, 1000);
        let (rows, _) = draw(&d);
        assert!(!rows.join("\n").contains("? help"), "the chrome hides:\n{}", rows.join("\n"));
        // Any other click still only reveals it.
        let before = (d.focus, d.panels[1].selected);
        click(&mut d, at(&rows, "Guide"));
        assert_eq!((d.focus, d.panels[1].selected), before, "the first click elsewhere only reveals");
        assert!(d.popup.is_none());
        frame(&d, 1000 + super::super::chrome::TAP + 10);
        let (rows, _) = draw(&d);
        assert!(!rows.join("\n").contains("? help"), "hidden again:\n{}", rows.join("\n"));
        click(&mut d, at(&rows, "the plan"));
        assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "plan.md"), "{:?} {:?}", d.popup, d.status);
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

    /// Review 3: the file's name in the reader's top border linked to itself.
    #[test]
    fn the_readers_own_title_is_no_link() {
        let dir = scratch("title");
        std::fs::write(dir.join("plan.md"), "# The plan\n\nSee plan.md again.\n").unwrap();
        let mut d = board(&dir);
        d.open_reader("plan.md");
        let (rows, b) = draw(&d);
        let y = rows.iter().position(|r| r.contains('╭') && r.contains(" plan.md ")).unwrap_or_else(|| panic!("{}", rows.join("\n")));
        let x = rows[y][..rows[y].find(" plan.md ").unwrap()].chars().count() as u16 + 1;
        assert_eq!(d.md_at(x, y as u16), None, "{}", rows[y]);
        assert!(!b[(x, y as u16)].modifier.contains(Modifier::UNDERLINED));
        let (x, y) = at(&rows, "plan.md again");
        assert_eq!(d.md_at(x, y).as_deref(), Some("plan.md"), "a path in the text still links");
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
    fn cells_are_read_only_from_the_rows_drawn() {
        let dir = scratch("rows");
        let mut d = board(&dir);
        let rows: Vec<Value> = (0..20_000).map(|n| serde_json::json!({"name": format!("n{n}"), "path": format!("doc{n}.md")})).collect();
        let result = serde_json::json!({"content": [{"type": "text", "text": Value::Array(rows).to_string()}]});
        d.set_fetched(0, super::super::Fetched { at: 1, result });
        draw(&d);
        let t = std::time::Instant::now();
        for _ in 0..3 {
            draw(&d);
        }
        let ms = t.elapsed().as_millis() / 3;
        let readable: Vec<String> = d.readable.borrow().iter().map(|(p, _)| p.clone()).collect();
        assert!(readable.contains(&"doc0.md".to_string()) && !readable.contains(&"doc19999.md".to_string()), "{readable:?}");
        assert!(readable.len() < 30, "only the rows in view: {}", readable.len());
        assert!(ms < 250, "a frame of a 20,000-row table took {ms} ms");
    }

    #[test]
    fn a_click_on_a_md_cell_selects_its_row_then_opens_the_reader() {
        let dir = scratch("select");
        std::fs::write(dir.join("b.md"), "# B").unwrap();
        let mut d = board(&dir);
        let rows = r#"[{"name": "Alpha", "path": "a.txt"}, {"name": "Beta", "path": "b.md"}, {"name": "Gamma", "path": "c.txt"}]"#;
        let result = serde_json::json!({"content": [{"type": "text", "text": rows}]});
        d.set_fetched(0, super::super::Fetched { at: 1, result });
        d.hold_still();
        let (rows, _) = draw(&d);
        click(&mut d, at(&rows, "Alpha"));
        assert_eq!(d.panels[1].selected, 0);
        let (rows, _) = draw(&d);
        click(&mut d, at(&rows, "b.md"));
        assert_eq!(d.panels[1].selected, 1, "the clicked row is selected");
        assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "b.md"), "{:?}", d.popup);
    }

    #[test]
    fn a_cell_with_a_space_is_a_sentence_not_a_path() {
        let dir = scratch("sentence");
        let mut d = board(&dir);
        let rows = r#"[{"name": "Write REPORT.md", "path": "guide.md"}, {"name": "writing docs/GALLERY.md", "path": "x"}]"#;
        let result = serde_json::json!({"content": [{"type": "text", "text": rows}]});
        d.set_fetched(0, super::super::Fetched { at: 1, result });
        d.hold_still();
        let (rows, b) = draw(&d);
        let (x, y) = at(&rows, "REPORT.md");
        assert!(!b[(x, y)].modifier.contains(Modifier::UNDERLINED) && d.md_at(x, y).is_none());
        let (x, y) = at(&rows, "GALLERY.md");
        assert!(!b[(x, y)].modifier.contains(Modifier::UNDERLINED) && d.md_at(x, y).is_none());
        let (x, y) = at(&rows, "guide.md");
        assert!(d.md_at(x, y).is_some());
        assert!(d.readable.borrow().iter().all(|(p, _)| !p.contains(' ')), "{:?}", d.readable.borrow());
    }

    #[test]
    fn a_path_from_data_or_a_shown_file_stays_in_the_boards_folder() {
        let top = scratch("root");
        let (dir, out) = (top.join("board"), top.join("outside"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("free.md"), "# Free").unwrap();
        std::fs::write(out.join("data.md"), "# Data").unwrap();
        std::os::unix::fs::symlink(out.join("data.md"), dir.join("link.md")).unwrap();
        std::fs::write(dir.join("inside.md"), "# Inside\n\nGo to ../outside/free.md now.\n").unwrap();
        let spec = r#"
title = "Root"
[[source]]
id = "docs"
file = "docs.json"
[[panel]]
title = "Notes"
kind = "text"
text = "Read ../outside/free.md now."
[[panel]]
title = "Docs"
kind = "table"
source = "docs"
columns = ["[].path"]
"#;
        let mut dash = crate::dash::spec::Dashboard::parse(spec).unwrap();
        dash.dir = dir.clone();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        let rows = r#"[{"path": "../outside/data.md"}, {"path": "link.md"}, {"path": "inside.md"}]"#;
        d.set_fetched(0, super::super::Fetched { at: 1, result: serde_json::json!({"content": [{"type": "text", "text": rows}]}) });
        d.hold_still();
        let refused = |d: &Dash| {
            let (msg, err) = d.status.clone().expect("a refusal");
            assert!(err && msg.contains("outside the board's folder") && !msg.contains('\n'), "{msg}");
        };
        // The spec's own text may name any path.
        let (rows, _) = draw(&d);
        click(&mut d, at(&rows, "../outside/free.md"));
        assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "free.md"), "{:?} {:?}", d.popup, d.status);
        press(&mut d, KeyCode::Esc);
        // A cell's path, a link out, an absolute path or ~ from data: refused.
        for cell in ["../outside/data.md", "link.md"] {
            let (rows, _) = draw(&d);
            click(&mut d, at(&rows, cell));
            assert!(d.popup.is_none(), "{cell}");
            refused(&d);
            // The path as written and the reason lead, so they show at 100
            // columns; the full paths come last.
            let (rows, _) = draw_at(&d, 100, 24);
            let foot = rows.last().unwrap();
            assert!(foot.contains(&format!("{cell} leads outside the board's folder")), "{foot}");
        }
        d.open_reader(out.join("data.md").to_str().unwrap());
        assert!(d.popup.is_none());
        refused(&d);
        // A link inside a shown file: refused too, and the reader stays.
        let (rows, _) = draw(&d);
        click(&mut d, at(&rows, "inside.md"));
        assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "inside.md"), "{:?} {:?}", d.popup, d.status);
        let (rows, _) = draw(&d);
        click(&mut d, at(&rows, "../outside/free.md"));
        assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "inside.md"));
        refused(&d);
    }

    #[test]
    fn the_palette_lists_only_paths_on_screen() {
        let dir = scratch("onscreen");
        let spec = r#"
title = "Screen"
[[panel]]
title = "Notes"
kind = "text"
text = "top.md\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\n\nbottom.md"
"#;
        let mut dash = crate::dash::spec::Dashboard::parse(spec).unwrap();
        dash.dir = dir.to_path_buf();
        let d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        draw(&d);
        let readable: Vec<String> = d.readable.borrow().iter().map(|(p, _)| p.clone()).collect();
        assert_eq!(readable, ["top.md"]);
    }

    #[test]
    fn the_palette_keeps_and_opens_a_path_its_box_covers() {
        let dir = scratch("under");
        let text: String = (1..=20).map(|n| format!("{}p{n}.md\n\n", "filler ".repeat(10))).collect();
        std::fs::write(dir.join("p5.md"), "# Five").unwrap();
        let spec = format!("title = \"Under\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\ntext = '''\n{text}'''\n");
        let mut dash = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        dash.dir = dir.to_path_buf();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        draw(&d);
        let before = d.readable.borrow().clone();
        assert!(before.iter().any(|(p, _)| p == "p5.md"), "{before:?}");
        press(&mut d, KeyCode::Char(':'));
        let (rows, _) = draw(&d);
        assert!(!rows.join("\n").contains("filler p5.md"), "the box covers p5.md:\n{}", rows.join("\n"));
        assert_eq!(*d.readable.borrow(), before, "the palette lists what the board showed when it opened");
        for c in "read p5.md".chars() {
            press(&mut d, KeyCode::Char(c));
            draw(&d);
        }
        press(&mut d, KeyCode::Enter);
        assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "p5.md"), "{:?} {:?}", d.popup, d.status);
    }

    fn ms(f: impl FnOnce()) -> u128 {
        let t = std::time::Instant::now();
        f();
        t.elapsed().as_millis()
    }

    /// Review 2's timings (debug build): a screen of opening marks took up
    /// to 3.5 s, and 20,000 targets with a space 3 s. Now under 0.1 s each
    /// when run alone; the bounds leave room for a loaded machine.
    #[test]
    fn find_is_quick_on_runs_of_opening_marks_and_many_spaced_targets() {
        let one = strs(&["docs/plan.md"]);
        for mark in ["(", "|", "\"", "*", "_", "["] {
            let row = mark.repeat(400);
            let b = buf(&vec![row.as_str(); 100]);
            let t = ms(|| assert!(find(&b, &one).is_empty()));
            assert!(t < 1000, "find on 400x100 of {mark} took {t} ms");
        }
        let spaced: Vec<String> = (0..20_000).map(|n| format!("my notes {n}.md")).collect();
        let row = "see my notes 7.md and my notes 19999.md, then more words to fill the row out to its end here and there ok";
        let b = buf(&vec![row; 60]);
        let mut found = vec![];
        let t = ms(|| found = find(&b, &spaced));
        assert!(t < 500, "find with 20,000 spaced targets took {t} ms");
        assert_eq!(found.iter().filter(|l| l.area.y == 0).map(|l| l.target.as_str()).collect::<Vec<_>>(), ["my notes 7.md", "my notes 19999.md"]);
    }

    /// Review 3 (debug): with an address of 214 letters noted, 400x100 of
    /// `(` took 1135 ms against 11 ms for a screen of `a`. Measured against
    /// that screen, so a loaded machine does not fail it.
    #[test]
    fn find_is_quick_on_runs_of_marks_with_a_long_target_noted() {
        for n in [64, 214] {
            let long = strs(&[&format!("https://x.dev/{}", "a".repeat(n - 14))]);
            let time = |c: &str| {
                let row = c.repeat(400);
                let b = buf(&vec![row.as_str(); 100]);
                ms(|| assert!(find(&b, &long).is_empty()))
            };
            let (plain, marks) = (time("a"), time("("));
            assert!(marks < 5 * plain + 50, "with {n} letters noted, 400x100 of ( took {marks} ms, of a {plain} ms");
        }
    }

    /// The time of a frame after the first, on a board of one panel.
    fn frame_ms(dir: &std::path::Path, panel: &str, data: Option<Value>) -> u128 {
        let spec = format!("title = \"B\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[panel]]\ntitle = \"P\"\n{panel}\n");
        let mut dash = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        dash.dir = dir.to_path_buf();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        if let Some(v) = data {
            d.set_fetched(0, super::super::Fetched { at: 1, result: serde_json::json!({"content": [{"type": "text", "text": v.to_string()}]}) });
        }
        d.hold_still();
        draw(&d);
        ms(|| {
            draw(&d);
        })
    }

    /// A board frame on the same data, against the same board with plain
    /// words (review 2: 0.4 s against 4 ms, and 1.6 s against 0.18 s).
    #[test]
    fn a_board_frame_is_quick_on_brackets_and_many_spaced_links() {
        let dir = scratch("brackets");
        let text = |c: &str| format!("kind = \"text\"\ntext = '''\n{}'''", c.repeat(3900));
        let (marks, plain) = (frame_ms(&dir, &text("("), None), frame_ms(&dir, &text("a"), None));
        assert!(marks < 5 * plain + 50, "a frame of 3900 brackets took {marks} ms, of letters {plain} ms");
        let log = |path: &dyn Fn(usize) -> String| {
            let changes: Vec<Value> = (0..3000)
                .map(|n| serde_json::json!({"version": format!("v{n}"), "date": "2026-12-01", "body": format!("See [the notes]({}).", path(n))}))
                .collect();
            frame_ms(&dir, "kind = \"changelog\"\nsource = \"s\"\nitems = \"changes\"", Some(serde_json::json!({ "changes": changes })))
        };
        let (spaced, bare) = (log(&|n| format!("my notes {n}.md")), log(&|n| format!("notes-{n}.md")));
        assert!(spaced < 2 * bare + 50, "a frame of 3000 entries took {spaced} ms with spaced links, {bare} ms with bare ones");
    }

    #[test]
    fn a_label_that_is_itself_an_address_or_a_path_links_nowhere_else() {
        let dir = scratch("labels");
        let spec = "title = \"L\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\ntext = '''\nGo [https://good.example/x](https://evil.example/y) or [a.md](b.md) or [the plan](plan.md).\n'''\n";
        let mut dash = crate::dash::spec::Dashboard::parse(spec).unwrap();
        dash.dir = dir.to_path_buf();
        let d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        let (rows, _) = draw(&d);
        let (x, y) = at(&rows, "https://good.example/x ");
        let links = d.links.borrow().clone();
        let on = |x: u16, y: u16| links.iter().filter(|l| l.area.contains(ratatui::layout::Position { x, y })).map(|l| l.target.clone()).collect::<Vec<_>>();
        assert!(on(x, y).iter().all(|t| t != "https://evil.example/y"), "{:?}", on(x, y));
        let (x, y) = at(&rows, "https://evil.example/y");
        assert_eq!(on(x, y), ["https://evil.example/y"], "the address itself still links");
        let (x, y) = at(&rows, "a.md ");
        assert_ne!(d.md_at(x, y).as_deref(), Some("b.md"));
        let (x, y) = at(&rows, "b.md");
        assert_eq!(d.md_at(x, y).as_deref(), Some("b.md"));
        let (x, y) = at(&rows, "the plan");
        assert_eq!(d.md_at(x, y).as_deref(), Some("plan.md"), "a label in words still links");
    }

    /// Review 3's table: a space or a word beside the address in a label got
    /// it past the rule above.
    #[test]
    fn a_label_with_an_address_or_a_path_in_any_word_links_nowhere_else() {
        let dir = scratch("words");
        let text = "\
A [https://good.example/1 ](https://evil.example/y)

B [ https://good.example/2](https://evil.example/y)

C [see https://good.example/3](https://evil.example/y)

D [a.md ](b.md)

E [plan.md](plan.md) ‹<https://evil.example/y>›

F [(c.md)](d.md)

G [the notes in notes.md](docs/notes.md)
";
        let spec = format!("title = \"W\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\nsize = \"full\"\ntext = '''\n{text}'''\n");
        let mut dash = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        dash.dir = dir.to_path_buf();
        let d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        let (rows, _) = draw(&d);
        let screen = rows.join("\n");
        let links = d.links.borrow().clone();
        let on = |(x, y): (u16, u16)| links.iter().filter(|l| l.area.contains(ratatui::layout::Position { x, y })).map(|l| l.target.clone()).collect::<Vec<_>>();
        for word in ["https://good.example/1", "https://good.example/2", "see https", "https://good.example/3"] {
            assert_eq!(on(at(&rows, word)), Vec::<String>::new(), "{word}:\n{screen}");
        }
        assert_eq!(on(at(&rows, "plan.md ‹")), ["plan.md"], "its own path, not the address beside it:\n{screen}");
        assert_eq!(on(at(&rows, "https://evil.example/y")), ["https://evil.example/y"], "the address itself still links");
        for (word, path) in [("D a.md", "b.md"), ("F (c.md)", "d.md")] {
            let (x, y) = at(&rows, word);
            assert_eq!(d.md_at(x + 2, y), None, "{word} must not open {path}:\n{screen}");
        }
        let (x, y) = at(&rows, "the notes in");
        assert_eq!(d.md_at(x, y).as_deref(), Some("docs/notes.md"), "a label naming its own file still links");
    }

    #[test]
    fn underscore_and_star_open_a_link_only_at_the_start_of_a_word() {
        let row = "weekly_report.md x*report.md *report.md* _report.md_ __report.md (_report.md_)";
        let b = buf(&[row]);
        let xs: Vec<u16> = find(&b, &strs(&["report.md"])).iter().map(|l| l.area.x).collect();
        let want: Vec<u16> = [" *report", " _report", "__report", "(_report"]
            .iter()
            .map(|w| (row.find(w).unwrap() + w.len() - "report".len()) as u16)
            .collect();
        assert_eq!(xs, want, "{row}");
    }

    /// The try board's text, from the lead's own test in Rex.
    const TRY: &str = "## Your launch files (click a name to read it, Esc to come back)
- A web one: [the faceplate repository on GitHub, its releases](https://github.com/vib-z/faceplate/releases)
- The X thread: [X-THREAD-FINAL.md](../../launch/X-THREAD-FINAL.md)
- The Reddit post so far: [REDDIT-CLAUDECODE-FINAL.md](../../launch/REDDIT-CLAUDECODE-FINAL.md)
- The day-by-day plan: [LAUNCH-CALENDAR.md](../../../jobs/2026-12-06-faceplate-distribution/LAUNCH-CALENDAR.md)
.
.
.
.
.
.
";

    #[test]
    fn a_label_links_when_its_address_wrapped_onto_the_next_row() {
        let dir = scratch("wrapped");
        let spec = format!("title = \"Try\"\n[[panel]]\ntitle = \"Click these\"\nkind = \"text\"\nsize = \"full\"\ntext = '''\n{TRY}'''\n");
        let mut dash = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        dash.dir = dir.to_path_buf();
        let d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        for w in [80, 60, 50] {
            let (rows, _) = draw_at(&d, w, 30);
            let screen = rows.join("\n");
            for (label, target) in [
                ("REDDIT-CLAUDECODE-FINAL.md", "../../launch/REDDIT-CLAUDECODE-FINAL.md"),
                ("LAUNCH-CALENDAR.md", "../../../jobs/2026-12-06-faceplate-distribution/LAUNCH-CALENDAR.md"),
            ] {
                let (x, y) = at(&rows, label);
                // Only where the address is drawn whole does its label link.
                let whole = rows.iter().any(|r| r.contains(&format!("‹{target}›")));
                assert_eq!(d.md_at(x, y).as_deref(), whole.then_some(target), "{w} columns, {label}:\n{screen}");
            }
            // The web label, on every row it wraps across.
            let whole = rows.iter().any(|r| r.contains("‹https://github.com/vib-z/faceplate/releases›"));
            for word in ["the faceplate", "releases"] {
                let (x, y) = at(&rows, word);
                let web = d.links.borrow().iter().any(|l| l.target == "https://github.com/vib-z/faceplate/releases" && l.area.contains(ratatui::layout::Position { x, y }));
                assert_eq!(web, whole, "{w} columns, {word} of the web label:\n{screen}");
            }
            if w == 80 {
                assert!(rows.iter().any(|r| r.trim_start_matches('│').trim_start().starts_with("‹../../launch/REDDIT")), "the address wraps at 80:\n{screen}");
            }
        }
    }

    /// A heading that happens to sit over an address at the start of a line
    /// is not a label: the address would have fit after it.
    #[test]
    fn a_row_above_an_address_is_a_label_only_if_the_address_wrapped() {
        let mut b = buf(&["│Docs                                │", "│‹https://x.dev/a›                   │"]);
        for x in 1..5 {
            b[(x, 0)].modifier.insert(Modifier::UNDERLINED);
        }
        let found = find(&b, &strs(&["https://x.dev/a"]));
        assert_eq!(found.iter().map(|l| l.area).collect::<Vec<_>>(), [Rect::new(2, 1, 15, 1)]);
        // Wrapped: the label fills the row, and the address cannot fit after it.
        let mut b = buf(&["│a long label here   │", "│‹https://x.dev/a›   │"]);
        for x in 1..18 {
            b[(x, 0)].modifier.insert(Modifier::UNDERLINED);
        }
        let found = find(&b, &strs(&["https://x.dev/a"]));
        assert_eq!(found.iter().map(|l| l.area).collect::<Vec<_>>(), [Rect::new(2, 1, 15, 1), Rect::new(1, 0, 17, 1)]);
    }

    /// Review 3: an address at the end of the row above a link's label was
    /// taken for the wrapped start of that label.
    #[test]
    fn a_label_never_covers_a_link_found_on_its_row_or_above() {
        let dir = scratch("cover");
        let text = "See the project page on the web, it is at <https://github.com/vib-z/faceplate>\n[REDDIT-FINAL.md](launch/REDDIT-FINAL.md)\n";
        let spec = format!("title = \"C\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\nsize = \"full\"\ntext = '''\n{text}'''\n");
        let mut dash = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        dash.dir = dir.to_path_buf();
        let d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        let (rows, _) = draw_at(&d, 80, 24);
        let screen = rows.join("\n");
        let (x, y) = at(&rows, "https://github.com/vib-z/faceplate");
        assert_eq!(at(&rows, "REDDIT-FINAL.md ‹").1, y + 1, "the label is on the next row:\n{screen}");
        for x in x..x + "https://github.com/vib-z/faceplate".len() as u16 {
            assert_eq!(d.md_at(x, y), None, "column {x}:\n{screen}");
        }
        let (x, y) = at(&rows, "REDDIT-FINAL.md ‹");
        assert_eq!(d.md_at(x, y).as_deref(), Some("launch/REDDIT-FINAL.md"), "its own label still links");
    }

    #[test]
    fn the_reader_on_a_1_mb_file_of_links_draws_quickly() {
        let dir = scratch("big");
        let big: String = (0..20_000).map(|n| format!("line {n} with https://x.dev/{n} and doc{n}.md\n")).collect();
        std::fs::write(dir.join("big.md"), &big[..big.len().min((1 << 20) - 1)]).unwrap();
        let mut d = board(&dir);
        d.open_reader("big.md");
        assert!(d.status.is_none(), "{:?}", d.status);
        draw(&d);
        let t = std::time::Instant::now();
        let (rows, _) = draw(&d);
        let ms = t.elapsed().as_millis();
        assert!(ms < 250, "a frame of the reader on 1 MB took {ms} ms");
        let (x, y) = at(&rows, "https://x.dev/1 ");
        assert!(d.links.borrow().iter().any(|l| l.target == "https://x.dev/1" && l.area.x == x && l.area.y == y));
        let (x, y) = at(&rows, "doc1.md");
        assert_eq!(d.md_at(x, y).as_deref(), Some("doc1.md"));
    }

    /// Review 2: a 1 MB file that is one line was wrapped whole every frame,
    /// 280 ms a frame (debug).
    #[test]
    fn the_reader_on_a_1_mb_file_of_one_line_draws_quickly() {
        let dir = scratch("oneline");
        let big: String = (0..40_000).map(|n| format!("word https://x.dev/{n} and doc{n}.md ")).collect();
        std::fs::write(dir.join("big.md"), &big[..big.len().min((1 << 20) - 1)]).unwrap();
        let mut d = board(&dir);
        d.open_reader("big.md");
        assert!(d.status.is_none(), "{:?}", d.status);
        draw(&d);
        let mut rows = vec![];
        let t = ms(|| rows = draw(&d).0);
        assert!(t < 100, "a frame of the reader on one 1 MB line took {t} ms");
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

    #[test]
    fn print_and_json_carry_no_osc8() {
        let dir = scratch("print");
        let d = board(&dir);
        let out = crate::dash::print(&d, 150);
        assert!(out.contains("‹https://x.dev/run›") && !out.contains("\x1b]8"), "{out}");
        let json = serde_json::to_string(&crate::dash::json_view(&d)).unwrap();
        assert!(json.contains("https://x.dev/run") && !json.contains("\\u001b]8"), "{json}");
    }
}
