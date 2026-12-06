//! Drawing for the card kinds in `cards.rs`: stat cards and the rest of the
//! data display. The house rules hold: theme colours by role, every number
//! printed, states as a glyph and a word, a one-line form that drops whole
//! parts as it narrows, and motion in four states (entrance, update,
//! attention, rest) built on `ui/motion`.

mod board;
mod tree;
mod cohort;
mod month;
mod compare;
mod changelog;
mod badges;
mod a2ui;
mod groups;
mod data_table;
mod tool_calls;
mod tokens;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use super::motion::enter::{arrived, grown};
use super::{Dash, Effect, Hit, big_text};
use crate::dash::cards::{self, Card, Move, Stat};
use crate::dash::mapping::{Format, NumFmt, fmt_num};
use crate::dash::model::PanelData;
use crate::dash::spec::Kind;
use crate::motion as m;

/// Card kinds whose items scroll with the wheel.
pub fn scrolls(k: Kind) -> bool {
    matches!(k, Kind::TokenMeter)
}

/// Terminal cells a string takes.
fn cells(s: &str) -> usize {
    super::charts::cells(s)
}

fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(Span::width).sum()
}

/// The first of `forms` that fits `w` cells, else the last.
fn first_fit(forms: Vec<Vec<Span<'static>>>, w: usize) -> Vec<Span<'static>> {
    let n = forms.len();
    forms.into_iter().enumerate().find(|(k, f)| spans_width(f) <= w || k + 1 == n).map(|x| x.1).unwrap_or_default()
}

impl Dash {
    fn card(&self, i: usize) -> Option<&Card> {
        match &self.panels[i].data {
            Ok(PanelData::Card(c)) => Some(c),
            _ => None,
        }
    }

    fn card_before(&self, i: usize) -> Option<&Card> {
        match &self.panels[i].before {
            Some(PanelData::Card(c)) => Some(c),
            _ => None,
        }
    }

    // -----------------------------------------------------------------------
    // Sizes
    // -----------------------------------------------------------------------

    pub(super) fn card_height(&self, i: usize) -> u16 {
        match self.card(i) {
            Some(Card::Stat(s)) => 2 + 3 + 1 + 1 + 1 + u16::from(s.note.is_some()),
            Some(Card::Tokens(_)) => self.tokens_height(i),
            Some(Card::Board(b)) => b.len() as u16 + 2,
            // The header, the cohorts and the average, inside the border.
            Some(Card::Cohort(c)) => c.cohorts.len() as u16 + 4,
            Some(Card::Tree(t)) => self.tree_height(i, t),
            // The weekdays, two lines a week and the month's line.
            Some(Card::Month(mo)) => 2 * mo.weeks().max(5) as u16 + 4,
            Some(Card::Compare(c)) => Self::compare_height(c),
            Some(Card::Changelog(e)) => self.changelog_height(e),
            Some(Card::Badges(b)) => Self::badges_height(b),
            Some(Card::A2ui(u)) => Self::a2ui_height(u),
            None => match self.dash.panels[i].kind {
                Kind::StatCard => 8,
                _ => 6,
            },
        }
    }

    pub(super) fn card_min(&self, i: usize) -> u16 {
        match self.dash.panels[i].kind {
            Kind::StatCard => 4,
            Kind::TokenMeter => 3,
            Kind::Tree => 4,
            Kind::Badges => 3,
            Kind::A2ui => 3,
            _ => 5,
        }
    }

    pub(super) fn card_max(&self, i: usize) -> u16 {
        self.natural_height(i)
    }

    /// Box rows (border included) the full form needs.
    pub(super) fn card_fits(&self, i: usize) -> u16 {
        match self.dash.panels[i].kind {
            Kind::StatCard => 4,
            _ => 4,
        }
    }

    // -----------------------------------------------------------------------
    // Drawing
    // -----------------------------------------------------------------------

    pub(super) fn draw_card(&self, f: &mut Frame, i: usize, r: Rect, c: &Card, color: Color, hovered: Option<usize>) {
        match c {
            Card::Stat(s) => self.draw_stat(f, i, r, s, color, hovered),
            Card::Tokens(t) => self.draw_tokens(f, i, r, t, color, hovered),
            Card::Board(b) => self.draw_board(f, i, r, b, color, hovered),
            Card::Cohort(c) => self.draw_cohort(f, i, r, c, color, hovered),
            Card::Tree(t) => self.draw_tree(f, i, r, t, color, hovered),
            Card::Month(mo) => self.draw_month(f, i, r, mo, color, hovered),
            Card::Compare(c) => self.draw_compare(f, i, r, c, color, hovered),
            Card::Changelog(e) => self.draw_changelog(f, i, r, e, color, hovered),
            Card::Badges(b) => self.draw_badges(f, i, r, b, color, hovered),
            Card::A2ui(u) => self.draw_a2ui(f, i, r, u, hovered),
        }
    }

    /// The tone of a move: good or bad by `good`, muted when flat.
    fn move_color(&self, better: Option<bool>) -> Color {
        match better {
            Some(true) => self.palette.good,
            Some(false) => self.palette.bad,
            None => self.palette.muted,
        }
    }

    /// The stat's number as it draws now: counting up from zero on its
    /// first data, settling in eighths on an update.
    fn stat_shown(&self, i: usize, s: &Stat) -> serde_json::Value {
        let Some(n) = s.number() else { return s.value.clone() };
        let tick = self.tick();
        let v = if let Some(u) = self.entrance(i) {
            n * grown(Some(u))
        } else if let (Some(fr), Some(Card::Stat(b))) = (self.updating(i, tick), self.card_before(i)) {
            b.number().map_or(n, |b| m::settle(b, n, fr))
        } else {
            n
        };
        // A whole number counts in whole steps, never through "153.62".
        let v = if n.fract() == 0.0 { v.round() } else { v };
        serde_json::Number::from_f64(v).map_or(s.value.clone(), serde_json::Value::Number)
    }

    fn draw_stat(&self, f: &mut Frame, i: usize, r: Rect, s: &Stat, color: Color, _hovered: Option<usize>) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        self.hit(r, Hit::Item(i, 0));
        let pad = u16::from(r.width >= 16);
        let r = Rect::new(r.x + pad, r.y, r.width.saturating_sub(2 * pad), r.height);
        let w = r.width as usize;
        let h = r.height as usize;
        let shown = self.stat_shown(i, s);
        let exact = cards::stat_text(&Stat { value: shown, ..s.clone() }, &p.fmt);
        let alarm = self.kpi_alarm(i);
        let mut vstyle = Style::default().fg(alarm.map_or(color, |a| a.0)).add_modifier(Modifier::BOLD);
        if let Some(a) = alarm {
            vstyle = vstyle.add_modifier(a.2);
        }
        if s.number().is_none() {
            vstyle = self.st(pal.muted).add_modifier(Modifier::BOLD);
        }
        let entering = self.entrance(i);
        let delta = s.delta();
        let mv = delta.map(|d| d.1);
        let tone = self.move_color(mv.and_then(|mv| s.better(mv)));
        // The value: big digits in a card of five rows and thirty cells when
        // the exact text fits them, else bold text, so a strip reads evenly.
        let big = big_text(&exact);
        let use_big = s.number().is_some() && h >= 5 && w >= 28 && cells(&big[0]) <= w;
        // The delta line: the badge, then the amount and the period words
        // when they fit whole. Every card in a strip reads the same way.
        let mut delta_line: Vec<Span<'static>> = vec![];
        if let Some((d, mv)) = delta {
            // The period words outrank the amount: "▲ +12.5% vs last month".
            let b = Span::styled(cards::badge(Some(mv)), self.st(tone).add_modifier(Modifier::BOLD));
            let amount = Span::styled(format!(" {}", cards::signed(d, &p.fmt)), self.st(tone));
            let words = Span::styled(format!(" {}", s.period_words()), self.st(pal.muted));
            let mut forms = vec![];
            if mv != Move::Flat && d.is_finite() {
                forms.push(vec![b.clone(), amount, words.clone()]);
            }
            forms.extend([vec![b.clone(), words], vec![b]]);
            delta_line = first_fit(forms, w);
        }
        if let Some((_, word, m)) = alarm {
            delta_line.push(Span::styled(format!("  {word}"), self.st(alarm.map_or(tone, |a| a.0)).add_modifier(m)));
        }
        // The trend in words, shortest last: the judgement outlasts the arrow.
        let trend = mv.map(|mv| {
            let (word, short) = match mv {
                Move::Up(_) => ("Trending up", "Up"),
                Move::Down(_) => ("Trending down", "Down"),
                Move::Flat => ("Holding flat", "Flat"),
                Move::New(_) => ("New since the baseline", "New"),
            };
            let judge = match (s.good_down, s.better(mv)) {
                (true, Some(true)) => " · better",
                (true, Some(false)) => " · worse",
                _ => "",
            };
            let arrow = match mv {
                Move::Up(_) => " ↗",
                Move::New(d) if d > 0.0 => " ↗",
                Move::Down(_) | Move::New(_) => " ↘",
                Move::Flat => "",
            };
            [format!("{word}{judge}{arrow}"), format!("{word}{judge}"), format!("{short}{judge}{arrow}")]
                .into_iter()
                .find(|t| cells(t) <= w)
                .unwrap_or_else(|| super::compact::cut_words(&format!("{short}{judge}"), w))
        });
        let mut under: Vec<(u8, Line<'static>)> = vec![];
        if !delta_line.is_empty() {
            // The badge draws last: its row waits, empty, so nothing shifts.
            under.push((3, if entering.is_some() { Line::default() } else { Line::from(delta_line) }));
        }
        if let Some(t) = trend {
            under.push((1, Line::from(Span::styled(t, Style::default().fg(pal.text).add_modifier(Modifier::BOLD)))));
        }
        let note = s.note.as_deref().map(|n| super::agents::wrap(n, w));
        if note.is_some() {
            under.push((2, Line::default()));
        }
        let value_rows = if use_big { 3 } else { 1 };
        while value_rows + under.len() > h && !under.is_empty() {
            let k = under.iter().enumerate().min_by_key(|(_, (rank, _))| *rank).map(|(k, _)| k).unwrap_or(0);
            under.remove(k);
        }
        // The note is last and takes the rows to spare, wrapped at words.
        if let Some(lines) = note.filter(|_| under.last().is_some_and(|l| l.0 == 2)) {
            under.pop();
            let room = h.saturating_sub(value_rows + under.len() + usize::from(!under.is_empty())).max(1);
            let shown = lines.len().min(room);
            for (k, l) in lines.iter().take(shown).enumerate() {
                let l = if k + 1 == shown && shown < lines.len() { super::compact::cut_words(&format!("{l}…"), w) } else { l.clone() };
                under.push((2, Line::from(Span::styled(l, self.st(pal.muted)))));
            }
        }
        // Entrance: the lines under the value arrive one after another.
        if entering.is_some() {
            under.truncate(arrived(under.len(), entering));
        }
        let spacer = usize::from(value_rows + under.len() < h && !under.is_empty());
        // A changed value goes bold from its first changed character.
        #[allow(irrefutable_let_patterns)]
        let before_text = self.card_before(i).and_then(|b| if let Card::Stat(b) = b { Some(cards::stat_text(b, &p.fmt)) } else { None });
        let final_text = cards::stat_text(s, &p.fmt);
        let flash_from = (self.updating(i, self.tick()).is_some() && before_text.as_deref() != Some(&final_text))
            .then(|| before_text.as_deref().map_or(0, |b| b.chars().zip(final_text.chars()).take_while(|(a, b)| a == b).count()));
        let buf = f.buffer_mut();
        let mut y = r.y;
        if use_big {
            let from_col = flash_from.map(|k| {
                let head: String = final_text.chars().take(k).collect();
                if head.is_empty() { 0 } else { cells(&big_text(&head)[0]) + 1 }
            });
            for row in &big {
                buf.set_stringn(r.x, y, row, w, vstyle.remove_modifier(Modifier::BOLD).add_modifier(if alarm.is_some() { Modifier::BOLD } else { Modifier::empty() }));
                if let Some(c) = from_col.filter(|c| *c < cells(row)) {
                    let tail: String = row.chars().skip(c).collect();
                    buf.set_stringn(r.x + c as u16, y, &tail, w.saturating_sub(c), vstyle.add_modifier(Modifier::BOLD));
                }
                y += 1;
            }
        } else {
            let spans = match flash_from {
                Some(_) => self.flash(i, before_text.as_deref(), &exact, vstyle.remove_modifier(Modifier::BOLD)),
                None => vec![Span::styled(exact.clone(), vstyle)],
            };
            let line = Line::from(spans);
            let line = if line.width() > w {
                Line::from(Span::styled(super::charts::trunc(&exact, w), vstyle))
            } else {
                line
            };
            buf.set_line(r.x, y, &line, r.width);
            y += 1;
        }
        y += spacer as u16;
        for (_, line) in under {
            if y >= r.bottom() {
                break;
            }
            buf.set_line(r.x, y, &line, r.width);
            y += 1;
        }
    }

    // -----------------------------------------------------------------------
    // One line, the strip, and the skeleton
    // -----------------------------------------------------------------------

    /// The panel in one line, richest form first; the title is already
    /// beside it, so the line never repeats it.
    pub(super) fn card_line(&self, i: usize, c: &Card, w: usize) -> Vec<Span<'static>> {
        match c {
            Card::Stat(s) => self.stat_line(i, s, w),
            Card::Tokens(t) => self.tokens_line(i, t, w),
            Card::Board(b) => self.board_line(i, b, w),
            Card::Cohort(c) => self.cohort_line(c, w),
            Card::Tree(t) => self.tree_line(i, t, w),
            Card::Month(mo) => self.month_line(i, mo, w),
            Card::Compare(c) => self.compare_line(c, w),
            Card::Changelog(e) => self.changelog_line(e, w),
            Card::Badges(b) => self.badges_line(i, b, w),
            Card::A2ui(u) => self.a2ui_line(u, w),
        }
    }

    fn stat_forms(&self, i: usize, s: &Stat) -> Vec<Vec<Span<'static>>> {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let color = self.panel_color(i);
        let strong = Style::default().fg(color).add_modifier(Modifier::BOLD);
        let exact = cards::stat_text(s, &p.fmt);
        let short = match s.number() {
            Some(n) => {
                let money = p.fmt.format == Format::Money;
                fmt_num(n, &NumFmt {
                    format: Format::Compact,
                    prefix: p.fmt.prefix.clone().or(money.then(|| "$".into())),
                    suffix: p.fmt.suffix.clone(),
                })
            }
            None => exact.clone(),
        };
        let mv = s.delta().map(|d| d.1);
        let tone = self.st(self.move_color(mv.and_then(|mv| s.better(mv))));
        let badge = cards::badge(mv);
        let tight = match badge.find(" too large") {
            Some(k) => badge[..k].to_string(),
            None => badge.replace("▲ ", "▲").replace("▼ ", "▼").replace(['+', '−'], ""),
        };
        let words = s.period_words();
        let v = |t: &str| Span::styled(t.to_string(), strong);
        let sp = || Span::raw(" ");
        match mv {
            None => vec![vec![v(&exact)], vec![v(&short)]],
            Some(_) => vec![
                vec![v(&exact), sp(), Span::styled(badge.clone(), tone), sp(), Span::styled(words, self.st(pal.muted))],
                vec![v(&exact), sp(), Span::styled(badge.clone(), tone)],
                vec![v(&short), sp(), Span::styled(badge, tone)],
                vec![v(&short), sp(), Span::styled(tight, tone)],
                vec![v(&short)],
            ],
        }
    }

    fn stat_line(&self, i: usize, s: &Stat, w: usize) -> Vec<Span<'static>> {
        first_fit(self.stat_forms(i, s), w)
    }

    /// A card in the number strip: its short form.
    pub(super) fn card_strip(&self, i: usize, c: &Card) -> Vec<Span<'static>> {
        match c {
            Card::Stat(s) => {
                let forms = self.stat_forms(i, s);
                let n = forms.len();
                forms.into_iter().nth(n.saturating_sub(2)).unwrap_or_default()
            }
            Card::Tokens(t) => self.tokens_line(i, t, 24),
            Card::Board(b) => self.board_line(i, b, 24),
            Card::Cohort(c) => self.cohort_line(c, 24),
            Card::Tree(t) => self.tree_line(i, t, 24),
            Card::Month(mo) => self.month_line(i, mo, 24),
            Card::Compare(c) => self.compare_line(c, 24),
            Card::Changelog(e) => self.changelog_line(e, 24),
            Card::Badges(b) => self.badges_line(i, b, 24),
            Card::A2ui(u) => self.a2ui_line(u, 24),
        }
    }

    /// The card's shape while its first data loads: (indent, length) per row.
    pub(super) fn card_shape(&self, i: usize, w: usize, rows: usize) -> Vec<(usize, usize)> {
        let pad = usize::from(w >= 16);
        let inner = w.saturating_sub(2 * pad);
        match self.dash.panels[i].kind {
            Kind::StatCard => {
                let digits = (inner * 3 / 5).max(3);
                let mut out: Vec<(usize, usize)> = (0..rows.min(3)).map(|_| (pad, digits)).collect();
                for (k, frac) in [0.7, 0.55, 0.8].iter().enumerate() {
                    if out.len() + 1 < rows && k < 3 {
                        out.push((pad, ((inner as f64) * frac) as usize));
                    }
                }
                out
            }
            _ => (0..rows).map(|k| (0, w * [9, 7, 8, 6][k % 4] / 10)).collect(),
        }
    }

    // -----------------------------------------------------------------------
    // Keys, scroll, attention
    // -----------------------------------------------------------------------

    /// A card panel's own keys. None hands the key on.
    pub(super) fn card_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        // `g` and `G` are not reserved: a spec action on either wins over
        // any card's own top and bottom.
        if let KeyCode::Char(c @ ('g' | 'G')) = k.code
            && self.dash.actions.iter().any(|a| a.key == c)
        {
            return None;
        }
        self.a2ui_key(k).or_else(|| self.tree_key(k)).or_else(|| self.month_key(k)).or_else(|| self.compare_key(k)).or_else(|| self.cohort_key(k)).or_else(|| self.group_key(k)).or_else(|| self.data_key(k))
    }

    /// Keys the focused card answers, for help.
    pub(super) fn card_keys(&self, i: usize) -> Vec<(&'static str, &'static str)> {
        match self.dash.panels.get(i).map(|p| p.kind) {
            Some(Kind::StatCard) => vec![("Enter", "the value, its baseline and the change, as text")],
            Some(Kind::TokenMeter) => vec![("↑↓", "a context"), ("Enter", "its tokens and costs, as text")],
            Some(Kind::Changelog) => vec![("↑↓", "an entry"), ("Enter", "the whole entry, its notes as written")],
            Some(Kind::Badges) => vec![("←→", "a badge"), ("Enter", "the panel's action on it, behind y/N; without one, the badge as text")],
            Some(Kind::A2ui) => vec![
                ("↑↓", "scroll"),
                ("←→", "a button"),
                ("Enter", "the board's action on the button, behind y/N; a dim button has none"),
            ],
            Some(Kind::Tree) => vec![
                ("↑↓", "a node"),
                ("←", "fold the node, or go to its parent"),
                ("→", "open the node, or go to its first child"),
                ("/", "filter by name, keeping ancestors"),
            ],
            Some(Kind::Table) if self.dash.panels.get(i).is_some_and(crate::dash::cards::is_versus) => vec![
                ("←→", "an option; narrow, the option shown"),
                ("↑↓", "a feature"),
                ("Enter", "the cell, whether it is best, and its note"),
            ],
            Some(Kind::Calendar) if self.dash.panels.get(i).is_some_and(crate::dash::cards::is_month) => vec![
                ("←→", "a day"),
                ("↑↓", "a week"),
                ("Enter", "the day's value and its rows"),
            ],
            Some(Kind::Heatmap) if self.dash.panels.get(i).is_some_and(crate::dash::cards::is_cohort) => vec![
                ("↑↓", "a cohort"),
                ("←→", "a period"),
                ("Enter", "the cell's share, its count and the cohort's size"),
            ],
            Some(Kind::Table) if self.is_grouped(i) => vec![
                ("←", "fold the selected row's group"),
                ("→", "open a folded group"),
                ("F", "fold every group, or open them all"),
            ],
            Some(Kind::Table) if self.is_data_table(i) => {
                let p = &self.dash.panels[i];
                let mut keys = vec![];
                if !p.facets.is_empty() {
                    keys.push(("f", "filter by the next facet chip; Esc clears"));
                }
                if p.select {
                    keys.extend([("space", "tick the row"), ("a", "tick every row shown, or none"), ("Y", "copy the ticked rows")]);
                }
                keys.extend([("c", "choose the columns"), ("PgUp PgDn", "a page")]);
                keys
            }
            _ => vec![],
        }
    }

    pub(super) fn card_scroll(&mut self, i: usize, d: i64) {
        let max = self.len(i).saturating_sub(self.view(i));
        let ps = &mut self.panels[i];
        ps.offset = (ps.offset as i64 + d).clamp(0, max as i64) as usize;
    }

    /// The panel's one loop, in its title, while something waits on the owner.
    pub(super) fn card_mark(&self, i: usize, c: &Card) -> Option<String> {
        match c {
            Card::Tree(t) => self.tree_mark(i, t),
            Card::Month(mo) => self.month_mark(i, mo),
            Card::Badges(b) => self.badges_mark(b),
            _ => None,
        }
    }

    /// Enter on a card that opens its own view. False hands it on.
    pub(super) fn card_enter(&mut self, i: usize) -> bool {
        self.changelog_enter(i) || self.badges_enter(i) || self.a2ui_enter(i)
    }

    /// Hover text a card words itself, with the pinned clock.
    pub(super) fn cards_caption(&self, _i: usize, d: &PanelData, item: usize) -> Option<String> {
        match d {
            PanelData::Card(Card::Changelog(e)) => self.changelog_caption(e, item),
            _ => None,
        }
    }

    /// Toasts for what changed in a card panel with its last fetch.
    pub(super) fn card_toasts(&mut self, i: usize) {
        match self.dash.panels[i].kind {
            Kind::TokenMeter => self.tokens_toasts(i),
            Kind::Changelog => self.changelog_toasts(i),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::spec::Dashboard;
    use crate::dash::ui::{Fetched, motion::Clock};
    use crate::theme::{Palette, Preset};
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::{Value, json};

    /// A dashboard of `panels` over one file source, at a pinned frame.
    pub(crate) fn fed(panels: &str, data: Value, frame: u64) -> Dash {
        let spec = format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{panels}");
        let spec = Dashboard::parse(&spec).unwrap_or_else(|e| panic!("{e:#}"));
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        d.clock.set(Clock { pinned: Some(frame), now: Some(1_796_500_000), ..Clock::default() });
        feed(&mut d, data);
        d
    }

    pub(crate) fn feed(d: &mut Dash, data: Value) {
        let result = json!({"content": [{"type": "text", "text": data.to_string()}]});
        d.set_fetched(0, Fetched { at: 1_796_500_000, result });
    }

    pub(crate) fn at(d: &Dash, frame: u64) {
        d.clock.set(Clock { pinned: Some(frame), ..d.clock.get() });
    }

    /// Panel 0 alone in a `w` x `h` box, as text.
    pub(crate) fn panel(d: &Dash, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw_panel(f, 0, f.area())).unwrap();
        crate::dash::print_buffer(t.backend().buffer())
    }

    pub(crate) fn styled(d: &Dash, w: u16, h: u16) -> Terminal<TestBackend> {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw_panel(f, 0, f.area())).unwrap();
        t
    }

    /// The style of the first cell of `needle`.
    pub(crate) fn style_at(t: &Terminal<TestBackend>, needle: &str) -> Option<Style> {
        let buf = t.backend().buffer();
        for y in 0..buf.area.height {
            let row: Vec<String> = (0..buf.area.width).map(|x| buf[(x, y)].symbol().to_string()).collect();
            let text: String = row.concat();
            if let Some(b) = text.find(needle) {
                let col = text[..b].chars().count();
                // A wide letter takes two cells; count cells, not chars.
                let mut x = 0;
                let mut seen = 0;
                while seen < col && x < row.len() {
                    seen += row[x].chars().count().max(1);
                    x += 1;
                }
                return Some(buf[(x as u16, y)].style());
            }
        }
        None
    }

    const STAT: &str = "[[panel]]\ntitle = \"Revenue\"\nsource = \"s\"\nkind = \"stat_card\"\nvalue = \"now\"\ncompare = \"before\"\nperiod = \"last month\"\nformat = \"money\"\nnote = \"Visitors for the last 6 months\"\n";

    /// Review finding 11: from 0 to −5 where lower is better, a doubling at
    /// 1e-16, and a change too large for a number.
    #[test]
    fn a_stat_card_keeps_its_direction_and_scale() {
        let spec = "[[panel]]\ntitle = \"Errors\"\nsource = \"s\"\nkind = \"stat_card\"\nvalue = \"now\"\ncompare = \"before\"\nperiod = \"yesterday\"\ngood = \"down\"\n";
        let json_of = |d: &Dash| d.panels[0].data.as_ref().unwrap().json(&d.dash.panels[0].fmt);
        let d = fed(spec, json!({"now": -5, "before": 0}), 100);
        d.hold_still();
        let p = panel(&d, 40, 8);
        assert!(p.contains("▼ new −5 vs yesterday") && p.contains("better"), "{p}");
        assert_eq!((json_of(&d)["badge"].clone(), json_of(&d)["better"].clone()), (json!("▼ new"), json!(true)));
        let d = fed(spec, json!({"now": 2e-16, "before": 1e-16}), 100);
        let j = json_of(&d);
        assert_eq!((j["delta"].clone(), j["delta_pct"].clone(), j["badge"].clone()), (json!(1e-16), json!(100.0), json!("▲ +100.0%")));
        let d = fed(spec, json!({"now": 1e308, "before": -1e308}), 100);
        d.hold_still();
        let j = json_of(&d);
        assert_eq!((j["delta"].clone(), j["delta_overflow"].clone(), j["delta_pct"].clone()), (json!(null), json!(true), json!(200.0)));
        assert_eq!(j["badge"], "▲ +200.0%");
        let p = panel(&d, 40, 8);
        assert!(p.contains("▲ +200.0% vs yesterday") && !p.contains("+—"), "{p}");
    }

    #[test]
    fn a_stat_card_reads_value_badge_period_trend_and_note() {
        let d = fed(STAT, json!({"now": 1250, "before": 1111.11}), 100);
        d.hold_still();
        let s = panel(&d, 44, 9);
        assert!(s.contains("▲ +12.5%"), "{s}");
        assert!(s.contains("+$138.89 vs last month"), "{s}");
        assert!(s.contains("Trending up ↗"), "{s}");
        assert!(s.contains("Visitors for the last 6 months"), "{s}");
        assert!(s.contains("█"), "big digits where they fit:\n{s}");
        // Narrow: bold text, and the badge moves under it.
        let s = panel(&d, 22, 7);
        assert!(s.contains("$1,250.00") && s.contains("▲ +12.5%"), "{s}");
        // Three sizes and a one-row form, never a panic.
        for (w, h) in [(30, 6), (60, 20), (160, 40), (20, 3), (12, 1)] {
            panel(&d, w, h);
        }
        assert_eq!(d.compact_line(0, 60).to_string(), "$1,250.00 ▲ +12.5% vs last month");
        assert_eq!(d.compact_line(0, 20).to_string(), "$1,250.00 ▲ +12.5%");
        assert_eq!(d.compact_line(0, 15).to_string(), "$1.2k ▲ +12.5%");
        assert_eq!(d.compact_line(0, 12).to_string(), "$1.2k ▲12.5%");
    }

    #[test]
    fn a_cost_that_rises_is_the_bad_kind_and_says_so() {
        let d = fed(&format!("{STAT}good = \"down\"\n"), json!({"now": 1250, "before": 1111.11}), 100);
        d.hold_still();
        let t = styled(&d, 44, 9);
        assert_eq!(style_at(&t, "▲ +12.5%").unwrap().fg, Some(d.palette.bad));
        assert!(panel(&d, 44, 9).contains("Trending up · worse"));
    }

    #[test]
    fn odd_values_show_a_dash_never_a_wrong_number() {
        for v in [json!(null), json!("n/a"), json!({"x": 1})] {
            let d = fed(STAT, json!({"now": v, "before": 5}), 100);
            d.hold_still();
            let s = panel(&d, 40, 8);
            assert!(!s.contains("$0.00"), "{s}");
        }
        let d = fed(STAT, json!({"now": null, "before": 5}), 100);
        d.hold_still();
        assert!(panel(&d, 40, 8).contains('—'));
    }

    #[test]
    fn the_first_data_counts_up_and_the_lines_arrive_then_it_rests() {
        let d = fed(STAT, json!({"now": 1000, "before": 800}), 100);
        // Mid-entrance: a smaller number and no badge yet.
        at(&d, 101);
        let mid = d.compact_line(0, 60).to_string();
        let s = panel(&d, 30, 9);
        assert!(!s.contains("▲ +25.0%"), "the badge waits for the end:\n{s}");
        at(&d, 100 + crate::dash::ui::motion::enter::ENTER);
        let rest = panel(&d, 30, 9);
        assert!(rest.contains("$1,000.00") && rest.contains("▲ +25.0%"), "{rest}");
        assert!(mid.contains("$1,000.00"), "the one-line form is the rest frame: {mid}");
        // Reduced motion: the rest frame at once.
        let still = fed(STAT, json!({"now": 1000, "before": 800}), 100);
        still.hold_still();
        assert_eq!(panel(&still, 30, 9), rest);
    }

    #[test]
    fn an_update_settles_in_steps_and_flashes_the_changed_digits() {
        let mut d = fed(STAT, json!({"now": 1000, "before": 800}), 100);
        at(&d, 200);
        feed(&mut d, json!({"now": 1800, "before": 800}));
        let seen: Vec<String> = (200..205)
            .map(|f| {
                at(&d, f);
                let Some(Card::Stat(s)) = d.card(0) else { panic!() };
                cards::stat_text(&Stat { value: d.stat_shown(0, s), ..s.clone() }, &NumFmt { format: Format::Money, ..Default::default() })
            })
            .collect();
        assert_eq!(seen.first().unwrap() != seen.last().unwrap(), true);
        assert_eq!(seen.last().unwrap(), "$1,800.00");
        assert!(seen.windows(2).all(|w| w[0] <= w[1] || w[0].len() < w[1].len()), "rises in steps: {seen:?}");
        // While it settles the changed part is bold; then plain.
        at(&d, 200 + m::SETTLE);
        let t = styled(&d, 20, 6);
        assert!(!style_at(&t, "800").unwrap().add_modifier.contains(Modifier::REVERSED));
    }

    /// Every kind this lane built, from the gallery, drawn at every small
    /// size and printed: no size panics.
    #[test]
    fn the_card_kinds_draw_at_every_small_size_without_a_panic() {
        let titles = [
            "stat_card · revenue against last month",
            "token_meter · agents' context windows",
            "data_table · tasks",
            "grouped_table · spend by team",
            "cohort · weekly retention",
            "tree · a project by lines",
            "month_grid · net sales by day",
            "tool_calls · an assistant's tools",
            "leaderboard · top accounts",
            "table · spark table: watchlist with trends",
            "compare_table · plans",
            "changelog · releases and incidents",
            "badges · pull requests",
        ];
        for title in titles {
            let mut d = crate::dash::ui::motion::tests::load("gallery/gallery.toml", 100, &[title]);
            assert_eq!(d.dash.panels.len(), 1, "{title}");
            for print in [false, true] {
                d.print = print;
                for w in [1, 2, 3, 4, 5, 7, 9, 12, 16, 20, 24, 30, 40, 60, 160, 500] {
                    for h in [1, 2, 3, 4, 5, 6, 8, 12, 40] {
                        panel(&d, w, h);
                        board(&d, w, h);
                    }
                }
            }
        }
    }

    /// The whole board at `w` x `h`, as text.
    pub(crate) fn board(d: &Dash, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        crate::dash::print_buffer(t.backend().buffer())
    }

    // -- spark table: the table kind's spark, delta and range columns ------

    const SPARKS: &str = "[[panel]]\ntitle = \"Watchlist\"\nsource = \"s\"\nkind = \"table\"\ncolumns = [\n { path = \"r[].sym\", title = \"Symbol\" },\n { path = \"r[].last\", title = \"Last\", format = \"number\", spark = \"r[].h\", range = true },\n { path = \"r[].chg\", title = \"Change\", format = \"percent\", delta = true },\n]\n";

    fn market() -> Value {
        json!({"r": [
            {"sym": "BTC", "last": 62874.87, "chg": 6.6, "h": [58000, 59000, 60500, 61000, 62874.87]},
            {"sym": "ACME", "last": 176.83, "chg": -1.4, "h": [180, 179, 178, 177, 176.83]},
            {"sym": "FLAT", "last": 10, "chg": 0, "h": [10, 10, 10]},
            {"sym": "ODD", "last": null, "chg": "n/a", "h": [1, "x", null, 3]},
            {"sym": "NONE", "last": 5, "chg": 1e300, "h": []},
        ]})
    }

    #[test]
    fn a_spark_table_draws_sparks_deltas_and_ranges() {
        let d = fed(SPARKS, market(), 100);
        d.hold_still();
        let s = panel(&d, 60, 9);
        let btc = s.lines().find(|l| l.contains("BTC")).unwrap();
        assert!(btc.contains("62,874.87") && btc.contains("▁▂▅▅█") && btc.contains("├──●┤"), "{s}");
        assert!(btc.contains("▲ +6.6%"), "{s}");
        assert!(s.lines().any(|l| l.contains("ACME") && l.contains("▼ −1.4%")), "{s}");
        assert!(s.lines().any(|l| l.contains("FLAT") && l.contains("■ 0%") && l.contains("▅▅▅")), "a flat series sits mid-height:\n{s}");
        // Odd data: a gap in a series keeps its place, blank; an empty one
        // draws nothing; a word stays a word.
        assert!(s.lines().any(|l| l.contains("ODD") && l.contains("n/a") && l.contains("▁  █")), "{s}");
        // Tone: up good, down bad (the selected row reads reversed instead).
        let t = styled(&d, 60, 9);
        assert_eq!(style_at(&t, "▲ +1.0e300%").unwrap().fg, Some(d.palette.good));
        assert_eq!(style_at(&t, "▼ −1.4%").unwrap().fg, Some(d.palette.bad));
        // Three sizes and a board; narrow drops the extras before a column.
        for (w, h) in [(30, 6), (160, 40), (40, 12)] {
            panel(&d, w, h);
            board(&d, w, h);
        }
        let narrow = panel(&d, 34, 8);
        assert!(narrow.contains("Last") && !narrow.contains('├'), "{narrow}");
        // One line: the selected row with its spark.
        let line = d.compact_line(0, 80).to_string();
        assert!(line.starts_with("5 rows · BTC · 62,874.87 · ▲ +6.6%") && line.ends_with("▁▂▅▅█"), "{line}");
        // Hover: the trend's first, low, high and last.
        let cap = d.data_caption(0, d.panels[0].data.as_ref().unwrap(), 0).unwrap();
        assert!(cap.ends_with("Last trend first 58,000 · low 58,000 · high 62,874.87 · last 62,874.87"), "{cap}");
    }

    /// Review finding 17: a change of 0.0001%, and a series with gaps.
    #[test]
    fn a_tiny_change_is_not_zero_and_a_gap_keeps_its_place() {
        // A percent too small for its places reads in full (fmt_num, since
        // 83c2ca3); an integer format rounds, so a delta says "<1".
        let fmt = NumFmt { format: crate::dash::mapping::Format::Percent, ..Default::default() };
        assert_eq!(crate::dash::cards::delta_text(&json!(0.0001), &fmt), "▲ +1.0e-4%");
        let int = NumFmt { format: crate::dash::mapping::Format::Int, ..Default::default() };
        assert_eq!(crate::dash::cards::delta_text(&json!(0.4), &int), "▲ <1");
        assert_eq!(crate::dash::cards::delta_text(&json!(-0.4), &int), "▼ <1");
        assert_eq!(crate::dash::cards::delta_text(&json!(-2.4), &int), "▼ −2");
        let d = fed(SPARKS, json!({"r": [{"sym": "GAP", "last": 2, "chg": 0.0001, "h": [1, null, 3, "4", null, 2]}]}), 100);
        d.hold_still();
        let s = panel(&d, 60, 6);
        assert!(s.lines().any(|l| l.contains("GAP") && l.contains("▁ ▆█ ▃") && l.contains("▲ +1.0e-4%")), "{s}");
        let j = crate::dash::cards::table_json(&d.dash.panels[0], d.panels[0].data.as_ref().unwrap());
        assert_eq!(j["series"]["Last"][0], json!([1.0, null, 3.0, 4.0, null, 2.0]));
        let cap = d.data_caption(0, d.panels[0].data.as_ref().unwrap(), 0).unwrap();
        assert!(cap.ends_with("first 1 · low 1 · high 4 · last 2 · 2 gaps"), "{cap}");
    }

    #[test]
    fn a_spark_table_sorts_by_its_delta_as_numbers_and_json_has_the_series() {
        let mut d = fed(SPARKS, market(), 100);
        d.hold_still();
        d.sort_column(0, 2);
        let Ok(PanelData::Table { cells, .. }) = &d.panels[0].data else { panic!() };
        let order: Vec<&str> = cells.iter().map(|c| c[0].as_str()).collect();
        assert_eq!(order, ["NONE", "BTC", "FLAT", "ACME", "ODD"], "high to low, the word last: {order:?}");
        d.sort_column(0, 2);
        let Ok(PanelData::Table { cells, .. }) = &d.panels[0].data else { panic!() };
        let order: Vec<&str> = cells.iter().map(|c| c[0].as_str()).collect();
        assert_eq!(order, ["ACME", "FLAT", "BTC", "NONE", "ODD"], "low to high, the word still last: {order:?}");
        let j = crate::dash::cards::table_json(&d.dash.panels[0], d.panels[0].data.as_ref().unwrap());
        assert_eq!(j["series"]["Last"][0], json!([180.0, 179.0, 178.0, 177.0, 176.83]));
        assert_eq!(crate::dash::cards::delta_text(&json!(-0.0), &NumFmt::default()), "■ 0");
    }

    #[test]
    fn a_spark_table_enters_top_down_and_shows_changed_digits_in_bold() {
        let mut d = fed(SPARKS, market(), 100);
        // Frame one: the header and the first rows; sparks partly traced.
        let first = panel(&d, 60, 9);
        assert!(first.contains("Symbol") && first.contains("BTC") && !first.contains("NONE"), "{first}");
        at(&d, 100 + crate::dash::ui::motion::enter::ENTER);
        let rest = panel(&d, 60, 9);
        assert!(rest.contains("NONE") && rest.contains("▁▂▅▅█"), "{rest}");
        // Reduced motion draws the rest frame at once.
        let still = fed(SPARKS, market(), 100);
        still.hold_still();
        assert_eq!(panel(&still, 60, 9), rest);
        // An update: the changed price goes bold from its first changed digit.
        at(&d, 200);
        let mut m = market();
        m["r"][0]["last"] = json!(62880.12);
        feed(&mut d, m);
        let t = styled(&d, 60, 9);
        let bold = |needle: &str| style_at(&t, needle).unwrap().add_modifier.contains(Modifier::BOLD);
        assert!(bold("80.12") && !bold("62,8"), "bold from the first changed digit");
        at(&d, 200 + m::SETTLE);
        let t = styled(&d, 60, 9);
        assert!(!style_at(&t, "80.12").unwrap().add_modifier.contains(Modifier::BOLD), "then plain");
    }
}
