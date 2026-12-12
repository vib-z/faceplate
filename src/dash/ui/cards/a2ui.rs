//! Drawing for the a2ui kind. The surface is laid out once per data and
//! width into a scratch buffer at its natural height, by a2ui-tui's own
//! scrolled render; the rows that fit the box are copied in, in the
//! terminal's colours with no painted background, and scroll like a text
//! panel. The same render says where it drew each button. A button with no
//! `[[action]]` on its name is dim; pressing one only ever asks for the
//! board's own action, behind its confirm.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

use a2ui_tui::{
    components::button::record_buttons,
    wrap::web::{self, Address},
};

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame, Terminal,
    backend::TestBackend,
    buffer::{Buffer, CellWidth},
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Span,
};
use serde_json::Value;

use super::super::{Dash, Effect, Hit, markdown};
use crate::dash::cards::Card;
use crate::dash::cards::a2ui::Ui;
use crate::dash::model::PanelData;
use crate::dash::spec::Kind;

/// Rows a surface draws at most; past this it is cut.
pub const MAX_ROWS: u16 = 500;
/// The width a natural height assumes: a 60-column board's panel.
const FLOW: u16 = 58;

/// A surface laid out at one width: its rows and where each button is.
pub struct Drawn {
    pub buf: Buffer,
    /// Where each of the panel's buttons is, if it was drawn.
    pub buttons: Vec<Option<(Rect, u16)>>,
    /// Each button's checks pass: it can be pressed.
    pub enabled: Vec<bool>,
    addresses: Vec<Address>,
    addresses_by_row: Vec<Vec<usize>>,
}

type Cache = Vec<((u16, bool), Vec<Value>, Rc<Drawn>)>;

thread_local! {
    // ponytail: the last 16 layouts, compared by their messages; a board with
    // more a2ui panels than that lays some out again each frame.
    static CACHE: RefCell<Cache> = const { RefCell::new(vec![]) };
    /// The width each panel was last drawn at, for keys that move to a button.
    static WIDTH: RefCell<HashMap<usize, u16>> = RefCell::new(HashMap::new());
}

/// The surface laid out `width` cells wide, from the cache when it has it.
fn drawn(u: &Ui, width: u16, track_web: bool) -> Rc<Drawn> {
    let width = width.max(1);
    let key = (width, track_web);
    if let Some(d) = CACHE.with(|c| {
        c.borrow()
            .iter()
            .find(|(k, m, _)| *k == key && *m == u.messages)
            .map(|x| x.2.clone())
    }) {
        return d;
    }
    let d = Rc::new(lay_out(u, width, track_web));
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() == 16 {
            c.remove(0);
        }
        c.push((key, u.messages.clone(), d.clone()));
    });
    d
}

fn lay_out(u: &Ui, width: u16, track_web: bool) -> Drawn {
    let Ok(s) = crate::ui::Surface::new(&u.messages) else {
        return Drawn {
            buf: Buffer::empty(Rect::new(0, 0, width, 1)),
            buttons: vec![],
            enabled: vec![],
            addresses: vec![],
            addresses_by_row: vec![vec![]],
        };
    };
    let rows = s.height(width).unwrap_or(1).clamp(1, MAX_ROWS);
    let area = Rect::new(0, 0, width, rows);
    // One render, which says where it drew each button.
    let mut t = Terminal::new(TestBackend::new(width, rows)).expect("test backend");
    let mut draw = || record_buttons(|| t.draw(|f| s.draw(f, area, None)).map(|_| ()));
    let ((_, drawn), addresses) = if track_web {
        web::record(draw)
    } else {
        (draw(), vec![])
    };
    let buf = t.backend().buffer().clone();
    let spot = |id: &str| drawn.iter().find(|d| d.id == id && !d.templated);
    let buttons = u.buttons.iter().map(|b| spot(&b.id).filter(|d| d.label_row < area.bottom()).map(|d| (d.area.intersection(area), d.label_row))).collect();
    let enabled = u.buttons.iter().map(|b| spot(&b.id).is_some_and(|d| d.enabled)).collect();
    squeeze(buf, buttons, enabled, addresses)
}

/// a2ui-tui gives every component a margin of a cell on each side, made for
/// a full screen. In a box that is mostly air: drop each row that holds only
/// spaces and vertical borders, and move the buttons with their rows.
fn squeeze(
    buf: Buffer,
    buttons: Vec<Option<(Rect, u16)>>,
    enabled: Vec<bool>,
    mut addresses: Vec<Address>,
) -> Drawn {
    let (w, h) = (buf.area.width, buf.area.height);
    let air = |y: u16| (0..w).all(|x| matches!(buf[(x, y)].symbol(), " " | "" | "│" | "┃" | "║"));
    let keep: Vec<u16> = (0..h).filter(|&y| !air(y)).collect();
    if keep.is_empty() {
        return Drawn {
            buf: Buffer::empty(Rect::new(0, 0, w, 1)),
            buttons: vec![None; buttons.len()],
            enabled,
            addresses: vec![],
            addresses_by_row: vec![vec![]],
        };
    }
    let mut out = Buffer::empty(Rect::new(0, 0, w, keep.len() as u16));
    let mut mapped = vec![None; usize::from(h)];
    for (ny, &y) in keep.iter().enumerate() {
        mapped[usize::from(y)] = Some(ny as u16);
        for x in 0..w {
            out[(x, ny as u16)] = buf[(x, y)].clone();
        }
    }
    // A button's rows are the kept rows inside its old ones.
    let buttons = buttons
        .into_iter()
        .map(|b| {
            let (b, label) = b?;
            let label = keep.binary_search(&label).ok()? as u16;
            let rows: Vec<usize> = keep.iter().enumerate().filter(|(_, y)| (b.y..b.bottom()).contains(y)).map(|(n, _)| n).collect();
            let (first, last) = (*rows.first()?, *rows.last()?);
            Some((Rect::new(b.x, first as u16, b.width, (last - first + 1) as u16), label))
        })
        .collect();
    addresses.retain_mut(|address| {
        address.crop(buf.area);
        address.parts.retain_mut(|part| {
            if let Some(y) = mapped[usize::from(part.y)] {
                part.y = y;
                true
            } else {
                address.complete = false;
                false
            }
        });
        !address.parts.is_empty()
    });
    let mut addresses_by_row = vec![vec![]; keep.len()];
    for (index, address) in addresses.iter().enumerate() {
        let first = usize::from(address.parts[0].y);
        let last = usize::from(address.parts.last().unwrap().y);
        for row in &mut addresses_by_row[first..=last] {
            row.push(index);
        }
    }
    Drawn {
        buf: out,
        buttons,
        enabled,
        addresses,
        addresses_by_row,
    }
}

impl Dash {
    fn a2ui(&self, i: usize) -> Option<&Ui> {
        match &self.panels.get(i)?.data {
            Ok(PanelData::Card(Card::A2ui(u))) => Some(u),
            _ => None,
        }
    }

    /// The board's action on button `name` of panel `i`.
    pub(in crate::dash::ui) fn a2ui_action(&self, i: usize, name: &str) -> Option<usize> {
        self.dash.actions.iter().position(|a| a.panel == Some(i) && a.on.as_deref() == Some(name))
    }

    pub(in crate::dash::ui) fn a2ui_bound(&self, i: usize, k: usize) -> bool {
        self.a2ui(i).and_then(|u| u.buttons.get(k))
            .is_some_and(|b| self.a2ui_action(i, &b.name).is_some())
    }

