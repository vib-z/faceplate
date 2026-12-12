//! Markdown for `text` panels, line by line: one screen line per source
//! line, so heights and scrolling match the text, except a table.
//! Headings, bullets (nested by indent), numbered items, task items,
//! fenced code, quotes, rules, and inline bold, italic, code and links.
//! A table (GFM) is parsed by pulldown-cmark and drawn as a grid that fits
//! the width, or as `Header: value` lines when it is too narrow for one.
//! Links from data keep their addresses in sight. A spec can draw just
//! its own web labels and note their positions when it paints them.
//! Every web address and `.md` path drawn is noted for the frame (`take`):
//! the frame finds them on screen, to make them clickable.

use ratatui::{
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use crate::dash::command;
use crate::theme::Palette;

use super::links::PositionedLabel;
use a2ui_tui::wrap::web::{Address, Layout, LogicalAddress, SpanKind, bare_word};

pub(super) const MAX_HIDDEN_ADDRESS: usize = 120;

thread_local! {
    static NOTED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) };
    static WEB: std::cell::RefCell<Vec<(usize, Address)>> = const { std::cell::RefCell::new(vec![]) };
    static LABELS: std::cell::RefCell<Vec<PositionedLabel>> = const { std::cell::RefCell::new(vec![]) };
}

/// The addresses and `.md` paths drawn since the last call.
pub fn take() -> Vec<String> {
    NOTED.with(|n| std::mem::take(&mut *n.borrow_mut()))
}

/// Label-only links painted in this frame, with their drawn box and screen rect.
pub(super) fn take_labels() -> Vec<PositionedLabel> {
    LABELS.with(|labels| std::mem::take(&mut *labels.borrow_mut()))
}

/// Addresses placed in this frame, including any visible pieces of a clipped address.
pub(super) fn take_web() -> Vec<(usize, Address)> {
    WEB.with(|web| std::mem::take(&mut *web.borrow_mut()))
}

/// The positioned records already in the frame before a scratch draw.
pub(super) struct LinkMark {
    web: usize,
    labels: usize,
}

pub(super) fn link_mark() -> LinkMark {
    LinkMark {
        web: WEB.with(|web| web.borrow().len()),
        labels: LABELS.with(|labels| labels.borrow().len()),
    }
}

/// Keep records for the copied cells and give them those cells' new coordinates.
pub(super) fn copy_links(mark: LinkMark, source: Rect, to: Position) {
    let move_rect = |r: &mut Rect| {
        r.x = to.x + (r.x - source.x);
        r.y = to.y + (r.y - source.y);
    };
    WEB.with(|web| {
        let mut web = web.borrow_mut();
        let mut copied = web.split_off(mark.web);
        copied.retain_mut(|(_, address)| address.place(source, to));
        web.extend(copied);
    });
    LABELS.with(|labels| {
        let mut labels = labels.borrow_mut();
        let mut copied = labels.split_off(mark.labels);
        copied.retain_mut(|label| {
            let visible = source.intersection(label.link.area);
            if visible.is_empty() {
                return false;
            }
            label.complete &= visible == label.link.area;
            label.link.area = visible;
            move_rect(&mut label.link.area);
            true
        });
        labels.extend(copied);
    });
}

pub(super) fn note_web(owner: Option<usize>, address: Address) {
    if let Some(owner) = owner {
        WEB.with(|web| web.borrow_mut().push((owner, address)));
    }
}

// The parser uses these until the address layout assigns real scratch
// tags. Indexed colours are distinct from the RGB tags used by both layouts.
const EXPLICIT_WEB: Color = Color::Indexed(255);
const PLAIN_LABEL: Color = Color::Indexed(254);
const UNLINKED: Color = Color::Indexed(253);

fn tag_web(layout: &mut Layout, lines: &mut [Line<'_>]) {
    layout.tag(lines, |span| match span.style.underline_color {
        Some(EXPLICIT_WEB) => {
            span.style.underline_color = None;
            SpanKind::Address
        }
        Some(PLAIN_LABEL) => {
            span.style.underline_color = None;
            SpanKind::Ignore
        }
        Some(UNLINKED) => {
            span.style.underline_color = None;
            SpanKind::Unlinked
        }
        Some(Color::Rgb(..)) => SpanKind::Ignore,
        _ => SpanKind::Plain,
    });
}

pub(super) fn wrap(
    lines: Vec<Line<'static>>,
    width: u16,
    layout: &Layout,
) -> (a2ui_tui::wrap::Wrapped, Vec<LogicalAddress>) {
    let mut wrapped = a2ui_tui::wrap::wrap(lines, width, false);
    let addresses = layout.finish_logical(&mut wrapped.rows);
    (wrapped, addresses)
}

/// The wrapper preserves styles when it splits or joins spans. Use that
/// channel to carry each label's index through wrapping. These underline
/// colour values are scratch tags and are removed before painting.
fn label_tag(index: usize) -> Color {
    let [_, r, g, b] = (index as u32).to_be_bytes();
    Color::Rgb(r, g, b)
}

pub(super) fn note_labels(
    row: &mut Line<'_>,
    owner: Option<usize>,
    row_area: Rect,
    targets: &[String],
) {
    let mut x = 0;
    for span in &mut row.spans {
        let width = span.width();
        if let Some(Color::Rgb(r, g, b)) = span.style.underline_color {
            span.style.underline_color = None;
            let index = u32::from_be_bytes([0, r, g, b]) as usize;
            if width > 0
                && x + width <= usize::from(row_area.width)
                && let Some(owner) = owner
            {
                let link = super::links::Link {
                    target: targets[index].as_str().into(),
                    area: Rect::new(
                        row_area.x.saturating_add(x as u16),
                        row_area.y,
                        width as u16,
                        1,
                    ),
                    label_only: true,
                    wrap_start: None,
                };
                LABELS.with(|labels| {
                    labels.borrow_mut().push(PositionedLabel {
                        owner,
                        link,
                        complete: true,
                    });
                });
            }
        }
        x += width;
    }
}

/// Notes `t` when it is a web address or a `.md` path.
pub fn note(t: &str) {
    if super::links::is_web(t) || super::links::is_md(t) {
        NOTED.with(|n| n.borrow_mut().push(t.to_string()));
    }
}

/// A bare word that is an address or a path, without the marks before it
/// or the punctuation after it, and without a table row's pipes.
fn note_word(chars: &[char]) {
    let end = chars.iter().position(|c| c.is_whitespace()).unwrap_or(chars.len());
    let word: String = chars[..end].iter().collect();
    note(bare_word(&word));
}

/// Notes bare links in the cells a server-drawn panel actually shows.
pub(super) fn note_buffer(buf: &ratatui::buffer::Buffer, area: Rect, addresses: &[Address]) {
    let mut recorded = vec![vec![false; usize::from(area.width)]; usize::from(area.height)];
    for part in addresses.iter().flat_map(|address| &address.parts) {
        let part = part.intersection(area);
        if !part.is_empty() {
            recorded[usize::from(part.y - area.y)]
                [usize::from(part.x - area.x)..usize::from(part.right() - area.x)]
                .fill(true);
        }
    }
    for y in area.top()..area.bottom() {
        let row = &recorded[usize::from(y - area.y)];
        let mut word = String::new();
        let mut in_record = false;
        for x in area.left()..=area.right() {
            let symbol = if x == area.right() {
                " "
            } else {
                buf[(x, y)].symbol()
            };
            if symbol.trim().is_empty() {
                let target = bare_word(&word);
                if !in_record || super::links::is_md(target) {
                    note(target);
                }
                word.clear();
                in_record = false;
            } else {
                in_record |= row[usize::from(x - area.x)];
                word.push_str(symbol);
            }
        }
    }
}

/// Draws `text` as lines and tags web destinations for the layout.
pub(super) fn render_for_layout(
    text: &str,
    pal: &Palette,
    width: u16,
    layout: &mut Layout,
) -> Vec<Line<'static>> {
    lines(text, pal, width, &mut vec![], Labels::Inline, layout)
}

