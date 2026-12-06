//! Dashboard blocks, drawn (the model is `dash/blocks.rs`): a range toggle
//! in a chart's top border (`range.rs`), metric tabs that choose a chart's
//! series (`tabs.rs`), board filters (`chips.rs`) and tab groups
//! (`group.rs`), the sidebar that names a board's pages (`sidebar.rs`),
//! the detail drawer over a row (`drawer.rs`) and the bento grid
//! (`bento.rs`). The hooks the rest of the screen calls are here; each
//! asks every block in turn.

mod bento;
mod chips;
mod drawer;
mod group;
mod range;
mod sidebar;
mod tabs;

use std::collections::HashMap;

use crossterm::event::KeyEvent;
use ratatui::{
    Frame,
    layout::Rect,
    style::Color,
    text::Span,
};
use serde_json::Value;

use super::motion::wipe;
use super::{Dash, Effect, next_rev};
use crate::dash::model::{PanelData, evaluate};

/// The blocks' share of the screen state.
#[derive(Debug, Default)]
pub struct State {
    /// A ranged panel's data in each of its ranges, then in the window
    /// before the one on show; evaluated once per refresh.
    /// And whether the data covers the window before.
    ranges: HashMap<usize, (Vec<Option<PanelData>>, Option<PanelData>, bool)>,
    /// The last switch of a panel's choice: its frame and the choice left.
    switched: HashMap<usize, (u64, usize)>,
    /// When a panel's chart began to retrace after what it shows changed.
    traced: HashMap<usize, u64>,
    /// Each metric tabs panel's cards over its data and over its data
    /// before the last change, reduced once a revision of that data.
    /// Each panel's data rev and whether it has blocked items, so the rail
    /// counts its pages' trouble once a refresh, not every frame.
    blocked: std::cell::RefCell<HashMap<usize, (u64, bool)>>,
    cards: std::cell::RefCell<HashMap<usize, (u64, Vec<crate::dash::blocks::Metric>, Vec<crate::dash::blocks::Metric>)>>,
    /// Each metric tabs panel's chosen card: where it is, and its series,
    /// which finds a card made per series again when a refresh reorders
    /// them (a spec card keeps its place).
    tab: HashMap<usize, (usize, String)>,
    /// The board filter whose options are open, and the option the keys
    /// are on.
    pub(in crate::dash::ui) menu: Option<(usize, usize)>,
    /// When each board filter last changed.
    chip_at: HashMap<usize, u64>,
    /// Each tab group's tab on show.
    active: HashMap<usize, usize>,
    /// The sidebar's rail, and what it keeps between frames.
    rail: std::cell::RefCell<sidebar::Memo>,
    /// The detail drawer on show, and when it opened.
    drawer: std::cell::Cell<Option<drawer::Open>>,
    /// The board is on its bento grid this frame.
    bento: std::cell::Cell<bool>,
    /// The filters show as the chip row this frame, not the header word.
    chips: std::cell::Cell<bool>,
    /// Data that landed for a filter choice still waiting on another source.
    staged: HashMap<usize, crate::dash::ui::Fetched>,
    /// Sources whose fetch in flight is for a choice given up.
    dropped: std::collections::HashSet<usize>,
}

impl State {
    /// The open filter menu and drawer, for the view signature.
    pub(in crate::dash::ui) fn menus_sig(&self) -> String {
        format!("{:?} {:?}", self.menu, self.drawer.get())
    }
}

/// Cells a string takes.
fn cells(s: &str) -> u16 {
    Span::raw(s).width() as u16
}

/// The first part, then each next one that still fits `w`, joined by ` · `.
fn fit_parts(parts: Vec<String>, w: usize) -> String {
    let mut out = String::new();
    for p in parts {
        if !out.is_empty() {
            if cells(&out) as usize + 3 + cells(&p) as usize > w {
                break;
            }
            out.push_str(" · ");
        }
        out.push_str(&p);
    }
    out
}