    /// A server's colour by its role in the theme; never a background.
    fn a2ui_tone(&self, c: Color, boxy: bool) -> Color {
        let p = &self.palette;
        match c {
            Color::DarkGray if boxy => p.line,
            Color::DarkGray | Color::Gray => p.muted,
            Color::Cyan | Color::LightCyan | Color::Blue | Color::LightBlue => p.accent,
            Color::Green | Color::LightGreen => p.good,
            Color::Yellow | Color::LightYellow => p.warn,
            Color::Red | Color::LightRed => p.bad,
            Color::Magenta | Color::LightMagenta => p.idle,
            _ => p.text,
        }
    }

    pub(in crate::dash::ui) fn a2ui_height(u: &Ui) -> u16 {
        drawn(u, FLOW, false)
            .buf
            .area
            .height
            .saturating_add(2)
            .clamp(4, 24)
    }

    pub(in crate::dash::ui) fn draw_a2ui(&self, f: &mut Frame, i: usize, r: Rect, u: &Ui, hovered: Option<usize>) {
        if r.width == 0 || r.height == 0 {
            return;
        }
        let r = r.intersection(f.area());
        let d = drawn(u, r.width, !self.print);
        WIDTH.with(|w| w.borrow_mut().insert(i, r.width));
        let (all, h) = (d.buf.area.height as usize, r.height as usize);
        self.wheel.lines.borrow_mut().insert(i, all);
        self.visible.borrow_mut()[i] = h;
        // Rewrapped wider, an old offset can pass the end: keep the last rows.
        let top = self.panels[i].offset.min(all.saturating_sub(h));
        let used = (all - top).min(h) as u16;
        let buf = f.buffer_mut();
        for y in 0..used {
            for x in 0..r.width {
                let src = &d.buf[(x, top as u16 + y)];
                if src.cell_width() > r.width - x {
                    continue;
                }
                let boxy = src.symbol().chars().next().is_some_and(|c| ('\u{2500}'..='\u{257F}').contains(&c));
                let (fg, mods) = (self.a2ui_tone(src.fg, boxy), src.modifier - Modifier::REVERSED);
                if let Some(cell) = buf.cell_mut((r.x + x, r.y + y)) {
                    cell.set_symbol(src.symbol()).set_style(Style::reset().fg(fg).add_modifier(mods));
                }
            }
        }
        // On first data the rows arrive top down: a button is pressable
        // only where the final frame shows it.
        let rows = Rect::new(r.x, r.y, r.width, used);
        let shown = self.unveiled(i, rows);
        let view = Rect::new(0, top as u16, shown.width, shown.height);
        let visible_rows = top..top + usize::from(view.height);
        let visible_addresses: BTreeSet<_> = d.addresses_by_row[visible_rows]
            .iter()
            .flatten()
            .copied()
            .collect();
        let addresses: Vec<_> = visible_addresses
            .into_iter()
            .filter_map(|index| {
                let mut address = d.addresses[index].clone();
                address.place(view, shown.as_position()).then_some(address)
            })
            .collect();
        markdown::note_buffer(f.buffer_mut(), shown, &addresses);
        let owner = self.link_box();
        for address in addresses {
            markdown::note_web(owner, address);
        }
        let ps = &self.panels[i];
        for (k, (b, at)) in u.buttons.iter().zip(&d.buttons).enumerate() {
            let Some((at, label)) = at else { continue };
            let (y0, y1) = ((at.y as usize).max(top), (at.bottom() as usize).min(top + used as usize));
            if y0 >= y1 {
                continue;
            }
            let area = Rect::new(r.x + at.x, r.y + (y0 - top) as u16, at.width, (y1 - y0) as u16);
            let mut st = Style::default();
            if self.a2ui_action(i, &b.name).is_none() {
                st = st.fg(self.palette.muted).add_modifier(Modifier::DIM);
            }
            if self.picked(i) && !ps.unpicked && k == ps.selected {
                st = st.add_modifier(Modifier::REVERSED);
            } else if hovered == Some(k) {
                st = st.add_modifier(Modifier::UNDERLINED);
            }
            f.buffer_mut().set_style(area, st);
            let area = area.intersection(shown);
            if usize::from(*label) >= top
                && usize::from(*label) < top + usize::from(shown.height)
                && !area.is_empty()
            {
                self.hit(area, Hit::Item(i, k));
            }
        }
        self.unveil_rows(f, i, rows);
    }

