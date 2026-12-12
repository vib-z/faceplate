//! Faceplate patch: carry whole web addresses through text layout.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
};

use ratatui::{
    layout::{Position, Rect},
    style::Color,
    text::{Line, Span},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub target: String,
    pub parts: Vec<Rect>,
    pub complete: bool,
}

impl Address {
    /// Keep the visible parts, including partial addresses that must not
    /// be picked up by a later one-row link scan.
    pub fn crop(&mut self, area: Rect) {
        self.parts.retain_mut(|part| {
            let visible = part.intersection(area);
            self.complete &= visible == *part;
            *part = visible;
            !part.is_empty()
        });
    }

    /// Keep and move the parts whose cells are copied to `to`.
    pub fn place(&mut self, source: Rect, to: Position) -> bool {
        self.crop(source);
        for part in &mut self.parts {
            part.x = to.x + (part.x - source.x);
            part.y = to.y + (part.y - source.y);
        }
        !self.parts.is_empty()
    }
}

/// An address in text layout, before it is placed in a terminal buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicalAddress {
    pub target: String,
    pub parts: Vec<LogicalPart>,
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicalPart {
    pub x: usize,
    pub y: usize,
    pub width: usize,
}

impl LogicalAddress {
    /// Place only the parts that reach the viewport.
    pub fn project(&self, mut place: impl FnMut(&LogicalPart) -> Option<Rect>) -> Option<Address> {
        let mut complete = self.complete;
        let parts: Vec<_> = self
            .parts
            .iter()
            .filter_map(|part| {
                let placed = place(part);
                complete &= placed.is_some_and(|r| usize::from(r.width) == part.width);
                placed
            })
            .collect();
        (!parts.is_empty()).then(|| Address {
            target: self.target.clone(),
            parts,
            complete,
        })
    }

    pub fn visible(&self, top: usize, view: Rect) -> Option<Address> {
        let bottom = top.saturating_add(usize::from(view.height));
        if self.parts.last()?.y < top || self.parts[0].y >= bottom {
            return None;
        }
        self.project(|part| {
            if !(top..bottom).contains(&part.y) || part.x >= usize::from(view.width) {
                return None;
            }
            Some(Rect::new(
                view.x.saturating_add(part.x as u16),
                view.y.saturating_add((part.y - top) as u16),
                part.width.min(usize::from(view.width) - part.x) as u16,
                1,
            ))
        })
    }
}

fn has_web_prefix(target: &str) -> bool {
    ["http://", "https://"].iter().any(|prefix| {
        target.len() > prefix.len()
            && target
                .get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
    })
}

pub fn is_web(target: &str) -> bool {
    has_web_prefix(target) && target.bytes().all(|b| b.is_ascii_graphic())
}

/// Trim the punctuation around a bare address or path. Brackets that
/// close ones inside the word belong to the word.
pub fn bare_word(word: &str) -> &str {
    let word = word.trim_start_matches(['(', '[', '"', '\'', '*', '_', '`', '|']);
    let trim = |c: char| ".,;:!?`*_\"'|".contains(c);
    let tail = word.trim_end_matches(trim);
    if !tail.ends_with([')', ']']) {
        return tail;
    }
    let unmatched = |open, close| {
        tail.matches(close)
            .count()
            .saturating_sub(tail.matches(open).count())
    };
    let mut parens = unmatched('(', ')');
    let mut brackets = unmatched('[', ']');
    let mut end = tail.len();
    for c in tail.chars().rev() {
        match c {
            ')' if parens > 0 => parens -= 1,
            ']' if brackets > 0 => brackets -= 1,
            c if trim(c) => {}
            _ => break,
        }
        end -= c.len_utf8();
    }
    &tail[..end]
}