#[cfg(test)]
fn render(text: &str, pal: &Palette, width: u16) -> Vec<Line<'static>> {
    let mut layout = Layout::default();
    let mut rows = render_for_layout(text, pal, width, &mut layout);
    layout.finish_logical(&mut rows);
    rows
}

pub(super) enum Labels<'a> {
    Inline,
    Plain,
    Linked(&'a mut Vec<String>),
}

/// Renders the spec's own prose with its eligible web addresses hidden.
pub(super) fn render_labels(
    text: &str,
    pal: &Palette,
    width: u16,
    labels: Labels<'_>,
    layout: &mut Layout,
) -> Vec<Line<'static>> {
    let mut rows = lines(text, pal, width, &mut vec![], labels, layout);
    // The label-only decision sees the original text. Paint the same
    // control-character sanitisation as the rest of the text panels.
    for span in rows.iter_mut().flat_map(|row| &mut row.spans) {
        span.content = crate::translate::strip(&span.content).into();
    }
    rows
}

/// `render_for_layout` for a caller that keeps the lines and draws only some.
/// Keep each source line's rows and notes together, for scrolling and resize.
pub(super) fn render_by_line(
    text: &str,
    pal: &Palette,
    width: u16,
    layout: &mut Layout,
) -> Vec<(Vec<Line<'static>>, Vec<String>)> {
    let from = noted();
    let mut starts = vec![];
    let out = lines(text, pal, width, &mut starts, Labels::Inline, layout);
    let made = NOTED.with(|n| n.borrow_mut().split_off(from));
    let mut each: Vec<(Vec<Line<'static>>, Vec<String>)> = text.lines().map(|_| (vec![], vec![])).collect();
    let ends = starts.iter().skip(1).map(|s| s.1).chain([from + made.len()]);
    for ((line, (src, start)), end) in out.into_iter().zip(starts.iter().copied()).zip(ends) {
        each[src].0.push(line);
        each[src].1.extend_from_slice(&made[start - from..end - from]);
    }
    each
}

/// Collect the fallback notes from one layout without adding them to the frame.
pub(super) fn capture_notes<T>(draw: impl FnOnce() -> T) -> (T, Vec<String>) {
    let from = noted();
    let result = draw();
    (
        result,
        NOTED.with(|notes| notes.borrow_mut().split_off(from)),
    )
}

/// How many notes are in the frame's list.
fn noted() -> usize {
    NOTED.with(|n| n.borrow().len())
}

/// Notes again what `render_by_line` noted for lines drawn this frame.
pub fn note_again(notes: &[String]) {
    NOTED.with(|n| n.borrow_mut().extend_from_slice(notes));
}

/// One line a source line, but for a table; `starts` gets each line's
/// source line and where its notes begin.
fn lines(
    text: &str,
    pal: &Palette,
    width: u16,
    starts: &mut Vec<(usize, usize)>,
    mut labels: Labels<'_>,
    layout: &mut Layout,
) -> Vec<Line<'static>> {
    let mut prose = |text: &str, style| inline_links(text, style, pal, &mut labels);
    let st = |c| Style::default().fg(c);
    let mut fence: Option<String> = None;
    let mut out = vec![];
    let src: Vec<&str> = text.lines().collect();
    let mut skip = 0;
    for (i, &raw) in src.iter().enumerate() {
        if i < skip {
            continue;
        }
        if fence.is_none()
            && let Some(n) = table(&src, i, pal, width, &mut out, starts, layout)
        {
            skip = i + n;
            continue;
        }
        starts.push((i, noted()));
        let t = raw.trim_start();
        let indent = raw.len() - t.len();
        if let Some(marker) = &fence {
            if t.starts_with(marker.as_str()) {
                fence = None;
                out.push(Line::from(Span::styled("└─", st(pal.line))));
            } else {
                out.push(Line::from(vec![
                    Span::styled("│ ", st(pal.line)),
                    Span::styled(raw.to_string(), st(pal.text)),
                ]));
            }
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            let marker = &t[..3];
            fence = Some(marker.to_string());
            let lang = t[3..].trim();
            let mut l = vec![Span::styled("┌─", st(pal.line))];
            if !lang.is_empty() {
                l.push(Span::styled(format!(" {lang}"), st(pal.muted)));
            }
            out.push(Line::from(l));
            continue;
        }
        let hashes = t.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            let (color, extra) = match hashes {
                1 => (pal.accent, Modifier::UNDERLINED),
                2 => (pal.accent, Modifier::empty()),
                _ => (pal.text, Modifier::empty()),
            };
            let head = Style::default()
                .fg(color)
                .add_modifier(Modifier::BOLD | extra);
            out.push(Line::from(prose(t[hashes..].trim(), head)));
            continue;
        }
        let rule = ['-', '*', '_'].iter().any(|&m| {
            t.chars().filter(|&c| c == m).count() >= 3 && t.chars().all(|c| c == m || c == ' ')
        });
        if rule {
            out.push(Line::from(Span::styled(
                "─".repeat(width as usize),
                st(pal.line),
            )));
            continue;
        }
        let pad = " ".repeat(indent);
        let body = st(pal.text);
        if let Some(q) = t.strip_prefix('>') {
            let mut l = vec![Span::raw(pad), Span::styled("▎ ", st(pal.muted))];
            l.extend(prose(
                q.trim_start(),
                body.fg(pal.muted).add_modifier(Modifier::ITALIC),
            ));
            out.push(Line::from(l));
            continue;
        }
        if let Some(item) = ["- ", "* ", "+ "].iter().find_map(|m| t.strip_prefix(m)) {
            let (mark, rest, color) = match task(item) {
                Some((true, rest)) => ("✓ ", rest, pal.good),
                Some((false, rest)) => ("○ ", rest, pal.muted),
                None => (if indent >= 2 { "◦ " } else { "• " }, item, pal.accent),
            };
            let mut l = vec![Span::raw(pad), Span::styled(mark, st(color))];
            l.extend(prose(rest, body));
            out.push(Line::from(l));
            continue;
        }
        let digits = t.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 && (t[digits..].starts_with(". ") || t[digits..].starts_with(") ")) {
            let mut l = vec![
                Span::raw(pad),
                Span::styled(format!("{}. ", &t[..digits]), st(pal.accent)),
            ];
            l.extend(prose(&t[digits + 2..], body));
            out.push(Line::from(l));
            continue;
        }
        let mut l = vec![Span::raw(pad)];
        l.extend(prose(t, body));
        out.push(Line::from(l));
    }
    tag_web(layout, &mut out);
    out
}