    /// One line: the first heading or text, else how many items.
    pub(in crate::dash::ui) fn a2ui_line(&self, u: &Ui, w: usize) -> Vec<Span<'static>> {
        vec![Span::styled(super::super::charts::trunc(&crate::dash::command::visible(&u.summary()), w), self.st(self.palette.text))]
    }

    /// Keys on a focused a2ui panel: ↑↓ scroll it like text, ←→ pick a
    /// button, Enter presses it.
    pub(in crate::dash::ui) fn a2ui_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        let n = self.a2ui(i)?.buttons.len();
        let view = self.view(i) as i64;
        match k.code {
            KeyCode::Down | KeyCode::Char('j') => self.a2ui_scroll(i, 1),
            KeyCode::Up | KeyCode::Char('k') => self.a2ui_scroll(i, -1),
            KeyCode::PageDown | KeyCode::Char(' ') => self.a2ui_scroll(i, view.max(2) - 1),
            KeyCode::PageUp => self.a2ui_scroll(i, -(view.max(2) - 1)),
            KeyCode::Home | KeyCode::Char('g') => self.panels[i].offset = 0,
            KeyCode::End | KeyCode::Char('G') => self.a2ui_scroll(i, i64::MAX / 2),
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Left | KeyCode::Char('h') if n > 0 => {
                let ps = &self.panels[i];
                let at = if ps.unpicked { 0 } else { ps.selected.min(n - 1) };
                let to = if matches!(k.code, KeyCode::Right | KeyCode::Char('l')) { (at + 1).min(n - 1) } else { at.saturating_sub(1) };
                self.a2ui_pick(i, to);
            }
            KeyCode::Enter if n > 0 => {
                if !self.panels[i].unpicked {
                    let k = self.panels[i].selected.min(n - 1);
                    self.a2ui_press(i, k);
                }
            }
            _ => return None,
        }
        Some(None)
    }

    fn a2ui_scroll(&mut self, i: usize, d: i64) {
        let max = self.wheel.lines.borrow().get(&i).copied().unwrap_or(0).saturating_sub(self.view(i));
        let ps = &mut self.panels[i];
        ps.offset = (ps.offset.min(max) as i64 + d).clamp(0, max as i64) as usize;
    }

    /// Select button `k` and scroll it into view.
    pub(in crate::dash::ui) fn a2ui_pick(&mut self, i: usize, k: usize) {
        let Some(u) = self.a2ui(i) else { return };
        let width = WIDTH.with(|w| w.borrow().get(&i).copied()).unwrap_or(FLOW);
        let at = drawn(u, width, !self.print)
            .buttons
            .get(k)
            .copied()
            .flatten();
        let view = self.view(i);
        let ps = &mut self.panels[i];
        ps.selected = k;
        ps.unpicked = false;
        if let Some((_, label)) = at {
            let (y0, y1) = (label as usize, label as usize + 1);
            if y0 < ps.offset {
                ps.offset = y0;
            } else if y1 > ps.offset + view {
                ps.offset = y1.saturating_sub(view);
            }
        }
    }

    /// Press button `k`: the board's action on its name, through the usual
    /// gate and confirm; without one, say so and run nothing.
    pub(in crate::dash::ui) fn a2ui_press(&mut self, i: usize, k: usize) {
        let Some(b) = self.a2ui(i).and_then(|u| u.buttons.get(k)) else { return };
        let name = b.name.clone();
        if !self.a2ui_shown(i, k) {
            return;
        }
        self.a2ui_pick(i, k);
        match self.a2ui_action(i, &name) {
            Some(a) => self.request_action(a),
            None => self.status = Some((format!("no action for button {name}"), true)),
        }
    }

    /// Before an action with `on` asks: its button selected, so `{fields}`
    /// read that button. Only an enabled button the last frame drew can be
    /// pressed; one that is there but out of sight is brought into view
    /// first, and Err says why nothing was sent.
    pub(in crate::dash::ui) fn a2ui_select(&mut self, i: usize, name: &str) -> Result<(), String> {
        let none = || format!("no {name} button on show; nothing was sent");
        let u = self.a2ui(i).ok_or_else(none)?;
        let named: Vec<usize> = u.buttons.iter().enumerate().filter(|(_, b)| b.name == name).map(|(k, _)| k).collect();
        let ps = &self.panels[i];
        // The selected button if it has the name, else one in sight, else the first.
        let k = named
            .iter()
            .find(|&&k| !ps.unpicked && k == ps.selected)
            .or_else(|| named.iter().find(|&&k| self.a2ui_shown(i, k)))
            .or(named.first())
            .copied()
            .ok_or_else(none)?;
        let width = WIDTH.with(|w| w.borrow().get(&i).copied()).unwrap_or(FLOW);
        let d = drawn(u, width, !self.print);
        if d.buttons.get(k).copied().flatten().is_none() {
            return Err(format!("the {name} button is not drawn (another tab of the panel?); nothing was sent"));
        }
        if !self.a2ui_shown(i, k) {
            // Out of sight: scrolled off, folded, or on another page.
            self.set_focus(i);
            if self.hidden().contains(&i) {
                self.set_zoom(true);
            }
            self.a2ui_pick(i, k);
            return Err(format!("the {name} button is in view now; press again to run"));
        }
        if !d.enabled.get(k).copied().unwrap_or(false) {
            return Err(format!("the {name} button is disabled; nothing was sent"));
        }
        self.a2ui_pick(i, k);
        Ok(())
    }

    /// Button `k` of panel `i` is in the last frame: a row it drew still
    /// resolves to that button.
    fn a2ui_shown(&self, i: usize, k: usize) -> bool {
        let drawn: Vec<usize> = self.hits.borrow().iter().filter_map(|(_, h)| match *h {
            Hit::Item(p, j) if p == i => Some(j),
            _ => None,
        }).collect();
        drawn.into_iter().any(|j| self.drawn_row(i, j) == Some(k))
    }

    /// An a2ui panel scrolls by rows, like text.
    pub(in crate::dash::ui) fn is_a2ui(&self, i: usize) -> bool {
        self.dash.panels.get(i).is_some_and(|p| p.kind == Kind::A2ui)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tests::{fed, panel, style_at, styled};
    use crate::dash::cards::Card;
    use crate::dash::model::PanelData;
    use crate::dash::ui::{Dash, Popup};
    use crate::dash::ui::motion::Clock;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::style::Modifier;
    use serde_json::{Value, json};

    const SPEC: &str = "[[panel]]\nid = \"deploy\"\ntitle = \"Deploy\"\nsource = \"s\"\nkind = \"a2ui\"\npath = \"card\"\n";
    const ACK: &str = "[[action]]\nkey = \"a\"\nlabel = \"Acknowledge\"\npanel = \"deploy\"\non = \"ack\"\nexec = [\"echo\", \"acknowledged\", \"{deploy}\"]\n";

    /// A server's deploy card: a heading, a list of steps, two buttons.
    fn card(steps: usize) -> Value {
        let kids: Vec<String> = (0..steps).map(|k| format!("s{k}")).collect();
        let mut comps = vec![
            json!({"id": "root", "component": "Column", "children": ["title", "steps", "ack", "undo"]}),
            json!({"id": "title", "component": "Text", "text": "Deploy api v2.14", "variant": "h3"}),
            json!({"id": "steps", "component": "List", "children": kids}),
            json!({"id": "ack", "component": "Button", "child": "ack_l", "action": {"event": {"name": "ack", "context": {"deploy": "api v2.14"}}}}),
            json!({"id": "ack_l", "component": "Text", "text": "Acknowledge"}),
            json!({"id": "undo", "component": "Button", "child": "undo_l", "action": {"event": {"name": "rollback"}}}),
            json!({"id": "undo_l", "component": "Text", "text": "Roll back"}),
        ];
        comps.extend((0..steps).map(|k| json!({"id": format!("s{k}"), "component": "Text", "text": format!("✓ step {k} passed")})));
        json!({"card": [
            {"version": "v1.0", "createSurface": {"surfaceId": "deploy", "catalogId": "basic"}},
            {"version": "v1.0", "updateComponents": {"surfaceId": "deploy", "components": comps}},
        ]})
    }

    fn ui(d: &Dash) -> crate::dash::cards::a2ui::Ui {
        match &d.panels[0].data {
            Ok(PanelData::Card(Card::A2ui(u))) => (**u).clone(),
            other => panic!("{other:?}"),
        }
    }

    fn key(d: &mut Dash, code: KeyCode) {
        d.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn a2ui_component_replay_scales_with_input_count() {
        use crate::translate::{BASIC_CATALOG, sanitize_messages};
        use crate::dash::ui::links::tests::cpu_now;
        let input = |n: usize| {
            let mut components: Vec<_> = (0..n).map(|i| {
                json!({"id": format!("c{i}"), "component":"Text", "text":"initial text"})
            }).collect();
            components.push(json!({"id":"c0", "component":"Text", "text":"updated text"}));
            vec![
                json!({"version":"v1.0", "createSurface":{"surfaceId":"s","catalogId":BASIC_CATALOG}}),
                json!({"version":"v1.0", "updateComponents":{"surfaceId":"s","components":components}}),
            ]
        };
        let time = |n| {
            let messages = input(n);
            let start = cpu_now();
            let out = sanitize_messages(messages).unwrap();
            let elapsed = cpu_now() - start;
            assert_eq!(out[1]["updateComponents"]["components"][0]["text"], "updated text");
            elapsed
        };
        let small = (0..3).map(|_| time(2_000)).min().unwrap();
        let large = (0..2).map(|_| time(20_000)).min().unwrap();
        assert!(large < small * 20 + std::time::Duration::from_millis(100), "{small:?} vs {large:?}");
        assert!(large < std::time::Duration::from_secs(2), "{large:?}");
    }

    #[test]
    fn a2ui_format_precision_is_bounded_in_print_and_panel() {
        let mut value = card(0);
        value["card"][1]["updateComponents"]["components"][1]["text"] =
            json!({"call": "formatNumber", "args": {"value": 1.5, "decimals": 65536}});
        let raw = crate::translate::translate(&value["card"], "test", None);
        let app = crate::ui::App::new(crate::theme::Palette::preset(crate::theme::Preset::Terminal), "test", &raw).unwrap();
        assert!(crate::ui::print(&app, 80).contains("1.50000000000000000000"));
        let d = fed(SPEC, value, 100);
        d.hold_still();
        assert!(panel(&d, 80, 16).contains("1.50000000000000000000"));
    }

    #[test]
    fn a2ui_hostile_sizes_and_scrolling_stay_inside_the_panel() {
        let mut value = card(0);
        let mut nested = json!("deep");
        for _ in 0..40 {
            nested = json!({"child": nested});
        }
        value["card"][0]["createSurface"]["dataModel"] = json!({
            "nested": nested, "precision": 65536, "template": "${formatString(value:/template)}",
            "call": {"call": "formatCurrency", "args": {"value": 1e300, "currency": "GBP", "decimals": -1e300}}
        });
        let c = value["card"][1]["updateComponents"]["components"].as_array_mut().unwrap();
        c[0]["children"] = json!(["title","f0","f1","f2","f3","f4","f5","f6","wide","modal","deep0","ack"]);
        let formats = [
            json!({"call":"formatNumber","args":{"value":1.5,"decimals":1e300}}),
            json!({"call":"formatNumber","args":{"value":1.5,"decimals":-1e300}}),
            json!({"call":"formatCurrency","args":{"value":1.75,"currency":"USD","decimals":65536}}),
            json!({"call":"formatCurrency","args":{"value":1.75,"currency":"USD","decimals":-65536}}),
            json!({"call":"formatString","args":{"value":"${formatNumber(value:1.5, decimals:65536)} ${formatCurrency(value:1.5, decimals:65536, currency:'GBP')}"}}),
            json!({"call":"formatString","args":{"value":"${formatNumber(value:1.5, decimals:-65536)} ${formatCurrency(value:1.5, decimals:/precision, currency:'GBP')}"}}),
            json!({"call":"formatString","args":{"value":{"path":"/template"}}}),
        ];
        for (i, text) in formats.into_iter().enumerate() {
            c.push(json!({"id":format!("f{i}"),"component":"Text","text":text}));
        }
        c.push(json!({"id":"wide","component":"Text","text":"界e\u{301}\u{1b}[2J\u{202e} ".repeat(670)}));
        c.push(json!({"id":"modal","component":"Modal","trigger":"trig","content":"overlay","open":true}));
        c.push(json!({"id":"trig","component":"Text","text":"trigger"}));
        c.push(json!({"id":"overlay","component":"Text","text":"y/N"}));
        for i in 0..27 {
            c.push(json!({"id":format!("deep{i}"),"component":"Column","children":[format!("deep{}", i + 1)]}));
        }
        c.push(json!({"id":"deep27","component":"Text","text":"deep component"}));
        let mut d = fed(SPEC, value, 100);
        d.hold_still();
        let u = ui(&d);
        assert_eq!(u.messages[0]["createSurface"]["dataModel"]["call"]["args"]["decimals"], 0);
        let full = panel(&d, 120, 60);
        assert!(full.contains("GBP 1.50000000000000000000"), "{full}");
        assert!(full.contains("USD 1.75000000000000000000"), "{full}");
        assert!(!full.contains("y/N"), "{full}");
        for w in 1u16..=200 {
            for h in 1u16..=60 {
                d.hits.borrow_mut().clear();
                d.drawn_rows.borrow_mut().clear();
                d.panels[0].offset = if h % 2 == 0 { 0 } else { usize::MAX };
                let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
                let inner = Rect::new(1, 1, w.saturating_sub(2), h.saturating_sub(2));
                t.draw(|f| d.draw_a2ui(f, 0, inner, &u, None)).unwrap();
                let buf = t.backend().buffer();
                for y in 0..h {
                    for x in 0..w {
                        let cell = &buf[(x, y)];
                        assert!(!cell.symbol().contains('\u{1b}'), "{w}x{h} at {x},{y}");
                        if !inner.contains(ratatui::layout::Position {x, y}) {
                            assert_eq!(cell, &ratatui::buffer::Cell::EMPTY, "{w}x{h} at {x},{y}");
                        } else {
                            assert!(cell.cell_width() <= inner.right() - x, "{w}x{h} at {x},{y}");
                        }
                    }
                }
                let _ = super::super::super::markdown::take();
            }
        }
    }

    #[test]
    fn a2ui_top_border_does_not_enable_a_hidden_label() {
        let mut d = fed(&format!("{SPEC}{ACK}"), card(0), 100);
        d.interactive = true;
        d.hold_still();
        let text = frame(&d, 60, 20);
        let (y, line) = text.lines().enumerate().find(|(_, l)| l.contains('┌')).unwrap();
        let x = line[..line.find('┌').unwrap()].chars().count() as u16;
        let clipped = frame(&d, 60, y as u16 + 2);
        assert!(clipped.contains('┌') && !clipped.contains("Acknowledge"), "{clipped}");
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y as u16, modifiers: KeyModifiers::NONE });
        assert!(d.popup.is_none());
        d.panels[0].unpicked = false;
        key(&mut d, KeyCode::Enter);
        assert!(d.popup.is_none());
        key(&mut d, KeyCode::Char('a'));
        assert!(d.popup.is_none());
        assert!(frame(&d, 60, 20).contains("Acknowledge"));
        key(&mut d, KeyCode::Char('a'));
        assert!(matches!(d.popup, Some(Popup::Confirm { .. })));
    }

    #[test]
    fn a2ui_buttons_use_board_click_and_text_rules() {
        let mut value = card(0);
        value["card"][1]["updateComponents"]["components"][5]["action"]["event"]["name"] =
            json!("rollback\u{202e}");
        let mut d = fed(SPEC, value, 100);
        d.interactive = true;
        d.hold_still();
        let screen = frame(&d, 60, 20);
        let (y, line) = screen.lines().enumerate().find(|(_, l)| l.contains("Roll back")).unwrap();
        let x = line[..line.find("Roll back").unwrap()].chars().count() as u16;
        let click = |d: &mut Dash, column, row| {
            d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column, row, modifiers: KeyModifiers::NONE });
        };
        click(&mut d, x, y as u16);
        assert!(d.popup.is_none());
        assert!(d.picked(0));
        d.last_click = None;
        click(&mut d, x, y as u16);
        assert!(d.panels[0].unpicked);
        d.last_click = None;
        click(&mut d, x, y as u16);
        click(&mut d, 2, 1);
        assert!(d.panels[0].unpicked);
        click(&mut d, x, y as u16);
        click(&mut d, x, y as u16);
        let Some(Popup::Detail { title, lines, .. }) = &d.popup else { panic!("details did not open") };
        assert!(title.starts_with("Panel data · ") && title.contains(r"\u{202e}"), "{title}");
        assert!(lines.iter().all(|line| line.starts_with("│ ") && !line.contains('\u{202e}')));
        let (rows, _) = crate::dash::ui::links::tests::draw_at(&d, 22, 20);
        assert!(rows.iter().any(|row| row.contains("Panel data")), "{rows:?}");
        assert!(rows.iter().filter(|row| row.contains(r"\u{202e}")).all(|row| row.contains("│ │ ")), "{rows:?}");
        key(&mut d, KeyCode::Esc);
        let (rows, _) = crate::dash::ui::links::tests::draw_at(&d, 60, 20);
        assert!(rows.last().unwrap().contains(r"no action for button rollback\u{202e}"), "{rows:?}");
    }

    #[test]
    fn a2ui_shortcut_wins_when_a_log_panel_has_focus() {
        for shortcut in ['g', 'G'] {
            let action = ACK.replace("key = \"a\"", &format!("key = \"{shortcut}\""));
            let spec = format!("{SPEC}[[panel]]\nid = \"log\"\ntitle = \"Log\"\nsource = \"s\"\nkind = \"log\"\n{action}");
            let mut d = fed(&spec, card(0), 100);
            d.hold_still();
            d.interactive = true;
            assert!(frame(&d, 60, 20).contains("Acknowledge"));
            d.set_focus(1);
            key(&mut d, KeyCode::Char(shortcut));
            assert!(matches!(d.popup, Some(Popup::Confirm { .. })), "{shortcut}: {:?}", d.status);
        }
    }

    #[test]
    fn a2ui_wrapped_web_address_links_only_to_the_full_target() {
        use crate::dash::ui::links::tests::draw_at;
        let target = format!("https://x.test/{}", "a".repeat(100));
        let value = json!({"card": [
            {"version": "v1.0", "createSurface": {"surfaceId": "deploy", "catalogId": "basic"}},
            {"version": "v1.0", "updateComponents": {"surfaceId": "deploy", "components": [
                {"id": "root", "component": "Column", "children": ["text"]},
                {"id": "text", "component": "Text", "text": target},
            ]}},
        ]});
        let d = fed(SPEC, value, 100);
        d.hold_still();
        let (_, mut buf) = draw_at(&d, 60, 14);
        d.hyperlink(&mut buf);
        let targets: Vec<_> = buf
            .content
            .iter()
            .filter_map(|c| c.symbol().strip_prefix("\x1b]8;id="))
            .map(|s| s.split_once(';').unwrap().1.split_once("\x1b\\").unwrap().0)
            .collect();
        assert!(
            targets.iter().all(|&actual| actual == target),
            "{targets:?}"
        );
        assert_eq!(targets.len(), target.len());
    }

    #[test]
    fn a2ui_scratch_copies_place_and_clip_recorded_parts() {
        let target = format!("https://x.test/{}", "a".repeat(100));
        let messages = [
            json!({"version": "v1.0", "createSurface": {"surfaceId": "main", "catalogId": crate::translate::BASIC_CATALOG}}),
            json!({"version": "v1.0", "updateComponents": {"surfaceId": "main", "components": [
                {"id": "root", "component": "Column", "children": ["text"]},
                {"id": "text", "component": "Text", "text": target},
            ]}}),
        ];
        let surface = crate::ui::Surface::new(&messages).unwrap();
        let draw = |height, scroll| {
            let mut t = super::Terminal::new(super::TestBackend::new(60, 14)).unwrap();
            let area = ratatui::layout::Rect::new(3, 4, 40, height);
            let (result, addresses) = a2ui_tui::wrap::web::record(|| {
                t.draw(|f| surface.render(f, area, scroll)).map(|_| ())
            });
            result.unwrap();
            (t.backend().buffer().clone(), addresses)
        };
        let (buf, full) = draw(8, 0);
        assert_eq!(full.len(), 1);
        assert!(full[0].complete);
        let shown: String = full[0]
            .parts
            .iter()
            .flat_map(|r| (r.left()..r.right()).map(|x| buf[(x, r.y)].symbol()))
            .collect();
        assert_eq!(shown, target);

        let second = full[0].parts[1];
        let (buf, cut) = draw(1, usize::from(second.y - 4));
        assert_eq!(cut.len(), 1);
        assert!(!cut[0].complete);
        assert_eq!(cut[0].target, target);
        let [part] = cut[0].parts.as_slice() else {
            panic!("expected one visible part: {cut:?}");
        };
        assert_eq!((part.x, part.y, part.width), (second.x, 4, second.width));
        let shown: String = (part.left()..part.right())
            .map(|x| buf[(x, part.y)].symbol())
            .collect();
        assert_eq!(shown, "a".repeat(usize::from(part.width)));
    }

    #[test]
    fn a2ui_markdown_paths_take_the_data_link_route() {
        use crate::dash::ui::links::tests::{at, click, draw_at, scratch};
        let temp = scratch("a2ui-links");
        let board = temp.join("board");
        std::fs::create_dir(&board).unwrap();
        std::fs::write(temp.join("out.md"), "# Outside").unwrap();
        std::fs::write(board.join("in.md"), "# Inside").unwrap();
        let mut value = card(0);
        value["card"][1]["updateComponents"]["components"][1]["text"] = json!("in.md ../out.md");
        let mut d = fed(SPEC, value, 100);
        d.dash.dir = board;
        d.hold_still();
        let (rows, _) = draw_at(&d, 60, 20);
        let outside = at(&rows, "../out.md");
        assert_eq!(d.md_at(outside.0, outside.1).as_deref(), Some("../out.md"));
        click(&mut d, outside);
        assert!(d.popup.is_none());
        assert!(d.status.as_ref().unwrap().0.contains("outside the board’s folder") ||
            d.status.as_ref().unwrap().0.contains("outside the board's folder"));
        click(&mut d, at(&rows, "in.md"));
        assert!(matches!(d.popup, Some(Popup::Reader { .. })));
    }

    #[test]
    fn a2ui_source_errors_are_escaped_in_compact_chrome_and_toasts() {
        let mut d = fed(SPEC, card(0), 100);
        let error = "refresh\u{200b}\u{1b}y/N";
        d.panels[0].data = Err(error.into());
        let expected = r"refresh\u{200b}\u{1b}y/N";
        assert!(d.panel_summary(0).contains(expected));
        d.set_failed(0, error.into());
        assert!(d.panel_summary(0).contains(expected));
        assert!(d.toasts.last().unwrap().text.contains(expected));
    }

    #[test]
    fn a2ui_confirm_keeps_the_reviewed_arguments_after_refresh() {
        use crate::dash::ui::links::tests::draw_at;
        let mut value = card(0);
        value["card"][1]["updateComponents"]["components"][3]["action"]["event"]["context"]["deploy"] =
            json!("old\u{200b} value");
        let mut d = fed(&format!("{SPEC}{ACK}"), value, 100);
        d.hold_still();
        d.interactive = true;
        draw_at(&d, 80, 24);
        key(&mut d, KeyCode::Char('a'));
        let Some(Popup::Confirm { args, .. }) = &d.popup else { panic!("no confirmation") };
        let old = args.clone();
        let (rows, _) = draw_at(&d, 80, 24);
        assert!(rows.join("\n").contains(r"old\u{200b} value"));
        d.confirm_written();
        assert!(d.key(KeyEvent::from(KeyCode::Char('y'))).is_none());
        super::super::tests::feed(&mut d, card(0));
        let Some(Popup::Confirm { args, .. }) = &d.popup else { panic!("refresh replaced the confirmation") };
        assert_eq!(args, &old);
        d.a_moment_later();
        assert!(matches!(d.key(KeyEvent::from(KeyCode::Char('y'))), Some(Effect::Run { args, .. }) if args == old));
    }

    #[test]
    fn a_servers_messages_draw_inside_the_box_at_every_size() {
        let d = fed(SPEC, card(3), 100);
        d.hold_still();
        let u = ui(&d);
        assert_eq!(u.summary(), "Deploy api v2.14");
        assert_eq!(u.buttons.iter().map(|b| (b.name.as_str(), b.label.as_str())).collect::<Vec<_>>(), [("ack", "Acknowledge"), ("rollback", "Roll back")]);
        assert_eq!(u.buttons[0].row, json!({"deploy": "api v2.14", "name": "ack", "label": "Acknowledge", "button": "ack"}));
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            let t = styled(&d, w, h);
            let buf = t.backend().buffer();
            let text = panel(&d, w, h);
            // The box's own border holds: nothing of the surface past it.
            let rows: Vec<&str> = text.lines().collect();
            assert_eq!(rows.len(), h as usize, "{text}");
            assert!(rows[0].starts_with('╭') && rows[h as usize - 1].starts_with('╰'), "{w}x{h}:\n{text}");
            assert!(rows[1..h as usize - 1].iter().all(|r| r.starts_with('│') && r.trim_end().ends_with('│')), "{w}x{h}:\n{text}");
            assert!(text.contains("Deploy api v2.14"), "{w}x{h}:\n{text}");
            // The terminal's colours: no painted background, no RGB.
            for c in buf.content.iter() {
                assert_eq!(c.bg, ratatui::style::Color::Reset, "{w}x{h}: {:?}", c.symbol());
                assert!(!matches!(c.fg, ratatui::style::Color::Rgb(..)));
            }
        }
        let big = panel(&d, 160, 40);
        assert!(big.contains("✓ step 2 passed") && big.contains("Acknowledge") && big.contains("Roll back"), "{big}");
        // Tiny boxes never panic.
        for (w, h) in [(1, 1), (2, 3), (4, 3), (20, 3), (40, 12)] {
            panel(&d, w, h);
        }
    }

    #[test]
    fn a_plain_tool_result_is_translated_and_drawn() {
        let spec = "[[panel]]\ntitle = \"Issues\"\nsource = \"s\"\nkind = \"a2ui\"\n";
        let d = fed(spec, json!({"issues": [{"title": "Login fails on Safari", "state": "open"}, {"title": "Slow search", "state": "closed"}]}), 100);
        d.hold_still();
        let u = ui(&d);
        assert!(u.buttons.is_empty());
        let text = panel(&d, 80, 40);
        assert!(text.contains("Login fails on Safari") && text.contains("state: closed"), "{text}");
        // The panel's title is not repeated as a heading.
        assert!(!Value::from(u.messages.clone()).to_string().contains("\"Issues\""), "{:?}", u.messages);
        // An MCP App: its text fallback, with a one-line note.
        let app = json!({"_meta": {"ui": {"resourceUri": "ui://weather/app.html"}}, "content": [{"type": "text", "text": "Sunny, 21°C"}]});
        let spec = "[[panel]]\ntitle = \"Weather\"\nsource = \"s\"\nkind = \"a2ui\"\n";
        let mut d = fed(spec, json!(null), 100);
        d.set_fetched(0, crate::dash::ui::Fetched { at: 1_796_500_000, result: app });
        d.hold_still();
        let text = panel(&d, 70, 8);
        assert!(text.contains("MCP App: its HTML is not drawn here") && text.contains("Sunny, 21°C"), "{text}");
        // Its URI was only in `_meta`: the note says it, in the panel and in `--json`.
        assert!(text.contains("uri: ui://weather/app.html"), "{text}");
        assert!(Value::from(ui(&d).messages).to_string().contains("ui://weather/app.html"));
    }

    #[test]
    fn folded_it_says_the_heading_and_json_gives_the_summary() {
        let d = fed(SPEC, card(3), 100);
        d.hold_still();
        assert_eq!(d.compact_line(0, 60).to_string(), "Deploy api v2.14");
        assert_eq!(d.compact_line(0, 10).to_string(), "Deploy ap…");
        assert_eq!(d.panel_summary(0), "Deploy api v2.14");
        // A one-row box: the title and the summary on one line.
        let one = panel(&d, 50, 1);
        assert!(one.contains("Deploy") && one.contains("Deploy api v2.14"), "{one}");
        let j = d.panels[0].data.as_ref().unwrap().json(&Default::default());
        assert_eq!(j["summary"], "Deploy api v2.14");
        assert_eq!(j["buttons"][0]["name"], "ack");
        assert!(j["messages"].is_array());
        // No text at all: how many items.
        let bare = json!({"card": [
            {"version": "v1.0", "createSurface": {"surfaceId": "x", "catalogId": "basic"}},
            {"version": "v1.0", "updateComponents": {"surfaceId": "x", "components": [{"id": "root", "component": "Column", "children": ["d"]}, {"id": "d", "component": "Divider"}]}},
        ]});
        let d = fed(SPEC, bare, 100);
        assert_eq!(ui(&d).summary(), "2 items");
    }

    #[test]
    fn it_scrolls_with_the_wheel_and_keys_like_text() {
        let mut d = fed(SPEC, card(30), 100);
        d.hold_still();
        panel(&d, 40, 10);
        let top = panel(&d, 40, 10);
        assert!(top.contains("Deploy api v2.14"));
        key(&mut d, KeyCode::Down);
        key(&mut d, KeyCode::Down);
        assert_eq!(d.panels[0].offset, 2);
        key(&mut d, KeyCode::PageDown);
        assert!(d.panels[0].offset > 2);
        key(&mut d, KeyCode::Char('G'));
        let end = panel(&d, 40, 10);
        assert!(end.contains("Roll back") && !end.contains("Deploy api"), "{end}");
        key(&mut d, KeyCode::Char('g'));
        assert_eq!(d.panels[0].offset, 0);
        // The wheel over the panel scrolls it.
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 10)).unwrap();
        t.draw(|f| d.draw(f)).unwrap();
        let buf = t.backend().buffer().clone();
        let y = (0..10).find(|&y| (0..40).map(|x| buf[(x, y)].symbol()).collect::<String>().contains("Deploy api")).unwrap();
        d.mouse(MouseEvent { kind: MouseEventKind::ScrollDown, column: 5, row: y, modifiers: KeyModifiers::NONE });
        assert!(d.panels[0].offset > 0, "the wheel scrolls the panel");
    }

    #[test]
    fn a_button_with_an_action_asks_first_and_one_without_is_dim_and_runs_nothing() {
        let mut d = fed(&format!("{SPEC}{ACK}"), card(2), 100);
        d.interactive = true;
        d.hold_still();
        d.touch();
        let t = styled(&d, 60, 20);
        // Acknowledge has an action; Roll back has none and is dim.
        assert!(!style_at(&t, "Acknowledge").unwrap().add_modifier.contains(Modifier::DIM));
        let undo = style_at(&t, "Roll back").unwrap();
        assert!(undo.add_modifier.contains(Modifier::DIM) && undo.fg == Some(d.palette.muted));
        // Enter on Acknowledge (the first button) opens its confirm, with
        // the button's context filled in.
        key(&mut d, KeyCode::Enter);
        match &d.popup {
            Some(Popup::Confirm { action: 0, command: Some(c), .. }) => assert!(format!("{c:?}").contains("api v2.14"), "{c:?}"),
            other => panic!("{other:?} {:?}", d.status),
        }
        key(&mut d, KeyCode::Esc);
        // Roll back: no action, so nothing asks and nothing runs.
        key(&mut d, KeyCode::Right);
        key(&mut d, KeyCode::Enter);
        assert!(d.popup.is_none());
        assert_eq!(d.status.as_ref().unwrap().0, "no action for button rollback");
        // A click on a button presses it.
        let screen = panel(&d, 60, 20);
        let (y, line) = screen.lines().enumerate().find(|(_, l)| l.contains("Acknowledge")).unwrap();
        let x = line[..line.find("Acknowledge").unwrap()].chars().count();
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 20)).unwrap();
        t.draw(|f| d.draw_panel(f, 0, f.area())).unwrap();
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x as u16, row: y as u16, modifiers: KeyModifiers::NONE });
        assert!(matches!(d.popup, Some(Popup::Confirm { action: 0, .. })), "{:?}", d.status);
        // The action's own key presses its button, whichever is selected.
        d.popup = None;
        key(&mut d, KeyCode::Right);
        key(&mut d, KeyCode::Char('a'));
        assert!(matches!(d.popup, Some(Popup::Confirm { action: 0, .. })), "{:?}", d.status);
        assert_eq!(d.panels[0].selected, 0, "the key selects the button it presses");
    }

    #[test]
    fn a_button_runs_nothing_when_the_board_is_not_interactive_or_its_button_is_gone() {
        let mut d = fed(&format!("{SPEC}{ACK}"), card(2), 100);
        d.hold_still();
        // A board that is not interactive (--print, --json) never runs anything.
        d.interactive = false;
        key(&mut d, KeyCode::Enter);
        assert!(d.popup.is_none());
        d.interactive = true;
        // A refresh that took the button away: the key says so.
        let mut gone = card(2);
        gone["card"][1]["updateComponents"]["components"][3]["action"]["event"]["name"] = json!("other");
        super::super::tests::feed(&mut d, gone);
        key(&mut d, KeyCode::Char('a'));
        assert!(d.popup.is_none());
        assert!(d.status.as_ref().unwrap().0.contains("no ack button on show"), "{:?}", d.status);
    }

    #[test]
    fn a_huge_min_height_draws_fast_and_bounded() {
        // Thirty buttons, each asking for 60,000 rows.
        let mut c = card(0);
        let comps = c["card"][1]["updateComponents"]["components"].as_array_mut().unwrap();
        let ids: Vec<String> = (0..30).map(|k| format!("b{k}")).collect();
        comps[0]["children"] = json!(ids);
        for (k, id) in ids.iter().enumerate() {
            comps.push(json!({"id": id, "component": "Button", "child": "ack_l", "minHeight": 60000, "action": {"event": {"name": format!("n{k}")}}}));
        }
        let start = std::time::Instant::now();
        let d = fed(SPEC, c, 100);
        let u = ui(&d);
        assert!(u.messages[1].to_string().contains("\"minHeight\":100.0"), "clamped");
        let drawn = super::drawn(&u, 200, true);
        assert!(drawn.buf.area.height <= super::MAX_ROWS);
        panel(&d, 200, 50);
        assert!(start.elapsed() < std::time::Duration::from_secs(5), "{:?}", start.elapsed());
        // Unsanitized, straight to the renderer: its scratch is capped too.
        let raw = json!([
            {"version": "v1.0", "createSurface": {"surfaceId": "main", "catalogId": crate::translate::BASIC_CATALOG}},
            {"version": "v1.0", "updateComponents": {"surfaceId": "main", "components": [{"id": "root", "component": "Column", "children": ["t"], "minHeight": 65535}, {"id": "t", "component": "Text", "text": "x"}]}},
        ]);
        let s = crate::ui::Surface::new(raw.as_array().unwrap()).unwrap();
        assert_eq!(s.height(300), Some(a2ui_tui::surface::MAX_SCRATCH_ROWS));
        let start = std::time::Instant::now();
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(300, 10)).unwrap();
        t.draw(|f| s.draw(f, f.area(), None)).unwrap();
        assert!(start.elapsed() < std::time::Duration::from_secs(2), "{:?}", start.elapsed());
    }

    /// A new frame of the panel alone: the last frame's hits go, as in a
    /// full draw.
    fn frame(d: &Dash, w: u16, h: u16) -> String {
        d.hits.borrow_mut().clear();
        d.drawn_rows.borrow_mut().clear();
        panel(d, w, h)
    }

    #[test]
    fn a_key_presses_only_a_button_the_frame_showed() {
        // Thirty steps: at 40x10 the buttons are below the box.
        let mut d = fed(&format!("{SPEC}{ACK}"), card(30), 100);
        d.interactive = true;
        d.hold_still();
        let top = frame(&d, 40, 10);
        assert!(!top.contains("Acknowledge"), "{top}");
        // Unseen: scrolled to, not run.
        key(&mut d, KeyCode::Char('a'));
        assert!(d.popup.is_none());
        assert!(d.status.as_ref().unwrap().0.contains("press again"), "{:?}", d.status);
        assert!(d.panels[0].offset > 0, "scrolled to the button");
        // Drawn now: the same key asks.
        let shown = frame(&d, 40, 10);
        assert!(shown.contains("Acknowledge"), "{shown}");
        key(&mut d, KeyCode::Char('a'));
        assert!(matches!(d.popup, Some(Popup::Confirm { action: 0, .. })), "{:?}", d.status);
        // Enter on a selected button scrolled away: the same.
        d.popup = None;
        key(&mut d, KeyCode::Char('g'));
        frame(&d, 40, 10);
        key(&mut d, KeyCode::Enter);
        assert!(d.popup.is_none() && d.status.as_ref().unwrap().0.contains("press again"), "{:?}", d.status);
    }

    #[test]
    fn a_button_the_entrance_still_hides_is_never_pressed() {
        // Where Acknowledge sits at rest.
        let rest = fed(&format!("{SPEC}{ACK}"), card(1), 100);
        rest.hold_still();
        let screen = panel(&rest, 60, 20);
        let (y, line) = screen.lines().enumerate().find(|(_, l)| l.contains("Acknowledge")).unwrap();
        let (x, y) = (line[..line.find("Acknowledge").unwrap()].chars().count() as u16, y as u16);
        // Motion on, the first frame of the entrance: the top rows only.
        let mut d = fed(&format!("{SPEC}{ACK}"), card(1), 100);
        d.interactive = true;
        d.clock.set(Clock { pinned: Some(100), ..d.clock.get() });
        d.enter();
        let first = frame(&d, 60, 20);
        assert!(first.contains("Deploy api") && !first.contains("Acknowledge"), "{first}");
        key(&mut d, KeyCode::Char('a'));
        assert!(d.popup.is_none(), "key: {:?}", d.status);
        key(&mut d, KeyCode::Enter);
        assert!(d.popup.is_none(), "Enter: {:?}", d.status);
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
        assert!(d.popup.is_none(), "click: {:?}", d.status);
        // At rest it shows, and the same click asks.
        d.clock.set(Clock { pinned: Some(200), ..d.clock.get() });
        d.panels[0].offset = 0;
        assert!(frame(&d, 60, 20).contains("Acknowledge"));
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
        assert!(matches!(d.popup, Some(Popup::Confirm { action: 0, .. })), "{:?}", d.status);
    }

    #[test]
    fn a_disabled_or_undrawn_button_is_never_pressed() {
        let mut c = card(1);
        let comps = c["card"][1]["updateComponents"]["components"].as_array_mut().unwrap();
        comps[3]["checks"] = json!([{"condition": false, "message": "not yet"}]);
        let mut d = fed(&format!("{SPEC}{ACK}"), c, 100);
        d.interactive = true;
        d.hold_still();
        frame(&d, 60, 20);
        key(&mut d, KeyCode::Char('a'));
        assert!(d.popup.is_none());
        assert!(d.status.as_ref().unwrap().0.contains("disabled"), "{:?}", d.status);
        // In a tab the panel does not show: never drawn, never pressed.
        let tabs = json!({"card": [
            {"version": "v1.0", "createSurface": {"surfaceId": "x", "catalogId": "basic"}},
            {"version": "v1.0", "updateComponents": {"surfaceId": "x", "components": [
                {"id": "root", "component": "Tabs", "tabs": [{"title": "One", "child": "t"}, {"title": "Two", "child": "ack"}]},
                {"id": "t", "component": "Text", "text": "first tab"},
                {"id": "ack", "component": "Button", "child": "l", "action": {"event": {"name": "ack"}}},
                {"id": "l", "component": "Text", "text": "Acknowledge"},
            ]}},
        ]});
        let mut d = fed(&format!("{SPEC}{ACK}"), tabs, 100);
        d.interactive = true;
        let text = frame(&d, 60, 20);
        assert!(text.contains("Two") && !text.contains("Acknowledge"), "{text}");
        for _ in 0..2 {
            key(&mut d, KeyCode::Char('a'));
            assert!(d.popup.is_none());
            assert!(d.status.as_ref().unwrap().0.contains("not drawn"), "{:?}", d.status);
            key(&mut d, KeyCode::Enter);
            assert!(d.popup.is_none());
        }
    }

    #[test]
    fn a_click_after_a_refresh_never_lands_on_another_button() {
        let both = format!("{SPEC}{ACK}[[action]]\nkey = \"b\"\nlabel = \"Roll back\"\npanel = \"deploy\"\non = \"rollback\"\nexec = [\"echo\", \"{{id}}\"]\n");
        let with_ids = |ack: &str, undo: &str| {
            let mut c = card(1);
            let comps = c["card"][1]["updateComponents"]["components"].as_array_mut().unwrap();
            comps[3]["action"]["event"]["context"]["id"] = json!(ack);
            comps[5]["action"]["event"]["context"] = json!({"id": undo});
            c
        };
        let mut d = fed(&both, with_ids("1", "2"), 100);
        d.interactive = true;
        d.hold_still();
        let click = |d: &mut Dash, label: &str| {
            let screen = panel(d, 60, 20);
            let (y, line) = screen.lines().enumerate().find(|(_, l)| l.contains(label)).unwrap();
            let x = line[..line.find(label).unwrap()].chars().count() as u16;
            (x, y as u16)
        };
        let (x, y) = click(&mut d, "Acknowledge");
        d.hits.borrow_mut().clear();
        d.drawn_rows.borrow_mut().clear();
        panel(&d, 60, 20);
        // The refresh swaps the two buttons' `id` context before the click lands.
        super::super::tests::feed(&mut d, with_ids("2", "1"));
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
        assert!(d.popup.is_none(), "{:?}", d.popup);
        assert!(d.status.as_ref().unwrap().0.contains("changed since it was drawn"), "{:?}", d.status);
        // Drawn again, the same cell is Acknowledge, with its new context.
        d.hits.borrow_mut().clear();
        d.drawn_rows.borrow_mut().clear();
        panel(&d, 60, 20);
        d.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
        assert!(matches!(d.popup, Some(Popup::Confirm { action: 0, .. })), "{:?} {:?}", d.popup, d.status);
        // Identity is the component and action, not the context's id.
        assert_eq!(d.panels[0].data.as_ref().unwrap().identity(0, None).unwrap(), "a2ui ack ack");
    }

    #[test]
    fn an_action_on_g_or_big_g_wins_over_scrolling() {
        for c in ['g', 'G'] {
            let spec = format!("{SPEC}{}", ACK.replace("key = \"a\"", &format!("key = \"{c}\"")));
            let mut d = fed(&spec, card(1), 100);
            d.interactive = true;
            d.hold_still();
            frame(&d, 60, 20);
            key(&mut d, KeyCode::Char(c));
            assert!(matches!(d.popup, Some(Popup::Confirm { action: 0, .. })), "{c}: {:?} {:?}", d.popup, d.status);
        }
    }

    #[test]
    fn typed_input_fills_input_and_value() {
        let spec = format!("{SPEC}[[action]]\nkey = \"n\"\nlabel = \"Note\"\npanel = \"deploy\"\non = \"ack\"\ninput = \"Why?\"\nexec = [\"echo\", \"{{deploy}}\", \"--\", \"{{value}}\"]\n");
        let mut d = fed(&spec, card(1), 100);
        d.interactive = true;
        d.hold_still();
        panel(&d, 60, 20);
        key(&mut d, KeyCode::Enter);
        assert!(matches!(d.popup, Some(Popup::Input { .. })), "{:?}", d.status);
        for c in "late".chars() {
            key(&mut d, KeyCode::Char(c));
        }
        key(&mut d, KeyCode::Enter);
        match &d.popup {
            Some(Popup::Confirm { command: Some(c), .. }) => assert!(format!("{c:?}").contains("late"), "{c:?}"),
            other => panic!("{other:?} {:?}", d.status),
        }
    }

    fn submit_input_after_a2ui_button_disappears(value: &str) -> Dash {
        use crate::dash::ui::links::tests::{at, click, draw_at};
        let spec = format!("{SPEC}[[action]]\nkey = \"n\"\nlabel = \"Note\"\npanel = \"deploy\"\non = \"note\"\ninput = \"Why?\"\nexec = [\"echo\", \"{{deploy}}\", \"{{input}}\"]\n");
        let mut data = card(0);
        data["card"][1]["updateComponents"]["components"][3]["action"]["event"] =
            json!({"name": "note", "context": {"deploy": value}});
        let mut d = fed(&spec, data, 100);
        d.hold_still();
        d.interactive = true;
        let (rows, _) = draw_at(&d, 90, 20);
        click(&mut d, at(&rows, "Acknowledge"));
        assert!(matches!(d.popup, Some(Popup::Input { .. })), "{:?}", d.popup);
        key(&mut d, KeyCode::Char('x'));
        super::super::tests::feed(&mut d, json!({"card": []}));
        assert!(d.key(KeyEvent::from(KeyCode::Enter)).is_none());
        assert!(d.popup.is_none(), "{:?}", d.popup);
        d
    }

    #[test]
    fn vanished_a2ui_input_target_is_escaped_in_the_footer() {
        let d = submit_input_after_a2ui_button_disappears("X\u{200d}\u{202e}[2J\u{200b}Y");
        let (rows, buffer) = crate::dash::ui::links::tests::draw_at(&d, 120, 20);
        let footer = rows.last().unwrap();
        assert!(footer.contains(r#"deploy "X\u{200d}\u{202e}[2J\u{200b}Y""#), "{footer:?}");
        assert!(buffer.content.iter().all(|c| !c.symbol().contains(['\u{200d}', '\u{202e}', '\u{200b}'])));
    }

    #[test]
    fn vanished_a2ui_input_target_shows_outcome_in_a_narrow_footer() {
        let d = submit_input_after_a2ui_button_disappears(&"long deploy name ".repeat(40));
        let (rows, _) = crate::dash::ui::links::tests::draw_at(&d, 30, 20);
        let footer = rows.last().unwrap();
        assert!(footer.contains("nothing was sent"), "{footer:?}");
    }

    #[test]
    fn on_must_name_an_a2ui_panel_and_path_belongs_to_a2ui() {
        let bad = |s: &str| crate::dash::spec::Dashboard::parse(&format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{s}")).unwrap_err().to_string();
        let list = "[[panel]]\nid = \"l\"\ntitle = \"L\"\nsource = \"s\"\nkind = \"list\"\nlabel = \"x[].y\"\n";
        assert!(bad(&format!("{list}[[action]]\nkey = \"a\"\nlabel = \"A\"\npanel = \"l\"\non = \"ack\"\nexec = [\"echo\"]\n")).contains("panel must name an a2ui panel"));
        assert!(bad(&format!("{SPEC}{ACK}{}", ACK.replace("key = \"a\"", "key = \"b\""))).contains("already on \"ack\""));
        assert!(bad(&format!("{list}path = \"x\"\n")).contains("path works on a2ui panels"));
    }
}