/// Spans joined by a muted ` · `: the first `keep` always, each next one
/// while it fits `w`.
fn fit_spans(dash: &Dash, parts: Vec<Vec<Span<'static>>>, keep: usize, w: usize) -> Vec<Span<'static>> {
    let mut out: Vec<Span<'static>> = vec![];
    let mut x = 0;
    for (k, part) in parts.into_iter().enumerate() {
        let pw: usize = part.iter().map(Span::width).sum();
        let sep = if k == 0 { 0 } else { 3 };
        if k >= keep && x + sep + pw > w {
            break;
        }
        if k > 0 {
            out.push(Span::styled(" · ", dash.st(dash.palette.line)));
        }
        x += sep + pw;
        out.extend(part);
    }
    out
}

impl Dash {
    /// After panels were evaluated (all, or one source's).
    pub(super) fn blocks_recomputed(&mut self, source: Option<usize>) {
        for i in 0..self.dash.panels.len() {
            let p = &self.dash.panels[i];
            if source.is_some() && p.source != source {
                continue;
            }
            if p.blocks.range.is_some() {
                self.evaluate_ranges(i);
            }
            if self.panels[i].data.is_ok() {
                self.drive(i);
            }
        }
    }

    fn result_of(&self, i: usize) -> Option<&Value> {
        let s = self.dash.panels[i].source?;
        self.sources[s].now.as_ref().map(|f| &f.result)
    }

    /// Evaluate one panel again after the owner changed what it shows: the
    /// old data is what its numbers settle from.
    fn reevaluate(&mut self, i: usize) {
        let frame = self.tick().frame;
        let p = &self.dash.panels[i];
        let data = evaluate(p, self.result_of(i)).map(|d| super::table::arrange(&mut self.charts.arrange, i, p, d));
        let ps = &mut self.panels[i];
        let old = std::mem::replace(&mut ps.data, data);
        ps.rev = next_rev();
        ps.changed = Some(frame);
        ps.before = old.ok();
        let len = ps.data.as_ref().map_or(0, PanelData::len);
        ps.selected = ps.selected.min(len.saturating_sub(1));
        ps.offset = ps.offset.min(len.saturating_sub(1));
        self.evaluate_ranges(i);
    }

    /// Frames since panel `i`'s choice switched and the choice it left,
    /// while a motion of `frames` runs.
    fn since_switch(&self, i: usize, frames: u64) -> Option<(u64, usize)> {
        let &(at, from) = self.blocks.switched.get(&i)?;
        self.running(at, frames).map(|s| (s, from))
    }

    /// Frames since `at`, while a motion of `frames` from it runs.
    fn running(&self, at: u64, frames: u64) -> Option<u64> {
        let tick = self.tick();
        let s = tick.frame.saturating_sub(at);
        (!tick.still && s < frames).then(|| {
            self.moving();
            s
        })
    }

    /// Panel `i`'s choice became `k`; `from` is the one it left. Its slide
    /// and the retrace of the chart it changes start now.
    fn switched(&mut self, i: usize, from: usize, chart: Option<usize>) {
        let frame = self.tick().frame;
        self.blocks.switched.insert(i, (frame, from));
        if let Some(c) = chart {
            self.blocks.traced.insert(c, frame);
        }
    }

    /// Switch panel `i` to choice `k`: a range, or a metric tab.
    pub(super) fn choose(&mut self, i: usize, k: usize) {
        if self.tab_panels(i).is_some() {
            return self.switch_tab_group(i, k);
        }
        self.set_focus(i);
        if self.dash.panels[i].blocks.tabs.is_some() {
            self.choose_tab(i, k);
        } else {
            self.choose_range(i, k);
        }
    }

    /// Keys the blocks answer on the focused panel; a spec action on the
    /// same key wins.
    pub(super) fn blocks_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        if let Some(effect) = self.chips_key(k) {
            return Some(effect);
        }
        if let crossterm::event::KeyCode::Char(c) = k.code
            && self.dash.actions.iter().any(|a| a.key == c)
        {
            return None;
        }
        self.tab_group_key(k).or_else(|| self.tabs_key(k)).or_else(|| self.range_key(k))
    }

    pub(super) fn block_keys(&self, i: usize) -> Vec<(&'static str, &'static str)> {
        let p = &self.dash.panels[i];
        let mut keys: Vec<_> = self.tab_group_keys(i).into_iter().collect();
        if p.blocks.tabs.is_some() {
            keys.push(("← →", "the card before or after, and the series its chart shows (or click one)"));
        } else if p.blocks.range.is_some() {
            keys.push(("< >", "the range before or after (or click one in the top border)"));
        }
        if !self.dash.filters.list.is_empty() && !p.kind.is_collab() && !self.dash.actions.iter().any(|a| a.key == 'f') {
            keys.push(("f", "the board's filters: ↑ ↓ an option, ← → a filter, Enter to choose (or click a chip)"));
        }
        keys
    }

    /// Whether a block's bottom line shows instead of the selected point:
    /// metric tabs always, a ranged chart until the owner picks a point.
    pub(super) fn block_caption_wins(&self, i: usize) -> bool {
        let p = &self.dash.panels[i];
        p.blocks.tabs.is_some() || (p.blocks.range.is_some() && (i != self.focus || self.panels[i].selected == 0))
    }

    /// The bottom border a block writes.
    pub(super) fn block_caption(&self, i: usize, width: u16) -> Option<String> {
        if self.dash.panels[i].blocks.tabs.is_some() {
            return self.tabs_caption(i, width);
        }
        self.range_caption(i, width)
    }

    /// The caption while the pointer is on choice `k` of panel `i`.
    pub(super) fn choice_caption(&self, i: usize, k: usize, width: u16) -> Option<(String, Color)> {
        let text = if self.tab_panels(i).is_some() {
            self.tab_group_caption(i, k, width)
        } else if self.dash.panels[i].blocks.tabs.is_some() {
            self.card_caption(i, k, width)
        } else {
            self.range_choice_caption(i, k, width)
        };
        text.map(|t| (t, self.palette.text))
    }

    /// The one-line form of a block.
    pub(super) fn block_line(&self, i: usize, d: &PanelData, w: usize) -> Option<Vec<Span<'static>>> {
        if self.tab_panels(i).is_some() {
            return self.tab_group_line(i, w);
        }
        if self.dash.panels[i].blocks.tabs.is_some() {
            return self.tabs_line(i, w);
        }
        self.range_line(i, d, w)
    }

    fn tone_of(&self, o: std::cmp::Ordering) -> Color {
        match o {
            std::cmp::Ordering::Greater => self.palette.good,
            std::cmp::Ordering::Less => self.palette.bad,
            std::cmp::Ordering::Equal => self.palette.muted,
        }
    }

    /// `--json`: what a block adds to its panel.
    pub fn blocks_json(&self, i: usize, o: &mut Value) {
        self.range_json(i, o);
        self.tabs_json(i, o);
        self.tab_group_json(i, o);
        self.drawer_json(i, o);
    }

    /// Before a frame of a board `w` by `h`: the sidebar decides its rail,
    /// and a drawer that closed is forgotten.
    pub(in crate::dash::ui) fn blocks_frame(&self, w: u16, h: u16) {
        self.plan_rail(w, h);
        self.plan_chips(w, h);
        self.drawer_frame();
        self.blocks.bento.set(false);
    }

    /// What a block draws over a panel already drawn in `r`: the range
    /// toggle in its top border, and the retrace after a switch.
    pub(super) fn after_panel(&self, f: &mut Frame, i: usize, r: Rect) {
        if r.height <= 2 || r.width < 12 {
            return;
        }
        self.range_tabs(f, i, r);
        self.tab_group_tabs(f, i, r);
        if let Some(s) = self.blocks.traced.get(&i).and_then(|&at| self.running(at, wipe::RETRACE)) {
            let inner = Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
            let shown = wipe::trace(inner.width as usize, wipe::RETRACE, 0, Some(s));
            wipe::retrace(f.buffer_mut(), inner, shown as u16);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::dash::ui::Fetched;
    use crate::dash::ui::motion::Clock;
    use crate::theme::{Palette, Preset};
    use crossterm::event::{KeyCode, KeyModifiers};
    use serde_json::json;

    /// A board of `panels` over one file source holding `data`, its clock
    /// pinned to `frame`.
    pub fn fed(panels: &str, data: Value, frame: u64) -> Dash {
        fed_board("", panels, data, frame)
    }

    /// As `fed`, with `head` among the board's own keys.
    pub fn fed_board(head: &str, panels: &str, data: Value, frame: u64) -> Dash {
        let spec = format!("title = \"t\"\n{head}[[source]]\nid = \"s\"\nfile = \"s.json\"\n{panels}");
        let spec = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        d.clock.set(Clock { pinned: Some(frame), ..Clock::default() });
        let result = json!({"content": [{"type": "text", "text": data.to_string()}]});
        d.set_fetched(0, Fetched { at: crate::views::now(), result });
        d
    }

    /// A spec's error, or "" when it parses.
    pub fn problem(panels: &str) -> String {
        let spec = format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{panels}");
        crate::dash::spec::Dashboard::parse(&spec).err().map(|e| format!("{e:#}")).unwrap_or_default()
    }

    pub fn visitors() -> Value {
        serde_json::from_str(include_str!("../../../gallery/data/visitors.json")).unwrap()
    }

    pub fn at(d: &Dash, frame: u64) {
        let mut c = d.clock.get();
        c.pinned = Some(frame);
        d.clock.set(c);
    }

    pub fn key(d: &mut Dash, code: KeyCode) {
        d.key(KeyEvent::new(code, KeyModifiers::NONE));
    }
}
