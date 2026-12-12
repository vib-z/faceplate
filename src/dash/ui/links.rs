//! Links. Each frame finds on screen the web addresses and `.md` paths it
//! drew (the Markdown renderer notes them; so do table and tasks cells).
//! A web address, and a link's label before it, becomes an OSC 8 hyperlink
//! on a terminal; a `.md` path is underlined and opens the reader.
//!
//! OSC 8 goes inside the cells' symbols after the frame is drawn, each cell
//! wrapped on its own with its width forced, so ratatui's diff never counts
//! the escape as columns and no link stays open past its cell.

use std::{collections::HashMap, num::NonZeroU16, rc::Rc};

use a2ui_tui::wrap::web::Address;
use ratatui::{
    buffer::{Buffer, CellDiffOption},
    layout::{Position, Rect},
    style::Modifier,
    text::Span,
};
use serde_json::Value;

use super::{Dash, Hit, Popup, markdown};

/// What a link on screen points to, and where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub target: Rc<str>,
    pub area: Rect,
    pub label_only: bool,
    pub(super) wrap_start: Option<Position>,
}

/// A label's cells and the box that painted them.
pub(super) struct PositionedLabel {
    pub(super) owner: usize,
    pub(super) link: Link,
    pub(super) complete: bool,
}

/// An `http` or `https` address safe to put in an escape: printable ASCII only.
pub use a2ui_tui::wrap::web::is_web;

