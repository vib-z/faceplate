//! Drawing for the a2ui kind. The surface is laid out once per data and
//! width into a scratch buffer at its natural height, by a2ui-tui's own
//! scrolled render; the rows that fit the box are copied in, in the
//! terminal's colours with no painted background, and scroll like a text
//! panel. The same render says where it drew each button. A button with no
//! `[[action]]` on its name is dim; pressing one only ever asks for the
//! board's own action, behind its confirm.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use a2ui_tui::components::button::record_buttons;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame, Terminal,
    backend::TestBackend,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Span,
};
use serde_json::Value;

use super::super::{Dash, Effect, Hit};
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
    pub buttons: Vec<Option<Rect>>,
    /// Each button's checks pass: it can be pressed.
    pub enabled: Vec<bool>,
}

type Cache = Vec<(u16, Vec<Value>, Rc<Drawn>)>;

thread_local! {
    // ponytail: the last 16 layouts, compared by their messages; a board with
    // more a2ui panels than that lays some out again each frame.
    static CACHE: RefCell<Cache> = const { RefCell::new(vec![]) };
    /// The width each panel was last drawn at, for keys that move to a button.
    static WIDTH: RefCell<HashMap<usize, u16>> = RefCell::new(HashMap::new());
}

/// The surface laid out `width` cells wide, from the cache when it has it.
pub fn drawn(u: &Ui, width: u16) -> Rc<Drawn> {
    let width = width.max(1);
    if let Some(d) = CACHE.with(|c| c.borrow().iter().find(|(w, m, _)| *w == width && *m == u.messages).map(|x| x.2.clone())) {
        return d;
    }
    let d = Rc::new(lay_out(u, width));
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() == 16 {
            c.remove(0);
        }
        c.push((width, u.messages.clone(), d.clone()));
    });
    d
}

fn lay_out(u: &Ui, width: u16) -> Drawn {
    let Ok(s) = crate::ui::Surface::new(&u.messages) else {
        return Drawn { buf: Buffer::empty(Rect::new(0, 0, width, 1)), buttons: vec![], enabled: vec![] };
    };
    let rows = s.height(width).unwrap_or(1).clamp(1, MAX_ROWS);
    let area = Rect::new(0, 0, width, rows);
    // One render, which says where it drew each button.
    let mut t = Terminal::new(TestBackend::new(width, rows)).expect("test backend");
    let (_, drawn) = record_buttons(|| t.draw(|f| s.draw(f, area, None)).map(|_| ()));
    let buf = t.backend().buffer().clone();
    let spot = |id: &str| drawn.iter().find(|d| d.id == id && !d.templated);
    let buttons = u.buttons.iter().map(|b| spot(&b.id).map(|d| d.area.intersection(area)).filter(|r| !r.is_empty())).collect();
    let enabled = u.buttons.iter().map(|b| spot(&b.id).is_some_and(|d| d.enabled)).collect();
    squeeze(buf, buttons, enabled)
}