/// A delimiter row as far as its characters go, `|:--|--:|`; pulldown-cmark
/// has the last word on whether it makes a table.
fn delimiter_row(t: &str) -> bool {
    let t = t.trim();
    t.contains('-') && t.chars().all(|c| "|:- \t".contains(c))
}

/// A table's alignments and the source text of each cell, header row
/// first, as pulldown-cmark reads `block`; none if it reads no table there,
/// or one that is not the whole block. A ragged row is padded with empty
/// cells, and `\|` in a cell is a pipe, in a code span too.
fn parse_table(block: &str) -> Option<(Vec<pulldown_cmark::Alignment>, Vec<Vec<String>>)> {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    let mut aligns = None;
    let mut rows: Vec<Vec<String>> = vec![];
    for (ev, range) in Parser::new_ext(block, Options::ENABLE_TABLES).into_offset_iter() {
        match ev {
            Event::Start(Tag::Table(a)) if aligns.is_none() && block[..range.start].trim().is_empty() => aligns = Some(a),
            Event::Start(Tag::TableHead | Tag::TableRow) => rows.push(vec![]),
            Event::Start(Tag::TableCell) => rows.last_mut()?.push(block[range].trim().replace("\\|", "|")),
            _ => {}
        }
    }
    let aligns = aligns?;
    for r in &mut rows {
        r.resize(aligns.len(), String::new());
    }
    Some((aligns, rows))
}

/// The table that starts at `src[i]`, if one does: a header row, a
/// delimiter row, and body rows up to a blank line or a line with no pipe.
/// It is drawn into `out`, and the source lines it took are returned.
fn table(
    src: &[&str],
    i: usize,
    pal: &Palette,
    width: u16,
    out: &mut Vec<Line<'static>>,
    starts: &mut Vec<(usize, usize)>,
    layout: &mut Layout,
) -> Option<usize> {
    if !src[i].contains('|') || !delimiter_row(src.get(i + 1)?) {
        return None;
    }
    let end = (i + 2..src.len())
        .find(|&k| src[k].trim().is_empty() || !src[k].contains('|'))
        .unwrap_or(src.len());
    let (aligns, rows) = parse_table(&src[i..end].join("\n"))?;
    if rows.len() != end - i - 1 {
        return None;
    }
    // The source line of each row: the delimiter row is no row.
    let line_of = |r: usize| if r == 0 { i } else { i + 1 + r };
    let n = aligns.len();
    let width = width as usize;
    let line = Style::default().fg(pal.line);
    let head = Style::default().fg(pal.text).add_modifier(Modifier::BOLD);
    let body = Style::default().fg(pal.text);
    let span_width = |s: &[Span]| s.iter().map(Span::width).sum::<usize>();
    // A grid needs about 3 cells a column, a space each side and borders,
    // and room for each header's longest word.
    let mut grid = None;
    // A header word wider than all the columns' room never fits: no cell
    // need be drawn to know it.
    let room = width.saturating_sub(3 * n + 1);
    let from = noted();
    let fits = rows[0].iter().all(|h| {
        let h: String = inline(h, head, pal).iter().map(|s| s.content.as_ref()).collect();
        h.split_whitespace().all(|word| Span::raw(word).width() <= room)
    });
    NOTED.with(|n| n.borrow_mut().truncate(from));
    if width >= 6 * n + 1 && fits {
        // Each cell drawn once, where its row's notes start, then the widths.
        let from = noted();
        let mut at = vec![];
        let cells: Vec<Vec<Vec<Span<'static>>>> = rows
            .iter()
            .enumerate()
            .map(|(r, row)| {
                at.push(noted());
                row.iter().map(|c| inline(c, if r == 0 { head } else { body }, pal)).collect()
            })
            .collect();
        let mut cols: Vec<usize> = (0..n).map(|c| cells.iter().map(|row| span_width(&row[c])).max().unwrap_or(0).max(1)).collect();
        // Too wide: the widest column gives a cell at a time.
        while cols.iter().sum::<usize>() > room {
            let (k, _) = cols.iter().enumerate().rev().max_by_key(|&(_, w)| *w).unwrap();
            cols[k] -= 1;
        }
        let words_fit = cells[0].iter().zip(&cols).all(|(h, &w)| {
            let h: String = h.iter().map(|s| s.content.as_ref()).collect();
            h.split_whitespace().all(|word| Span::raw(word).width() <= w)
        });
        if words_fit {
            grid = Some((cells, at, cols));
        } else {
            NOTED.with(|n| n.borrow_mut().truncate(from));
        }
    }
    let Some((cells, at, cols)) = grid else {
        // Too narrow: each body row as `Header: value` lines, a blank line
        // between rows; the header is drawn, and noted, again for each.
        // An empty cell draws no line, so a ragged table cannot draw many
        // more lines than it has characters.
        // With no body rows, the header's cells are a line each.
        if rows.len() == 1 {
            let at = noted();
            for h in rows[0].iter().filter(|h| !h.is_empty()) {
                out.push(Line::from(inline(h, head, pal)));
                starts.push((i, at));
            }
        }
        // Each header is drawn once, cut to 40 cells, and its notes kept to
        // note again for each row: a long header cannot cost a row more.
        let heads: Vec<(Vec<Span<'static>>, Vec<String>)> = rows[0]
            .iter()
            .map(|h| {
                let from = noted();
                let mut cut = wrap_cell(&inline(h, head, pal), 39);
                let mut l = cut.remove(0);
                if !cut.is_empty() {
                    for span in &mut l {
                        span.style = span.style.underline_color(PLAIN_LABEL);
                    }
                    l.push(Span::styled("…", head));
                }
                if !l.is_empty() {
                    l.push(Span::styled(": ", line));
                }
                (l, NOTED.with(|n| n.borrow_mut().split_off(from)))
            })
            .collect();
        let drawn = out.len();
        for (r, row) in rows.iter().enumerate().skip(1) {
            // ponytail: past 10,000 lines the rest of the rows draw as they
            // are, a line each, so a hostile file costs about its size.
            // Here, not in `lines`: rows of `|-|-` would start a table again.
            if out.len() - drawn > 10_000 {
                for (k, raw) in src.iter().enumerate().take(end).skip(line_of(r)) {
                    starts.push((k, noted()));
                    out.push(Line::from(inline(raw.trim(), body, pal)));
                }
                return Some(end - i);
            }
            let at = noted();
            for ((h, notes), v) in heads.iter().zip(row).filter(|(_, v)| !v.is_empty()) {
                note_again(notes);
                let mut l = h.clone();
                l.extend(inline(v, body, pal));
                out.push(Line::from(l));
                starts.push((line_of(r), at));
            }
            if r + 1 < rows.len() {
                out.push(Line::default());
                starts.push((line_of(r), at));
            }
        }
        return Some(end - i);
    };
    let wrapped: Vec<Vec<Vec<Vec<Span<'static>>>>> = cells
        .into_iter()
        .map(|row| {
            row.into_iter()
                .zip(&cols)
                .map(|(cell, &w)| {
                    let mut line = Line::from(cell);
                    tag_web(layout, std::slice::from_mut(&mut line));
                    wrap_cell(&line.spans, w)
                })
                .collect()
        })
        .collect();
    let tall = wrapped.iter().skip(1).any(|row| row.iter().any(|c| c.len() > 1));
    let rule = |l: &str, m: &str, r: &str| {
        let mid: Vec<String> = cols.iter().map(|&w| "─".repeat(w + 2)).collect();
        Line::from(Span::styled(format!("{l}{}{r}", mid.join(m)), line))
    };
    // A line's notes are its row's: every line of a row, and the rule
    // under it, starts where the row's notes start.
    let mut push = |l: Line<'static>, src: usize, at: usize| {
        out.push(l);
        starts.push((src, at));
    };
    push(rule("┌", "┬", "┐"), i, at[0]);
    for (r, row) in wrapped.iter().enumerate() {
        if r == 1 {
            // The rule under the header is the delimiter row's.
            push(rule("├", "┼", "┤"), i + 1, at[1]);
        } else if r > 1 && tall {
            push(rule("├", "┼", "┤"), line_of(r - 1), at[r - 1]);
        }
        for y in 0..row.iter().map(Vec::len).max().unwrap_or(1) {
            let mut l = vec![Span::styled("│", line)];
            for ((cell, &w), a) in row.iter().zip(&cols).zip(&aligns) {
                let text = cell.get(y).cloned().unwrap_or_default();
                // ponytail: a letter wider than its column passes it, by a
                // cell; it cannot panic.
                let gap = w.saturating_sub(span_width(&text));
                let left = match a {
                    pulldown_cmark::Alignment::Right => gap,
                    pulldown_cmark::Alignment::Center => gap / 2,
                    _ => 0,
                };
                l.push(Span::raw(" ".repeat(left + 1)));
                l.extend(text);
                l.push(Span::raw(" ".repeat(gap - left + 1)));
                l.push(Span::styled("│", line));
            }
            push(Line::from(l), line_of(r), at[r]);
        }
    }
    push(rule("└", "┴", "┘"), line_of(rows.len() - 1), at[rows.len() - 1]);
    Some(end - i)
}