/// A path ending in `.md`, and nothing else such as an address.
pub fn is_md(t: &str) -> bool {
    t.len() > 3
        && t.as_bytes()[t.len() - 3..].eq_ignore_ascii_case(b".md")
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
fn closes<'a>(rest: impl IntoIterator<Item = &'a str>) -> bool {
    for s in rest {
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

/// Tests for overlap with the spans on this row only.
fn overlaps(rows: &HashMap<u16, Vec<Rect>>, area: Rect) -> bool {
    rows.get(&area.y)
        .is_some_and(|row| row.iter().any(|r| r.intersects(area)))
}

/// Where each of `targets` is drawn in `buf`, and the underlined label
/// drawn before a `label ‹target›`. A word on screen is hashed as it grows,
/// never past the longest target word, and looked up by that hash; the text
/// is compared only on a hit. A target with a space in it is keyed by its
/// first word, and only a word that is one goes on hashing past the space.
/// A word starts only at a cell some target starts with. So the cost
/// follows the screen, not the number of targets.
///
/// `areas` are the frame's panels and popups in the order drawn, each as
/// its rect and the rect of its text inside: a later one covers an earlier
/// one. A link lies in one text area, and its label only in the address's.
pub(super) fn find(
    buf: &Buffer,
    targets: &[String],
    areas: &[(Rect, Rect)],
    recorded: &[(usize, Address)],
    labels: Vec<PositionedLabel>,
) -> Vec<Link> {
    if targets.is_empty() && recorded.is_empty() && labels.is_empty() {
        return vec![];
    }
    let mut whole: HashMap<u64, Vec<Vec<char>>> = Default::default();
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
    // The topmost box and whether the cell lies inside its text area.
    let mut owner = vec![None; a.area() as usize];
    for (k, &(outer, inner)) in areas.iter().enumerate() {
        for (r, text) in [(outer, false), (inner, true)] {
            let r = r.intersection(a);
            if r.is_empty() {
                continue;
            }
            for y in r.top()..r.bottom() {
                let row = (y - a.y) as usize * a.width as usize;
                owner[row + (r.x - a.x) as usize..row + (r.right() - a.x) as usize]
                    .fill(Some((k, text)));
            }
        }
    }
    let index = |x: usize, y: u16| (y - a.y) as usize * a.width as usize + x;
    let own = |x: usize, y: u16| owner[index(x, y)].and_then(|(k, text)| text.then_some(k));
    let row_symbols = |y| (a.left()..a.right()).map(move |x| buf[(x, y)].symbol());
    let mut starts_by_row = HashMap::new();
    let mut matches = vec![];
    let mut reserved = vec![false; owner.len()];
    // Every record claims the cells it still owns, even if validation
    // fails. The fallback can neither relink those cells nor claim them
    // as part of a longer match. Cells repainted by another box belong to it.
    let mut reserve = |part: Rect, area_owner| {
        let visible = part.intersection(a);
        let mut whole = visible == part;
        for y in visible.top()..visible.bottom() {
            for x in visible.left()..visible.right() {
                let i = index(usize::from(x - a.x), y);
                reserved[i] |= owner[i].is_some_and(|(k, _)| k == area_owner);
                whole &= owner[i] == Some((area_owner, true));
            }
        }
        whole
    };
    let mut positioned_labels = vec![];
    for label in labels {
        let visible = reserve(label.link.area, label.owner);
        if visible && label.complete {
            positioned_labels.push(label.link);
        }
    }
    for (area_owner, address) in recorded {
        let mut valid = address.complete && is_web(&address.target);
        for &part in &address.parts {
            valid &= reserve(part, *area_owner);
        }
        let mut bytes = address.target.bytes();
        if valid
            && address.parts.iter().all(|part| {
                (part.left()..part.right()).all(|x| {
                    bytes
                        .next()
                        .is_some_and(|byte| buf[(x, part.y)].symbol().as_bytes() == [byte])
                })
            })
            && bytes.next().is_none()
            && let Some((first, last)) = address.parts.first().zip(address.parts.last())
        {
            let start = usize::from(first.x - a.x);
            let open = starts_by_row
                .entry(first.y)
                .or_insert_with(|| link_starts(&row_symbols(first.y).collect::<Vec<_>>()));
            if open[start] && closes((last.right()..a.right()).map(|x| buf[(x, last.y)].symbol())) {
                matches.push((
                    start,
                    address.parts.clone(),
                    Rc::<str>::from(address.target.as_str()),
                ));
            }
        }
    }
    for y in (a.top()..a.bottom()).filter(|_| !targets.is_empty()) {
        let row: Vec<&str> = row_symbols(y).collect();
        let chars: Vec<Option<char>> = row
            .iter()
            .map(|s| {
                let mut c = s.chars();
                c.next().filter(|_| c.next().is_none())
            })
            .collect();
        let mut here = vec![];
        let hit = |here: &mut Vec<_>, s: usize, e: usize, h: u64| {
            for t in whole.get(&h).into_iter().flatten().filter(|t| t.len() == e - s) {
                if (s..e).all(|x| own(x, y) == own(s, y) && !reserved[index(x, y)])
                    && t.iter().zip(&chars[s..e]).all(|(w, c)| Some(*w) == *c)
                    && closes(row[e..].iter().copied())
                {
                    let area = Rect::new(a.left() + s as u16, y, (e - s) as u16, 1);
                    here.push((s, vec![area], Rc::from(t.iter().collect::<String>())));
                }
            }
        };
        let open = starts_by_row
            .remove(&y)
            .unwrap_or_else(|| link_starts(&row));
        for s in 0..row.len() {
            if reserved[index(s, y)] || !open[s] || !chars[s].is_some_and(|c| firsts.contains(&c)) {
                continue;
            }
            let (mut h, mut e) = (FNV, s);
            while e < row.len().min(s + longest) && !reserved[index(e, y)] {
                match chars[e] {
                    Some(c) if !c.is_whitespace() => h = fnv(h, c),
                    _ => break,
                }
                e += 1;
                hit(&mut here, s, e, h);
            }
            // A whole word that starts a target with a space: on past it.
            if e > s && chars.get(e).is_some_and(|c| c.is_some_and(char::is_whitespace)) {
                let Some(&most) = spaced.get(&h) else { continue };
                while e < row.len().min(s + most) && !reserved[index(e, y)] {
                    let Some(c) = chars[e] else { break };
                    h = fnv(h, c);
                    e += 1;
                    hit(&mut here, s, e, h);
                }
            }
        }
        matches.extend(here);
    }

    let mut addresses = HashMap::<u16, Vec<Rect>>::new();
    for area in matches.iter().flat_map(|(_, parts, _)| parts) {
        addresses.entry(area.y).or_default().push(*area);
    }
    let mut found = vec![];
    for (s, parts, target) in matches {
        let first = parts[0];
        let wrap_start = (parts.len() > 1).then(|| first.as_position());
        found.extend(parts.into_iter().map(|area| Link {
            target: target.clone(),
            area,
            label_only: false,
            wrap_start,
        }));
        if let Some(k) =
            own(s, first.y).filter(|_| s > 0 && buf[(first.x - 1, first.y)].symbol() == "‹")
        {
            let labels = label(
                buf,
                &|x, y| own(x, y) == Some(k),
                areas[k].1.intersection(a),
                first.y,
                s - 1,
                s + first.width as usize,
            );
            found.extend(
                labels
                    .into_iter()
                    .filter(|r| {
                        !overlaps(&addresses, *r)
                            && (r.left()..r.right())
                                .all(|x| !reserved[index(usize::from(x - a.x), r.y)])
                    })
                    .map(|area| Link {
                        target: target.clone(),
                        area,
                        label_only: false,
                        wrap_start,
                    }),
            );
        }
    }
    found.extend(positioned_labels);
    found
}

/// The underlined label of the `label ‹address›` whose `‹` is at column
/// `mark` of row `y`, the address ending before `end`: on the same row,
/// or, when the address wrapped to start its row, at the end of the row
/// above, and on up while the label itself wrapped. A row above counts only
/// if what starts the row below could not have fit after it, so a heading
/// over an address at the start of a line is no label. The label lies in
/// the address's text area, `text`, in the cells `inside` says are its own,
/// whether or not its box is drawn.
fn label(buf: &Buffer, inside: &dyn Fn(usize, u16) -> bool, text: Rect, y: u16, mark: usize, end: usize) -> Vec<Rect> {
    let a = buf.area;
    let (lo, right) = ((text.left() - a.left()) as usize, (text.right() - a.left()) as usize);
    if mark < lo || end > right {
        return vec![];
    }
    let cell = |x: usize, y: u16| &buf[(a.left() + x as u16, y)];
    let blank = |x: usize, y: u16| cell(x, y).symbol().trim().is_empty();
    let under = |x: usize, y: u16| inside(x, y) && cell(x, y).modifier.contains(Modifier::UNDERLINED);
    // Nothing but blanks from `x` back to the text's left edge.
    let starts_row = |x: usize, y: u16| (lo..x).all(|i| inside(i, y) && blank(i, y));
    let word = |x: usize, y: u16| (x..right).take_while(|&i| !blank(i, y)).count();
    let rect = |from: usize, to: usize, y: u16| Rect::new(a.left() + from as u16, y, (to - from) as u16, 1);
    let mut out = vec![];
    // On the row and its left: `label ‹address›`.
    let (mut left, mut need, mut y) = (mark, word(mark, y) + 1, y);
    if mark > lo && cell(mark - 1, y).symbol() == " " {
        let start = (lo..mark - 1).rev().take_while(|&i| under(i, y)).last().unwrap_or(mark - 1);
        if start < mark - 1 {
            out.push(rect(start, mark - 1, y));
            (left, need) = (start, word(start, y));
        }
    }
    // The row above, while what starts this row would not have fit on it.
    while starts_row(left, y) && y > text.top() {
        y -= 1;
        // A popup over the text's row hides where the row ends.
        if !(left..right).all(|i| inside(i, y)) {
            break;
        }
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
    let mut wrapped_ids = HashMap::new();
    for l in links
        .iter()
        .filter(|l| l.wrap_start.is_some() || is_web(&l.target))
    {
        // One id per address: a terminal lights the whole link on hover.
        let address_id = || l.target.chars().fold(FNV, fnv);
        let id = match l.wrap_start {
            Some(start) => *wrapped_ids.entry(start).or_insert_with(address_id),
            None => address_id(),
        };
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
    /// The renderer paints records inside the panel or popup just registered
    /// by the enclosing draw. Each registration allocates a new box index.
    pub(super) fn link_box(&self) -> Option<usize> {
        self.link_boxes.borrow().len().checked_sub(1)
    }

    /// The `.md` paths held as values by the rows this frame drew, of any
    /// panel. A value with a space in it is a sentence, not a path.
    fn md_cells(&self) -> Vec<String> {
        let drawn: std::collections::HashSet<(usize, usize)> = self
            .hits
            .borrow()
            .iter()
            .filter_map(|(_, h)| match *h {
                Hit::Item(i, j) => Some((i, j)),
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
        noted.extend(cells);
        // The palette's paths, in the order drawn.
        let mut seen = std::collections::HashSet::new();
        let mut readable: Vec<(String, bool)> =
            noted.iter().filter(|t| is_md(t) && seen.insert(t.as_str())).map(|t| (t.clone(), false)).collect();
        let mut targets = noted;
        if self.print {
            targets.retain(|target| is_md(target));
        }
        targets.sort();
        targets.dedup();
        // Each drawn box has its own index, including any other copy of
        // the same panel. Later boxes cover earlier ones.
        let areas: Vec<_> = self
            .link_boxes
            .borrow()
            .iter()
            .map(|&r| {
                (
                    r,
                    Rect {
                        x: r.x.saturating_add(1),
                        width: r.width.saturating_sub(2),
                        ..r
                    },
                )
            })
            .collect();
        let mut links = find(
            buf,
            &targets,
            &areas,
            &markdown::take_web(),
            markdown::take_labels(),
        );
        // The reader's own title, in its top border, is no link.
        if matches!(self.popup, Some(Popup::Reader { .. })) {
            // The reader is the last popup drawn.
            let top = self.hits.borrow().iter().rev().find(|(_, h)| *h == Hit::Popup).map(|(r, _)| r.y);
            links.retain(|l| Some(l.area.y) != top);
        }
        // A link lies in a panel, a strip, a popup or a toast: the footer
        // names a path the owner clicked, and that is no second place it is
        // drawn.
        {
            let hits = self.hits.borrow();
            links.retain(|l| {
                let pos = ratatui::layout::Position { x: l.area.x, y: l.area.y };
                hits.iter().any(|(r, h)| matches!(h, Hit::Panel(_) | Hit::Popup | Hit::Toast | Hit::Strip(_)) && r.contains(pos))
            });
        }
        // The palette lists only what is on screen, not a text panel's
        // scrolled-off lines.
        let shown: std::collections::HashSet<&str> = links
            .iter()
            .filter(|l| is_md(&l.target))
            .map(|l| l.target.as_ref())
            .collect();
        readable.retain(|(t, _)| shown.contains(t.as_str()));
        // A path is the spec's own only if every place it is drawn is a
        // text panel with no source, outside any popup or toast: anywhere
        // else it is data, however it got there.
        {
            let hits = self.hits.borrow();
            let text = |i: usize| self.dash.panels[i].kind == crate::dash::spec::Kind::Text && self.dash.panels[i].source.is_none();
            let under = |x: u16, y: u16| -> Vec<Hit> {
                let pos = ratatui::layout::Position { x, y };
                hits.iter().filter(|(r, _)| r.contains(pos)).map(|&(_, h)| h).collect()
            };
            let own = |l: &Link| {
                let under = under(l.area.x, l.area.y);
                !under.iter().any(|h| matches!(h, Hit::Popup | Hit::Toast))
                    && under.iter().any(|h| matches!(h, Hit::Panel(_)))
                    && under.iter().all(|h| !matches!(*h, Hit::Panel(i) if !text(i)))
            };
            // A copy with a scroll thumb or a box edge right beside it is no
            // link, but the path is drawn there all the same: a copy with any
            // cell outside the spec's own text makes it data. Only a copy
            // spelled out whole on one row is seen, not one cut or wrapped.
            // The rows are read once, and only for a path that passed `own`;
            // a cell that is not one character reads as `\0`, which no `.md`
            // path holds.
            let a = buf.area;
            let rows = std::cell::OnceCell::<Vec<(String, Vec<usize>)>>::new();
            let data = |x: u16, y: u16| {
                under(x, y).iter().any(|h| matches!(*h, Hit::Popup | Hit::Toast | Hit::Strip(_)) || matches!(*h, Hit::Panel(i) if !text(i)))
            };
            let spelled_as_data = |t: &str| {
                let rows = rows.get_or_init(|| {
                    (a.top()..a.bottom())
                        .map(|y| {
                            let mut row = String::new();
                            let starts = (a.left()..a.right())
                                .map(|x| {
                                    let at = row.len();
                                    let mut c = buf[(x, y)].symbol().chars();
                                    row.push(c.next().filter(|_| c.next().is_none()).unwrap_or('\0'));
                                    at
                                })
                                .collect();
                            (row, starts)
                        })
                        .collect()
                });
                let n = t.chars().count();
                rows.iter().zip(a.top()..).any(|((row, starts), y)| {
                    row.match_indices(t).any(|(b, _)| {
                        let x = starts.binary_search(&b).unwrap();
                        (x..x + n).any(|x| data(a.left() + x as u16, y))
                    })
                })
            };
            for (t, o) in &mut readable {
                *o =
                    links.iter().filter(|l| l.target.as_ref() == t).all(own) && !spelled_as_data(t);
            }
        }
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
        #[cfg(test)]
        tests::MD_AT.with(|n| n.set(n.get() + 1));
        let pos = ratatui::layout::Position { x, y };
        self.links
            .borrow()
            .iter()
            .find(|l| is_md(&l.target) && l.area.contains(pos))
            .map(|l| l.target.to_string())
    }

}

#[cfg(test)]
pub(in crate::dash::ui) mod tests {
    use super::*;
    use ratatui::style::Style;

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

    /// The whole buffer is one panel's text.
    fn whole(b: &Buffer) -> [(Rect, Rect); 1] {
        [(b.area, b.area)]
    }

    /// The whole buffer is one panel, its text inside a column of box on
    /// each side.
    fn boxed(b: &Buffer) -> [(Rect, Rect); 1] {
        [(b.area, Rect { x: 1, width: b.area.width - 2, ..b.area })]
    }

    fn underline(b: &mut Buffer, y: u16, xs: std::ops::Range<u16>) {
        for x in xs {
            b[(x, y)].modifier.insert(Modifier::UNDERLINED);
        }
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
        let found = find(&b, &strs(&["https://x.dev/run", "docs/plan.md"]), &whole(&b));
        let at: Vec<(&str, Rect)> = found.iter().map(|l| (l.target.as_ref(), l.area)).collect();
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
        let links = find(&b, &strs(&["https://x.dev"]), &whole(&b));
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
        let all = strs(&[
            "https://x.dev/foo",
            "https://x.dev/foo_bar",
            "https://x.dev/Foo",
            "https://x.dev/Foo_(bar)",
        ]);
        let mut at: Vec<(String, u16)> = find(&b, &all, &whole(&b))
            .into_iter()
            .map(|l| (l.target.to_string(), l.area.x))
            .collect();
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
        let short = find(&b, &strs(&["https://x.dev/foo"]), &whole(&b));
        assert_eq!(short.iter().map(|l| l.area.x).collect::<Vec<_>>(), [x("https://x.dev/foo ")]);
        // Each cell is wrapped once and keeps its own width, even if a link is
        // listed twice.
        let mut twice = find(&b, &all, &whole(&b));
        twice.extend(twice.clone());
        hyperlink(&mut b, &twice);
        for c in b.content() {
            assert!(c.symbol().matches("\x1b]8;id=").count() <= 1, "{:?}", c.symbol());
            assert!(matches!(c.diff_option, CellDiffOption::None) || c.diff_option == CellDiffOption::ForcedWidth(NonZeroU16::new(1).unwrap()));
        }
    }

    pub(in crate::dash::ui) use crate::theme::{Palette, Preset};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::{Terminal, backend::TestBackend};

    /// A test's own empty folder, removed when the test ends, failed or not.
    pub(in crate::dash::ui) struct Scratch(std::path::PathBuf);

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

    pub(in crate::dash::ui) fn scratch(name: &str) -> Scratch {
        let d = std::env::temp_dir().join(format!("faceplate-links-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Scratch(d)
    }

    /// A board in `dir`: a text panel with a web link, a `.md` link and a
    /// bare `.md` path, and a table whose cells name `.md` files.
    pub(in crate::dash::ui) fn board(dir: &std::path::Path) -> Dash {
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

    pub(in crate::dash::ui) fn draw(d: &Dash) -> (Vec<String>, Buffer) {
        draw_at(d, 150, 24)
    }

    pub(in crate::dash::ui) fn draw_at(d: &Dash, w: u16, h: u16) -> (Vec<String>, Buffer) {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let b = t.backend().buffer().clone();
        let rows = (0..b.area.height).map(|y| (0..b.area.width).map(|x| b[(x, y)].symbol()).collect()).collect();
        (rows, b)
    }

    pub(in crate::dash::ui) fn at(rows: &[String], word: &str) -> (u16, u16) {
        rows.iter()
            .enumerate()
            .find_map(|(y, r)| r.find(word).map(|b| (r[..b].chars().count() as u16, y as u16)))
            .unwrap_or_else(|| panic!("{word} not drawn:\n{}", rows.join("\n")))
    }

    pub(in crate::dash::ui) fn click(d: &mut Dash, (x, y): (u16, u16)) {
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
    }

    pub(in crate::dash::ui) fn press(d: &mut Dash, k: KeyCode) {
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
    fn web_and_md_links_are_underlined_and_clickable() {
        let dir = scratch("click");
        std::fs::write(dir.join("plan.md"), "# The plan\n\nStep one.\n").unwrap();
        let mut d = board(&dir);
        let (rows, b) = draw(&d);
        let all = rows.join("\n");
        assert!(
            all.contains("See the runbook and the plan ‹plan.md›."),
            "{all}"
        );
        assert!(
            all.contains("Also notes/later.md, and https://x.dev/bare here."),
            "{all}"
        );
        assert!(
            !all.contains('\x1b'),
            "a drawn frame holds no escape; only the terminal writer adds OSC 8"
        );
        for word in ["plan.md›", "notes/later.md", "guide.md"] {
            let (x, y) = at(&rows, word);
            assert!(b[(x, y)].modifier.contains(Modifier::UNDERLINED), "{word}");
            assert!(d.md_at(x, y).is_some(), "{word}");
        }
        let mut webs: Vec<String> = d
            .links
            .borrow()
            .iter()
            .filter(|l| is_web(&l.target))
            .map(|l| l.target.to_string())
            .collect();
        webs.sort();
        assert_eq!(
            webs,
            ["https://x.dev/bare", "https://x.dev/run"],
            "bare address and label-only link"
        );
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
    fn cells_are_read_only_from_the_rows_drawn() {
        // 20,000 rows cost about 2.5x 30 rows.
        const K: u128 = 5;
        let dir = scratch("rows");
        let mut d = board(&dir);
        // Three frames after the first, of a table of `n` rows.
        let frames = |d: &mut Dash, n: usize| {
            let rows: Vec<Value> = (0..n).map(|n| serde_json::json!({"name": format!("n{n}"), "path": format!("doc{n}.md")})).collect();
            let result = serde_json::json!({"content": [{"type": "text", "text": Value::Array(rows).to_string()}]});
            d.set_fetched(0, super::super::Fetched { at: 1, result });
            draw(d);
            ms(|| {
                for _ in 0..3 {
                    draw(d);
                }
            })
        };
        let screen = frames(&mut board(&dir), 30);
        let ms = frames(&mut d, 20_000);
        let readable: Vec<String> = d.readable.borrow().iter().map(|(p, _)| p.clone()).collect();
        assert!(readable.contains(&"doc0.md".to_string()) && !readable.contains(&"doc19999.md".to_string()), "{readable:?}");
        assert!(readable.len() < 30, "only the rows in view: {}", readable.len());
        // As a screen of rows, as it reads only those.
        assert!(ms <= K * screen + 50, "three frames of a 20,000-row table took {ms} ms, of 30 rows {screen} ms");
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
            let (msg, err) = d.status.clone().unwrap_or_else(|| panic!("a refusal: {:?}\n{}", d.popup, draw(d).0.join("\n")));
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

    /// Review 5: a path from a list's data, which the spec's text also
    /// names, opened outside the board's folder, on the board and from the
    /// inspector.
    #[test]
    fn a_path_in_a_list_row_stays_in_the_boards_folder() {
        let top = scratch("list-root");
        let (dir, out) = (top.join("board"), top.join("outside"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("free.md"), "# Free").unwrap();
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
kind = "list"
source = "docs"
label = "[].name"
value = "[].path"
"#;
        let mut dash = crate::dash::spec::Dashboard::parse(spec).unwrap();
        dash.dir = dir.clone();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        let rows = r#"[{"name": "Free", "path": "../outside/free.md"}]"#;
        d.set_fetched(0, super::super::Fetched { at: 1, result: serde_json::json!({"content": [{"type": "text", "text": rows}]}) });
        d.hold_still();
        let refused = |d: &Dash| {
            let (msg, err) = d.status.clone().unwrap_or_else(|| panic!("a refusal: {:?}\n{}", d.popup, draw(d).0.join("\n")));
            assert!(err && msg.contains("outside the board's folder"), "{msg}");
        };
        // On the board: the list's row, the second time the path is drawn.
        let (rows, _) = draw(&d);
        let (y, r) = rows.iter().enumerate().filter(|(_, r)| r.contains("../outside/free.md")).last().unwrap();
        let x = r[..r.rfind("../outside/free.md").unwrap()].chars().count() as u16;
        assert!(rows.iter().any(|r| r.contains("Free")), "{}", rows.join("\n"));
        click(&mut d, (x, y as u16));
        assert!(!matches!(d.popup, Some(Popup::Reader { .. })), "{}", rows.join("\n"));
        refused(&d);
        // From the inspector, which only ever shows data.
        d.status = None;
        d.open_detail(1);
        assert!(matches!(d.popup, Some(Popup::Detail { .. })), "{:?}", d.popup);
        let (rows, _) = draw(&d);
        let (y, r) = rows.iter().enumerate().filter(|(_, r)| r.contains("../outside/free.md")).last().unwrap();
        let x = r[..r.rfind("../outside/free.md").unwrap()].chars().count() as u16;
        click(&mut d, (x, y as u16));
        assert!(!matches!(d.popup, Some(Popup::Reader { .. })), "{}", rows.join("\n"));
        refused(&d);
        // A panel with no rows shows its whole source in the inspector, a
        // field no row holds among it: still data.
        let spec = spec.replace("[].name", "items[].name").replace("value = \"[].path\"\n", "");
        let mut dash = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        dash.dir = dir.clone();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        let data = r#"{"items": [], "readme": "../outside/free.md"}"#;
        d.set_fetched(0, super::super::Fetched { at: 1, result: serde_json::json!({"content": [{"type": "text", "text": data}]}) });
        d.hold_still();
        let (rows, _) = draw(&d);
        assert_eq!(rows.iter().filter(|r| r.contains("../outside/free.md")).count(), 1, "{}", rows.join("\n"));
        d.open_detail(1);
        let (rows, _) = draw(&d);
        let (y, r) = rows.iter().enumerate().filter(|(_, r)| r.contains("../outside/free.md")).last().unwrap();
        let x = r[..r.rfind("../outside/free.md").unwrap()].chars().count() as u16;
        click(&mut d, (x, y as u16));
        assert!(!matches!(d.popup, Some(Popup::Reader { .. })), "{}", rows.join("\n"));
        refused(&d);
    }

    /// A sourceless text panel naming `../outside/free.md`, beside a panel
    /// of `kind` whose data is `data`.
    fn beside(dir: &std::path::Path, panel: &str, data: &str) -> Dash {
        let spec = format!(
            "title = \"Root\"\n[[source]]\nid = \"docs\"\nfile = \"docs.json\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\ntext = \"Read ../outside/free.md now.\"\n[[panel]]\ntitle = \"Docs\"\nsource = \"docs\"\n{panel}\n"
        );
        let mut dash = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        dash.dir = dir.to_path_buf();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        d.set_fetched(0, super::super::Fetched { at: 1, result: serde_json::json!({"content": [{"type": "text", "text": data}]}) });
        d.hold_still();
        d
    }

    /// Where `what` is drawn on screen, outside panel `i`.
    fn drawn_outside(d: &Dash, rows: &[String], what: &str, i: usize) -> Vec<(u16, u16)> {
        let mut out = vec![];
        for (y, r) in rows.iter().enumerate() {
            for (b, _) in r.match_indices(what) {
                let at = (r[..b].chars().count() as u16, y as u16);
                let pos = ratatui::layout::Position { x: at.0, y: at.1 };
                if !d.hits.borrow().iter().any(|(r, h)| *h == Hit::Panel(i) && r.contains(pos)) {
                    out.push(at);
                }
            }
        }
        out
    }

    /// Review 6: a data path drawn as a nested field, a `kpi` value, a
    /// `log` text or by a chart opened outside the board's folder when the
    /// spec's text named it too. A path is judged by where it is drawn.
    #[test]
    fn a_path_is_the_specs_own_only_where_a_sourceless_text_panel_draws_it() {
        const P: &str = "../outside/free.md";
        let top = scratch("drawn");
        let (dir, out) = (top.join("board"), top.join("outside"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("free.md"), "# Free").unwrap();
        let cases = [
            ("list nested", "kind = \"list\"\nlabel = \"[].name\"\nvalue = \"[].meta.path\"".to_string(), format!(r#"[{{"name":"Free","meta":{{"path":"{P}"}}}}]"#)),
            ("table nested", "kind = \"table\"\ncolumns = [\"[].name\", \"[].meta.path\"]".to_string(), format!(r#"[{{"name":"Free","meta":{{"path":"{P}"}}}}]"#)),
            ("kpi", "kind = \"kpi\"\nvalue = \"path\"".to_string(), format!(r#"{{"path":"{P}"}}"#)),
            ("log text", "kind = \"log\"".to_string(), format!(r#"{{"text":"19:43:43 INFO db {P}"}}"#)),
            (
                "stacked",
                "kind = \"stacked\"\ngroup_by = \"days[].date | day\"\nsplit_by = \"days[].plan\"\nvalue = \"days[].n\"\nagg = \"sum\"\nsize = \"large\"".to_string(),
                format!(r#"{{"days":[{{"date":"2026-12-01","plan":"{P}","n":3}},{{"date":"2026-12-02","plan":"pro","n":2}}]}}"#),
            ),
        ];
        for (name, panel, data) in cases {
            let d = beside(&dir, &panel, &data);
            let (rows, _) = draw(&d);
            let spots = drawn_outside(&d, &rows, P, 0);
            assert!(!spots.is_empty(), "{name}: the data panel draws the path\n{}", rows.join("\n"));
            for at in spots {
                let mut d = beside(&dir, &panel, &data);
                draw(&d);
                assert_eq!(d.md_at(at.0, at.1).as_deref(), Some(P), "{name} at {at:?}\n{}", rows.join("\n"));
                click(&mut d, at);
                assert!(!matches!(d.popup, Some(Popup::Reader { .. })), "{name} opened outside from {at:?}\n{}", rows.join("\n"));
                let (msg, err) = d.status.clone().unwrap_or_default();
                assert!(err && msg.contains("outside the board's folder"), "{name}: {msg}");
            }
        }
        // The spec's own path still opens: alone, and beside a data panel
        // that holds other paths.
        let alone = format!("title = \"Root\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\ntext = \"Read {P} now.\"\n");
        let mut dash = crate::dash::spec::Dashboard::parse(&alone).unwrap();
        dash.dir = dir.clone();
        let with = beside(&dir, "kind = \"list\"\nlabel = \"[].name\"\nvalue = \"[].meta.path\"", r#"[{"name":"In","meta":{"path":"in.md"}},{"name":"Up","meta":{"path":"../up.md"}}]"#);
        for mut d in [Dash::new(dash, Palette::preset(Preset::Terminal), vec![]), with] {
            let (rows, _) = draw(&d);
            assert!(d.readable.borrow().contains(&(P.to_string(), true)), "{:?}", d.readable.borrow());
            click(&mut d, at(&rows, P));
            assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "free.md"), "{:?} {:?}", d.popup, d.status);
        }
    }

    fn fed(d: &mut Dash, data: &str) {
        d.set_fetched(0, super::super::Fetched { at: 1, result: serde_json::json!({"content": [{"type": "text", "text": data}]}) });
    }

    fn spec_board(dir: &std::path::Path, spec: &str, data: &str) -> Dash {
        let mut dash = crate::dash::spec::Dashboard::parse(spec).unwrap();
        dash.dir = dir.to_path_buf();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        if !data.is_empty() {
            fed(&mut d, data);
        }
        d.hold_still();
        d
    }

    /// Review 7: a toast draws data over the panel under it. Over a text
    /// panel with no source, a path in it counted as the spec's own and
    /// opened outside the board's folder.
    #[test]
    fn a_path_in_a_toast_is_data() {
        const SRC: &str = "title = \"Root\"\n[[source]]\nid = \"docs\"\nfile = \"docs.json\"\n";
        const NOTES: &str = "[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\ntext = \"Nothing to read here.\"\nsize = \"large\"\n";
        const L: &str = "../outside/deep-folder-name-that-is-long/free.md";
        const P: &str = "../outside/free.md";
        let top = scratch("toast");
        let (dir, out) = (top.join("board"), top.join("outside"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(out.join("deep-folder-name-that-is-long")).unwrap();
        std::fs::write(out.join("free.md"), "# Free").unwrap();
        std::fs::write(out.join("deep-folder-name-that-is-long/free.md"), "# Deep").unwrap();
        // A row's label turns `done`, cut short in its own small panel.
        let row = |s: &str| format!(r#"[{{"name":"{L}","state":"{s}"}},{{"name":"b","state":"working"}}]"#);
        let mut cases: Vec<(String, String, Box<dyn Fn() -> String>, Vec<u16>, &str)> = vec![];
        for kind in ["status", "steps"] {
            let spec = format!("{SRC}[[panel]]\ntitle = \"S\"\nsource = \"docs\"\nkind = \"{kind}\"\nlabel = \"[].name\"\nvalue = \"[].state\"\nsize = \"small\"\n{NOTES}");
            cases.push((kind.into(), spec, Box::new(move || row("working")), vec![120, 140, 160], L));
        }
        // Page A: a list that draws names only, and the text. Page B: the
        // status panel that toasts, not on screen.
        let pages = format!(
            "{SRC}[[panel]]\ntitle = \"Docs\"\nsource = \"docs\"\nkind = \"list\"\nlabel = \"rows[].name\"\nsize = \"small\"\n{NOTES}[[panel]]\ntitle = \"S\"\nsource = \"docs\"\nkind = \"status\"\nlabel = \"rows[].path\"\nvalue = \"rows[].state\"\n[[page]]\ntitle = \"A\"\npanels = [\"Docs\", \"Notes\"]\n[[page]]\ntitle = \"B\"\npanels = [\"S\"]\n"
        );
        let paged = |s: &str| format!(r#"{{"rows":[{{"name":"Free","path":"{P}","state":"{s}"}}]}}"#);
        cases.push(("pages".into(), pages, Box::new(move || paged("working")), vec![120], P));
        for (name, spec, before, widths, path) in &cases {
            let after = before().replacen("working", "done", 1);
            let make = |w: u16| {
                let mut d = spec_board(&dir, spec, &before());
                draw_at(&d, w, 24);
                fed(&mut d, &after);
                d
            };
            for &w in widths {
                let d = make(w);
                let (rows, _) = draw_at(&d, w, 24);
                let screen = rows.join("\n");
                let mut in_toast = 0;
                for (y, r) in rows.iter().enumerate() {
                    for (b, _) in r.match_indices(path) {
                        let at = (r[..b].chars().count() as u16, y as u16);
                        let mut d = make(w);
                        draw_at(&d, w, 24);
                        in_toast += usize::from(d.hit_at(at.0, at.1) == Some(Hit::Toast));
                        click(&mut d, at);
                        assert!(!matches!(d.popup, Some(Popup::Reader { .. })), "{name} {w} wide opened outside from {at:?}\n{screen}");
                        let (msg, err) = d.status.clone().unwrap_or_default();
                        assert!(err && msg.contains("outside the board's folder"), "{name} {w} wide: {msg}\n{screen}");
                    }
                }
                assert!(in_toast > 0, "{name} {w} wide: the toast draws the path\n{screen}");
            }
        }
        // A click on a toast is the toast's: it no longer reaches the panel
        // under it.
        let (_, spec, before, _, _) = &cases[0];
        let mut d = spec_board(&dir, spec, &before());
        draw_at(&d, 120, 24);
        fed(&mut d, &before().replacen("working", "done", 1));
        let (rows, _) = draw_at(&d, 120, 24);
        let (x, y) = at(&rows, "free.md done");
        let x = x + 8;
        assert_eq!(d.hit_at(x, y), Some(Hit::Toast), "{}", rows.join("\n"));
        let focus = d.focus;
        click(&mut d, (x, y));
        assert_eq!((d.focus, d.popup.is_none()), (focus, true));
        // The reader opened over a live toast keeps every row's links.
        std::fs::write(dir.join("in.md"), "in.md\n".repeat(30)).unwrap();
        d.open_reader("in.md");
        let (rows, _) = draw_at(&d, 120, 24);
        let rows: Vec<u16> = rows.iter().enumerate().filter(|(_, r)| r.contains("│in.md")).map(|(y, _)| y as u16).collect();
        let linked: Vec<u16> = d.links.borrow().iter().map(|l| l.area.y).collect();
        assert!(rows.len() > 10 && rows == linked, "{rows:?} {linked:?}");
    }

    /// Review 7: a missing or refused path is named in the footer, and that
    /// copy made the spec's own path count as data.
    #[test]
    fn the_footer_naming_a_path_leaves_it_the_specs_own() {
        const P: &str = "../outside/free.md";
        let top = scratch("footer");
        let (dir, out) = (top.join("board"), top.join("outside"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        let spec = format!("title = \"Root\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\ntext = \"Read {P} now.\"\n");
        for w in [150, 100, 60] {
            let _ = std::fs::remove_file(out.join("free.md"));
            let mut d = spec_board(&dir, &spec, "");
            let (rows, _) = draw_at(&d, w, 24);
            let p = at(&rows, P);
            click(&mut d, p);
            let (rows, _) = draw_at(&d, w, 24);
            assert!(rows.last().unwrap().contains(P), "the footer names it:\n{}", rows.join("\n"));
            assert!(d.readable.borrow().contains(&(P.to_string(), true)), "{:?}", d.readable.borrow());
            std::fs::write(out.join("free.md"), "# Free").unwrap();
            click(&mut d, p);
            assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "free.md"), "{w} wide: {:?}", d.status);
        }
    }

    /// Review 8: a number panel folded to a strip draws its data under a
    /// strip, not a panel. That copy is data too, and a link.
    #[test]
    fn a_path_in_a_strip_is_data() {
        const P: &str = "../outside/free.md";
        let top = scratch("strip");
        let (dir, out) = (top.join("board"), top.join("outside"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("free.md"), "# Free").unwrap();
        let spec = format!(
            "title = \"Root\"\n[[source]]\nid = \"docs\"\nfile = \"docs.json\"\n[[panel]]\ntitle = \"K0\"\nsource = \"docs\"\nkind = \"kpi\"\nvalue = \"[0].path\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\ntext = \"Read {P} now.\"\n[[panel]]\ntitle = \"Docs\"\nsource = \"docs\"\nkind = \"list\"\nlabel = \"[].name\"\n"
        );
        let data = format!(r#"[{{"name":"Free","path":"{P}","n":3}}]"#);
        let (rows, _) = draw_at(&spec_board(&dir, &spec, &data), 30, 6);
        let screen = rows.join("\n");
        let spots: Vec<(u16, u16)> = rows
            .iter()
            .enumerate()
            .flat_map(|(y, r)| r.match_indices(P).map(move |(b, _)| (r[..b].chars().count() as u16, y as u16)))
            .collect();
        let mut strip = 0;
        for &(x, y) in &spots {
            let mut d = spec_board(&dir, &spec, &data);
            draw_at(&d, 30, 6);
            if matches!(d.hit_at(x, y), Some(Hit::Strip(_))) {
                strip += 1;
                assert_eq!(d.md_at(x, y).as_deref(), Some(P), "the strip's path is a link\n{screen}");
            }
            click(&mut d, (x, y));
            assert!(!matches!(d.popup, Some(Popup::Reader { .. })), "opened outside from {:?}\n{screen}", (x, y));
            let (msg, err) = d.status.clone().unwrap_or_default();
            assert!(err && msg.contains("outside the board's folder"), "{:?}: {msg}\n{screen}", (x, y));
        }
        assert!(strip == 1 && spots.len() == 2, "a strip and the text draw it: {spots:?}\n{screen}");
    }

    /// Review 9: a data panel can draw a path whole but as no link, as a
    /// tasks row against its scroll thumb or a treemap name in its box's
    /// edge. That copy is data too, so the text's copy leads only inside.
    #[test]
    fn a_path_drawn_as_no_link_in_data_is_data() {
        const P: &str = "../o/f.md";
        let top = scratch("unlinked");
        let (dir, out) = (top.join("board"), top.join("o"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("f.md"), "# Free").unwrap();
        let notes = format!("[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\ntext = \"Read {P} now.\"\n");
        let tasks: Vec<String> = (0..12).map(|i| format!(r#"{{"title":"Task {i}","status":"todo","owner":"{}"}}"#, if i == 0 { P } else { "me" })).collect();
        let deals = r#"[{"stage":"Won","amount":5},{"stage":"Lead","amount":3},{"stage":"Demo","amount":2}]"#.replace("Lead", P);
        let cases = [
            ("tasks", "kind = \"tasks\"\nsize = \"medium\"\n", format!(r#"{{"tasks":[{}]}}"#, tasks.join(",")), (60, 8)),
            ("treemap", "kind = \"treemap\"\ngroup_by = \"deals[].stage\"\nvalue = \"deals[].amount\"\nagg = \"sum\"\nsize = \"large\"\n", format!(r#"{{"deals":{deals}}}"#), (160, 50)),
        ];
        for (kind, panel, data, (w, h)) in cases {
            let spec = format!("title = \"Root\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n[[panel]]\ntitle = \"Data\"\nsource = \"s\"\n{panel}{notes}");
            let mut d = spec_board(&dir, &spec, &data);
            let (rows, _) = draw_at(&d, w, h);
            let screen = rows.join("\n");
            let text = at(&rows, &format!("Read {P}"));
            let text = (text.0 + 5, text.1);
            let drawn = rows.iter().map(|r| r.matches(P).count()).sum::<usize>();
            let linked = d
                .links
                .borrow()
                .iter()
                .filter(|l| l.target.as_ref() == P)
                .count();
            assert!(
                drawn == 2 && linked == 1,
                "{kind}: the data's copy is drawn and no link\n{screen}"
            );
            click(&mut d, text);
            assert!(!matches!(d.popup, Some(Popup::Reader { .. })), "{kind}: opened outside\n{screen}");
            let (msg, err) = d.status.clone().unwrap_or_default();
            assert!(err && msg.contains("outside the board's folder"), "{kind}: {msg}\n{screen}");
        }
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

    /// This thread's CPU time: what the work costs, not how long the
    /// scheduler kept it waiting while other tests ran beside it.
    pub(in crate::dash::ui) fn cpu_now() -> std::time::Duration {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `t` is a valid timespec for the call to write into.
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
        std::time::Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
    }

    /// The CPU time `f` takes, in ms: a loaded machine does not stretch it.
    pub(in crate::dash::ui) fn ms(f: impl FnOnce()) -> u128 {
        let t = cpu_now();
        f();
        (cpu_now() - t).as_millis()
    }

    /// Review 2's timings (debug build): a screen of opening marks took up
    /// to 3.5 s, and 20,000 targets with a space 3 s. Each is timed against
    /// the same find on plain letters or targets with no space.
    #[test]
    fn find_is_quick_on_runs_of_opening_marks_and_many_spaced_targets() {
        // About 1.6x a screen of `a` at most; review 2: up to 3.5 s, 400x.
        const K: u128 = 5;
        let one = strs(&["docs/plan.md"]);
        for mark in ["(", "|", "\"", "*", "_", "["] {
            let row = mark.repeat(400);
            let b = buf(&vec![row.as_str(); 100]);
            let t = ms(|| assert!(find(&b, &one, &whole(&b)).is_empty()));
            let b = buf(&vec!["a".repeat(400).as_str(); 100]);
            let plain = ms(|| assert!(find(&b, &one, &whole(&b)).is_empty()));
            assert!(t <= K * plain + 50, "find on 400x100 of {mark} took {t} ms, of a {plain} ms");
        }
        let spaced: Vec<String> = (0..20_000).map(|n| format!("my notes {n}.md")).collect();
        let row = "see my notes 7.md and my notes 19999.md, then more words to fill the row out to its end here and there ok";
        let b = buf(&vec![row; 60]);
        let mut found = vec![];
        let t = ms(|| found = find(&b, &spaced, &whole(&b)));
        let bare: Vec<String> = (0..20_000).map(|n| format!("my-notes-{n}.md")).collect();
        let plain = ms(|| drop(find(&b, &bare, &whole(&b))));
        assert!(
            t <= K * plain + 50,
            "find with 20,000 spaced targets took {t} ms, bare ones {plain} ms"
        );
        assert_eq!(
            found
                .iter()
                .filter(|l| l.area.y == 0)
                .map(|l| l.target.as_ref())
                .collect::<Vec<_>>(),
            ["my notes 7.md", "my notes 19999.md"]
        );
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
                ms(|| assert!(find(&b, &long, &whole(&b)).is_empty()))
            };
            let (plain, marks) = (time("a"), time("("));
            assert!(marks < 5 * plain + 50, "with {n} letters noted, 400x100 of ( took {marks} ms, of a {plain} ms");
        }
    }

    /// Review 4: with nothing to find, `find` still built its table of
    /// owners and walked every row, each frame of a board with no links.
    #[test]
    fn find_does_nothing_when_there_is_nothing_to_find() {
        let row = "x".repeat(400);
        let b = buf(&vec![row.as_str(); 100]);
        let areas = vec![(b.area, b.area); 2000];
        let took = ms(|| assert!(find(&b, &[], &areas).is_empty()));
        let walk = ms(|| assert!(find(&b, &strs(&["docs/plan.md"]), &areas).is_empty()));
        // Before, no targets walked the rows as one does.
        assert!(took * 10 <= walk, "400x100 under 2000 panels, no targets: {took} ms, one target {walk} ms");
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
        let on = |x: u16, y: u16| {
            links
                .iter()
                .filter(|l| l.area.contains(ratatui::layout::Position { x, y }))
                .map(|l| l.target.to_string())
                .collect::<Vec<_>>()
        };
        assert!(
            on(x, y).iter().all(|t| t != "https://evil.example/y"),
            "{:?}",
            on(x, y)
        );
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
        let on = |(x, y): (u16, u16)| {
            links
                .iter()
                .filter(|l| l.area.contains(ratatui::layout::Position { x, y }))
                .map(|l| l.target.to_string())
                .collect::<Vec<_>>()
        };
        for word in [
            "https://good.example/1",
            "https://good.example/2",
            "see https",
            "https://good.example/3",
        ] {
            assert_eq!(
                on(at(&rows, word)),
                Vec::<String>::new(),
                "{word}:\n{screen}"
            );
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

    /// Review 4: the inspector underlined a `.md` path, and a click on it did
    /// nothing.
    #[test]
    fn a_md_path_in_the_inspector_opens_the_reader() {
        let dir = scratch("inspector");
        std::fs::write(dir.join("guide.md"), "# Guide").unwrap();
        let open = |dir: &std::path::Path| {
            let mut d = board(dir);
            let (rows, _) = draw(&d);
            click(&mut d, at(&rows, "Guide"));
            press(&mut d, KeyCode::Enter);
            assert!(matches!(d.popup, Some(Popup::Detail { .. })));
            let (rows, _) = draw(&d);
            (d, rows)
        };
        // Its other clicks and keys are as before: a click on its plain text
        // keeps it, Esc or a click outside closes it.
        let (mut d, rows) = open(&dir);
        click(&mut d, at(&rows, "name"));
        assert!(matches!(d.popup, Some(Popup::Detail { .. })), "{}", rows.join("\n"));
        press(&mut d, KeyCode::Esc);
        assert!(d.popup.is_none());
        let (mut d, _) = open(&dir);
        click(&mut d, (0, 23));
        assert!(d.popup.is_none());
        // A path on the board beside it is outside it: a click there closes
        // it, as on any other spot outside.
        std::fs::write(dir.join("plan.md"), "# Plan").unwrap();
        let (mut d, rows) = open(&dir);
        click(&mut d, at(&rows, "plan.md"));
        assert!(d.popup.is_none(), "{}", rows.join("\n"));
        // The path in its body, and the name in its title, open the reader.
        let (_, rows) = open(&dir);
        let spots: Vec<(u16, u16)> = rows.iter().enumerate().flat_map(|(y, r)| r.match_indices("guide.md").map(move |(b, _)| (r[..b].chars().count() as u16, y as u16))).collect();
        assert!(spots.len() >= 2, "{}", rows.join("\n"));
        for spot in spots {
            let (mut d, _) = open(&dir);
            click(&mut d, spot);
            assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "guide.md"), "{spot:?}:\n{}", rows.join("\n"));
        }
    }

    /// Review 4's table: an address glued to another character, or in
    /// capitals, got a label past the rule above.
    #[test]
    fn a_label_with_an_address_anywhere_in_it_links_nowhere_else() {
        let dir = scratch("glued");
        for (src, label) in [
            ("[Docs:https://good.example/x](https://evil.example/y)", true),
            ("[x,https://good.example/x](https://evil.example/y)", true),
            ("[HTTPS://good.example/x](https://evil.example/y)", true),
            ("[go\u{200b}https://good.example/x](https://evil.example/y)", true),
            // Review 5: a zero-width character inside the scheme.
            ("[ht\u{200b}tps://good.example/x](https://evil.example/y)", true),
            ("[https:\u{200b}//good.example/x](https://evil.example/y)", true),
            ("[https:/\u{2060}/good.example/x](https://evil.example/y)", true),
            ("[h\u{ad}ttps://good.example/x](https://evil.example/y)", true),
            ("[see:a.md](b.md)", false),
            ("[A.MD](b.md)", false),
            ("[a.md/](b.md)", false),
            ("[dir/a.md](b.md)", false),
            // Review 6: a zero-width character inside a `.md` word.
            ("[a.m\u{200b}d](b.md)", false),
            ("[a.\u{200b}md](b.md)", false),
            ("[see a.m\u{200b}d](b.md)", false),
            ("[a.m\u{2060}d](b.md)", false),
            ("[a\u{feff}.md](b.md)", false),
        ] {
            let d = text_board(&dir, &format!("Q {src} end"));
            let (rows, b) = draw_at(&d, 120, 10);
            let screen = rows.join("\n");
            let (x, y) = at(&rows, "Q ");
            let (x, y) = (x + 2, y);
            let on: Vec<String> = d
                .links
                .borrow()
                .iter()
                .filter(|l| l.area.contains(ratatui::layout::Position { x, y }))
                .map(|l| l.target.to_string())
                .collect();
            assert_eq!(on, Vec::<String>::new(), "{src}:\n{screen}");
            assert!(!b[(x, y)].modifier.contains(Modifier::UNDERLINED), "{src}:\n{screen}");
            if label {
                let (x, y) = at(&rows, "https://evil.example/y");
                assert!(d.links.borrow().iter().any(|l| l.area.contains(ratatui::layout::Position { x, y })), "the address itself still links:\n{screen}");
            }
        }
        // Words with no address still link.
        let d = text_board(&dir, "Q [the http notes](https://good.example/x) end");
        let (rows, _) = draw_at(&d, 120, 10);
        let (x, y) = at(&rows, "the http");
        assert!(d.links.borrow().iter().any(|l| l.area.contains(ratatui::layout::Position { x, y })), "{}", rows.join("\n"));
    }

    thread_local! {
        /// How many times this thread asked `md_at`.
        pub(super) static MD_AT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// Review 4's nit: a press asked `md_at` twice.
    #[test]
    fn a_press_looks_for_a_link_once() {
        let dir = scratch("once");
        std::fs::write(dir.join("plan.md"), "# Plan").unwrap();
        for word in ["the plan", "Also"] {
            let mut d = board(&dir);
            let (rows, _) = draw(&d);
            MD_AT.with(|n| n.set(0));
            click(&mut d, at(&rows, word));
            assert_eq!(MD_AT.with(|n| n.get()), 1, "{word}");
        }
    }

    /// A board of one text panel holding `text`, in `dir`.
    fn text_board(dir: &std::path::Path, text: &str) -> Dash {
        let spec = format!("title = \"P\"\n[[panel]]\ntitle = \"Text\"\nkind = \"text\"\ntext = '''\n{text}\n'''\n");
        let mut dash = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        dash.dir = dir.to_path_buf();
        Dash::new(dash, Palette::preset(Preset::Terminal), vec![])
    }

    #[test]
    fn a_recorded_url_must_end_at_the_visible_word_boundary() {
        let dir = scratch("recorded-word-end");
        let d = text_board(&dir, "<https://x.test>.example");
        d.hold_still();
        let (rows, mut buf) = draw_at(&d, 60, 14);
        let start = at(&rows, "https://x.test.example");
        d.hyperlink(&mut buf);
        assert_eq!(buf[start].symbol(), "h");
    }

    #[test]
    fn a_wrapped_url_must_end_at_the_visible_word_boundary() {
        let dir = scratch("wrapped-word-end");
        let d = text_board(&dir, "<https://x.test/abcdefghijklmnopqrstuvwx>.example");
        d.hold_still();
        let (rows, mut buf) = draw_at(&d, 36, 14);
        let first = at(&rows, "https://x.test/abcdefghijklmnopqrs");
        let last = at(&rows, "tuvwx.example");
        assert_eq!(last.1, first.1 + 1);
        d.hyperlink(&mut buf);
        assert!(
            buf.content()
                .iter()
                .all(|cell| !cell.symbol().contains("\x1b]8")),
            "{:?}",
            buf[first].symbol()
        );
    }

    #[test]
    fn hover_leaves_the_filter_menu_and_its_options_intact() {
        let dir = scratch("hover-filter-menu");
        let target = format!("https://x.test/{}", "a".repeat(105));
        let spec = format!(
            r#"title = "P"
[[filter]]
id = "region"
title = "Region"
options = ["all", "north", "south"]
[[source]]
id = "data"
file = "{{filter.region}}.json"
[[panel]]
title = "Text"
kind = "text"
text = "0123456789012345678901234 [Guide]({target})"
"#
        );
        let mut d = spec_board(&dir, &spec, "[]");
        d.hold_still();
        press(&mut d, KeyCode::Char('f'));
        let (before, _) = draw_at(&d, 40, 7);
        let hits = d.hits.borrow().clone();
        let guide = at(&before, "Guide");
        assert_eq!(guide, (27, 2));
        for (index, option) in ["all", "north", "south"].into_iter().enumerate() {
            let (x, y) = at(&before, option);
            assert_eq!(d.hit_at(x, y), Some(Hit::FilterOption(0, index)));
        }
        d.mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: guide.0,
            row: guide.1,
            modifiers: KeyModifiers::NONE,
        });
        let (after, mut buf) = draw_at(&d, 40, 7);
        assert_eq!(after, before);
        assert_eq!(*d.hits.borrow(), hits);
        d.hyperlink(&mut buf);
        for x in guide.0..guide.0 + 5 {
            let cell = &buf[(x, guide.1)];
            assert!(!cell.symbol().contains("\x1b]8"));
            assert!(!cell.modifier.contains(Modifier::UNDERLINED));
        }

        press(&mut d, KeyCode::Esc);
        let (_, mut buf) = draw_at(&d, 40, 7);
        d.hyperlink(&mut buf);
        assert!(buf[guide].symbol().contains(&target));
    }

    /// Review 4: a label with no address, at the end of a row, was taken for
    /// the wrapped label of an empty-labelled address on the row below.
    #[test]
    fn a_label_with_an_empty_address_is_plain_text() {
        let dir = scratch("empty-url");
        // Review 5: a label equal to an address that is neither web nor
        // `.md`, a `<…>` that is no valid address, and labels whose click
        // does nothing are plain too.
        for (first, word) in [
            ("[official release notes at good.example]()", "official"),
            ("[good.example](good.example)", "good.example"),
            ("<https://good.example/release notes>", "https://good"),
            ("<https://good.example/\u{e9}>", "https://good"),
            ("[good.example](#)", "good.example"),
            ("[good.example]( )", "good.example"),
            ("[good.example](mailto:a@good.example)", "good.example"),
        ] {
            for next in ["[](https://evil.example/y)", "[](evil.md)", "[x](https://evil.example/y)"] {
                let text = format!("Open the {first}\n{next}");
                for w in 30..=90 {
                    let d = text_board(&dir, &text);
                    let (rows, b) = draw_at(&d, w, 10);
                    let screen = rows.join("\n");
                    let (x, y) = at(&rows, word);
                    assert!(!b[(x, y)].modifier.contains(Modifier::UNDERLINED), "{first} {w} wide:\n{screen}");
                    for l in d.links.borrow().iter() {
                        let row: Vec<char> = rows[l.area.y as usize].chars().collect();
                        let drawn: String = row.iter().skip(l.area.x as usize).take(l.area.width as usize).collect();
                        // x is the next line's own label.
                        let own_x = drawn == "x"
                            && (l.label_only || row.get(l.area.right() as usize + 1) == Some(&'‹'));
                        assert!(
                            drawn == l.target.as_ref() || own_x,
                            "{first} {w} wide, a label tied to an address:\n{screen}"
                        );
                    }
                }
            }
        }
    }

    /// Review 6: a `#` heading is underlined, and was taken for the wrapped
    /// label of an empty-labelled address on the next line.
    #[test]
    fn a_heading_is_never_the_label_of_an_address_with_none() {
        let dir = scratch("heading");
        let rows = [
            ("# good.example", "https://evil.example/y", 20..=60),
            ("# Release notes at good.example", "https://evil.example/y", 20..=60),
            ("# good.example", "evil.md", 16..=40),
        ];
        // Review 7: a label of zero-width characters is drawn as none.
        let labels = ["", "\u{200b}", "\u{feff}", "\u{2060}", "\u{200d}\u{200b}"];
        for (label, (head, addr, widths)) in labels.iter().flat_map(|l| rows.clone().map(|r| (l, r))) {
            let text = format!("{head}\n[{label}]({addr})");
            for w in widths {
                let d = text_board(&dir, &text);
                let (rows, _) = draw_at(&d, w, 10);
                let screen = rows.join("\n");
                let (_, head) = at(&rows, "good.example");
                assert!(d.links.borrow().iter().all(|l| l.area.y != head), "{label:?}, {w} wide, the heading links:\n{screen}");
                let Some(whole) = ["https://evil.example/y", "evil.md"].into_iter().find(|t| screen.contains(t)) else { continue };
                let (x, y) = at(&rows, whole);
                assert!(d.links.borrow().iter().any(|l| l.area.contains(ratatui::layout::Position { x, y })), "the address still links, {w} wide:\n{screen}");
            }
        }
    }

    #[test]
    fn underscore_and_star_open_a_link_only_at_the_start_of_a_word() {
        let row = "weekly_report.md x*report.md *report.md* _report.md_ __report.md (_report.md_)";
        let b = buf(&[row]);
        let xs: Vec<u16> = find(&b, &strs(&["report.md"]), &whole(&b)).iter().map(|l| l.area.x).collect();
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
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        d.interactive = false; // Exercise the visible web label and address.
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
                let web = d.links.borrow().iter().any(|l| {
                    l.target.as_ref() == "https://github.com/vib-z/faceplate/releases"
                        && l.area.contains(ratatui::layout::Position { x, y })
                });
                assert_eq!(
                    web, whole,
                    "{w} columns, {word} of the web label:\n{screen}"
                );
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
        let found = find(&b, &strs(&["https://x.dev/a"]), &boxed(&b));
        assert_eq!(found.iter().map(|l| l.area).collect::<Vec<_>>(), [Rect::new(2, 1, 15, 1)]);
        // Wrapped: the label fills the row, and the address cannot fit after it.
        let mut b = buf(&["│a long label here   │", "│‹https://x.dev/a›   │"]);
        for x in 1..18 {
            b[(x, 0)].modifier.insert(Modifier::UNDERLINED);
        }
        let found = find(&b, &strs(&["https://x.dev/a"]), &boxed(&b));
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

    /// Review 4: with minimal chrome hidden, a panel's box is blank, so a
    /// label's rows ran on into the panel beside it.
    #[test]
    fn a_label_is_sought_only_in_its_own_panel() {
        // Two panels side by side, their boxes hidden: blank cells.
        let (left, right) = (Rect::new(0, 0, 20, 3), Rect::new(20, 0, 20, 3));
        let inset = |r: Rect| Rect { x: r.x + 1, width: r.width - 2, ..r };
        let two = [(left, inset(left)), (right, inset(right))];
        let mut b = buf(&[&format!(" notes in the long{}the plan here  ", " ".repeat(7)), " text are these", " ‹a.md›"]);
        // A label in the right panel, at the end of the row above the address.
        underline(&mut b, 0, 25..38);
        underline(&mut b, 1, 1..15);
        let at: Vec<Rect> = find(&b, &strs(&["a.md"]), &two).iter().map(|l| l.area).collect();
        assert_eq!(at, [Rect::new(2, 2, 4, 1), Rect::new(1, 1, 14, 1)], "the label is the left panel's, never the plan");

    }

    /// Review 4: the row above ran on into the next panel, so underlined
    /// text at its end, such as another link's label, became this label.
    #[test]
    fn underlined_text_outside_the_addresss_panel_is_never_its_label() {
        let (left, right) = (Rect::new(0, 0, 20, 3), Rect::new(20, 0, 20, 3));
        let inset = |r: Rect| Rect { x: r.x + 1, width: r.width - 2, ..r };
        let two = [(left, inset(left)), (right, inset(right))];
        // The address would have fit on the row above in its own panel: no
        // label, and never the plan beside it.
        let mut b = buf(&["", &format!(" short{}the plan here  ", " ".repeat(19)), " ‹a.md›"]);
        underline(&mut b, 1, 1..6);
        underline(&mut b, 1, 25..38);
        let at: Vec<Rect> = find(&b, &strs(&["a.md"]), &two).iter().map(|l| l.area).collect();
        assert_eq!(at, [Rect::new(2, 2, 4, 1)]);

        // A row outside any panel (a header) never supplies a label.
        let mut b = buf(&["the header here, all of it", " ‹a.md›"]);
        underline(&mut b, 0, 0..26);
        let body = Rect::new(0, 1, 26, 1);
        let at: Vec<Rect> = find(&b, &strs(&["a.md"]), &[(body, inset(body))]).iter().map(|l| l.area).collect();
        assert_eq!(at, [Rect::new(2, 1, 4, 1)]);

        // Nor does a popup's row over the panel.
        let mut b = buf(&["", " the popup's own link here   ", " ‹a.md›"]);
        underline(&mut b, 1, 1..26);
        let (panel, popup) = (Rect::new(0, 0, 30, 3), Rect::new(0, 0, 30, 2));
        let at: Vec<Rect> = find(&b, &strs(&["a.md"]), &[(panel, inset(panel)), (popup, popup)]).iter().map(|l| l.area).collect();
        assert_eq!(at, [Rect::new(2, 2, 4, 1)]);
    }

    /// A full-width panel whose box is hidden: the row's room ends at the
    /// panel's text, not at the blank box column after it.
    #[test]
    fn a_full_width_label_links_with_its_box_hidden_or_shown() {
        for edge in [" ", "│"] {
            // 20 columns of text; the label leaves 6, and `‹a.md›` needs 7.
            let mut b = buf(&[&format!("{edge}the long label{}{edge}", " ".repeat(6)), &format!("{edge}‹a.md›{}{edge}", " ".repeat(14))]);
            underline(&mut b, 0, 1..15);
            let at: Vec<Rect> = find(&b, &strs(&["a.md"]), &boxed(&b)).iter().map(|l| l.area).collect();
            assert_eq!(at, [Rect::new(2, 1, 4, 1), Rect::new(1, 0, 14, 1)], "box {edge:?}");
        }
    }

    /// Review 4's board: `the notes` / `‹notes.md›` wraps in the left of two
    /// panels. It links with the chrome shown and with it hidden.
    #[test]
    fn a_wrapped_label_links_in_a_panel_beside_another_with_chrome_hidden_or_shown() {
        let dir = scratch("beside");
        std::fs::write(dir.join("notes.md"), "# Notes").unwrap();
        let spec = r#"
title = "Beside"
[[panel]]
title = "Text"
kind = "text"
text = """
Go [https://good.example/x](https://evil.example/y) or [a.md](b.md), or [the notes](notes.md).
"""
[[panel]]
title = "Other"
kind = "text"
text = """
Some words here, then [the plan](plan.md) and [more](more.md) to fill the rows.
"""
"#;
        for chrome in [crate::dash::spec::Chrome::Always, crate::dash::spec::Chrome::Minimal] {
            let mut wrapped = 0;
            for w in 100..=180 {
                let mut dash = crate::dash::spec::Dashboard::parse(spec).unwrap();
                dash.dir = dir.to_path_buf();
                dash.chrome = chrome;
                let d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
                d.clock.set(super::super::motion::Clock { pinned: Some(1000), ..d.clock.get() });
                let (rows, _) = draw_at(&d, w, 20);
                let screen = rows.join("\n");
                if chrome == crate::dash::spec::Chrome::Minimal {
                    assert!(!screen.contains('│'), "the boxes hide:\n{screen}");
                }
                let whole = screen.contains("‹notes.md›");
                // The label's word `notes`, not the path's.
                let (x, y) = rows
                    .iter()
                    .enumerate()
                    .find_map(|(y, r)| r.match_indices("notes").find(|(b, _)| !r[b + 5..].starts_with(".md")).map(|(b, _)| (r[..b].chars().count() as u16, y as u16)))
                    .unwrap_or_else(|| panic!("{screen}"));
                if whole && !rows[y as usize].contains("‹notes.md›") {
                    wrapped += 1;
                }
                assert_eq!(d.md_at(x, y).as_deref(), whole.then_some("notes.md"), "{chrome:?} at {w}:\n{screen}");
                // The panels sit side by side, and nothing in the other links to notes.md.
                let (other, top) = at(&rows, "Some words");
                assert!(other > 0 && top <= y, "{chrome:?} at {w}:\n{screen}");
                assert!(
                    d.links
                        .borrow()
                        .iter()
                        .filter(|l| l.target.as_ref() == "notes.md")
                        .all(|l| l.area.x < other),
                    "{chrome:?} at {w}:\n{screen}"
                );
            }
            assert!(wrapped > 0, "{chrome:?}: some width wraps the label away from its address");
        }
    }

    fn find(buf: &Buffer, targets: &[String], areas: &[(Rect, Rect)]) -> Vec<Link> {
        super::find(buf, targets, areas, &[], vec![])
    }

    fn find_wrapped(
        buf: &Buffer,
        targets: &[String],
        areas: &[(Rect, Rect)],
        start: (u16, u16),
        left: u16,
        width: u16,
    ) -> Vec<Link> {
        let target = &targets[0];
        let (mut x, mut y) = start;
        let mut remaining = target.len();
        let mut parts = vec![];
        while remaining > 0 {
            let count = remaining.min(usize::from(left + width - x)) as u16;
            parts.push(Rect::new(x, y, count, 1));
            remaining -= usize::from(count);
            x = left;
            y += 1;
        }
        let address = Address {
            target: target.clone(),
            parts,
            complete: true,
        };
        super::find(buf, targets, areas, &[(0, address)], vec![])
    }

    const WRAPPED_WEB: &str = "https://x.test/a-long-address";

    #[test]
    fn wrapped_web_cells_and_label_share_the_full_osc8_target() {
        let mut b = buf(&[
            "│Guide ‹https://x.│",
            "│test/a-long-addre│",
            "│ss›              │",
        ]);
        underline(&mut b, 0, 1..6);
        let links = find_wrapped(&b, &strs(&[WRAPPED_WEB]), &boxed(&b), (8, 0), 1, 17);
        hyperlink(&mut b, &links);
        let mut ids = std::collections::HashSet::new();
        for (y, cells) in [(0, 1..6), (0, 8..18), (1, 1..18), (2, 1..3)] {
            for x in cells {
                let symbol = b[(x, y)].symbol();
                let (id, rest) = symbol
                    .strip_prefix("\x1b]8;id=")
                    .and_then(|s| s.split_once(';'))
                    .unwrap_or_else(|| panic!("missing OSC 8 at ({x}, {y}): {symbol:?}"));
                assert!(
                    rest.starts_with(&format!("{WRAPPED_WEB}\x1b\\")),
                    "{symbol:?}"
                );
                ids.insert(id);
            }
        }
        assert_eq!(ids.len(), 1);
    }

    #[test]
    fn wrapping_requires_exact_adjacent_cells_including_the_text_edges() {
        let target = strs(&[WRAPPED_WEB]);
        for rows in [
            ["https://x.test/a-", "long-addrexs"],
            ["https://x.test/a-", " long-address"],
            ["https://x.test/a- ", "long-address"],
            ["https://x.test/a-", "long-address-tail"],
            ["https://x.test/a-", "long-address"],
        ] {
            let b = buf(&rows);
            let mut area = b.area;
            if rows[1].ends_with("-tail") {
                area.width = rows[1].len() as u16 - 6;
            }
            let found = find_wrapped(
                &b,
                &target,
                &[(area, area)],
                (0, 0),
                0,
                rows[0].len() as u16,
            );
            if rows[1] == "long-address" && !rows[0].ends_with(' ') {
                assert_eq!(found.len(), 2, "exact continuation: {rows:?}");
            } else {
                assert!(found.is_empty(), "invalid continuation: {rows:?} {found:?}");
            }
        }
    }

    #[test]
    fn a_web_wrap_cannot_cross_panels_or_an_overlay() {
        let b = buf(&["https://x.test/a-", "long-address"]);
        let targets = strs(&[WRAPPED_WEB]);
        let a = b.area;
        let top = Rect { height: 1, ..a };
        let bottom = Rect {
            y: 1,
            height: 1,
            ..a
        };
        assert!(
            find_wrapped(&b, &targets, &[(top, top), (bottom, bottom)], (0, 0), 0, 17).is_empty()
        );
        for popup in [Rect::new(0, 1, 1, 1), Rect::new(16, 0, 1, 1)] {
            assert!(
                find_wrapped(&b, &targets, &[(a, a), (popup, popup)], (0, 0), 0, 17).is_empty()
            );
        }
        assert_eq!(
            find_wrapped(&b, &targets, &whole(&b), (0, 0), 0, 17).len(),
            2,
            "one unobscured panel"
        );
    }

    #[test]
    fn an_invalid_record_reserves_the_cells_its_box_still_owns() {
        const PREFIX: &str = "https://x.test/a-";
        let b = buf(&[PREFIX, "long-address"]);
        let bounds = b.area;
        let first_row = Rect::new(0, 0, bounds.width, 1);
        let text = Rect::new(0, 1, bounds.width, 1);
        let targets = strs(&[WRAPPED_WEB, PREFIX]);
        let areas = [(bounds, text)];
        assert!(
            find(&b, &targets, &areas)
                .iter()
                .any(|link| link.target.as_ref() == PREFIX)
        );
        let found = find_wrapped(&b, &targets, &areas, (0, 0), 0, bounds.width);
        assert!(
            found.is_empty(),
            "fallback linked an invalid record: {found:?}"
        );

        let covered = [(bounds, text), (first_row, first_row)];
        let found = find_wrapped(&b, &targets, &covered, (0, 0), 0, bounds.width);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].target.as_ref(), PREFIX);
    }

    #[test]
    fn md_paths_still_need_one_row_when_web_addresses_wrap() {
        let b = buf(&[
            "https://x.test/a-",
            "long-address",
            "notes/long-files-",
            "name.md",
        ]);
        let found = find_wrapped(
            &b,
            &strs(&[WRAPPED_WEB, "notes/long-files-name.md"]),
            &whole(&b),
            (0, 0),
            0,
            17,
        );
        assert!(found.iter().all(|l| !is_md(&l.target)));
        assert_eq!(found.len(), 2, "only the web address spans rows");
    }

    fn hard_break_keeps_its_own_address(separator: &str) {
        let dir = scratch(&format!("hard-break-{}", separator.len()));
        let address = format!("https://x.test/{}", "a".repeat(43));
        let longer = format!("{address}/tail");
        let d = text_board(&dir, &format!("{address}\n/tail{separator}<{longer}>"));
        d.hold_still();
        let (rows, mut b) = draw_at(&d, 60, 14);
        let (x, y) = at(&rows, &address);
        d.hyperlink(&mut b);
        for col in x..x + 58 {
            let cell = b[(col, y)].symbol();
            assert!(cell.contains(&format!(";{address}\x1b\\")), "{cell:?}");
        }
        let tail = at(&rows, "/tail");
        assert!(!b[tail].symbol().contains("\x1b]8"));
        // The same board also draws the actual long address across a soft
        // wrap. Its first row is identical to the stand-alone address.
        let (long_x, long_y) = rows
            .iter()
            .enumerate()
            .skip(y as usize + 1)
            .find_map(|(row, line)| line.find(&address).map(|col| (col as u16, row as u16)))
            .expect("long address is drawn below the short one");
        assert!(
            b[(long_x, long_y)]
                .symbol()
                .contains(&format!(";{longer}\x1b\\"))
        );
        assert!(
            b[(long_x, long_y + 1)]
                .symbol()
                .contains(&format!(";{longer}\x1b\\"))
        );
    }

    #[test]
    fn hard_break_with_a_later_copy_of_the_longer_target() {
        hard_break_keeps_its_own_address("\n\n");
    }

    #[test]
    fn hard_break_without_a_blank_line() {
        hard_break_keeps_its_own_address("\n");
    }

    #[test]
    fn unrelated_web_prefixes_do_not_rescan_a_tall_buffer() {
        let b = buf(&["https://x.test/aaaaa"; 1_000]);
        assert_eq!(b.area, Rect::new(0, 0, 20, 1_000));
        let target = [format!("https://x.test/{}", "b".repeat(19_985))];
        let start = std::time::Instant::now();
        assert!(find_wrapped(&b, &target, &whole(&b), (0, 0), 0, 20).is_empty());
        assert!(
            start.elapsed() < std::time::Duration::from_millis(250),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn obscured_address_does_not_link_to_its_shorter_prefix() {
        let rows = [
            "https://x.test/aaaaa",
            "b...................",
            "....................",
            "z",
        ];
        let b = buf(&rows);
        assert_eq!(b.area, Rect::new(0, 0, 20, 4));
        let popup = Rect::new(0, 3, 1, 1);
        let targets = [rows.concat(), "https://x.test/aaaaab".into()];
        let found = find_wrapped(
            &b,
            &targets,
            &[(b.area, b.area), (popup, popup)],
            (0, 0),
            0,
            20,
        );
        assert!(found.is_empty(), "{found:?}");

        // An independently noted copy of the first row can link elsewhere.
        // Inside the obscured run it is still only a fragment.
        let targets = [rows.concat(), rows[0].into()];
        let found = find_wrapped(
            &b,
            &targets,
            &[(b.area, b.area), (popup, popup)],
            (0, 0),
            0,
            20,
        );
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn repeated_web_prefixes_do_not_rescan_a_tall_buffer() {
        let row = "https://x.test/aaaaa";
        let b = buf(&[row; 1_000]);
        assert_eq!(b.area, Rect::new(0, 0, 20, 1_000));
        let target = [format!("{}z", row.repeat(1_000))];
        let start = std::time::Instant::now();
        assert!(find_wrapped(&b, &target, &whole(&b), (0, 0), 0, 20).is_empty());
        assert!(
            start.elapsed() < std::time::Duration::from_millis(250),
            "{:?}",
            start.elapsed()
        );
    }

    fn invisible_label_shows_its_address(c: char) {
        let dir = scratch(&format!("invisible-label-{}", u32::from(c)));
        let target = "https://x.test/hidden";
        let d = text_board(&dir, &format!("[Re{c}port]({target})"));
        d.hold_still();
        let (rows, mut b) = draw_at(&d, 60, 14);
        let (x, y) = at(&rows, "Re");
        d.hyperlink(&mut b);
        assert!(
            rows[y as usize].contains(&format!("‹{target}›")),
            "{rows:?}"
        );
        for col in x..x + 6 {
            assert!(!b[(col, y)].symbol().contains("\x1b]8"), "{rows:?}");
        }
    }

    #[test]
    fn bidi_control_in_a_label_keeps_the_address_visible() {
        invisible_label_shows_its_address('\u{202e}');
    }

    #[test]
    fn zero_width_character_in_a_label_keeps_the_address_visible() {
        invisible_label_shows_its_address('\u{200b}');
    }

    fn address_is_drawn(target: &str) {
        let dir = scratch(&format!("visible-address-{}", target.len()));
        let d = text_board(&dir, &format!("[Account]({target})"));
        d.hold_still();
        let (rows, _) = draw_at(&d, 60, 14);
        let screen: String = rows
            .iter()
            .flat_map(|row| row.chars().filter(|&c| c != ' '))
            .collect();
        assert!(screen.contains(&format!("‹{target}›")), "{rows:?}");
        assert!(d.links.borrow().iter().all(|l| !l.label_only));
    }

    #[test]
    fn authority_with_user_info_keeps_the_address_visible() {
        address_is_drawn(
            "https://accounts.example.testaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa@other.test/path",
        );
        let dir = scratch("authority-shape");
        let mut mismatches = Vec::new();
        for (target, hides) in [
            ("https:///account.test@example.com/runbook", false),
            (r"https://a.test\@b.test/", false),
            (r"https://a.test\b.test/", false),
            ("https://a%40b.test/", false),
            ("https://[::1]/", false),
            ("https://:80/", false),
            ("https://a.test:/", false),
            ("https://a.test:123456/", false),
            ("https://a.test:abc/", false),
            ("https://a_b.test/", false),
            ("HTTPS://example.com/ok", true),
            ("hTtP://A-1.test", true),
            ("https://a.test:1", true),
            ("https://a.test:12345?q=@value", true),
            ("https://a.test#fragment", true),
        ] {
            let d = text_board(&dir, &format!("[Account]({target})"));
            d.hold_still();
            let (rows, mut b) = draw_at(&d, 60, 14);
            let inline = rows.join("\n").contains(&format!("‹{target}›"));
            let pos = at(&rows, "Account");
            d.hyperlink(&mut b);
            let label_only = d.links.borrow().iter().any(|l| l.label_only);
            let linked = b[pos].symbol().contains(&format!(";{target}\x1b\\"));
            if (inline, label_only) != (!hides, hides) || (hides && !linked) {
                mismatches.push((target, inline, label_only, linked, hides));
            }
        }
        assert!(
            mismatches.is_empty(),
            "(target, inline, label-only, linked label, should hide): {mismatches:#?}"
        );
    }

    #[test]
    fn an_address_of_121_characters_stays_visible() {
        let target = format!("https://x.test/{}", "a".repeat(106));
        assert_eq!(target.len(), 121);
        address_is_drawn(&target);
    }

    fn hover_guide(d: &mut Dash, width: u16) {
        d.hold_still();
        let (rows, _) = draw_at(d, width, 14);
        hover_at(d, at(&rows, "Guide"));
    }

    fn hover_at(d: &mut Dash, (column, row): (u16, u16)) {
        let moved = crossterm::event::Event::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        });
        d.batch_with(&[moved], std::time::Instant::now(), &mut |_, _| true);
    }

    async fn check_markdown_destinations(from_file: bool) {
        let dir = scratch(if from_file {
            "markdown-destinations-file"
        } else {
            "markdown-destinations-authored"
        });
        let mut failures = Vec::new();
        for (source, destination, clickable) in [
            (
                "[Guide](https://example.com/wiki/Plan_(v2))",
                Some("https://example.com/wiki/Plan_(v2)"),
                true,
            ),
            (
                r"[Guide](https://example.com/a_\(b\))",
                Some(r"https://example.com/a_\(b\)"),
                false,
            ),
            (
                "[Guide](https://example.com/search?a=1&amp;b=2)",
                Some("https://example.com/search?a=1&amp;b=2"),
                false,
            ),
            (
                "[Guide](<https://example.com/a>)",
                Some("https://example.com/a"),
                false,
            ),
            (
                r#"[Guide](https://example.com/a "title")"#,
                Some(r#"https://example.com/a "title""#),
                false,
            ),
            (
                r#"[Guide](<https://example.com/a> "title")"#,
                Some(r#"<https://example.com/a> "title""#),
                false,
            ),
            (
                "[Guide]( https://example.com/a )",
                Some("https://example.com/a"),
                false,
            ),
            (
                "[Guide](<https://example.com/a b>)",
                Some("https://example.com/a b"),
                false,
            ),
            ("[Guide](https://example.com/a_(b)", None, false),
            ("[Guide](<https://example.com/a)", None, false),
            ("[Guide](https://example.com/a", None, false),
            (
                "[Guide](https://example.com/a https://example.com/b",
                None,
                false,
            ),
        ] {
            let mut d = if from_file {
                std::fs::write(dir.join("notes.md"), source).unwrap();
                let mut board = spec_board(
                    &dir,
                    "title = \"Links\"\n[[source]]\nid = \"notes\"\nfile = \"notes.md\"\n\
                     [[panel]]\ntitle = \"Notes\"\nkind = \"text\"\nsource = \"notes\"",
                    "",
                );
                let result = crate::dash::fetch_local(&board.dash.sources[0], &dir)
                    .await
                    .unwrap();
                board.set_fetched(0, crate::dash::Fetched { at: 1, result });
                board
            } else {
                let spec = format!(
                    "title = \"Links\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\ntext = '{source}'"
                );
                spec_board(&dir, &spec, "")
            };
            let hidden = clickable && !from_file;
            let expected_text = match destination {
                Some(_) if hidden => "Guide".to_owned(),
                Some(url) => format!("Guide ‹{url}›"),
                None => source.to_owned(),
            };
            let (rows, mut buf) = draw_at(&d, 60, 14);
            let (x, y) = at(&rows, "Guide");
            let drawn = rows[y as usize].trim_matches('│').trim();
            d.hyperlink(&mut buf);
            let target = |symbol: &str| {
                symbol
                    .strip_prefix("\x1b]8;id=")
                    .and_then(|osc| osc.split_once(';'))
                    .and_then(|(_, osc)| osc.split_once("\x1b\\"))
                    .map(|(url, _)| url.to_owned())
            };
            let linked: Vec<_> = (0..60)
                .filter_map(|col| target(buf[(col, y)].symbol()).map(|url| (col, url)))
                .collect();
            let mut expected_links = Vec::new();
            if let Some(url) = destination.filter(|_| clickable) {
                expected_links.extend((x..x + 5).map(|col| (col, url.to_owned())));
                if from_file {
                    let start = x + 7;
                    expected_links
                        .extend((start..start + url.len() as u16).map(|col| (col, url.to_owned())));
                }
            }
            hover_guide(&mut d, 60);
            let hovered = draw_at(&d, 60, 14).0;
            let expected_footer = if hidden {
                destination.unwrap()
            } else {
                rows[13].trim()
            };
            let address_footer = (!hidden).then(|| {
                hover_at(&mut d, (x + 7, y));
                draw_at(&d, 60, 14).0[13].trim().to_owned()
            });
            if drawn != expected_text
                || linked != expected_links
                || hovered[13].trim() != expected_footer
                || address_footer
                    .as_deref()
                    .is_some_and(|footer| footer != expected_footer)
            {
                failures.push((
                    source,
                    drawn.to_owned(),
                    linked
                        .iter()
                        .map(|(_, url)| url.as_str())
                        .collect::<std::collections::BTreeSet<_>>()
                        .into_iter()
                        .map(str::to_owned)
                        .collect::<Vec<_>>(),
                    linked.len(),
                    hovered[13].trim().to_owned(),
                    address_footer,
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "(source, drawn, OSC 8 targets, linked cells, label footer, address footer): {failures:#?}"
        );
    }

    #[tokio::test]
    async fn complete_markdown_destinations_in_authored_text() {
        check_markdown_destinations(false).await;
    }

    #[tokio::test]
    async fn complete_markdown_destinations_in_file_text() {
        check_markdown_destinations(true).await;
    }

    fn check_team_plan_link(d: &mut Dash) {
        let (rows, mut buf) = draw_at(d, 60, 14);
        let filename = at(&rows, "Team Plan.md");
        let y = filename.1;
        d.hyperlink(&mut buf);
        assert!((0..60).all(|x| !buf[(x, y)].symbol().contains("\x1b]8")));
        hover_at(d, filename);
        assert_eq!(draw_at(d, 60, 14).0[13], rows[13]);
        let target = d.links.borrow().iter().find_map(|link| {
            link.area
                .contains(ratatui::layout::Position::new(filename.0, y))
                .then(|| link.target.clone())
        });
        click(d, filename);
        let (opened, _) = draw_at(d, 60, 14);
        assert!(
            matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "Team Plan.md"),
            "row: {:?}, target: {target:?}, popup: {:?}",
            rows[y as usize],
            d.popup
        );
        assert_eq!(target.as_deref(), Some("Team Plan.md"));
        assert!(
            rows[y as usize].contains("Guide ‹Team Plan.md›"),
            "{rows:?}"
        );
        assert!(opened.iter().any(|row| row.contains("Team plan body")));
    }

    #[test]
    fn a_board_markdown_link_opens_a_path_with_spaces() {
        let dir = scratch("markdown-space-board");
        std::fs::write(dir.join("Team Plan.md"), "Team plan body").unwrap();
        let mut d = spec_board(
            &dir,
            "title = \"Links\"\n[[panel]]\ntitle = \"Notes\"\nkind = \"text\"\ntext = '[Guide](Team Plan.md)'",
            "",
        );
        check_team_plan_link(&mut d);
    }

    #[test]
    fn a_reader_markdown_link_opens_a_path_with_spaces() {
        let dir = scratch("markdown-space-reader");
        std::fs::write(dir.join("Team Plan.md"), "Team plan body").unwrap();
        std::fs::write(dir.join("Start.md"), "[Guide](Team Plan.md)").unwrap();
        let mut d = text_board(&dir, "[Start](Start.md)");
        d.hold_still();
        let (rows, _) = draw_at(&d, 60, 14);
        click(&mut d, at(&rows, "Start.md"));
        assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "Start.md"));
        check_team_plan_link(&mut d);
    }

    #[test]
    fn complete_markdown_destinations_open_local_paths_in_the_reader() {
        let dir = scratch("markdown-destinations-reader");
        std::fs::write(dir.join("Plan_(v2).md"), "[Appendix](Appendix_(v2).md)").unwrap();
        std::fs::write(dir.join("Appendix_(v2).md"), "Appendix body").unwrap();
        let mut d = text_board(&dir, "[Guide](Plan_(v2).md)");
        d.hold_still();
        let (rows, _) = draw_at(&d, 60, 14);
        click(&mut d, at(&rows, "Plan_(v2).md"));
        assert!(matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "Plan_(v2).md"));
        let (rows, _) = draw_at(&d, 60, 14);
        click(&mut d, at(&rows, "Appendix_(v2).md"));
        assert!(
            matches!(&d.popup, Some(Popup::Reader { title, .. }) if title == "Appendix_(v2).md")
        );
    }

    #[test]
    fn complete_markdown_destinations_in_changelog_notes() {
        let dir = scratch("markdown-destinations-changelog");
        let spec = "title = \"Links\"\n[[source]]\nid = \"releases\"\nfile = \"releases.json\"\n\
                    [[panel]]\ntitle = \"Releases\"\nkind = \"changelog\"\nsource = \"releases\"";
        let d = spec_board(
            &dir,
            spec,
            r#"[{"version":"v2","title":"Release","body":"[Guide](https://example.com/wiki/Plan_(v2))"}]"#,
        );
        let (rows, mut buf) = draw_at(&d, 60, 14);
        let (x, y) = at(&rows, "Guide");
        d.hyperlink(&mut buf);
        for col in x..x + 5 {
            assert!(
                buf[(col, y)]
                    .symbol()
                    .contains(";https://example.com/wiki/Plan_(v2)\x1b\\")
            );
        }
        assert!(
            rows[y as usize].contains("Guide ‹https://example.com/wiki/Plan_(v2)›"),
            "{rows:?}"
        );
    }

    #[test]
    fn complete_markdown_destinations_cannot_link_an_unfinished_copy() {
        let dir = scratch("markdown-destinations-unfinished-copy");
        let d = text_board(
            &dir,
            "[Guide](https://example.com/a_(b)\nhttps://example.com/a_(b",
        );
        d.hold_still();
        let (rows, mut buf) = draw_at(&d, 60, 14);
        let (_, y) = at(&rows, "Guide");
        d.hyperlink(&mut buf);
        assert!((0..60).all(|col| !buf[(col, y)].symbol().contains("\x1b]8")));
        let (x, offset) = at(&rows[usize::from(y + 1)..], "https://example.com/a_(b");
        assert!(
            buf[(x, y + 1 + offset)]
                .symbol()
                .contains(";https://example.com/a_(b\x1b\\")
        );
    }

    #[test]
    fn long_hover_address_is_drawn_whole_at_40_columns() {
        let dir = scratch("long-hover");
        let target = format!("https://x.test/{}@tail", "a".repeat(100));
        assert_eq!(target.len(), 120);
        let mut d = text_board(&dir, &format!("[Guide]({target})"));
        hover_guide(&mut d, 40);
        let (rows, _) = draw_at(&d, 40, 14);
        let address: String = rows[11..].iter().map(|row| row.trim()).collect();
        assert_eq!(address, target);
    }

    #[test]
    fn hover_leaves_an_existing_status_visible() {
        let dir = scratch("hover-status");
        let target = "https://x.test/guide";
        let mut d = text_board(&dir, &format!("[Guide]({target})"));
        d.status = Some(("missing.md was refused".into(), true));
        hover_guide(&mut d, 60);
        let (rows, _) = draw_at(&d, 60, 14);
        assert!(rows[13].contains("missing.md was refused"), "{rows:?}");
        assert!(rows[12].contains(target), "{rows:?}");
    }

    #[test]
    fn hover_leaves_the_action_result_popup_intact() {
        let dir = scratch("hover-action-result");
        let target = format!("https://x.test/{}", "a".repeat(105));
        let mut d = text_board(&dir, &format!("[Guide]({target})"));
        d.hold_still();
        d.popup = Some(Popup::Result {
            title: "Action result".into(),
            lines: strs(&[
                "Result one",
                "Result two",
                "Result three",
                "Last result line",
            ]),
            error: false,
            scroll: 0,
        });
        d.status = Some(("Action finished".into(), false));
        let (before, _) = draw_at(&d, 100, 8);
        let hits = d.hits.borrow().clone();
        assert_eq!(at(&before, "Guide"), (1, 2));
        at(&before, "Last result line");
        at(&before, "Action finished");
        d.pointer = Some(Position::new(1, 2));
        let (after, mut buf) = draw_at(&d, 100, 8);
        assert_eq!(after, before);
        assert_eq!(*d.hits.borrow(), hits);
        d.hyperlink(&mut buf);
        for x in 1..6 {
            assert!(!buf[(x, 2)].symbol().contains("\x1b]8"));
            assert!(!buf[(x, 2)].modifier.contains(Modifier::UNDERLINED));
        }

        d.popup = None;
        let (_, mut buf) = draw_at(&d, 100, 8);
        d.hyperlink(&mut buf);
        assert!(buf[(1, 2)].symbol().contains(&target));
    }

    #[test]
    fn hover_leaves_the_error_toast_and_its_hit_area_intact() {
        let dir = scratch("hover-error-toast");
        let target = format!("https://x.test/{}", "a".repeat(105));
        let mut d = text_board(&dir, &format!("[Guide]({target})"));
        d.hold_still();
        d.toast(super::super::motion::State::Error, "Sync failed".into());
        let (before, _) = draw_at(&d, 40, 5);
        let toast = d
            .hits
            .borrow()
            .iter()
            .find(|(_, hit)| *hit == Hit::Toast)
            .copied()
            .unwrap();
        assert_eq!(at(&before, "Guide"), (1, 2));
        assert_eq!(at(&before, "✕ Sync failed  @ log").1, 3);
        d.pointer = Some(Position::new(1, 2));
        let (after, mut buf) = draw_at(&d, 40, 5);
        assert_eq!(after, before);
        assert!(d.hits.borrow().contains(&toast));
        d.hyperlink(&mut buf);
        for x in 1..6 {
            assert!(!buf[(x, 2)].symbol().contains("\x1b]8"));
            assert!(!buf[(x, 2)].modifier.contains(Modifier::UNDERLINED));
        }

        let mut clock = d.clock.get();
        clock.pinned = Some(d.toasts[0].frame + 1000);
        d.clock.set(clock);
        d.pointer = None;
        let (_, mut buf) = draw_at(&d, 40, 5);
        d.hyperlink(&mut buf);
        assert!(buf[(1, 2)].symbol().contains(&target));
    }

    const SCROLL_BOARD: &str = r#"
title = "P"
[[panel]]
title = "Runbook"
kind = "text"
text = """
First line
Second line
Third line
Fourth line
[Guide](https://example.com/guide)
Last line
"""
[[panel]]
title = "Next"
kind = "text"
text = "Next page"
[[page]]
title = "First"
panels = ["Runbook"]
[[page]]
title = "Second"
panels = ["Next"]
"#;

    fn scroll_board_three_rows(d: &mut Dash) {
        let event = crossterm::event::Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 0,
            row: 8,
            modifiers: KeyModifiers::NONE,
        });
        d.batch_at(&[event], std::time::Instant::now());
        assert_eq!(d.page.get(), 3);
        let mut clock = d.clock.get();
        clock.pinned = Some(d.tick().frame + 1000);
        d.clock.set(clock);
    }

    #[test]
    fn a_scrolled_page_moves_its_label_link_and_hover() {
        const TARGET: &str = "https://example.com/guide";
        let dir = scratch("scrolled-label");
        let mut d = spec_board(&dir, SCROLL_BOARD, "");
        let (rows, mut buf) = draw_at(&d, 60, 14);
        assert_eq!(at(&rows, "Guide"), (1, 7));
        d.hyperlink(&mut buf);
        assert!(buf[(1, 7)].symbol().contains(TARGET));

        scroll_board_three_rows(&mut d);
        let (rows, mut buf) = draw_at(&d, 60, 14);
        assert_eq!(at(&rows, "Guide"), (1, 4));
        d.hyperlink(&mut buf);
        for x in 1..6 {
            assert!(
                buf[(x, 4)].symbol().contains(TARGET),
                "missing OSC 8 at ({x}, 4)"
            );
        }

        for (row, show) in [(4, true), (7, false)] {
            d.batch_at(
                &[crossterm::event::Event::Mouse(MouseEvent {
                    kind: MouseEventKind::Moved,
                    column: 1,
                    row,
                    modifiers: KeyModifiers::NONE,
                })],
                std::time::Instant::now(),
            );
            let (rows, _) = draw_at(&d, 60, 14);
            assert_eq!(rows[13].contains(TARGET), show, "{rows:?}");
        }
    }

    #[test]
    fn a_shared_panel_keeps_each_pages_wrapped_address_and_guide_link() {
        let prefix = format!("https://x.test/{}", "a".repeat(43));
        let continuation = "b".repeat(40);
        let target = format!("{prefix}{continuation}");
        let spec = SCROLL_BOARD
            .replace("First line", &prefix)
            .replace("Third line", &target)
            .replace("panels = [\"Next\"]", "panels = [\"Runbook\", \"Next\"]");
        let dir = scratch("shared-panel-address");
        let mut d = spec_board(&dir, &spec, "");
        draw_at(&d, 60, 14);
        scroll_board_three_rows(&mut d);

        let check = |d: &Dash, expected_row| {
            let (rows, mut buf) = draw_at(d, 60, 14);
            let second = at(&rows, &continuation);
            assert_eq!(second, (1, expected_row + 1), "{rows:?}");
            assert!(rows[expected_row as usize].contains(&prefix), "{rows:?}");
            let guide = at(&rows, "Guide");
            assert_eq!(guide, (1, expected_row + 3), "{rows:?}");
            d.hyperlink(&mut buf);
            let mut ids = std::collections::HashSet::new();
            for (y, width) in [(expected_row, prefix.len()), (second.1, continuation.len())] {
                for x in 1..=width as u16 {
                    let symbol = buf[(x, y)].symbol();
                    let (id, rest) = symbol
                        .strip_prefix("\x1b]8;id=")
                        .and_then(|s| s.split_once(';'))
                        .unwrap_or_else(|| panic!("missing OSC 8 at ({x}, {y}): {symbol:?}"));
                    assert!(
                        rest.starts_with(&format!("{target}\x1b\\")),
                        "wrong OSC 8 destination at ({x}, {y}): {symbol:?}"
                    );
                    ids.insert(id);
                }
            }
            assert_eq!(ids.len(), 1);
            for x in 1..=5 {
                assert!(
                    buf[(x, guide.1)]
                        .symbol()
                        .contains(";https://example.com/guide\x1b\\"),
                    "missing Guide link at ({x}, {})",
                    guide.1
                );
            }
        };
        check(&d, 2);
        let copies: Vec<_> = d
            .hits
            .borrow()
            .iter()
            .filter_map(|(r, hit)| (*hit == Hit::Panel(0)).then_some(r.y))
            .collect();
        assert_eq!(copies, [2, 10]);
        // Bring the second copy's address and label fully into view.
        d.page.set(11);
        check(&d, 5);
    }

    #[test]
    fn a_wrapped_address_cut_by_the_page_edge_reserves_its_visible_cells() {
        let prefix = format!("https://x.test/{}", "a".repeat(43));
        let continuation = "b".repeat(58);
        let target = format!("{prefix}{continuation}c");
        let spec = SCROLL_BOARD
            .replace("Last line", &prefix)
            .replace("Next page", &target);
        let dir = scratch("scrolled-address");
        let mut d = spec_board(&dir, &spec, "");
        draw_at(&d, 60, 14);
        scroll_board_three_rows(&mut d);
        let (rows, mut buf) = draw_at(&d, 60, 14);
        let prefix_rows: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(y, row)| row.contains(&prefix).then_some(y as u16))
            .collect();
        assert_eq!(prefix_rows.len(), 2, "{rows:?}");
        let (x, y) = at(&rows, &continuation);
        assert_eq!(y, 12, "{rows:?}");
        let panel = d
            .hits
            .borrow()
            .iter()
            .find_map(|(area, hit)| (*hit == Hit::Panel(1)).then_some(*area))
            .unwrap();
        let text = Rect::new(panel.x + 1, panel.y, panel.width - 2, panel.height);
        let unreserved = find(&buf, std::slice::from_ref(&prefix), &[(panel, text)]);
        assert!(
            unreserved.iter().any(|link| link.area.y == prefix_rows[1]),
            "the fallback would link the prefix without the clipped record"
        );
        d.hyperlink(&mut buf);
        for (row, first) in [(prefix_rows[1], 1), (y, x)] {
            for col in first..first + 58 {
                assert!(
                    !buf[(col, row)].symbol().contains("\x1b]8"),
                    "clipped address linked at ({col}, {row}) to {:?}",
                    buf[(col, row)].symbol()
                );
            }
        }
        assert!(buf[(1, prefix_rows[0])].symbol().contains(&prefix));
    }

    #[test]
    fn only_sourceless_text_hides_the_address_and_links_its_label() {
        let dir = scratch("label-only");
        let text = "[Project guide](https://x.test/guide)";
        let own = text_board(
            &dir,
            &format!("{text}[Project guide](https://x.test/other)"),
        );
        own.hold_still();
        let (rows, mut b) = draw_at(&own, 60, 14);
        let data = spec_board(
            &dir,
            r#"
title = "Links"
[[source]]
id = "notes"
file = "notes.md"
[[panel]]
title = "Text"
kind = "text"
source = "notes"
"#,
            text,
        );
        assert!(
            draw_at(&data, 60, 14)
                .0
                .join("\n")
                .contains("Project guide ‹https://x.test/guide›")
        );
        assert!(
            !rows.join("\n").contains('‹'),
            "own address must be hidden: {rows:?}"
        );
        assert!(
            b.content()
                .iter()
                .all(|cell| cell.underline_color == ratatui::style::Color::Reset)
        );
        own.hyperlink(&mut b);
        let (start, y) = at(&rows, "Project guide");
        for x in start..start + 13 {
            assert!(b[(x, y)].symbol().contains(";https://x.test/guide\x1b\\"));
            assert_eq!(b[(x, y)].fg, own.palette.accent);
            assert!(b[(x, y)].modifier.contains(Modifier::UNDERLINED));
            assert!(
                b[(x + 13, y)]
                    .symbol()
                    .contains(";https://x.test/other\x1b\\")
            );
        }
    }

    #[test]
    fn spoofing_labels_stay_plain_when_other_labels_hide_their_addresses() {
        let dir = scratch("label-spoof");
        let d = text_board(
            &dir,
            "[Friendly](https://x.test/guide)\n[See https://good.test](https://evil.test)\n[notes.md](https://evil.test)",
        );
        d.hold_still();
        let (rows, mut b) = draw_at(&d, 60, 14);
        d.hyperlink(&mut b);
        for label in ["See https://good.test", "notes.md"] {
            let pos = at(&rows, label);
            assert!(!b[pos].modifier.contains(Modifier::UNDERLINED));
            assert!(!b[pos].symbol().contains("\x1b]8"));
        }
        let screen = rows.join("\n");
        assert_eq!(screen.matches("‹https://evil.test›").count(), 2);
        assert!(
            !screen.contains("‹https://x.test/guide›"),
            "eligible label should hide its address"
        );

        let mut mismatches = Vec::new();
        for (target, hides) in [
            ("https://example.com/other.md#section/run.md", false),
            ("https://example.com/other.md?x=/run.md", false),
            ("https://example.com/docs/run.md#top", true),
            ("https://example.com/docs/RUN.MD?x=1#top", true),
            ("https://run.md", false),
            ("https://example.com/docs/run.md/", false),
        ] {
            let d = text_board(&dir, &format!("[run.md]({target})"));
            d.hold_still();
            let (rows, mut b) = draw_at(&d, 60, 14);
            let inline = rows.join("\n").contains(&format!("‹{target}›"));
            let pos = at(&rows, "run.md");
            d.hyperlink(&mut b);
            let linked = b[pos].symbol().contains("\x1b]8");
            let underlined = b[pos].modifier.contains(Modifier::UNDERLINED);
            if (inline, linked, underlined) != (!hides, hides, hides) {
                mismatches.push((target, inline, linked, underlined, hides));
            }
        }
        assert!(
            mismatches.is_empty(),
            "(target, inline, linked label, underlined label, should hide): {mismatches:#?}"
        );
    }

    #[test]
    fn label_hover_shows_its_destination_until_the_pointer_leaves() {
        let dir = scratch("label-hover");
        let mut d = text_board(&dir, "[Project guide](https://x.test/guide)");
        d.hold_still();
        let (rows, _) = draw_at(&d, 60, 14);
        let (x, y) = at(&rows, "Project guide");
        let moved = |column, row| {
            crossterm::event::Event::Mouse(MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            })
        };
        d.batch_with(&[moved(x, y)], std::time::Instant::now(), &mut |_, _| true);
        assert!(
            draw_at(&d, 60, 14)
                .0
                .last()
                .unwrap()
                .contains("https://x.test/guide"),
            "hover should show the destination in the footer"
        );
        // Exercise the footer's escaping even though an OSC 8 target is
        // currently restricted to printable ASCII.
        let mut terminal = Terminal::new(TestBackend::new(60, 14)).unwrap();
        d.links
            .borrow_mut()
            .iter_mut()
            .find(|link| link.label_only)
            .unwrap()
            .target = "https://x.test/a\u{202e}b".into();
        terminal.draw(|f| d.draw_link_destination(f)).unwrap();
        let footer: String = (0..60)
            .map(|x| terminal.backend().buffer()[(x, 13)].symbol())
            .collect();
        assert!(footer.contains(r"https://x.test/a\u{202e}b"), "{footer}");
        assert!(!footer.contains('\u{202e}'), "{footer}");
        d.batch_with(&[moved(0, 0)], std::time::Instant::now(), &mut |_, _| true);
        assert!(
            !draw_at(&d, 60, 14)
                .0
                .last()
                .unwrap()
                .contains("https://x.test/guide")
        );
    }

    #[test]
    fn print_keeps_the_address_that_live_text_hides() {
        let dir = scratch("label-print");
        let d = text_board(&dir, "[Project guide](https://x.test/guide)");
        d.hold_still();
        let printed = crate::dash::print(&d, 60);
        assert!(
            printed.contains("Project guide ‹https://x.test/guide›"),
            "{printed}"
        );
        assert!(
            !draw_at(&d, 60, 14)
                .0
                .join("\n")
                .contains("‹https://x.test/guide›"),
            "live label should hide its address"
        );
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