/// a2ui-tui gives every component a margin of a cell on each side, made for
/// a full screen. In a box that is mostly air: drop each row that holds only
/// spaces and vertical borders, and move the buttons with their rows.
fn squeeze(buf: Buffer, buttons: Vec<Option<Rect>>, enabled: Vec<bool>) -> Drawn {
    let (w, h) = (buf.area.width, buf.area.height);
    let air = |y: u16| (0..w).all(|x| matches!(buf[(x, y)].symbol(), " " | "" | "│" | "┃" | "║"));
    let keep: Vec<u16> = (0..h).filter(|&y| !air(y)).collect();
    if keep.is_empty() {
        return Drawn { buf: Buffer::empty(Rect::new(0, 0, w, 1)), buttons: vec![None; buttons.len()], enabled };
    }
    let mut out = Buffer::empty(Rect::new(0, 0, w, keep.len() as u16));
    for (ny, &y) in keep.iter().enumerate() {
        for x in 0..w {
            out[(x, ny as u16)] = buf[(x, y)].clone();
        }
    }
    // A button's rows are the kept rows inside its old ones.
    let buttons = buttons
        .into_iter()
        .map(|b| {
            let b = b?;
            let rows: Vec<usize> = keep.iter().enumerate().filter(|(_, y)| (b.y..b.bottom()).contains(y)).map(|(n, _)| n).collect();
            let (first, last) = (*rows.first()?, *rows.last()?);
            Some(Rect::new(b.x, first as u16, b.width, (last - first + 1) as u16))
        })
        .collect();
    Drawn { buf: out, buttons, enabled }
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
        (drawn(u, FLOW).buf.area.height + 2).clamp(4, 24)
    }

    pub(in crate::dash::ui) fn draw_a2ui(&self, f: &mut Frame, i: usize, r: Rect, u: &Ui, hovered: Option<usize>) {
        if r.width == 0 || r.height == 0 {
            return;
        }
        let d = drawn(u, r.width);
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
        let ps = &self.panels[i];
        for (k, (b, at)) in u.buttons.iter().zip(&d.buttons).enumerate() {
            let Some(at) = at else { continue };
            let (y0, y1) = ((at.y as usize).max(top), (at.bottom() as usize).min(top + used as usize));
            if y0 >= y1 {
                continue;
            }
            let area = Rect::new(r.x + at.x, r.y + (y0 - top) as u16, at.width, (y1 - y0) as u16);
            let mut st = Style::default();
            if self.a2ui_action(i, &b.name).is_none() {
                st = st.fg(self.palette.muted).add_modifier(Modifier::DIM);
            }
            if self.picked(i) && k == ps.selected {
                st = st.add_modifier(Modifier::REVERSED);
            } else if hovered == Some(k) {
                st = st.add_modifier(Modifier::UNDERLINED);
            }
            f.buffer_mut().set_style(area, st);
            let area = area.intersection(shown);
            if !area.is_empty() {
                self.hit(area, Hit::Item(i, k));
            }
        }
        self.unveil_rows(f, i, rows);
    }

    /// One line: the first heading or text, else how many items.
    pub(in crate::dash::ui) fn a2ui_line(&self, u: &Ui, w: usize) -> Vec<Span<'static>> {
        vec![Span::styled(super::super::charts::trunc(&u.summary(), w), self.st(self.palette.text))]
    }

    /// Keys on a focused a2ui panel: ↑↓ scroll it like text, ←→ pick a
    /// button, Enter presses it.
    pub(in crate::dash::ui) fn a2ui_key(&mut self, k: KeyEvent) -> Option<Option<Effect>> {
        let i = self.focus;
        let n = self.a2ui(i)?.buttons.len();
        let view = self.view(i) as i64;
        // `g` and `G` are not reserved: a spec action on either wins.
        if let KeyCode::Char(c @ ('g' | 'G')) = k.code
            && self.dash.actions.iter().any(|a| a.key == c)
        {
            return None;
        }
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
                let k = self.panels[i].selected.min(n - 1);
                self.a2ui_press(i, k);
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
    fn a2ui_pick(&mut self, i: usize, k: usize) {
        let Some(u) = self.a2ui(i) else { return };
        let width = WIDTH.with(|w| w.borrow().get(&i).copied()).unwrap_or(FLOW);
        let at = drawn(u, width).buttons.get(k).copied().flatten();
        let view = self.view(i);
        let ps = &mut self.panels[i];
        ps.selected = k;
        ps.unpicked = false;
        if let Some(at) = at {
            let (y0, y1) = (at.y as usize, at.bottom() as usize);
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
        self.a2ui_pick(i, k);
        match self.a2ui_action(i, &name) {
            Some(a) => self.request_action(a),
            None => self.status = Some((format!("no action for {name}"), true)),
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
        let d = drawn(u, width);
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

    /// Enter on an a2ui panel with buttons presses the selected one.
    pub(in crate::dash::ui) fn a2ui_enter(&mut self, i: usize) -> bool {
        let Some(n) = self.a2ui(i).map(|u| u.buttons.len()).filter(|n| *n > 0) else { return false };
        let k = self.panels[i].selected.min(n - 1);
        self.a2ui_press(i, k);
        true
    }

    /// An a2ui panel scrolls by rows, like text.
    pub(in crate::dash::ui) fn is_a2ui(&self, i: usize) -> bool {
        self.dash.panels.get(i).is_some_and(|p| p.kind == Kind::A2ui)
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(d.status.as_ref().unwrap().0, "no action for rollback");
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
        let drawn = super::drawn(&u, 200);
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

    #[test]
    fn on_must_name_an_a2ui_panel_and_path_belongs_to_a2ui() {
        let bad = |s: &str| crate::dash::spec::Dashboard::parse(&format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{s}")).unwrap_err().to_string();
        let list = "[[panel]]\nid = \"l\"\ntitle = \"L\"\nsource = \"s\"\nkind = \"list\"\nlabel = \"x[].y\"\n";
        assert!(bad(&format!("{list}[[action]]\nkey = \"a\"\nlabel = \"A\"\npanel = \"l\"\non = \"ack\"\nexec = [\"echo\"]\n")).contains("panel must name an a2ui panel"));
        assert!(bad(&format!("{SPEC}{ACK}{}", ACK.replace("key = \"a\"", "key = \"b\""))).contains("already on \"ack\""));
        assert!(bad(&format!("{list}path = \"x\"\n")).contains("path works on a2ui panels"));
    }
}