/// `spans` wrapped at words into lines `w` cells wide; a word longer than
/// a line is broken where it reaches the end. A line is measured whole, as
/// ratatui measures it: `⚠️` is two cells, though its characters sum to one.
fn wrap_cell(spans: &[Span<'static>], w: usize) -> Vec<Vec<Span<'static>>> {
    use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
    // What a terminal draws as one: a character with the zero-width ones
    // after it, and the character after a joiner while the whole is at
    // most 2 cells, as an emoji sequence is: measured with the U+FE0F that
    // may follow it, so `👨‍⚕️` is one.
    let mut units: Vec<(String, Style)> = vec![];
    let mut join = false;
    for s in spans {
        for c in s.content.chars() {
            match units.last_mut() {
                Some(u) if c.width() == Some(0) || (join && format!("{}{c}\u{FE0F}", u.0).width() <= 2) => u.0.push(c),
                _ => units.push((c.to_string(), s.style)),
            }
            join = c == '\u{200D}';
        }
    }
    let width = |l: &[(String, Style)], more: &[(String, Style)]| {
        l.iter().chain(more).map(|u| u.0.as_str()).collect::<String>().width()
    };
    let mut lines: Vec<Vec<(String, Style)>> = vec![vec![]];
    let mut k = 0;
    while k < units.len() {
        let space = units[k].0 == " ";
        let e = (k..units.len()).find(|&e| (units[e].0 == " ") != space).unwrap_or(units.len());
        let word = &units[k..e];
        k = e;
        let cur = lines.last().unwrap();
        if !cur.is_empty() && width(cur, word) > w {
            lines.push(vec![]);
            if space {
                continue;
            }
        }
        let mut start = lines.last().unwrap().len();
        for u in word {
            let cur = lines.last_mut().unwrap();
            let u1 = std::slice::from_ref(u);
            if !cur.is_empty() && width(cur, u1) > w {
                // A long address breaks after its last `/`, `?`, `&`, `=`
                // or `#` on the line, if the rest fits on the next.
                let cut = (start + 1..=cur.len())
                    .rev()
                    .find(|&j| ["/", "?", "&", "=", "#"].contains(&cur[j - 1].0.as_str()))
                    .filter(|&j| width(&cur[j..], u1) <= w)
                    .unwrap_or(cur.len());
                let rest = cur.split_off(cut);
                lines.push(rest);
                start = 0;
            }
            lines.last_mut().unwrap().push(u.clone());
        }
    }
    lines
        .into_iter()
        .map(|mut l| {
            while l.last().is_some_and(|u| u.0 == " ") {
                l.pop();
            }
            let mut out: Vec<Span<'static>> = vec![];
            for (u, st) in l {
                match out.last_mut() {
                    Some(s) if s.style == st => s.content.to_mut().push_str(&u),
                    _ => out.push(Span::styled(u, st)),
                }
            }
            out
        })
        .collect()
}

/// `[ ] rest` or `[x] rest`: a task and whether it is done.
fn task(item: &str) -> Option<(bool, &str)> {
    let rest = item
        .strip_prefix("[ ] ")
        .map(|r| (false, r))
        .or_else(|| item.strip_prefix("[x] ").map(|r| (true, r)))
        .or_else(|| item.strip_prefix("[X] ").map(|r| (true, r)))?;
    Some(rest)
}

/// One line of text without its markup, for a one-line summary.
pub fn plain(line: &str) -> String {
    let t = line.trim_start();
    // A table row is its cells, `Day · What · Owner`; its delimiter row
    // is nothing, if a cell has two dashes or a colon: `| - |` is a row.
    // The row is read under a header as wide as it could be.
    if t.starts_with('|') {
        if delimiter_row(t) && (t.contains("--") || t.contains(':')) {
            return String::new();
        }
        let n = t.matches('|').count();
        if let Some((_, rows)) = parse_table(&format!("|{}\n|{}\n{t}", "x|".repeat(n), "-|".repeat(n)))
            && let Some(row) = rows.get(1)
        {
            let k = row.iter().rposition(|c| !c.is_empty()).map_or(0, |k| k + 1);
            return row[..k].iter().map(|c| bare(c)).collect::<Vec<_>>().join(" · ");
        }
    }
    let t = t.trim_start_matches('#').trim_start();
    let t = ["- ", "* ", "+ ", "> "]
        .iter()
        .find_map(|m| t.strip_prefix(m))
        .unwrap_or(t);
    bare(t)
}

/// `t`'s inline markup dropped.
fn bare(t: &str) -> String {
    let pal = Palette::preset(crate::theme::Preset::Terminal);
    inline(t, Style::default(), &pal)
        .iter()
        .map(|s| s.content.as_ref())
        .collect()
}

/// Bold, italic, code, links and escapes within a line.
fn inline(s: &str, base: Style, pal: &Palette) -> Vec<Span<'static>> {
    inline_links(s, base, pal, &mut Labels::Inline)
}

fn inline_links(
    s: &str,
    base: Style,
    pal: &Palette,
    labels: &mut Labels<'_>,
) -> Vec<Span<'static>> {
    let chars: Vec<char> = s.chars().collect();
    let closes = |from: usize, pat: &[char]| -> Option<usize> {
        (from..chars.len().saturating_sub(pat.len() - 1)).find(|&k| chars[k..k + pat.len()] == *pat)
    };
    let mut out: Vec<Span<'static>> = vec![];
    let mut buf = String::new();
    let (mut bold, mut em) = (false, false);
    let style = |bold: bool, em: bool| {
        let mut st = base;
        if bold {
            st = st.add_modifier(Modifier::BOLD);
        }
        if em {
            st = st.add_modifier(Modifier::ITALIC);
        }
        st
    };
    let flush = |buf: &mut String, out: &mut Vec<Span<'static>>, st: Style| {
        if !buf.is_empty() {
            out.push(Span::styled(std::mem::take(buf), st));
        }
    };
    // Whether all since the line's start or the last space are opening
    // marks: a word starts at the first letter after them, and is noted
    // there once, never again at each mark of a long run.
    let mark = |c: char| "([*_\"'`".contains(c);
    let mut lead = vec![true];
    for &c in &chars {
        lead.push(c.is_whitespace() || (lead[lead.len() - 1] && mark(c)));
    }
    let mut k = 0;
    while k < chars.len() {
        let c = chars[k];
        let prev_word = k > 0 && chars[k - 1].is_alphanumeric();
        let next = chars.get(k + 1).copied();
        match c {
            '\\' if next.is_some_and(|n| n.is_ascii_punctuation()) => {
                buf.push(chars[k + 1]);
                k += 2;
                continue;
            }
            '`' => {
                if let Some(end) = closes(k + 1, &['`']) {
                    flush(&mut buf, &mut out, style(bold, em));
                    let code: String = chars[k + 1..end].iter().collect();
                    note(&code);
                    let st = base.fg(pal.accent);
                    let st = if super::links::is_web(&code) {
                        st.underline_color(EXPLICIT_WEB)
                    } else {
                        st
                    };
                    out.push(Span::styled(code, st));
                    k = end + 1;
                    continue;
                }
            }
            '*' if next == Some('*') && (bold || closes(k + 2, &['*', '*']).is_some()) => {
                flush(&mut buf, &mut out, style(bold, em));
                bold = !bold;
                k += 2;
                continue;
            }
            '*' | '_'
                if (em
                    || (!(c == '_' && prev_word)
                        && next.is_some_and(|n| !n.is_whitespace())
                        && closes(k + 2, &[c]).is_some()))
                    && !(em && c == '_' && next.is_some_and(char::is_alphanumeric)) =>
            {
                flush(&mut buf, &mut out, style(bold, em));
                em = !em;
                k += 1;
                continue;
            }
            '[' => {
                if let Some(m) = closes(k + 1, &[']', '(']) {
                    flush(&mut buf, &mut out, style(bold, em));
                    let Some((mut url, len)) = link_destination(&chars[m + 2..]) else {
                        let source: String = chars[k..].iter().collect();
                        out.push(Span::styled(
                            source,
                            style(bold, em).underline_color(UNLINKED),
                        ));
                        break;
                    };
                    let end = m + 2 + len;
                    let label: String = chars[k + 1..m].iter().collect();
                    let web_address = url.split_once("://").is_some_and(|(scheme, _)| {
                        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
                    });
                    let mut agrees = false;
                    if web_address {
                        let raw: String = chars[m + 2..end - 1].iter().collect();
                        let source: String = chars[k..end].iter().collect();
                        agrees = commonmark_link_matches(&source, &raw);
                        let destination = raw.trim_ascii();
                        let destination = destination
                            .strip_prefix('<')
                            .and_then(|s| s.strip_suffix('>'))
                            .unwrap_or(destination);
                        url = destination.to_owned();
                    }
                    let web = super::links::is_web(&url);
                    let unlinked_web = web_address && !(web && agrees);
                    // An address with no label is drawn as itself, as `<…>`
                    // is, so no row above can pass for its label. The label
                    // is read as drawn, without its zero-width characters.
                    let drawn: String = label.chars().filter(|c| Span::raw(c.to_string()).width() > 0).collect();
                    if drawn.is_empty() && (web || super::links::is_md(&url)) {
                        let st = if unlinked_web {
                            base.fg(pal.muted).underline_color(UNLINKED)
                        } else {
                            note(&url);
                            let st = base.fg(pal.accent).add_modifier(Modifier::UNDERLINED);
                            if web {
                                st.underline_color(EXPLICIT_WEB)
                            } else {
                                st
                            }
                        };
                        out.push(Span::styled(url, st));
                        k = end;
                        continue;
                    }
                    // A label whose address is no web address or `.md` path,
                    // with an address anywhere in it, or with a path in any
                    // word, never links somewhere else: it is drawn as plain
                    // text. A `.md` word may name its own file from another
                    // folder. The label is searched as drawn.
                    let lower = drawn.to_lowercase();
                    let label_matches = url == label
                        || (!lower.contains("http://")
                            && !lower.contains("https://")
                            && drawn
                                .split_whitespace()
                                .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
                                .filter(|w| super::links::is_md(w))
                                .all(|w| names_file(&url, w, web)));
                    let other = !(web || super::links::is_md(&url)) || !label_matches;
                    let invisible =
                        !matches!(labels, Labels::Inline) && command::visible(&label) != label;
                    let link = if other || invisible || unlinked_web {
                        style(bold, em).remove_modifier(Modifier::UNDERLINED)
                    } else {
                        style(bold, em)
                            .fg(pal.accent)
                            .add_modifier(Modifier::UNDERLINED)
                    };
                    if !other
                        && !invisible
                        && !drawn.trim().is_empty()
                        && can_hide_address(&url)
                        && agrees
                        && !matches!(labels, Labels::Inline)
                    {
                        let style = match labels {
                            Labels::Linked(targets) => {
                                let tag = label_tag(targets.len());
                                targets.push(url);
                                link.underline_color(tag)
                            }
                            _ => style(bold, em).remove_modifier(Modifier::UNDERLINED),
                        };
                        out.push(Span::styled(label, style));
                        k = end;
                        continue;
                    }
                    if !unlinked_web {
                        note(&url);
                    }
                    let label_style = if unlinked_web {
                        link.underline_color(UNLINKED)
                    } else if web && url == label {
                        link.underline_color(EXPLICIT_WEB)
                    } else if other || invisible || !web {
                        link.underline_color(PLAIN_LABEL)
                    } else {
                        link
                    };
                    out.push(Span::styled(label.clone(), label_style));
                    if !url.is_empty() && url != label {
                        let st = base.fg(pal.muted);
                        if web && !unlinked_web {
                            out.push(Span::styled(" ‹", st));
                            out.push(Span::styled(url, st.underline_color(EXPLICIT_WEB)));
                            out.push(Span::styled("›", st));
                        } else {
                            let st = if unlinked_web {
                                st.underline_color(UNLINKED)
                            } else {
                                st
                            };
                            out.push(Span::styled(format!(" ‹{url}›"), st));
                        }
                    }
                    k = end;
                    continue;
                }
            }
            '<' => {
                if let Some(e) = closes(k + 1, &['>']) {
                    let url: String = chars[k + 1..e].iter().collect();
                    if super::links::is_web(&url) {
                        note(&url);
                        flush(&mut buf, &mut out, style(bold, em));
                        out.push(Span::styled(
                            url,
                            base.fg(pal.accent)
                                .add_modifier(Modifier::UNDERLINED)
                                .underline_color(EXPLICIT_WEB),
                        ));
                        k = e + 1;
                        continue;
                    }
                }
            }
            _ if lead[k] && !mark(c) => note_word(&chars[k..]),
            _ => {}
        }
        buf.push(c);
        k += 1;
    }
    flush(&mut buf, &mut out, style(bold, em));
    out
}

