//! What an exec action runs, resolved once when its confirm opens. The
//! confirm shows exactly this and the runner runs exactly this, so what the
//! owner approves is what starts.

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;
use ratatui::{
    buffer::CellWidth,
    style::Style,
    text::{Line, Span},
};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    /// An absolute path. A bare name is looked up on PATH when the confirm
    /// opens, not again when it runs.
    pub program: String,
    /// The spec's folder, absolute.
    pub cwd: PathBuf,
    /// Every argument after the program, exactly as the child receives it.
    pub args: Vec<String>,
}

impl Command {
    /// An exec action's command: its spec argv filled from the row, then
    /// resolved. A value never becomes an option: one that begins an
    /// argument before any `--` cannot start with `-`. A `{block_id}` must be
    /// a Rex block ID.
    pub fn new(spec: &Value, row: Option<&Value>, dir: &Path) -> Result<Command> {
        let raw: Vec<&str> = spec.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let argv = super::exec_argv(&super::spec::fill(spec, row)?);
        if raw.first().is_some_and(|p| p.contains('{')) {
            bail!("the program cannot be a {{template}}");
        }
        let end = raw.iter().position(|r| *r == "--").unwrap_or(raw.len());
        for (i, (r, v)) in raw.iter().zip(&argv).enumerate() {
            for path in paths_in(r) {
                if path.rsplit('.').next() == Some("block_id") {
                    let id = super::exec_argv(&Value::from(vec![super::spec::fill(&Value::from(format!("{{{path}}}")), row)?]));
                    if !is_block_id(&id[0]) {
                        bail!("{:?} is not a Rex block ID (block:…)", id[0]);
                    }
                }
            }
            if i < end && r.starts_with('{') && v.starts_with('-') {
                bail!("{v:?} starts with '-', so it could act as an option; the spec needs \"--\" before {r}");
            }
        }
        Command::resolve(&argv, dir)
    }

    pub fn resolve(argv: &[String], dir: &Path) -> Result<Command> {
        let (first, args) = argv.split_first().ok_or_else(|| anyhow!("exec needs a program"))?;
        let cwd = std::fs::canonicalize(dir)
            .with_context(|| format!("the spec's folder {}", dir.display()))?;
        let program = if first.contains('/') {
            // "./x" shows and is kept as "/folder/x": the same file.
            cwd.join(first).components().collect()
        } else {
            on_path(first).ok_or_else(|| anyhow!("{first:?} is not on PATH"))?
        };
        utf8(&cwd, "the spec's folder")?;
        let program = utf8(&program, "the program")?.to_string();
        Ok(Command { program, cwd, args: args.to_vec() })
    }

    /// The confirm's lines: the folder, the program, then each argument,
    /// every one `quoted`, so two different commands never look the same
    /// and every character is drawn.
    pub fn lines(&self) -> Vec<String> {
        // Lossless: `resolve` refuses a folder that is not UTF-8.
        let mut out = vec![
            format!("in       {}", quoted(&self.cwd.to_string_lossy())),
            format!("program  {}", quoted(&self.program)),
        ];
        out.extend(self.args.iter().enumerate().map(|(i, a)| format!("{:<8} {}", i + 1, quoted(a))));
        out
    }
}

/// A path as text, or why it cannot run. An approval is keyed on the text,
/// and two different paths that are not UTF-8 could read as the same text,
/// so one yes would stand for both: such a path never runs and asks nothing.
pub(crate) fn utf8<'a>(p: &'a Path, what: &str) -> Result<&'a str> {
    p.to_str()
        .ok_or_else(|| anyhow!("{what} {} is not a UTF-8 path, so it cannot be asked about exactly", p.display()))
}

/// The `{path}`s in one template string.
fn paths_in(s: &str) -> impl Iterator<Item = &str> {
    s.split('{').skip(1).filter_map(|t| t.split_once('}')).map(|(p, _)| p.trim())
}

/// Which row an action is for: the value of each `{path}` its args use,
/// `{input}` aside. Two rows with the same values are the same target.
pub fn target(args: &Value, row: &Value) -> Vec<(String, Value)> {
    let mut strings = vec![];
    let mut walk = vec![args];
    while let Some(v) = walk.pop() {
        match v {
            Value::String(s) => strings.push(s.as_str()),
            Value::Array(a) => walk.extend(a),
            Value::Object(o) => walk.extend(o.values()),
            _ => {}
        }
    }
    let mut out: Vec<(String, Value)> = vec![];
    for p in strings.into_iter().flat_map(paths_in) {
        if p != "input" && !out.iter().any(|(q, _)| q == p) {
            let v = super::spec::fill(&Value::from(format!("{{{p}}}")), Some(row)).unwrap_or(Value::Null);
            out.push((p.to_string(), v));
        }
    }
    out
}

