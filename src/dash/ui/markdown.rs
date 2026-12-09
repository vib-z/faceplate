//! Markdown for `text` panels, line by line and without a dependency: one
//! screen line per source line, so heights and scrolling match the text.
//! Headings, bullets (nested by indent), numbered items, task items,
//! fenced code, quotes, rules, and inline bold, italic, code and links.
//! A link keeps its address in sight, so a capture of the pane still has it.
//! Every web address and `.md` path drawn is noted for the frame (`take`):
//! the frame finds them on screen, to make them clickable.

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::theme::Palette;

thread_local! {
    static NOTED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) };
}

/// The addresses and `.md` paths drawn since the last call.
pub fn take() -> Vec<String> {
    NOTED.with(|n| std::mem::take(&mut *n.borrow_mut()))
}

/// Notes `t` when it is a web address or a `.md` path.
pub fn note(t: &str) {
    if super::links::is_web(t) || super::links::is_md(t) {
        NOTED.with(|n| n.borrow_mut().push(t.to_string()));
    }
}

/// A bare word that is an address or a path, without the marks before it
/// or the punctuation after it.
fn note_word(chars: &[char]) {
    let end = chars.iter().position(|c| c.is_whitespace()).unwrap_or(chars.len());
    let word: String = chars[..end].iter().collect();
    let mut w = word.trim_start_matches(['(', '[', '"', '\'', '*', '_', '`']);
    loop {
        let t = w.trim_end_matches(['.', ',', ';', ':', '!', '?', '`', '*', '_', '"', '\'']);
        // A closing bracket stays when it closes one the word opened.
        let t = match t.chars().last() {
            Some(c @ (')' | ']')) if t.matches(c).count() > t.matches(if c == ')' { '(' } else { '[' }).count() => {
                &t[..t.len() - 1]
            }
            _ => t,
        };
        if t == w {
            break;
        }
        w = t;
    }
    note(w);
}

/// Draws `text` as lines; a rule is `width` wide.
pub fn render(text: &str, pal: &Palette, width: u16) -> Vec<Line<'static>> {
    lines(text, pal, width, &mut vec![])
}

/// `render` for a caller that keeps the lines and draws only some: one
/// line a source line, each with the notes it made, which are taken out of
/// the frame's list; `note_again` puts back those of the lines drawn.
pub fn render_by_line(text: &str, pal: &Palette, width: u16) -> (Vec<Line<'static>>, Vec<Vec<String>>) {
    let from = NOTED.with(|n| n.borrow().len());
    let mut starts = vec![];
    let out = lines(text, pal, width, &mut starts);
    let made = NOTED.with(|n| n.borrow_mut().split_off(from));
    starts.push(from + made.len());
    let each = starts.windows(2).map(|w| made[w[0] - from..w[1] - from].to_vec()).collect();
    (out, each)
}

/// Notes again what `render_by_line` noted for lines drawn this frame.
pub fn note_again(notes: &[String]) {
    NOTED.with(|n| n.borrow_mut().extend_from_slice(notes));
}

/// One line a source line; `starts` gets where each line's notes begin.
fn lines(text: &str, pal: &Palette, width: u16, starts: &mut Vec<usize>) -> Vec<Line<'static>> {
    let st = |c| Style::default().fg(c);
    let mut fence: Option<String> = None;
    let mut out = vec![];
    for raw in text.lines() {
        starts.push(NOTED.with(|n| n.borrow().len()));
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
            out.push(Line::from(inline(t[hashes..].trim(), head, pal)));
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
            l.extend(inline(
                q.trim_start(),
                body.fg(pal.muted).add_modifier(Modifier::ITALIC),
                pal,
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
            l.extend(inline(rest, body, pal));
            out.push(Line::from(l));
            continue;
        }
        let digits = t.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 && (t[digits..].starts_with(". ") || t[digits..].starts_with(") ")) {
            let mut l = vec![
                Span::raw(pad),
                Span::styled(format!("{}. ", &t[..digits]), st(pal.accent)),
            ];
            l.extend(inline(&t[digits + 2..], body, pal));
            out.push(Line::from(l));
            continue;
        }
        let mut l = vec![Span::raw(pad)];
        l.extend(inline(t, body, pal));
        out.push(Line::from(l));
    }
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
    // is nothing. The row is read under a header as wide as it could be.
    if t.starts_with('|') {
        if delimiter_row(t) {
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
                    out.push(Span::styled(code, base.fg(pal.accent)));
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
                let mid = closes(k + 1, &[']', '(']);
                let end = mid.and_then(|m| closes(m + 2, &[')']));
                if let (Some(m), Some(e)) = (mid, end) {
                    flush(&mut buf, &mut out, style(bold, em));
                    let label: String = chars[k + 1..m].iter().collect();
                    let url: String = chars[m + 2..e].iter().collect();
                    note(&url);
                    // An address with no label is drawn as itself, as `<…>`
                    // is, so no row above can pass for its label. The label
                    // is read as drawn, without its zero-width characters.
                    let drawn: String = label.chars().filter(|c| Span::raw(c.to_string()).width() > 0).collect();
                    if drawn.is_empty() && (super::links::is_web(&url) || super::links::is_md(&url)) {
                        out.push(Span::styled(url, base.fg(pal.accent).add_modifier(Modifier::UNDERLINED)));
                        k = e + 1;
                        continue;
                    }
                    // A label whose address is no web address or `.md` path,
                    // with an address anywhere in it, or with a path in any
                    // word, never links somewhere else: it is drawn as plain
                    // text. A `.md` word may name its own file from another
                    // folder. The label is searched as drawn.
                    let lower = drawn.to_lowercase();
                    let other = !(super::links::is_web(&url) || super::links::is_md(&url))
                        || (url != label
                            && (lower.contains("http://")
                                || lower.contains("https://")
                                || drawn.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).any(|w| {
                                    let named = url == w || url.ends_with(&format!("/{w}"));
                                    !named && super::links::is_md(w)
                                })));
                    let link = if other {
                        style(bold, em)
                    } else {
                        style(bold, em).fg(pal.accent).add_modifier(Modifier::UNDERLINED)
                    };
                    out.push(Span::styled(label.clone(), link));
                    if !url.is_empty() && url != label {
                        out.push(Span::styled(format!(" ‹{url}›"), base.fg(pal.muted)));
                    }
                    k = e + 1;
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
                            base.fg(pal.accent).add_modifier(Modifier::UNDERLINED),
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

#[cfg(test)]
mod tests {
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

    #[test]
    fn a_table_row_sums_up_as_its_cells() {
        assert_eq!(plain("| Day | **What** | Owner |"), "Day · What · Owner");
        assert_eq!(plain("|:----|:----:|------:|"), "");
        assert_eq!(plain("| x \\| y | `p \\| q` |"), "x | y · p | q");
        assert_eq!(plain("| 1 |  | 3 |"), "1 ·  · 3");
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
            (120, 40, "2. See the runbook ‹https://example.com/run›"),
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