/// Read through the outer closing parenthesis, or leave the line unfinished.
fn link_destination(chars: &[char]) -> Option<(String, usize)> {
    let mut rest = chars.iter().copied().enumerate().peekable();
    while rest.next_if(|(_, c)| c.is_ascii_whitespace()).is_some() {}
    let mut angle = rest.next_if(|(_, c)| *c == '<').is_some();
    let mut depth = 0;
    let mut url = String::new();
    while let Some((i, c)) = rest.next() {
        match c {
            '\\' if rest.peek().is_some_and(|(_, next)| {
                matches!(next, '(' | ')' | '\\') || angle && matches!(next, '<' | '>')
            }) =>
            {
                url.push(rest.next().unwrap().1)
            }
            '(' if !angle => {
                depth += 1;
                url.push(c);
            }
            ')' if !angle && depth == 0 => {
                url.truncate(url.trim_ascii_end().len());
                return Some((url, i + 1));
            }
            ')' if !angle => {
                depth -= 1;
                url.push(c);
            }
            '<' if angle => return None,
            '>' if angle => {
                angle = false;
                while rest.next_if(|(_, c)| c.is_ascii_whitespace()).is_some() {}
                if let Some(&(end, ')')) = rest.peek() {
                    return Some((url, end + 1));
                }
                url.push(c);
            }
            _ => url.push(c),
        }
    }
    None
}

