//! Board filters: a chip row under the header, `Range [30d] · Region
//! [all]`, folded into the header word `filters 2` when the body beside
//! the rail is under 80 columns. A
//! click on a chip or `f` opens its options; choosing one fills the
//! sources that take it and refetches only those, with the refresh needle
//! on the panels they feed. The chip, the saved choice and the data change
//! together when the last of them lands; if one fails or its command is
//! not confirmed, nothing changes and the footer says why.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph},
};
use serde_json::{Value, json};

use super::{cells, fit_parts};
use crate::dash::blocks as b;
use crate::dash::ui::{Dash, Effect, Fetched, Hit};
use crate::motion as m;

/// Narrower than this, the chip row folds into the header word.
const CHIPS_MIN: u16 = 80;

impl Dash {
    /// Chips or the header word, chosen once a frame from the body the
    /// rail leaves (`w` by `h` before it), so exactly one of them shows.
    pub(in crate::dash::ui) fn plan_chips(&self, w: u16, h: u16) {
        let w = w - self.rail_cols(w, h);
        self.blocks.chips.set(self.print || (w >= CHIPS_MIN && h >= 2));
    }

    /// A chip's value goes bold for 300 ms after it changes.
    fn chip_changed(&self, f: usize) -> bool {
        self.blocks.chip_at.get(&f).and_then(|&at| self.running(at, m::SETTLE)).is_some()
    }