fn addresses(text: &str) -> impl Iterator<Item = (&str, Range<usize>)> {
    text.split_whitespace().filter_map(|word| {
        let bare = word.trim_start_matches(['(', '[', '"', '\'', '*', '_', '`', '|']);
        let target = bare
            .strip_prefix('‹')
            .and_then(|s| s.split_once('›').map(|(url, _)| url))
            .or_else(|| {
                bare.strip_prefix('<')
                    .and_then(|s| s.split_once('>').map(|(url, _)| url))
            })
            .unwrap_or_else(|| bare_word(word));
        let start = target.as_ptr() as usize - text.as_ptr() as usize;
        has_web_prefix(target).then_some((target, start..start + target.len()))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpanKind {
    Plain,
    Address,
    Ignore,
    /// Keep these cells out of the fallback scan as well.
    Unlinked,
}

/// Scratch underline colours carry address identity through the same
/// layout that paints the text. Restore the original style before painting.
#[derive(Default)]
pub struct Layout {
    targets: Vec<String>,
    tags: HashMap<Color, (usize, Option<Color>)>,
    next: u32,
    untracked: bool,
}

impl Layout {
    pub fn untracked() -> Self {
        Self {
            untracked: true,
            ..Self::default()
        }
    }

    pub fn tag(&mut self, lines: &mut [Line<'_>], classify: impl Fn(&mut Span<'_>) -> SpanKind) {
        if self.untracked {
            for span in lines.iter_mut().flat_map(|line| &mut line.spans) {
                classify(span);
            }
            return;
        }
        let used: HashSet<_> = lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.style).chain([l.style]))
            .filter_map(|style| style.underline_color)
            .collect();
        let mut colors = (self.next..=0xff_ffff_u32).filter_map(|n| {
            let [_, r, g, b] = (0xff_ffff - n).to_be_bytes();
            let color = Color::Rgb(r, g, b);
            (!used.contains(&color)).then_some((n, color))
        });
        let mut by_style = HashMap::new();
        for line in lines {
            let mut ranges = vec![];
            let mut offset = 0;
            let mut plain = String::new();
            let flush = |ranges: &mut Vec<_>, plain: &mut String, end: usize| {
                let start = end - plain.len();
                ranges.extend(addresses(plain).map(|(target, range)| {
                    (target.to_owned(), start + range.start..start + range.end)
                }));
                plain.clear();
            };
            for span in &mut line.spans {
                match classify(span) {
                    SpanKind::Plain => plain.push_str(&span.content),
                    kind => {
                        flush(&mut ranges, &mut plain, offset);
                        if kind == SpanKind::Address && is_web(&span.content) {
                            ranges.push((
                                span.content.to_string(),
                                offset..offset + span.content.len(),
                            ));
                        } else if kind == SpanKind::Unlinked {
                            ranges.push((String::new(), offset..offset + span.content.len()));
                        }
                    }
                }
                offset += span.content.len();
            }
            flush(&mut ranges, &mut plain, offset);
            if ranges.is_empty() {
                continue;
            }
            let mut ranges = ranges
                .into_iter()
                .map(|(target, range)| {
                    let index = self.targets.len();
                    self.targets.push(target);
                    (index, range)
                })
                .collect::<Vec<_>>()
                .into_iter()
                .peekable();
            let mut start = 0;
            for span in std::mem::take(&mut line.spans) {
                let end = start + span.content.len();
                let mut at = start;
                while let Some((index, range)) = ranges.peek() {
                    if range.start >= end {
                        break;
                    }
                    if at < range.start {
                        line.spans.push(Span::styled(
                            span.content[at - start..range.start - start].to_owned(),
                            span.style,
                        ));
                        at = range.start;
                    }
                    let until = end.min(range.end);
                    let old = span.style.underline_color;
                    let tag = *by_style.entry((*index, old)).or_insert_with(|| {
                        colors.next().map(|(n, tag)| {
                            self.next = n + 1;
                            self.tags.insert(tag, (*index, old));
                            tag
                        })
                    });
                    line.spans.push(Span::styled(
                        span.content[at - start..until - start].to_owned(),
                        tag.map_or(span.style, |tag| span.style.underline_color(tag)),
                    ));
                    at = until;
                    if at == range.end {
                        ranges.next();
                    } else {
                        break;
                    }
                }
                if at < end {
                    line.spans.push(Span::styled(
                        span.content[at - start..].to_owned(),
                        span.style,
                    ));
                }
                start = end;
            }
        }
    }

    pub fn finish_logical(&self, rows: &mut [Line<'_>]) -> Vec<LogicalAddress> {
        if self.tags.is_empty() {
            return vec![];
        }
        let mut by_tag = HashMap::new();
        let mut addresses: Vec<LogicalAddress> = vec![];
        for (y, row) in rows.iter_mut().enumerate() {
            let mut x = 0;
            for span in &mut row.spans {
                let width = span.width();
                if let Some(&(index, old)) = span
                    .style
                    .underline_color
                    .as_ref()
                    .and_then(|tag| self.tags.get(tag))
                {
                    span.style.underline_color = old;
                    if width > 0 {
                        let at = *by_tag.entry(index).or_insert_with(|| {
                            let at = addresses.len();
                            addresses.push(LogicalAddress {
                                target: self.targets[index].clone(),
                                parts: vec![],
                                complete: true,
                            });
                            at
                        });
                        let parts = &mut addresses[at].parts;
                        match parts.last_mut() {
                            Some(part) if part.y == y && part.x + part.width == x => {
                                part.width += width;
                            }
                            _ => parts.push(LogicalPart { x, y, width }),
                        }
                    }
                }
                x += width;
            }
        }
        for address in &mut addresses {
            address.complete = !address.target.is_empty()
                && address.parts.iter().map(|p| p.width).sum::<usize>() == address.target.len();
        }
        addresses
    }
}

thread_local! {
    static DRAWN: RefCell<Option<Vec<Address>>> = const { RefCell::new(None) };
}

pub fn record<T>(draw: impl FnOnce() -> T) -> (T, Vec<Address>) {
    let before = DRAWN.with(|d| d.replace(Some(vec![])));
    let result = draw();
    (
        result,
        DRAWN.with(|d| d.replace(before)).unwrap_or_default(),
    )
}

pub(crate) fn mark() -> usize {
    DRAWN.with(|drawn| drawn.borrow().as_ref().map_or(0, Vec::len))
}

pub(crate) fn copy_since(mark: usize, source: Rect, to: Position) {
    DRAWN.with(|drawn| {
        if let Some(drawn) = drawn.borrow_mut().as_mut() {
            let mut copied = drawn.split_off(mark);
            copied.retain_mut(|address| address.place(source, to));
            drawn.extend(copied);
        }
    });
}

pub(crate) fn wrap_text(mut lines: Vec<Line<'_>>, area: Rect) -> Vec<Line<'static>> {
    let layout = DRAWN.with(|drawn| drawn.borrow().is_some()).then(|| {
        let mut layout = Layout::default();
        layout.tag(&mut lines, |_| SpanKind::Plain);
        layout
    });
    let mut rows = super::wrap(lines, area.width, false).rows;
    if let Some(layout) = layout {
        let addresses = layout.finish_logical(&mut rows);
        DRAWN.with(|d| {
            d.borrow_mut().as_mut().unwrap().extend(
                addresses
                    .iter()
                    .filter_map(|address| address.visible(0, area)),
            );
        });
    }
    rows
}