fn commonmark_link_matches(source: &str, raw: &str) -> bool {
    use pulldown_cmark::{Event, LinkType, Parser, Tag};

    let mut links =
        Parser::new(source)
            .into_offset_iter()
            .filter_map(|(event, span)| match event {
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    ..
                }) => Some((link_type, dest_url, span)),
                _ => None,
            });
    matches!(links.next(), Some((LinkType::Inline, url, span))
        if span == (0..source.len()) && url.as_ref() == raw)
        && links.next().is_none()
}

fn names_file(url: &str, word: &str, web: bool) -> bool {
    if web {
        url.split_once("://")
            .and_then(|(_, rest)| rest.split(['?', '#']).next())
            .and_then(|authority_and_path| authority_and_path.split_once('/'))
            .and_then(|(_, path)| path.rsplit('/').next())
            .is_some_and(|file| file.eq_ignore_ascii_case(word))
    } else {
        url == word || url.ends_with(&format!("/{word}"))
    }
}

fn can_hide_address(url: &str) -> bool {
    // is_web requires printable ASCII, so every byte occupies one cell.
    url.len() <= MAX_HIDDEN_ADDRESS
        && super::links::is_web(url)
        && url.split_once("://").is_some_and(|(_, rest)| {
            let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
            let (host, port) = authority
                .split_once(':')
                .map_or((authority, None), |(host, port)| (host, Some(port)));
            !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
                && port.is_none_or(|port| {
                    (1..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit())
                })
        })
}

#[cfg(test)]
pub(in crate::dash::ui) mod tests {
    use super::*;