    /// The header word that stands for the chip row on a narrow board:
    /// `filters 2`. A click opens the first filter.
    pub(in crate::dash::ui) fn filters_word(&self) -> Option<Span<'static>> {
        let list = &self.dash.filters.list;
        if list.is_empty() || self.blocks.chips.get() {
            return None;
        }
        let pal = &self.palette;
        let style = match () {
            _ if self.blocks.menu.is_some() => self.st(pal.accent),
            _ if self.hover == Some(Hit::Filter(0)) => self.st(pal.accent).add_modifier(Modifier::UNDERLINED),
            _ => self.st(pal.muted),
        };
        let changed = (0..list.len()).any(|f| self.chip_changed(f));
        Some(Span::styled(format!("filters {}", list.len()), style.add_modifier(if changed { Modifier::BOLD } else { Modifier::empty() })))
    }

    /// The chip row at the top of `body`, and the body left under it.
    pub(in crate::dash::ui) fn draw_chips(&self, f: &mut Frame, body: Rect) -> Rect {
        let list = &self.dash.filters.list;
        if list.is_empty() || !self.blocks.chips.get() {
            return body;
        }
        let pal = &self.palette;
        let row = Rect::new(body.x, body.y, body.width, 1);
        let rest = Rect::new(body.x, body.y + 1, body.width, body.height - 1);
        self.chrome_row(row);
        if self.print {
            let parts = list.iter().map(|f| format!("{} {}", f.title, f.value())).collect();
            let text = fit_parts(parts, body.width.saturating_sub(11) as usize);
            let line = Line::from(vec![Span::styled(" filters: ", self.st(pal.muted)), Span::styled(text, self.st(pal.text))]);
            f.render_widget(Paragraph::new(line), row);
            return rest;
        }
        let sep = Span::styled(" · ", self.st(pal.muted));
        let mut spans = vec![Span::raw(" ")];
        let mut x = body.x + 1;
        let right = body.right().saturating_sub(1);
        for (k, filt) in list.iter().enumerate() {
            let hovered = self.hover == Some(Hit::Filter(k));
            let open = self.blocks.menu.is_some_and(|m| m.0 == k);
            let title = match () {
                _ if hovered => self.st(pal.accent).add_modifier(Modifier::UNDERLINED),
                _ if open => self.st(pal.accent),
                _ => self.st(pal.muted),
            };
            let bold = if self.chip_changed(k) || open { Modifier::BOLD } else { Modifier::empty() };
            let mut chip = vec![
                Span::styled(filt.title.clone(), title),
                Span::raw(" "),
                Span::styled("[", self.st(pal.accent)),
                Span::styled(filt.value().to_string(), self.st(pal.text).add_modifier(bold)),
            ];
            // A choice on its way follows the value until its data lands.
            if let Some(next) = filt.choosing {
                chip.push(Span::styled(format!(" → {}", filt.options[next]), self.st(pal.muted)));
            }
            chip.push(Span::styled("]", self.st(pal.accent)));
            let gap = if k > 0 { 3 } else { 0 };
            let cw: u16 = chip.iter().map(|s| s.width() as u16).sum();
            let more = list.len() - k;
            // The chips that do not fit fold into `+2`, which opens the first of them.
            let tail = if more > 1 { 3 + cells(&format!("+{}", more - 1)) } else { 0 };
            if x + gap + cw + tail > right {
                let label = format!("+{more}");
                if k > 0 {
                    spans.push(sep.clone());
                    x += 3;
                }
                self.hit(Rect::new(x, row.y, cells(&label), 1), Hit::Filter(k));
                let style = if hovered { self.st(pal.accent).add_modifier(Modifier::UNDERLINED) } else { self.st(pal.muted) };
                spans.push(Span::styled(label, style));
                break;
            }
            if k > 0 {
                spans.push(sep.clone());
                x += 3;
            }
            self.hit(Rect::new(x, row.y, cw, 1), Hit::Filter(k));
            spans.extend(chip);
            x += cw;
        }
        f.render_widget(Paragraph::new(Line::from(spans)), row);
        // Hovering a chip lists its options at the row's right end.
        if let Some(Hit::Filter(k)) = self.hover
            && let Some(filt) = list.get(k)
        {
            let hint = format!("{} · click to choose ", filt.options.join(" · "));
            let w = cells(&hint);
            if x + 2 + w <= body.right() {
                let r = Rect::new(body.right() - w, row.y, w, 1);
                f.render_widget(Paragraph::new(Span::styled(hint, self.st(pal.muted))), r);
            }
        }
        rest
    }

    /// Where filter `fi`'s options open: under its chip, else under what
    /// stands for it (`+2`, the header word).
    fn menu_anchor(&self, fi: usize, area: Rect) -> Rect {
        let hits = self.hits.borrow();
        let chip = |want: &dyn Fn(usize) -> bool| hits.iter().rev().find(|(_, h)| matches!(h, Hit::Filter(k) if want(*k))).map(|(r, _)| *r);
        chip(&|k| k == fi).or_else(|| chip(&|k| k < fi)).unwrap_or(Rect::new(area.x, area.y, 1, 1))
    }

    /// The open filter's options, in a box under its chip: the value on
    /// show marked `●`, the one the keys are on reversed.
    pub(in crate::dash::ui) fn draw_menu(&self, f: &mut Frame, area: Rect) -> bool {
        let Some((fi, at)) = self.blocks.menu else {
            return false;
        };
        let Some(filt) = self.dash.filters.list.get(fi) else {
            return false;
        };
        let pal = &self.palette;
        let on = match self.hover {
            Some(Hit::FilterOption(h, k)) if h == fi => k,
            _ => at,
        };
        let anchor = self.menu_anchor(fi, area);
        let inner = filt.options.iter().map(|o| cells(o)).max().unwrap_or(1) + 4;
        let w = (inner + 2).max(cells(&filt.title) + 6).min(area.width);
        let x = anchor.x.min(area.right().saturating_sub(w));
        let y = anchor.y + 1;
        let room = area.bottom().saturating_sub(y);
        if room < 3 {
            return false;
        }
        let rows = (filt.options.len() as u16).min(room - 2);
        let r = Rect::new(x, y, w, rows + 2);
        self.clear(f, r);
        let mut block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(self.st(pal.accent))
            .title(Span::styled(format!(" {} ", filt.title), self.st(pal.text).add_modifier(Modifier::BOLD)));
        if self.dash.filters.list.len() > 1 && w >= 8 {
            block = block.title_bottom(Span::styled(" ← → ", self.st(pal.muted)));
        }
        f.render_widget(block, r);
        self.hit(r, Hit::Popup);
        let top = on.saturating_sub(rows as usize - 1);
        for (row, k) in (top..filt.options.len()).take(rows as usize).enumerate() {
            let line_r = Rect::new(x + 1, y + 1 + row as u16, w - 2, 1);
            let o = &filt.options[k];
            let base = if k == on { Style::default().add_modifier(Modifier::REVERSED) } else { Style::default() };
            let mark = if k == filt.active { Span::styled(" ● ", base.fg(pal.accent)) } else { Span::styled("   ", base) };
            let pad = " ".repeat((w - 2).saturating_sub(3 + cells(o)) as usize);
            let text = Span::styled(format!("{o}{pad}"), base.fg(pal.text));
            f.render_widget(Paragraph::new(Line::from(vec![mark, text])), line_r);
            self.hit(line_r, Hit::FilterOption(fi, k));
        }
        true
    }

    fn open_menu(&mut self, fi: usize) {
        let at = self.dash.filters.list[fi].active;
        self.blocks.menu = Some((fi, at));
    }

    /// A click on a chip, one of its options, or anywhere while the
    /// options are open (which closes them).
    pub(in crate::dash::ui) fn chips_click(&mut self, hit: Option<Hit>) -> Option<Option<Effect>> {
        match hit {
            Some(Hit::Filter(k)) => {
                if self.blocks.menu.is_some_and(|m| m.0 == k) {
                    self.blocks.menu = None;
                } else {
                    self.open_menu(k);
                }
                Some(None)
            }
            // An option counts only while its own menu is open.
            Some(Hit::FilterOption(fi, k)) if self.blocks.menu.is_some_and(|m| m.0 == fi) => Some(self.choose_filter(fi, k)),
            Some(Hit::FilterOption(..)) => Some(None),
            Some(Hit::Popup) if self.blocks.menu.is_some() => Some(None),
            _ if self.blocks.menu.is_some() => {
                self.blocks.menu = None;
                Some(None)
            }
            _ => None,
        }
    }

    /// `f` opens the filters (unless an action or a collaboration panel
    /// takes it); while they are open, every key is theirs.
    pub(super) fn chips_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let n = self.dash.filters.list.len();
        let Some((fi, at)) = self.blocks.menu else {
            let free = !self.dash.actions.iter().any(|a| a.key == 'f')
                && !self.dash.panels.get(self.focus).is_some_and(|p| p.kind.is_collab());
            if k.code == KeyCode::Char('f') && n > 0 && free {
                self.open_menu(0);
                return Some(None);
            }
            return None;
        };
        let options = self.dash.filters.list[fi].options.len();
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.blocks.menu = Some((fi, at.saturating_sub(1))),
            KeyCode::Down | KeyCode::Char('j') => self.blocks.menu = Some((fi, (at + 1).min(options - 1))),
            KeyCode::Left | KeyCode::Char('h') => self.open_menu((fi + n - 1) % n),
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Tab => self.open_menu((fi + 1) % n),
            KeyCode::Enter | KeyCode::Char(' ') => return Some(self.choose_filter(fi, at)),
            KeyCode::Esc | KeyCode::Char('f') | KeyCode::Char('q') => self.blocks.menu = None,
            _ => {}
        }
        Some(None)
    }

    /// Choose option `k` of filter `fi`: fill the sources that take it,
    /// resolve their commands again (a new command asks once, as any new
    /// command does) and refetch only them. The old choice and its data
    /// stay until every one of them lands (`choice_landed`).
    fn choose_filter(&mut self, fi: usize, k: usize) -> Option<Effect> {
        self.blocks.menu = None;
        let filt = self.dash.filters.list.get(fi)?;
        if k >= filt.options.len() || k == filt.active {
            return None;
        }
        let takers = self.dash.filters.takers_of(fi);
        if self.busy() || takers.iter().any(|&s| self.sources[s].refreshing) {
            self.status = Some(("a refresh is running; choose again when it lands".into(), false));
            return None;
        }
        // The values filled in are checked as the source is; one that fails
        // is not chosen.
        let mut list = self.dash.filters.list.clone();
        list[fi].active = k;
        if let Err(e) = self.dash.filters.check(&list) {
            self.status = Some((format!("{} {:?} not chosen: {e:#}", list[fi].title, list[fi].value()), true));
            return None;
        }
        self.dash.filters.list[fi].choosing = Some(k);
        for s in b::apply(&mut self.dash, Some(fi)) {
            crate::dash::prepare(&mut self.dash.sources[s], &self.dash.dir);
        }
        Some(Effect::Refresh(takers))
    }

    /// The filters whose choice on its way waits on source `s`.
    fn choosing_by(&self, s: usize) -> Vec<usize> {
        let filters = &self.dash.filters;
        (0..filters.list.len()).filter(|&fi| filters.list[fi].choosing.is_some() && filters.takers_of(fi).contains(&s)).collect()
    }

    /// Source `s`'s data landed. Data for a choice waits, under the needle,
    /// for every source the choice fills; then the chip, the saved choice
    /// and the data change at once, and no change line compares across
    /// choices. Data for a choice given up is dropped. Any other data comes
    /// back to be shown.
    pub(in crate::dash::ui) fn choice_landed(&mut self, s: usize, f: Fetched) -> Option<Fetched> {
        if self.blocks.dropped.remove(&s) {
            self.sources[s].refreshing = false;
            return None;
        }
        let waiting = self.choosing_by(s);
        if waiting.is_empty() {
            return Some(f);
        }
        // A tool that answers with an error (isError) failed: the choice is
        // not made, as when the transport fails.
        if let Some(e) = crate::dash::mapping::error_text(&f.result) {
            self.set_failed(s, e);
            return None;
        }
        self.blocks.staged.insert(s, f);
        for fi in waiting {
            let takers = self.dash.filters.takers_of(fi);
            if !takers.iter().all(|t| self.blocks.staged.contains_key(t)) {
                continue;
            }
            let filt = &mut self.dash.filters.list[fi];
            filt.active = filt.choosing.take().unwrap_or(filt.active);
            self.blocks.chip_at.insert(fi, self.tick().frame);
            for t in takers {
                if let Some(f) = self.blocks.staged.remove(&t) {
                    self.sources[t].now = None;
                    self.set_fetched(t, f);
                }
            }
        }
        None
    }

    /// Source `s` failed, or its command was not confirmed. A choice that
    /// waits on it is not made: the filter keeps its value, its sources
    /// their command and data, and the footer says why. True when `s`
    /// answered a choice.
    pub(in crate::dash::ui) fn choice_failed(&mut self, s: usize, error: &str) -> bool {
        if self.blocks.dropped.remove(&s) {
            self.sources[s].refreshing = false;
            return true;
        }
        let waiting = self.choosing_by(s);
        for &fi in &waiting {
            let filt = &mut self.dash.filters.list[fi];
            let Some(k) = filt.choosing.take() else { continue };
            let why = if error == crate::dash::NOT_CONFIRMED { "its command was not confirmed read-only" } else { error };
            self.status = Some((format!("{} {:?} not chosen: {why}", filt.title, filt.options[k]), true));
            for t in b::apply(&mut self.dash, Some(fi)) {
                crate::dash::prepare(&mut self.dash.sources[t], &self.dash.dir);
                let st = &mut self.sources[t];
                if self.blocks.staged.remove(&t).is_some() || t == s {
                    st.refreshing = false;
                    st.live = false;
                } else if st.refreshing {
                    self.blocks.dropped.insert(t);
                }
            }
        }
        !waiting.is_empty()
    }

    pub(in crate::dash) fn filters_json(&self) -> Value {
        self.dash
            .filters
            .list
            .iter()
            .map(|f| json!({"id": f.id, "title": f.title, "value": f.value(), "options": f.options}))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::spec::{Dashboard, Fetch};
    use crate::dash::ui::blocks::tests::{at, key};
    use crate::dash::ui::body::tests::screen;
    use crate::dash::ui::Fetched;
    use crate::dash::ui::motion::Clock;
    use crate::theme::{Palette, Preset};
    use ratatui::{Terminal, backend::TestBackend};
    use std::collections::BTreeMap;

    const BOARD: &str = r#"title = "Revenue"
[[filter]]
id = "region"
options = ["all", "north", "south"]

[[filter]]
id = "plan"
options = ["Free", "Pro", "Team"]
default = "Pro"

[[source]]
id = "mrr"
file = "{filter.region}.json"

[[source]]
id = "plan"
exec = ["echo", "--plan={filter.plan}"]

[[source]]
id = "fixed"
file = "fixed.json"

[[panel]]
title = "MRR"
source = "mrr"
kind = "kpi"
value = "n"

[[panel]]
title = "Plan"
source = "plan"
kind = "kpi"
value = "n"

[[panel]]
title = "Fixed"
source = "fixed"
kind = "kpi"
value = "n"
"#;

    fn board(spec: &str) -> Dash {
        let mut d = Dash::new(Dashboard::parse(spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        d.clock.set(Clock { pinned: Some(100), ..Clock::default() });
        for s in 0..d.dash.sources.len() {
            let result = json!({"content": [{"type": "text", "text": "{\"n\": 7}"}]});
            d.set_fetched(s, Fetched { at: crate::views::now(), result });
        }
        d
    }

    /// A board of one exec source `s` that takes `filters`, read by a KPI.
    fn exec_board(filters: &str, exec: &str) -> String {
        format!("title = \"t\"\n{filters}\n[[source]]\nid = \"s\"\nexec = {exec}\n[[panel]]\ntitle = \"P\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n")
    }

    /// Review finding 1: the read-only and secret checks run on the values
    /// filled in, not only on the template.
    #[test]
    fn a_value_that_makes_a_source_write_is_refused_at_load_on_restore_and_on_a_choice() {
        let one = exec_board("[[filter]]\nid = \"verb\"\noptions = [\"pr\", \"delete\"]", r#"["gh", "{filter.verb}", "list"]"#);
        let e = format!("{:#}", Dashboard::parse(&one).unwrap_err());
        assert!(e.contains(r#"filter "verb" = "delete": source "s": "delete" looks like it writes or changes something"#), "{e}");
        // Each value reads with the other's default; together they write.
        let two = exec_board(
            "[[filter]]\nid = \"a\"\noptions = [\"x\", \"del\"]\n[[filter]]\nid = \"b\"\noptions = [\"y\", \"ete\"]",
            r#"["tool", "{filter.a}{filter.b}"]"#,
        );
        let mut d = board(&two);
        assert!(d.choose_filter(0, 1).is_some(), "del with y reads");
        assert!(d.choose_filter(1, 1).is_none(), "del with ete writes");
        assert_eq!(d.dash.filters.list[1].value(), "y", "the chip keeps its value");
        let (msg, bad) = d.status.clone().unwrap();
        assert!(bad && msg.contains(r#"B "ete" not chosen: source "s": "delete" looks like it writes"#), "{msg}");
        let mut dash = Dashboard::parse(&two).unwrap();
        let saved = [("a".to_string(), "del".to_string()), ("b".to_string(), "ete".to_string())].into();
        dash.filters.restore(&saved);
        assert_eq!(dash.filters.saved(), [("a".to_string(), "x".to_string()), ("b".to_string(), "y".to_string())].into(), "a saved pair that writes is not restored");
        // Verify: a secret split between the spec and a value is refused too,
        // in an exec's argv and in a tool's args.
        let e = format!("{:#}", Dashboard::parse(&exec_board("[[filter]]\nid = \"k\"\noptions = [\"x\", \"en-fixture-only\"]", r#"["tool", "tok{filter.k}"]"#)).unwrap_err());
        assert!(e.contains(r#"filter "k" = "en-fixture-only""#) && e.contains("secret"), "{e}");
        let tool = "title = \"t\"\n[[filter]]\nid = \"k\"\noptions = [\"x\", \"en-fixture-only\"]\n[[source]]\nid = \"s\"\ncommand = [\"server\"]\ntool = \"list\"\nargs = { q = \"tok{filter.k}\" }\n[[panel]]\ntitle = \"P\"\nsource = \"s\"\nkind = \"text\"\n";
        let e = format!("{:#}", Dashboard::parse(tool).unwrap_err());
        assert!(e.contains(r#"filter "k" = "en-fixture-only""#) && e.contains("secret"), "{e}");
    }

    /// The review's board: an echo of the choice in a text panel, and a
    /// second source that takes it when `two`.
    fn echo_board(two: bool) -> Dash {
        let mut spec = "title = \"t\"\n[[filter]]\nid = \"choice\"\noptions = [\"Plain choice\", \"Second \\\"choice\\\"\"]\n[[source]]\nid = \"s\"\nexec = [\"/bin/echo\", \"{filter.choice}\"]\n[[panel]]\ntitle = \"Echo\"\nsource = \"s\"\nkind = \"text\"\n".to_string();
        if two {
            spec += "[[source]]\nid = \"t\"\nexec = [\"/bin/echo\", \"also {filter.choice}\"]\n[[panel]]\ntitle = \"Also\"\nsource = \"t\"\nkind = \"text\"\n";
        }
        let mut d = Dash::new(Dashboard::parse(&spec).unwrap(), Palette::preset(Preset::Terminal), vec![]);
        d.clock.set(Clock { pinned: Some(100), ..Clock::default() });
        for s in 0..d.dash.sources.len() {
            d.set_fetched(s, echo(if s == 0 { "Plain choice" } else { "also Plain choice" }));
        }
        d
    }

    fn echo(text: &str) -> Fetched {
        Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": text}]}) }
    }

    fn choose_second(d: &mut Dash) -> Option<Effect> {
        key(d, KeyCode::Char('f'));
        key(d, KeyCode::Down);
        d.key(KeyEvent::from(KeyCode::Enter))
    }

    /// Review finding 14: one choice, made from the width the rail leaves,
    /// so at every width the header word or the chip row shows, never
    /// both and never neither.
    #[test]
    fn beside_a_rail_the_word_or_the_chips_show_at_every_width() {
        let spec = r#"title = "t"
nav = "sidebar"
[[filter]]
id = "region"
options = ["east", "west"]
[[source]]
id = "s"
file = "{filter.region}.json"
[[panel]]
title = "A"
source = "s"
kind = "kpi"
value = "n"
[[panel]]
title = "B"
source = "s"
kind = "kpi"
value = "n"
[[page]]
title = "One"
panels = ["A"]
[[page]]
title = "Two"
panels = ["B"]
"#;
        let d = board(spec);
        for w in 60..=120 {
            let shown = screen(&d, w, 20);
            let lines: Vec<&str> = shown.lines().collect();
            let (word, chips) = (lines[0].contains("filters 1"), lines[1].contains("Region [east]"));
            assert!(word != chips, "{w} columns: word {word}, chips {chips}\n{shown}");
        }
    }

    /// Review finding 2: the chip, the saved choice and the data change
    /// together, once the new choice's data has landed.
    #[test]
    fn a_declined_or_failed_choice_keeps_the_chip_the_saved_choice_and_the_data() {
        let plain = BTreeMap::from([("choice".to_string(), "Plain choice".to_string())]);
        let kept = |d: &Dash, why: &str| {
            let shown = screen(d, 100, 12);
            assert!(shown.lines().nth(1).unwrap().contains("Choice [Plain choice]"), "{shown}");
            let panels: Vec<&str> = shown.lines().skip(2).take(9).collect();
            assert!(panels[1].contains("Plain choice") && !panels.concat().contains("Second"), "{shown}");
            assert_eq!(d.dash.filters.saved(), plain);
            assert!(matches!(&d.dash.sources[0].fetch, Fetch::Exec(a) if a[1] == "Plain choice"), "{:?}", d.dash.sources[0].fetch);
            assert!(d.sources.iter().all(|s| !s.refreshing && s.error.is_none()));
            let (msg, bad) = d.status.clone().unwrap();
            assert!(bad && msg == format!("Choice \"Second \\\"choice\\\"\" not chosen: {why}"), "{msg}");
        };
        // f, Down, Enter, then n at the question: the command is not run.
        let mut d = echo_board(false);
        assert_eq!(choose_second(&mut d), Some(Effect::Refresh(vec![0])));
        d.set_failed(0, crate::dash::NOT_CONFIRMED.into());
        kept(&d, "its command was not confirmed read-only");
        // Confirmed, but the command fails.
        assert_eq!(choose_second(&mut d), Some(Effect::Refresh(vec![0])));
        d.start_refresh(&[0]);
        let waiting = screen(&d, 100, 12);
        assert!(waiting.lines().nth(1).unwrap().contains("Choice [Plain choice → Second \"choice\"]"), "{waiting}");
        d.set_failed(0, "exit 1".into());
        kept(&d, "exit 1");
        // The source answers, but with a tool error (isError): Codex's
        // "fixture refused south". It is a failure, not data.
        assert_eq!(choose_second(&mut d), Some(Effect::Refresh(vec![0])));
        d.start_refresh(&[0]);
        let refused = json!({"isError": true, "content": [{"type": "text", "text": "fixture refused south"}]});
        d.set_fetched(0, crate::dash::ui::Fetched { at: crate::views::now(), result: refused });
        kept(&d, "the tool returned an error: fixture refused south");
        // Two sources: one lands and waits; the other fails, and the first
        // one's data is dropped too.
        let mut d = echo_board(true);
        assert_eq!(choose_second(&mut d), Some(Effect::Refresh(vec![0, 1])));
        d.start_refresh(&[0, 1]);
        d.set_fetched(0, echo("Second \"choice\""));
        assert!(screen(&d, 100, 12).lines().nth(1).unwrap().contains("Choice [Plain choice →"), "the chip waits for both");
        d.set_failed(1, "exit 1".into());
        kept(&d, "exit 1");
        // Both land: all three change at once, with no change line across choices.
        assert_eq!(choose_second(&mut d), Some(Effect::Refresh(vec![0, 1])));
        d.start_refresh(&[0, 1]);
        d.set_fetched(1, echo("also Second \"choice\""));
        assert!(!screen(&d, 100, 12).contains("also Second"), "the first to land waits");
        d.set_fetched(0, echo("Second \"choice\""));
        let shown = screen(&d, 100, 12);
        assert!(shown.lines().nth(1).unwrap().contains("Choice [Second \"choice\"]") && shown.contains("also Second"), "{shown}");
        assert_eq!(d.dash.filters.saved()["choice"], "Second \"choice\"");
        assert!(d.sources.iter().all(|s| s.prev.is_none() && !s.refreshing));
    }

    fn line(d: &Dash, w: u16, h: u16, y: usize) -> String {
        screen(d, w, h).lines().nth(y).unwrap_or_default().trim_end().to_string()
    }

    /// Whether the cells of `text` on row `y` are bold.
    fn bold(d: &Dash, y: u16, text: &str) -> bool {
        let mut t = Terminal::new(TestBackend::new(160, 40)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let buf = t.backend().buffer();
        let row: String = (0..160).map(|x| buf[(x, y)].symbol().to_string()).collect();
        let x = row.find(text).unwrap() as u16;
        buf[(x, y)].modifier.contains(Modifier::BOLD)
    }

    #[test]
    fn the_chips_sit_under_the_header_and_fold_into_one_word_when_narrow() {
        let mut d = board(BOARD);
        assert_eq!(line(&d, 160, 40, 1), " Region [all] · Plan [Pro]");
        let narrow = screen(&d, 60, 20);
        assert!(narrow.lines().next().unwrap().contains("filters 2"), "{narrow}");
        assert!(narrow.lines().nth(1).unwrap().starts_with('╭'), "no chip row: {narrow}");
        // The word is what a click opens.
        let x = narrow.lines().next().unwrap().chars().position(|c| c == 'f').unwrap() as u16;
        assert_eq!(d.hit_at(x, 0), Some(Hit::Filter(0)));
        // Hovering a chip lists its options at the row's end.
        screen(&d, 160, 40);
        d.hover = Some(Hit::Filter(0));
        assert!(line(&d, 160, 40, 1).ends_with("all · north · south · click to choose"));
        // --print names the active filters above the panels, at any width.
        d.hover = None;
        d.print = true;
        for w in [100, 40] {
            let printed = crate::dash::print(&d, w);
            assert_eq!(printed.lines().nth(1), Some(" filters: Region all · Plan Pro"), "{printed}");
        }
        assert_eq!(d.filters_json()[1], json!({"id": "plan", "title": "Plan", "value": "Pro", "options": ["Free", "Pro", "Team"]}));
        // Chips that do not fit fold into `+N`.
        let many = BOARD.replace("options = [\"Free\", \"Pro\", \"Team\"]", "title = \"A plan with a very long name indeed, far too long for one row\"\noptions = [\"Free\", \"Pro\", \"Team\"]");
        let d = board(&many);
        assert_eq!(line(&d, 80, 20, 1), " Region [all] · +1");
    }

    #[test]
    fn a_choice_fills_only_its_sources_and_refetches_them_under_the_needle() {
        let mut d = board(BOARD);
        screen(&d, 160, 40);
        key(&mut d, KeyCode::Char('f'));
        let open = screen(&d, 160, 40);
        assert!(open.contains("╭ Region ") && open.contains("│ ● all") && open.contains("│   north"), "{open}");
        key(&mut d, KeyCode::Down);
        let effect = d.key(KeyEvent::from(KeyCode::Enter));
        assert_eq!(effect, Some(Effect::Refresh(vec![0])), "only the source that takes it");
        assert!(matches!(&d.dash.sources[0].fetch, Fetch::File(p) if p.to_str() == Some("north.json")));
        assert!(matches!(&d.dash.sources[2].fetch, Fetch::File(p) if p.to_str() == Some("fixed.json")));
        assert!(d.sources[0].now.is_some() && d.panels[0].data.is_ok(), "the old choice's data shows until the new lands");
        d.start_refresh(&[0]);
        let shown = screen(&d, 160, 40);
        assert!(shown.lines().nth(1).unwrap().contains("Region [all → north]"), "{shown}");
        let corners: Vec<&str> = shown.lines().nth(2).unwrap().split('╮').collect();
        assert!(corners[0].contains("refreshing") && !corners[1].contains("refreshing"), "{shown}");
        // Another choice waits for the refresh to land.
        key(&mut d, KeyCode::Char('f'));
        key(&mut d, KeyCode::Down);
        assert_eq!(d.key(KeyEvent::from(KeyCode::Enter)), None);
        assert!(d.status.as_ref().is_some_and(|s| s.0.contains("a refresh is running")));
        // It lands: the chip changes, bold for 300 ms, then rests.
        d.set_fetched(0, Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": "{\"n\": 5}"}]}) });
        assert!(line(&d, 160, 40, 1).starts_with(" Region [north] ·"));
        assert!(bold(&d, 1, "north"));
        at(&d, 100 + m::SETTLE);
        assert!(!bold(&d, 1, "north"));
        assert!(d.sources[0].prev.is_none(), "no change line compares across choices");
        // Reduced motion: the rest frame at once.
        let mut still = board(BOARD);
        still.hold_still();
        key(&mut still, KeyCode::Char('f'));
        key(&mut still, KeyCode::Up);
        key(&mut still, KeyCode::Right);
        key(&mut still, KeyCode::Down);
        assert_eq!(still.key(KeyEvent::from(KeyCode::Enter)), Some(Effect::Refresh(vec![1])));
        assert!(!bold(&still, 1, "Team"));
    }

    #[test]
    fn esc_then_a_click_on_the_closed_menus_option_chooses_nothing() {
        use crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let mut d = board(BOARD);
        d.dash.chrome = crate::dash::spec::Chrome::Always;
        screen(&d, 160, 40);
        key(&mut d, KeyCode::Char('f'));
        screen(&d, 160, 40);
        let (x, y) = (0..40).flat_map(|y| (0..160).map(move |x| (x, y))).find(|&(x, y)| d.hit_at(x, y) == Some(Hit::FilterOption(0, 1))).unwrap();
        let active = d.dash.filters.list[0].active;
        let click = Event::Mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
        let (effects, _) = d.batch(&[Event::Key(KeyEvent::from(KeyCode::Esc)), click]);
        assert!(effects.is_empty(), "{effects:?}");
        assert_eq!((d.blocks.menu, d.dash.filters.list[0].active), (None, active));
    }

    /// Review 8: a toast is no part of the menu, so a click on it closes the
    /// menu as a click anywhere else does.
    #[test]
    fn a_click_on_a_toast_closes_the_menu() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let mut d = board(BOARD);
        d.dash.chrome = crate::dash::spec::Chrome::Always;
        d.toast(crate::dash::ui::motion::State::Done, "toast over the board".into());
        key(&mut d, KeyCode::Char('f'));
        let s = screen(&d, 160, 40);
        assert!(d.blocks.menu.is_some(), "{s}");
        let (y, row) = s.lines().enumerate().find(|(_, r)| r.contains("toast over the board")).expect(&s);
        let x = row[..row.find("toast over").unwrap()].chars().count() as u16;
        let focus = d.focus;
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y as u16, modifiers: KeyModifiers::NONE });
        assert_eq!((d.blocks.menu, d.focus, d.popup.is_none()), (None, focus, true), "{s}");
    }

    #[test]
    fn clicks_open_choose_and_close_and_a_command_is_resolved_again() {
        let mut d = board(BOARD);
        screen(&d, 160, 40);
        d.click(Some(Hit::Filter(1)));
        assert_eq!(d.blocks.menu, Some((1, 1)));
        screen(&d, 160, 40);
        d.hover = Some(Hit::FilterOption(1, 2));
        assert!(screen(&d, 160, 40).contains("│ ● Pro"));
        assert_eq!(d.click(Some(Hit::FilterOption(1, 2))), Some(Effect::Refresh(vec![1])));
        assert!(matches!(&d.dash.sources[1].run, Some(Ok(c)) if c.args == ["--plan=Team"]), "{:?}", d.dash.sources[1].run);
        d.set_fetched(1, Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": "{\"n\": 5}"}]}) });
        // Choosing what is already chosen closes and fetches nothing.
        d.click(Some(Hit::Filter(1)));
        assert_eq!(d.click(Some(Hit::FilterOption(1, 2))), None);
        // A click anywhere else closes the options and does nothing more.
        d.click(Some(Hit::Filter(0)));
        let focus = d.focus;
        assert_eq!(d.click(Some(Hit::Panel(2))), None);
        assert_eq!((d.blocks.menu, d.focus), (None, focus));
        // Esc, f and q close; ← → go round the filters.
        key(&mut d, KeyCode::Char('f'));
        key(&mut d, KeyCode::Left);
        assert_eq!(d.blocks.menu, Some((1, 2)));
        key(&mut d, KeyCode::Esc);
        assert_eq!(d.blocks.menu, None);
        // On a narrow board the options open under the header word, and
        // still fit a short one.
        key(&mut d, KeyCode::Char('f'));
        let small = screen(&d, 30, 8);
        assert!(small.contains("● all"), "{small}");
    }

    #[test]
    fn an_action_on_f_keeps_it_and_odd_filters_give_words() {
        let with = format!("{BOARD}\n[[action]]\nkey = \"f\"\nlabel = \"Flag\"\nexec = [\"echo\", \"hi\"]\n");
        let mut d = board(&with);
        key(&mut d, KeyCode::Char('f'));
        assert_eq!(d.blocks.menu, None);
        let problem = |spec: String| Dashboard::parse(&spec).err().map(|e| format!("{e:#}")).unwrap_or_default();
        for (bad, why) in [
            (BOARD.replace("{filter.region}.json", "{filter.zone}.json"), "no filter \"zone\" (filters: region, plan)"),
            (BOARD.replace("file = \"{filter.region}.json\"", "file = \"all.json\""), "filter \"region\": no source takes it"),
            (BOARD.replace("default = \"Pro\"", "default = \"Gold\""), "the default \"Gold\" is not one of its options"),
            (BOARD.replace("[\"all\", \"north\", \"south\"]", "[\"all\", \"all\"]"), "\"all\" is an option twice"),
            (BOARD.replace("[\"all\", \"north\", \"south\"]", "[]"), "give 1 to 20 options"),
            (BOARD.replace("id = \"plan\"\noptions", "id = \"region\"\noptions"), "the id is used twice"),
            (BOARD.replace("[\"echo\", \"--plan={filter.plan}\"]", "[\"{filter.plan}\"]"), "the program cannot be a {filter}"),
            (BOARD.replace("\"south\"]", "\"bearer-made-up\"]"), "looks like it holds a secret"),
        ] {
            let e = problem(bad);
            assert!(e.contains(why), "{why}: {e}");
        }
    }

    #[test]
    fn the_choice_persists_per_board() {
        let dir = std::env::temp_dir().join(format!("mcpv-filters-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (f, n) in [("all", 3), ("north", 1), ("south", 2), ("fixed", 0)] {
            std::fs::write(dir.join(format!("{f}.json")), format!("{{\"n\": {n}}}")).unwrap();
        }
        std::fs::write(dir.join("board.toml"), BOARD).unwrap();
        let path = dir.join("board.toml");
        let (name, dash) = crate::dash::load(path.to_str().unwrap()).unwrap();
        let mut d = Dash::new(dash, Palette::preset(Preset::Terminal), vec![]);
        d.click(Some(Hit::Filter(0)));
        d.click(Some(Hit::FilterOption(0, 2)));
        // Saved only once its data has landed.
        let saved = |d: &Dash| {
            crate::dash::write_cache(&name, &d.dash, &d.sources);
            crate::dash::load(path.to_str().unwrap()).unwrap().1
        };
        assert_eq!(saved(&d).filters.list[0].value(), "all");
        d.set_fetched(0, Fetched { at: crate::views::now(), result: json!({"content": [{"type": "text", "text": "{\"n\": 2}"}]}) });
        let again = saved(&d);
        assert_eq!(again.filters.list[0].value(), "south");
        assert!(matches!(&again.sources[0].fetch, Fetch::File(p) if p.to_str() == Some("south.json")));
        assert_eq!(again.filters.list[1].value(), "Pro", "untouched filters keep their default");
        let _ = std::fs::remove_file(crate::dash::cache_file(&name, &again));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
