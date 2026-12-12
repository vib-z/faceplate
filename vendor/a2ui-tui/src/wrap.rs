//! faceplate patch: shared Paragraph word wrap for the reader and Text.

pub mod web;

use ratatui::{buffer::Buffer, layout::Rect, style::{Color, Modifier, Style}, text::{Line, Span}, widgets::{Paragraph, Widget, Wrap}};

/// `lines` wrapped at width `w`: the scratch buffer they were drawn into,
/// their area in it, and the rows, none wider than `w`.
pub struct Wrapped {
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
pub fn wrap(lines: Vec<Line<'_>>, w: u16, trim: bool) -> Wrapped {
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