    #[test]
    fn a_bare_path_is_noted_without_the_marks_before_it() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        take();
        render("(LAUNCH-CALENDAR.md day by day, [a.md] \"b.md\" 'c.md' *d.md* _e.md_)", &pal, 80);
        let mut noted = take();
        noted.sort();
        noted.dedup();
        assert_eq!(noted, ["LAUNCH-CALENDAR.md", "a.md", "b.md", "c.md", "d.md", "e.md"]);
    }

    /// Review 13: a table row drawn as it is, past the cap, has no space
    /// after its pipe, and its path was noted with the pipes.
    #[test]
    fn a_path_between_pipes_is_noted_without_them() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        take();
        render("|docs/r771.md| v |\n|https://x.dev/a|", &pal, 80);
        assert_eq!(take(), ["docs/r771.md", "https://x.dev/a"]);
    }

    #[test]
    fn a_bare_address_keeps_a_bracket_it_opened() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        take();
        render("see https://x.dev/Foo_(bar) (and https://x.dev/a), or https://x.dev/b).", &pal, 80);
        assert_eq!(take(), ["https://x.dev/Foo_(bar)", "https://x.dev/a", "https://x.dev/b"]);
    }

    fn text(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    fn styled<'a>(l: &'a Line, word: &str) -> &'a Span<'a> {
        l.spans.iter().find(|s| s.content.contains(word)).unwrap()
    }

    const DOC: &str = "# Release 4.2\n\
        Ship on **Friday**, after *review*.\n\
        \n\
        ## Steps\n\
        - [x] Tag the build\n\
        - [ ] Write the notes\n\
        - Tell support\n\
        \x20 - the EU desk too\n\
        1. Merge `main`\n\
        2. See [the runbook](https://example.com/run)\n\
        > Freeze from noon\n\
        ---\n\
        ```sh\n\
        make **release** # no markup in code\n\
        ```\n\
        snake_case_names stay, 2 * 3 * 4 stays, \\*literal\\*";

    #[test]
    fn markup_becomes_glyphs_and_styles_one_line_each() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        let lines = render(DOC, &pal, 10);
        assert_eq!(lines.len(), DOC.lines().count(), "one line per source line");
        assert_eq!(
            text(&lines),
            [
                "Release 4.2",
                "Ship on Friday, after review.",
                "",
                "Steps",
                "✓ Tag the build",
                "○ Write the notes",
                "• Tell support",
                "  ◦ the EU desk too",
                "1. Merge main",
                "2. See the runbook ‹https://example.com/run›",
                "▎ Freeze from noon",
                "──────────",
                "┌─ sh",
                "│ make **release** # no markup in code",
                "└─",
                "snake_case_names stay, 2 * 3 * 4 stays, *literal*",
            ]
        );
        assert!(
            styled(&lines[0], "Release")
                .style
                .add_modifier
                .contains(Modifier::BOLD)
        );
        assert!(
            styled(&lines[1], "Friday")
                .style
                .add_modifier
                .contains(Modifier::BOLD)
        );
        assert!(
            styled(&lines[1], "review")
                .style
                .add_modifier
                .contains(Modifier::ITALIC)
        );
        assert_eq!(styled(&lines[8], "main").style.fg, Some(pal.accent));
        let link = styled(&lines[9], "the runbook").style;
        assert!(link.add_modifier.contains(Modifier::UNDERLINED));
    }

    const TABLE: &str = "## Plan\n\
        | Day | What | Owner |\n\
        |:----|:----:|------:|\n\
        | Tue 15 | X thread at 9:00 ET, then [Reddit](https://reddit.com/r/ClaudeCode) | me |\n\
        | Wed 16 | Show HN, a much longer cell that has to wrap somewhere in a narrow pane | agent |\n\
        after";

    fn widths(lines: &[Line]) -> Vec<usize> {
        lines.iter().map(Line::width).collect()
    }

    #[test]
    fn a_table_draws_as_a_grid_that_fits_each_width() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        let wide = text(&render(TABLE, &pal, 160));
        assert_eq!(
            wide,
            [
                "Plan",
                "┌────────┬─────────────────────────────────────────────────────────────────────────┬───────┐",
                "│ Day    │                                  What                                   │ Owner │",
                "├────────┼─────────────────────────────────────────────────────────────────────────┼───────┤",
                "│ Tue 15 │   X thread at 9:00 ET, then Reddit ‹https://reddit.com/r/ClaudeCode›    │    me │",
                "│ Wed 16 │ Show HN, a much longer cell that has to wrap somewhere in a narrow pane │ agent │",
                "└────────┴─────────────────────────────────────────────────────────────────────────┴───────┘",
                "after",
            ]
        );
        for w in [60u16, 40, 33] {
            let lines = render(TABLE, &pal, w);
            let grid = &lines[1..lines.len() - 1];
            assert!(widths(grid).iter().all(|&g| g == widths(grid)[0] && g <= w as usize), "{w}: {:?}", text(grid));
            let all = text(&lines).join("\n");
            for word in ["Tue", "Wed", "agent", "pane", "Owner"] {
                assert!(all.contains(word), "{w}: {word} lost:\n{all}");
            }
            // A wrapped row is ruled off from the next.
            assert_eq!(all.matches('├').count(), 2, "{w}:\n{all}");
        }
        // Header bold, borders dim, no colour of its own on any cell.
        let lines = render(TABLE, &pal, 160);
        assert!(styled(&lines[2], "Day").style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(lines[1].spans[0].style.fg, Some(pal.line));
        assert!(lines.iter().flat_map(|l| &l.spans).all(|s| s.style.bg.is_none()));
    }

    #[test]
    fn a_tables_columns_keep_their_alignment() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        let t = "| left | centre | right | none |\n|:--|:-:|--:|---|\n| a | b | c | d |";
        assert_eq!(text(&render(t, &pal, 80))[3], "│ a    │   b    │     c │ d    │");
    }

    #[test]
    fn a_pipe_escaped_or_in_code_stays_in_its_cell() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        // By the spec a pipe in code splits the cell unless escaped.
        let t = "| a | b | c |\n|---|---|---|\n| x \\| y | `p \\| q` | `r | s` |";
        assert_eq!(text(&render(t, &pal, 80))[3], "│ x | y │ p | q │ `r │");
        assert_eq!(plain("| x \\| y | `p \\| q` |"), "x | y · p | q");
    }

    #[test]
    fn a_ragged_row_is_padded_or_cut_to_the_header() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        let t = "| a | b | c |\n|---|---|---|\n| 1 |\n| 1 | 2 | 3 | 4 |";
        assert_eq!(text(&render(t, &pal, 80))[3..5], ["│ 1 │   │   │", "│ 1 │ 2 │ 3 │"]);
    }

    #[test]
    fn a_wide_letter_takes_two_cells_of_its_column() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        let t = "| 名前 | x |\n|---|---|\n| 日本語 | 🚀 |\n| a | b |";
        let lines = render(t, &pal, 80);
        assert!(widths(&lines).iter().all(|&w| w == widths(&lines)[0]), "{:?}", text(&lines));
        assert_eq!(text(&lines)[3], "│ 日本語 │ 🚀 │");
        // Squeezed, a wide letter never splits or passes its column.
        let lines = render("| 名 | x |\n|---|---|\n| 日本語日本語日本語 | y |", &pal, 14);
        assert_eq!(text(&lines)[3..6], ["│ 日本語 │ y │", "│ 日本語 │   │", "│ 日本語 │   │"]);
        assert!(widths(&lines).iter().all(|&w| w == widths(&lines)[0] && w <= 14), "{:?}", text(&lines));
    }

    /// Review 11's table: an emoji with U+FE0F is two cells, as ratatui
    /// draws it, where its characters sum to one.
    pub(in crate::dash::ui) const EMOJI: &str = "| Check | Status | Notes |\n|---|---|---|\n\
        | Build passes on main | ⚠️ flaky | rerun the job twice |\n| Docs | ✔️ | fine |\n";

    #[test]
    fn an_emoji_in_a_squeezed_cell_never_passes_its_column() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        let more = "| a | b | c |\n|:-:|--:|:-:|\n\
            | ⚠️ ✔️ 1️⃣ ❤️ go | 👨‍👩‍👧 🇯🇵 日本 ✅ | ⚠️⚠️⚠️ ✔️✔️ ℹ️ |\n\
            | ok ⚠️ | 1️⃣ two ❤️ | ❤️❤️❤️❤️ 👨‍👩‍👧👨‍👩‍👧 |";
        for t in [EMOJI, more] {
            for w in 16..=200u16 {
                let lines = render(t, &pal, w);
                if text(&lines)[0].starts_with('┌') {
                    assert!(widths(&lines).iter().all(|&g| g == widths(&lines)[0] && g <= w as usize), "{w}: {:?}", text(&lines));
                }
            }
        }
    }

    /// Review 12: letters joined by U+200D were kept as one unit 8 cells
    /// wide, and a squeezed column drew a row past the others.
    #[test]
    fn letters_joined_by_a_zero_width_joiner_keep_to_their_column() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        let t = "| a | b |\n|---|---|\n| a\u{200d}b\u{200d}c\u{200d}d\u{200d}e\u{200d}f\u{200d}g\u{200d}h | 👨‍👩‍👧 x |";
        for w in 13..=40u16 {
            let lines = render(t, &pal, w);
            if text(&lines)[0].starts_with('┌') {
                assert!(widths(&lines).iter().all(|&g| g == widths(&lines)[0] && g <= w as usize), "{w}: {:?}", text(&lines));
            }
        }
    }

    /// Review 13: a sequence that joins a text-style symbol, `👨‍⚕️`, was
    /// measured before its U+FE0F, as 3 cells, and split in two.
    #[test]
    fn an_emoji_joined_to_a_symbol_with_its_selector_is_one_unit() {
        for e in ["👨\u{200d}⚕\u{fe0f}", "👩\u{200d}⚖\u{fe0f}", "🤷\u{200d}♂\u{fe0f}", "🏴\u{200d}☠\u{fe0f}", "👨\u{200d}👩\u{200d}👧"] {
            let rows = wrap_cell(&[Span::raw(e)], 1);
            assert_eq!(rows.len(), 1, "{e:?}: {rows:?}");
        }
        // Letters joined still keep to 2 cells a unit.
        assert_eq!(wrap_cell(&[Span::raw("a\u{200d}b\u{200d}c\u{200d}d")], 2).len(), 2);
    }

    #[test]
    fn a_table_too_narrow_for_a_grid_draws_header_value_lines() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        // 18 has no room for a grid; 22 has, but not for `Owner` whole.
        assert_eq!(render(TABLE, &pal, 22), render(TABLE, &pal, 18));
        let lines = text(&render(TABLE, &pal, 18));
        assert_eq!(
            lines,
            [
                "Plan",
                "Day: Tue 15",
                "What: X thread at 9:00 ET, then Reddit ‹https://reddit.com/r/ClaudeCode›",
                "Owner: me",
                "",
                "Day: Wed 16",
                "What: Show HN, a much longer cell that has to wrap somewhere in a narrow pane",
                "Owner: agent",
                "after",
            ]
        );
    }

    #[test]
    fn a_table_too_narrow_for_a_grid_draws_no_line_for_an_empty_cell() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        // Review 11's 4,000 characters: 500 headers, 499 rows of one cell.
        let t = format!("|{}\n|{}\n{}", "a|".repeat(500), "-|".repeat(500), "|a|\n".repeat(499));
        assert!(t.len() < 4100);
        let lines = render(&t, &pal, 80);
        assert!(lines.len() < 1000, "{} lines", lines.len());
        let t = "| a | b | c |\n|---|---|---|\n| 1 |\n| 1 | | 3 |";
        assert_eq!(text(&render(t, &pal, 12)), ["a: 1", "", "a: 1", "c: 3"]);
    }

    #[test]
    fn a_header_only_table_too_narrow_for_a_grid_draws_its_header() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        let t = "| alpha | beta |\n|---|---|\nafter";
        assert_eq!(text(&render(t, &pal, 8)), ["alpha", "beta", "after"]);
        let each = render_by_line(t, &pal, 8, &mut Layout::default());
        assert_eq!(each.iter().map(|e| e.0.len()).collect::<Vec<_>>(), [2, 0, 1]);
    }

    #[test]
    fn a_long_address_in_a_cell_breaks_after_a_slash() {
        let lines = |t: &str, w| -> Vec<String> {
            wrap_cell(&[Span::raw(t.to_string())], w).iter().map(|l| l.iter().map(|s| s.content.as_ref()).collect()).collect()
        };
        assert_eq!(lines("https://example.com/ClaudeCode", 14), ["https://", "example.com/", "ClaudeCode"]);
        assert_eq!(lines("see https://x.dev/a?q=1&r=2", 12), ["see", "https://", "x.dev/a?q=1&", "r=2"]);
        // With no separator to break after, a word breaks where it ends.
        assert_eq!(lines("abcdefghij", 4), ["abcd", "efgh", "ij"]);
    }

    #[test]
    fn what_is_no_table_draws_as_before() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        // A header with a different count of cells, and a setext heading.
        for t in ["| a | b |\n|---|\n| 1 | 2 |", "a | b\n---", "```\n| a |\n|---|\n```"] {
            let lines = render(t, &pal, 40);
            assert_eq!(lines.len(), t.lines().count(), "{t}");
            assert!(!text(&lines).join("").contains('┐'), "{t}");
        }
    }

    #[test]
    fn a_table_row_sums_up_as_its_cells() {
        assert_eq!(plain("| Day | **What** | Owner |"), "Day · What · Owner");
        assert_eq!(plain("|:----|:----:|------:|"), "");
        assert_eq!(plain("|---|-:|"), "");
        // A row of one dash a cell is more likely a row than a delimiter.
        assert_eq!(plain("| - |"), "-");
    }

    #[test]
    fn each_table_row_keeps_its_lines_and_notes() {
        let pal = Palette::preset(crate::theme::Preset::Terminal);
        take();
        for w in [160, 40, 18] {
            let each = render_by_line(TABLE, &pal, w, &mut Layout::default());
            assert_eq!(each.len(), TABLE.lines().count());
            let notes: Vec<&Vec<String>> = each.iter().map(|e| &e.1).collect();
            assert_eq!(notes[3], &["https://reddit.com/r/ClaudeCode"], "{w}");
            assert!(notes.iter().enumerate().all(|(k, n)| k == 3 || n.is_empty()), "{w}: {notes:?}");
        }
        assert!(take().is_empty());
    }

    #[test]
    fn a_summary_drops_the_markup() {
        assert_eq!(plain("## Runtime **errors**"), "Runtime errors");
        assert_eq!(
            plain("- see [docs](https://x.dev)"),
            "see docs ‹https://x.dev›"
        );
    }

    #[test]
    fn a_text_panel_draws_its_markdown_at_every_size() {
        use super::super::Dash;
        use ratatui::{Terminal, backend::TestBackend, style::Color};
        let spec = format!(
            "title = \"Notes\"\n[[panel]]\ntitle = \"Release notes\"\nkind = \"text\"\ntext = '''\n{DOC}'''\n"
        );
        let dash = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        let d = Dash::new(
            dash,
            Palette::preset(crate::theme::Preset::Terminal),
            vec![],
        );
        for (w, h, want) in [
            (120, 40, "2. See the runbook"),
            (80, 24, "✓ Tag the build"),
            (40, 12, "Release 4.2"),
        ] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| d.draw(f)).unwrap();
            let buf = t.backend().buffer();
            assert!(buf.content.iter().all(|c| c.bg == Color::Reset), "{w}x{h}");
            let s: String = (0..h)
                .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n")
                .collect();
            assert!(s.contains(want), "{w}x{h}:\n{s}");
            assert!(!s.contains("**") || s.contains("make **release**"), "{s}");
        }
    }
}