/// `block:` then letters, digits and dashes, as Rex writes a block's ID.
fn is_block_id(s: &str) -> bool {
    s.strip_prefix("block:")
        .is_some_and(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

/// A value a yes covers, as its question shows it: in quotes, with quotes,
/// backslashes, tabs, newlines and every character that is not printable
/// ASCII escaped (`\u{301}`). Each character is then one cell the terminal
/// draws, none is zero-width, wide or reordered, and the text reads back to
/// exactly one value.
pub fn quoted(s: &str) -> String {
    format!("\"{}\"", s.escape_default())
}

/// JSON text as a question shows it: every character that is not printable
/// ASCII written `\u{...}`, as `quoted` writes it. JSON already escapes a
/// backslash inside a string, so the text still reads back to one value.
pub fn ascii(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            ' '..='~' => c.to_string(),
            _ => c.escape_unicode().to_string(),
        })
        .collect()
}

/// The board author's words, with controls and invisible format characters
/// written as escapes. Keep letters, including their combining marks.
pub fn visible(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        // Unicode's Default_Ignorable_Code_Point, plus line and paragraph
        // separators. https://www.unicode.org/Public/17.0.0/ucd/DerivedCoreProperties.txt
        if c.is_control() || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' |
            '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}' |
            '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' |
            '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' |
            '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}' |
            '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}'
        ) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    // A mark with a base is visible. A grapheme with no cells would vanish.
    let text = Span::raw(out);
    let mut visible = String::new();
    for g in text.styled_graphemes(Style::default()) {
        if g.symbol.cell_width() == 0 {
            visible.extend(g.symbol.chars().flat_map(char::escape_unicode));
        } else {
            visible.push_str(g.symbol);
        }
    }
    visible
}

/// Cut at cell boundaries, keeping span styles and graphemes. ASCII values
/// cut character by character, with spaces at the ends of rows preserved.
pub fn hard_wrap(line: Line<'_>, w: usize) -> Vec<Line<'static>> {
    let mut rows: Vec<Vec<Span<'static>>> = vec![vec![]];
    let mut used = 0;
    for span in &line.spans {
        let mut piece = String::new();
        for g in span.styled_graphemes(Style::default()) {
            let cw = g.symbol.cell_width() as usize;
            if w > 0 && used > 0 && used + cw > w {
                rows.last_mut().unwrap().push(Span::styled(std::mem::take(&mut piece), span.style));
                rows.push(vec![]);
                used = 0;
            }
            piece.push_str(g.symbol);
            used += cw;
        }
        rows.last_mut().unwrap().push(Span::styled(piece, span.style));
    }
    rows.into_iter().map(Line::from).collect()
}

#[cfg(unix)]
fn on_path(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(name))
        .find(|p| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// How much of a confirm the owner has seen at the current width: `y` runs
/// only once every line has been on screen.
/// The most rows a confirm can be scrolled through.
pub const MOST_ROWS: usize = u16::MAX as usize;

/// How long a confirm must have been on screen before it takes an answer:
/// input already queued when it appeared can never approve it.
pub const GUARD: std::time::Duration = std::time::Duration::from_millis(250);

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Review {
    /// When the first frame holding it reached the terminal: set by the
    /// frame writer after the write and flush succeed.
    pub shown: Option<std::time::Instant>,
    width: u16,
    /// Rows the popup shows at once; 0 when it cannot show any.
    pub page: usize,
    /// Wrapped rows in all.
    pub rows: usize,
    /// Rows seen from the top without a gap.
    seen: usize,
    /// Every character is narrower than the body: Ratatui leaves out one
    /// wider than the row it wraps into, so a narrower body never counts.
    fits: bool,
}

impl Review {
    /// After a draw at `width`, showing `page` of `rows` rows from `top`;
    /// `fits` when no character of it is wider than `width`.
    pub fn saw(self, width: u16, page: usize, rows: usize, top: usize, fits: bool) -> Review {
        let mut r = if self.width == width { self } else { Review { width, shown: self.shown, ..Review::default() } };
        (r.page, r.rows, r.fits) = (page, rows, fits);
        if fits && page > 0 && top <= r.seen {
            r.seen = r.seen.max(top + page);
        }
        r
    }

    /// Every row has been on screen, and every row could be: a widget
    /// scrolls by u16 rows, so a longer preview never counts as read.
    pub fn complete(&self) -> bool {
        self.fits && self.page > 0 && self.rows <= MOST_ROWS && self.seen >= self.rows
    }

    /// Why an answer waits: on screen for less than `GUARD`.
    pub fn too_soon(&self) -> Option<&'static str> {
        match self.shown {
            Some(t) if t.elapsed() >= GUARD => None,
            _ => Some("the confirm just appeared: look, then answer"),
        }
    }

    /// Why `y` waits, or nothing when it may run.
    pub fn why_not(&self) -> Option<&'static str> {
        match () {
            _ if self.complete() => None,
            _ if self.rows > MOST_ROWS => Some("too long to show whole, so it cannot run"),
            _ if self.page > 0 && !self.fits => Some("make the window wider to answer · Esc cancels"),
            _ if self.page == 0 => Some("make the pane bigger · Esc cancels"),
            _ => Some("↓ read to the end first, then y"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_resolves_once_and_shows_every_byte() {
        let dir = std::env::temp_dir();
        let c = Command::resolve(&["sh".into(), "a\tb".into(), "a b".into(), "x\u{202e}y\n".into()], &dir).unwrap();
        assert!(Path::new(&c.program).is_absolute(), "{c:?}");
        assert_eq!(c.cwd, std::fs::canonicalize(&dir).unwrap());
        let l = c.lines();
        assert_eq!(&l[2..], ["1        \"a\\tb\"", "2        \"a b\"", "3        \"x\\u{202e}y\\n\""]);
        assert!(Command::resolve(&["no-such-program-here".into()], &dir).is_err());
        assert_eq!(visible("\"a\u{200b}b\" 界"), "\"a\\u{200b}b\" 界");
        assert_eq!(quoted("e\u{301}\u{200b}'\"\\界\u{7f}"), "\"e\\u{301}\\u{200b}\\'\\\"\\\\\\u{754c}\\u{7f}\"");
        assert_eq!(ascii("  \"k\": \"a\\\\u{1}界\u{7f}\","), "  \"k\": \"a\\\\u{1}\\u{754c}\\u{7f}\",");
    }

    #[test]
    fn a_path_that_is_not_utf8_never_runs() {
        use std::os::unix::ffi::OsStrExt;
        // Both read as "/a/\u{fffd}" when made lossy: one key, two folders.
        let (a, b) = (std::ffi::OsStr::from_bytes(b"/a/\xff"), std::ffi::OsStr::from_bytes(b"/a/\xfe"));
        assert_eq!(Path::new(a).to_string_lossy(), Path::new(b).to_string_lossy());
        for p in [a, b] {
            let e = utf8(Path::new(p), "the spec's folder").unwrap_err().to_string();
            assert!(e.starts_with("the spec's folder /a/") && e.contains("not a UTF-8 path"), "{e}");
        }
        assert_eq!(utf8(Path::new("/a/界"), "the program").unwrap(), "/a/界");
    }

    #[test]
    fn a_review_is_complete_only_when_every_row_was_seen() {
        let r = Review::default().saw(40, 3, 5, 0, true);
        assert!(!r.complete() && r.why_not().is_some_and(|w| w.contains("read to the end")));
        assert!(!r.saw(40, 3, 5, 4, true).complete(), "a jump past unseen rows does not count");
        assert!(r.saw(40, 3, 5, 2, true).complete());
        assert!(!r.saw(40, 3, 5, 2, true).saw(30, 3, 7, 4, true).complete(), "a new width starts again");
        assert!(Review::default().saw(40, 0, 5, 0, true).why_not().is_some());
    }

    #[test]
    fn a_confirm_too_long_to_scroll_through_never_runs() {
        // A widget scrolls by u16 rows: past that, rows cannot all be shown.
        let rows = u16::MAX as usize + 10;
        let (mut r, mut top) = (Review::default(), 0);
        while top < rows {
            r = r.saw(80, 20, rows, top, true);
            top += 20;
        }
        assert!(!r.complete() && r.why_not().is_some(), "{r:?}");
    }
}
