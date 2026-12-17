//! The terminal UI: an A2UI surface drawn by a2ui-tui inside our chrome
//! (header, optional item list, footer, confirm box), in the owner's palette.

use a2ui_base::catalog::Catalog;
use a2ui_base::message_processor::MessageProcessor;
use a2ui_tui::catalogs::basic::{build_basic_catalog, build_basic_registry};
use a2ui_tui::component_impl::ComponentRegistry;
use a2ui_tui::surface::SurfaceRenderer;
use anyhow::{Context, Result};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, MouseEventKind};
use ratatui::{
    Frame, Terminal,
    backend::TestBackend,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph},
};
use serde_json::Value;
use std::cell::Cell;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use crate::dash::command::{Review, hard_wrap, quoted};
use crate::dash::ui::scroll;
use crate::{rex, theme::Palette, translate::SURFACE};

fn format_boundary(text: &str, limit: usize) -> usize {
    let mut end = limit.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

// The catalog also gets calls parsed inside formatString and arguments
// resolved from paths. Bound precision again after that resolution.
fn bounded_catalog() -> Catalog {
    use a2ui_base::catalog::function_api::{FunctionImplementation, ReturnType};
    use a2ui_base::{error::A2uiError, model::data_context::DataContext};
    use std::collections::HashMap;

    struct BoundedFormat(Box<dyn FunctionImplementation>);

    impl FunctionImplementation for BoundedFormat {
        fn name(&self) -> &'static str {
            self.0.name()
        }

        fn return_type(&self) -> ReturnType {
            self.0.return_type()
        }

        fn execute(&self, args: &HashMap<String, Value>, context: &DataContext) -> Result<Value, A2uiError> {
            if self.name() == "formatString" {
                let Some(template) = args.get("value").and_then(Value::as_str) else {
                    return self.0.execute(args, context);
                };
                return self.string(template, context);
            }
            if args.get("decimals").and_then(Value::as_f64).is_some_and(|n| !(0.0..=20.0).contains(&n)) {
                let mut args = args.clone();
                crate::translate::cap_decimals(args.get_mut("decimals").expect("numeric precision"));
                return self.0.execute(&args, context);
            }
            self.0.execute(args, context)
        }
    }

    impl BoundedFormat {
        fn string(&self, mut input: &str, context: &DataContext) -> Result<Value, A2uiError> {
            // A nested formatString can read its own template from the model.
            // Share the expansion budget across all nested calls.
            thread_local! {
                static LEFT: Cell<Option<usize>> = const { Cell::new(None) };
            }
            thread_local! {
                static DEPTH: Cell<usize> = const { Cell::new(0) };
            }
            struct Reset(bool);
            impl Drop for Reset {
                fn drop(&mut self) {
                    DEPTH.set(DEPTH.get() - 1);
                    if self.0 {
                        LEFT.set(None);
                    }
                }
            }

            if DEPTH.get() == 16 {
                return Ok(Value::String("…".into()));
            }
            DEPTH.set(DEPTH.get() + 1);
            input = &input[..format_boundary(input, 16_000)];
            let outer = LEFT.get().is_none();
            if outer {
                LEFT.set(Some(128));
            }
            let _reset = Reset(outer);
            let mut out = String::new();
            while !input.is_empty() && out.len() < 16_000 {
                let Some(start) = input.find("${") else {
                    out.push_str(input);
                    break;
                };
                if let Some(prefix) = input[..start].strip_suffix('\\') {
                    out.push_str(prefix);
                    out.push_str("${");
                    input = &input[start + 2..];
                    continue;
                }
                out.push_str(&input[..start]);
                input = &input[start..];
                if out.len() >= 16_000 {
                    break;
                }

                let mut depth = 0;
                let end = input.char_indices().find_map(|(at, ch)| {
                    match ch {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => return None,
                    }
                    (depth == 0).then_some(at + 1)
                });
                let Some(end) = end else {
                    out.push_str("${");
                    input = &input[2..];
                    continue;
                };
                let Some(left) = LEFT.get().and_then(|left| left.checked_sub(1)) else {
                    out.push('…');
                    break;
                };
                LEFT.set(Some(left));
                // Let the catalog parse and resolve the expression. Keep only
                // a bounded output so repeated bindings cannot multiply it.
                let args = HashMap::from([("value".into(), Value::String(input[..end].into()))]);
                if let Value::String(part) = self.0.execute(&args, context)? {
                    out.push_str(&part[..format_boundary(&part, 16_000 - out.len())]);
                }
                input = &input[end..];
            }
            out.truncate(format_boundary(&out, 16_000));
            Ok(Value::String(out))
        }
    }

    let mut catalog = build_basic_catalog();
    for name in ["formatNumber", "formatCurrency", "formatString"] {
        if let Some(function) = catalog.functions.remove(name) {
            catalog = catalog.with_function(Box::new(BoundedFormat(function)));
        }
    }
    catalog
}

/// An A2UI surface ready to draw.
pub struct Surface {
    processor: MessageProcessor,
    registry: ComponentRegistry,
    catalog: Catalog,
}

impl Surface {
    pub fn new(messages: &[Value]) -> Result<Surface> {
        let mut processor = MessageProcessor::new(vec![bounded_catalog()]);
        for m in messages {
            let msg =
                MessageProcessor::parse_message(&m.to_string()).context("bad A2UI message")?;
            processor
                .process_message(msg)
                .context("A2UI message rejected")?;
        }
        Ok(Surface {
            processor,
            registry: build_basic_registry(),
            catalog: bounded_catalog(),
        })
    }

    fn renderer(&self) -> Option<SurfaceRenderer<'_>> {
        let surface = self
            .processor
            .model
            .get_surface(SURFACE)
            .or_else(|| self.processor.model.surfaces().next())?;
        Some(SurfaceRenderer::new(surface, &self.registry, &self.catalog))
    }

    /// Height drawn at `width`: the natural height, cut at the render cap
    /// (`a2ui_tui::surface::MAX_SCRATCH_ROWS`) so allocation, drawing and
    /// scrolling all agree. None when the renderer cannot measure it.
    pub fn height(&self, width: u16) -> Option<u16> {
        self.renderer()
            .and_then(|r| r.measure(width))
            .map(|h| h.min(a2ui_tui::surface::MAX_SCRATCH_ROWS))
    }

    pub fn render(&self, frame: &mut Frame, area: Rect, scroll: usize) {
        if let Some(r) = self.renderer() {
            r.render_scrolled(frame, area, scroll, None);
        }
    }

    /// The tree laid out at its natural height (at most
    /// `a2ui_tui::surface::MAX_SCRATCH_ROWS`) into `area` from its top, with
    /// `focused` drawn focused; no modal overlays.
    pub fn draw(&self, frame: &mut Frame, area: Rect, focused: Option<&str>) {
        if let Some(r) = self.renderer() {
            r.render_scrolled(frame, area, 0, focused);
        }
    }

    /// The surface's components and data model, read-only.
    pub fn with_model<T>(&self, f: impl FnOnce(&a2ui_base::model::components_model::SurfaceComponentsModel, &a2ui_base::model::data_model::DataModel) -> T) -> Option<T> {
        let s = self
            .processor
            .model
            .get_surface(SURFACE)
            .or_else(|| self.processor.model.surfaces().next())?;
        let (c, d) = (s.components.borrow(), s.data_model.borrow());
        Some(f(&c, &d))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle(String),
    Working { msg: String, progress: Option<u8> },
    Error(String),
}

impl Status {
    pub fn idle(msg: impl Into<String>) -> Status {
        Status::Idle(msg.into())
    }
    pub fn working(msg: impl Into<String>) -> Status {
        Status::Working {
            msg: msg.into(),
            progress: None,
        }
    }
    fn report(&self) {
        match self {
            Status::Idle(m) => rex::report("idle", None, Some(m)),
            Status::Working { msg, progress } => rex::report("working", *progress, Some(msg)),
            Status::Error(m) => rex::report("error", None, Some(m)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ItemKind {
    Heading,
    Tool { read_only: bool, app: bool },
    Resource,
    Prompt,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub kind: ItemKind,
}

pub enum Action {
    Select(usize),
    Call(usize),
    Confirmed(usize),
    Refresh,
}

pub enum Update {
    Show(Vec<Value>),
    Status(Status),
    Fetched(i64),
    Progress(u8),
}

pub struct App {
    pub palette: Palette,
    pub title: String,
    pub info: String,
    /// When the shown data was fetched (saved views): the header says how fresh it is.
    pub fetched_at: Option<i64>,
    pub surface: Surface,
    pub scroll: usize,
    pub items: Vec<Item>,
    pub selected: usize,
    pub status: Status,
    /// Item awaiting a y/N confirm, with the question.
    confirm: Option<(usize, String)>,
    confirm_fits: Cell<bool>,
    confirm_written_fits: bool,
    confirm_review: Review,
    confirm_hint: Option<&'static str>,
    pub keys: &'static str,
    pub quit: bool,
    started: Instant,
    view_h: Cell<u16>,
    content_h: Cell<u16>,
}

impl App {
    pub fn new(palette: Palette, title: impl Into<String>, messages: &[Value]) -> Result<App> {
        Ok(App {
            palette,
            title: title.into(),
            info: String::new(),
            fetched_at: None,
            surface: Surface::new(messages)?,
            scroll: 0,
            items: vec![],
            selected: 0,
            status: Status::idle("ready"),
            confirm: None,
            confirm_fits: Cell::new(false),
            confirm_written_fits: false,
            confirm_review: Review::default(),
            confirm_hint: None,
            keys: "↑↓ scroll · q quit",
            quit: false,
            started: Instant::now(),
            view_h: Cell::new(0),
            content_h: Cell::new(0),
        })
    }

    pub fn show(&mut self, messages: &[Value]) {
        match Surface::new(messages) {
            Ok(s) => {
                self.surface = s;
                self.scroll = 0;
            }
            Err(e) => self.status = Status::Error(format!("{e:#}")),
        }
    }

    pub fn apply(&mut self, u: Update) {
        match u {
            Update::Show(m) => self.show(&m),
            Update::Status(s) => self.status = s,
            Update::Fetched(t) => self.fetched_at = Some(t),
            Update::Progress(p) => {
                if let Status::Working { progress, .. } = &mut self.status {
                    *progress = Some(p);
                }
            }
        }
    }

    fn step(&mut self, down: bool) -> Option<Action> {
        if self.items.is_empty() {
            self.scroll_by(if down { 1 } else { -1 });
            return None;
        }
        let n = self.items.len();
        let mut i = self.selected;
        for _ in 0..n {
            i = if down {
                (i + 1).min(n - 1)
            } else {
                i.saturating_sub(1)
            };
            if self.items[i].kind != ItemKind::Heading {
                break;
            }
        }
        (self.items[i].kind != ItemKind::Heading && i != self.selected).then(|| {
            self.selected = i;
            Action::Select(i)
        })
    }

    fn scroll_by(&mut self, d: i64) {
        let max = self.content_h.get().saturating_sub(self.view_h.get()) as i64;
        self.scroll = (self.scroll as i64 + d).clamp(0, max.max(0)) as usize;
    }

    pub fn confirm_call(&mut self, i: usize) {
        let question = format!(
            "Run {} {}?\nIt is not marked read-only, so it may change or send something.",
            quoted(&self.title),
            quoted(&self.items[i].label),
        );
        self.confirm = Some((i, question));
        self.confirm_fits.set(false);
        self.confirm_review = Review::default();
        self.confirm_hint = None;
        self.status = Status::idle("waiting for confirm");
    }

    fn confirm_written(&mut self) {
        let fits = self.confirm_fits.get();
        if self.confirm_written_fits != fits {
            // A question that just grew enough to show in full must wait again.
            self.confirm_review = Review::default();
            self.confirm_written_fits = fits;
        }
        if self.confirm.is_some() {
            self.confirm_review.shown.get_or_insert_with(Instant::now);
        } else {
            self.confirm_review = Review::default();
        }
    }

    pub fn key(&mut self, code: KeyCode) -> Option<Action> {
        if let Some((i, _)) = &self.confirm {
            let i = *i;
            if matches!(code, KeyCode::Char('y' | 'Y' | 'n' | 'N'))
                && let Some(why) = self.confirm_review.too_soon()
            {
                self.confirm_hint = Some(why);
                return None;
            }
            match code {
                KeyCode::Char('y' | 'Y') if self.confirm_fits.get() => {
                    self.confirm = None;
                    self.confirm_hint = None;
                    return Some(Action::Confirmed(i));
                }
                KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => {
                    self.confirm = None;
                    self.confirm_hint = None;
                    self.status = Status::idle("cancelled");
                }
                _ => {}
            }
            return None;
        }
        match code {
            // Esc never quits; q and Ctrl-C do.
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Up | KeyCode::Char('k') => return self.step(false),
            KeyCode::Down | KeyCode::Char('j') => return self.step(true),
            KeyCode::PageDown | KeyCode::Char(' ') => {
                self.scroll_by(i64::from(self.view_h.get().max(2) - 1))
            }
            KeyCode::PageUp => self.scroll_by(-i64::from(self.view_h.get().max(2) - 1)),
            KeyCode::Char('J') => self.scroll_by(1),
            KeyCode::Char('K') => self.scroll_by(-1),
            KeyCode::Char('g') | KeyCode::Home => self.scroll = 0,
            KeyCode::Char('G') | KeyCode::End => self.scroll_by(i64::MAX / 2),
            KeyCode::Enter if !self.items.is_empty() => return Some(Action::Call(self.selected)),
            KeyCode::Char('r') => return Some(Action::Refresh),
            _ => {}
        }
        None
    }
}

fn status_glyph(app: &App) -> (String, ratatui::style::Color) {
    let p = &app.palette;
    match &app.status {
        Status::Idle(_) => ("○".into(), p.idle),
        Status::Working { .. } => {
            let frames = crate::theme::needle_frames();
            let i = (app.started.elapsed().as_millis() / 100) as usize % frames.len().max(1);
            (
                frames.get(i).cloned().unwrap_or_else(|| "…".into()),
                p.accent,
            )
        }
        Status::Error(_) => ("✕".into(), p.bad),
    }
}

pub fn draw(frame: &mut Frame, app: &App) {
    let p = app.palette;
    let area = frame.area();
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(area);

    let (glyph, glyph_color) = status_glyph(app);
    let left = Line::from(vec![
        Span::styled(format!(" {glyph} "), Style::default().fg(glyph_color)),
        Span::styled("faceplate", Style::default().fg(p.muted)),
        Span::styled(" · ", Style::default().fg(p.line)),
        Span::styled(
            app.title.clone(),
            Style::default().fg(p.text).add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(Paragraph::new(left), head);
    let fresh = app
        .fetched_at
        .map(|t| format!("updated {}", crate::views::ago(crate::views::now() - t)));
    let info = [fresh.unwrap_or_default(), app.info.clone()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let right = Line::from(Span::styled(
        format!("{info} "),
        Style::default().fg(p.muted),
    ))
    .right_aligned();
    frame.render_widget(Paragraph::new(right), head);

    let content = if app.items.is_empty() {
        body
    } else {
        let [list, rest] =
            Layout::horizontal([Constraint::Length(34), Constraint::Min(10)]).areas(body);
        draw_items(frame, app, list);
        rest
    };
    let width = content.width;
    app.view_h.set(content.height);
    app.content_h
        .set(app.surface.height(width).unwrap_or(content.height));
    let scroll = app
        .scroll
        .min(app.content_h.get().saturating_sub(content.height) as usize);
    app.surface.render(frame, content, scroll);

    let (msg, color) = match &app.status {
        Status::Idle(m) => (m.clone(), p.muted),
        Status::Working { msg, progress } => (
            progress.map_or_else(|| msg.clone(), |n| format!("{msg} {n}%")),
            p.accent,
        ),
        Status::Error(m) => (m.clone(), p.bad),
    };
    let (msg, color) = app.confirm_hint.map_or((msg.as_str(), color), |hint| (hint, p.warn));
    let footer = Line::from(vec![
        Span::styled(format!(" {msg}"), Style::default().fg(color)),
        Span::styled("  ", Style::default()),
        Span::styled(app.keys, Style::default().fg(p.line)),
    ]);
    frame.render_widget(Paragraph::new(footer), foot);

    if let Some((_, question)) = &app.confirm {
        let w = 60.min(area.width.saturating_sub(4));
        let inner_w = w.saturating_sub(2) as usize;
        let text_style = Style::default().fg(p.text);
        let mut text: Vec<_> = question
            .lines()
            .flat_map(|line| hard_wrap(Line::styled(line, text_style), inner_w))
            .collect();
        let answer = "y run it · n cancel";
        let fits = inner_w >= Span::raw(answer).width() && text.len() + 4 <= area.height as usize;
        app.confirm_fits.set(fits);
        if fits {
            text.push(Line::default());
            text.push(Line::styled(answer, Style::default().fg(p.muted)));
        } else {
            text = hard_wrap(
                Line::styled("Make the pane bigger · n or Esc cancels", Style::default().fg(p.warn)),
                inner_w,
            );
        }
        let h = (text.len() + 2).min(area.height as usize) as u16;
        let r = Rect::new(
            area.x + (area.width - w) / 2,
            area.y + (area.height.saturating_sub(h)) / 2,
            w,
            h,
        );
        frame.render_widget(Clear, r);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(p.warn))
            .title(Span::styled(" confirm ", Style::default().fg(p.warn)));
        frame.render_widget(Paragraph::new(text).block(block), r);
    }
    p.apply(frame.buffer_mut());
}

fn draw_items(frame: &mut Frame, app: &App, area: Rect) {
    let p = app.palette;
    let items: Vec<ListItem> = app
        .items
        .iter()
        .map(|it| match &it.kind {
            ItemKind::Heading => ListItem::new(Line::from(Span::styled(
                it.label.clone(),
                Style::default().fg(p.muted).add_modifier(Modifier::BOLD),
            ))),
            ItemKind::Tool { read_only, app } => {
                let mut spans = vec![Span::styled(
                    format!("  {}", it.label),
                    Style::default().fg(p.text),
                )];
                if *app {
                    spans.push(Span::styled(" ◆app", Style::default().fg(p.warn)));
                }
                if *read_only {
                    spans.push(Span::styled(" ro", Style::default().fg(p.good)));
                }
                ListItem::new(Line::from(spans))
            }
            ItemKind::Resource | ItemKind::Prompt => ListItem::new(Line::from(Span::styled(
                format!("  {}", it.label),
                Style::default().fg(p.text),
            ))),
        })
        .collect();
    let mut state = ListState::default().with_selected(Some(app.selected));
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::RIGHT)
                .border_style(Style::default().fg(p.line)),
        )
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    frame.render_stateful_widget(list, area, &mut state);
}

/// Draw once at full height and return the screen as plain text (non-interactive mode).
pub fn print(app: &App, width: u16) -> String {
    a2ui_tui::components::image::set_image_protocol(
        a2ui_tui::components::image::ImageProtocol::None,
    );
    let h = app.surface.height(width).unwrap_or(40).saturating_add(2).clamp(3, 2000);
    let mut term = Terminal::new(TestBackend::new(width, h)).expect("test backend");
    term.draw(|f| draw(f, app)).expect("draw");
    let buf = term.backend().buffer();
    (0..buf.area.height)
        .map(|y| {
            let line: String = (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect();
            line.trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The alternate screen with mouse capture (clicks, wheel and motion) and
/// focus reports. Mouse capture is released on exit (`restore_terminal`) and
/// on a panic, so the pane is never left in mouse mode.
pub fn init_terminal() -> ratatui::DefaultTerminal {
    use crossterm::event::{EnableFocusChange, EnableMouseCapture};
    let term = ratatui::init();
    let _ = crossterm::execute!(std::io::stdout(), EnableMouseCapture, EnableFocusChange);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        release_mouse();
        previous(info);
    }));
    term
}

fn release_mouse() {
    use crossterm::event::{DisableFocusChange, DisableMouseCapture};
    let _ = crossterm::execute!(std::io::stdout(), DisableMouseCapture, DisableFocusChange);
}

pub fn restore_terminal() {
    release_mouse();
    ratatui::restore();
}

/// Run the interactive loop until the owner quits.
pub fn run(
    mut app: App,
    rx: Receiver<Update>,
    mut on_action: impl FnMut(Action, &mut App),
) -> Result<()> {
    let mut term = init_terminal();
    let mut last = None;
    let result = (|| -> Result<()> {
        while !app.quit {
            while let Ok(u) = rx.try_recv() {
                app.apply(u);
            }
            if last.as_ref() != Some(&app.status) {
                app.status.report();
                last = Some(app.status.clone());
            }
            term.draw(|f| draw(f, &app))?;
            app.confirm_written();
            if !event::poll(Duration::from_millis(100))? {
                continue;
            }
            for input in scroll::drain(event::read()?)? {
                match input {
                    Event::Key(k) if k.kind == KeyEventKind::Press => {
                        if let Some(a) = app.key(k.code) {
                            on_action(a, &mut app);
                        }
                    }
                    // The wheel scrolls the result; it never moves the selection.
                    Event::Mouse(m) => match m.kind {
                        MouseEventKind::ScrollDown => app.scroll_by(3),
                        MouseEventKind::ScrollUp => app.scroll_by(-3),
                        _ => {}
                    },
                    Event::Resize(..) => {
                        app.confirm_fits.set(false);
                        app.confirm_review = Review::default();
                    }
                    _ => {}
                }
                if app.quit {
                    break;
                }
            }
        }
        Ok(())
    })();
    restore_terminal();
    rex::report("idle", None, None);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Preset;
    use crate::translate::translate;
    use serde_json::json;

    fn snapshot(name: &str, text: &str) {
        let path = format!("{}/tests/snapshots/{name}.txt", env!("CARGO_MANIFEST_DIR"));
        if std::env::var_os("UPDATE_SNAPSHOTS").is_some() || !std::path::Path::new(&path).exists() {
            std::fs::create_dir_all(std::path::Path::new(&path).parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        }
        assert_eq!(
            text,
            std::fs::read_to_string(&path).unwrap(),
            "snapshot {name} changed (UPDATE_SNAPSHOTS=1 to accept)"
        );
    }

    fn fixture(name: &str) -> Value {
        serde_json::from_str(
            &std::fs::read_to_string(format!(
                "{}/tests/fixtures/{name}",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn format_budget_keeps_only_complete_characters() {
        let text = "aé界🐘";
        for (limit, end) in [0, 1, 1, 3, 3, 3, 6, 6, 6, 6, 10, 10].into_iter().enumerate() {
            assert_eq!(format_boundary(text, limit), end);
        }
        assert_eq!(format_boundary("", 16_000), 0);
    }

    #[test]
    fn renders_calendar_fixture() {
        let msgs = translate(&fixture("calendar_events.json"), "list_events", None);
        let app = App::new(Palette::preset(Preset::Terminal), "list_events", &msgs).unwrap();
        let text = print(&app, 72);
        assert!(text.contains("Team standup"));
        assert!(text.contains("location: Room 4"));
        snapshot("calendar_events", &text);
    }

    #[test]
    fn renders_app_card_and_passthrough() {
        let tool = json!({"_meta": {"ui": {"resourceUri": "ui://weather/app.html"}}});
        let app_link = crate::translate::AppLink::from_tool(&tool);
        let msgs = translate(
            &json!({"content": [{"type": "text", "text": "Sunny, 21°C"}]}),
            "weather",
            app_link.as_ref(),
        );
        let app = App::new(Palette::preset(Preset::Terminal), "weather", &msgs).unwrap();
        let text = print(&app, 72);
        assert!(text.contains("ui://weather/app.html"));
        assert!(text.contains("Open App (not in v1)"));
        snapshot("app_card", &text);

        let msgs = translate(&fixture("a2ui_passthrough.json"), "x", None);
        let text = print(
            &App::new(Palette::preset(Preset::Terminal), "a2ui", &msgs).unwrap(),
            72,
        );
        assert!(text.contains("Hello from A2UI"));
        assert!(!text.contains("alert(1)"));
    }

    #[test]
    fn whole_screen_is_in_the_palette() {
        let p = Palette::preset(Preset::TokensLight);
        let msgs = translate(&fixture("calendar_events.json"), "t", None);
        let app = App::new(p, "t", &msgs).unwrap();
        let mut term = Terminal::new(TestBackend::new(60, 30)).unwrap();
        term.draw(|f| draw(f, &app)).unwrap();
        let buf = term.backend().buffer();
        let allowed = [
            p.text,
            p.muted,
            p.line,
            p.background,
            p.idle,
            p.accent,
            p.good,
            p.warn,
            p.bad,
        ];
        for cell in buf.content.iter() {
            assert!(
                allowed.contains(&cell.fg),
                "fg {:?} not in palette",
                cell.fg
            );
            assert!(
                allowed.contains(&cell.bg),
                "bg {:?} not in palette",
                cell.bg
            );
        }
    }

    #[test]
    fn terminal_theme_leaves_every_background_at_reset() {
        let p = Palette::preset(Preset::Terminal);
        let msgs = translate(&fixture("calendar_events.json"), "t", None);
        let app = App::new(p, "t", &msgs).unwrap();
        let mut term = Terminal::new(TestBackend::new(60, 30)).unwrap();
        term.draw(|f| draw(f, &app)).unwrap();
        for cell in term.backend().buffer().content.iter() {
            assert_eq!(cell.bg, ratatui::style::Color::Reset, "{:?}", cell.symbol());
            assert!(!matches!(cell.fg, ratatui::style::Color::Rgb(..)));
        }
    }

    #[test]
    fn a_column_that_sums_to_the_u16_limit_prints_bounded() {
        let raw = json!([
            {"version": "v1.0", "createSurface": {"surfaceId": "main", "catalogId": crate::translate::BASIC_CATALOG}},
            {"version": "v1.0", "updateComponents": {"surfaceId": "main", "components": [
                {"id": "root", "component": "Column", "children": ["a", "b"]},
                {"id": "a", "component": "Text", "text": "top", "minHeight": 40000},
                {"id": "b", "component": "Text", "text": "end", "minHeight": 40000}]}},
        ]);
        let app = App::new(Palette::preset(Preset::Terminal), "t", raw.as_array().unwrap()).unwrap();
        let cap = a2ui_tui::surface::MAX_SCRATCH_ROWS;
        assert_eq!(app.surface.height(80), Some(cap));
        let text = print(&app, 80);
        assert_eq!(text.lines().count(), usize::from(cap) + 2);
        assert!(text.contains("top"));
        // The scroll range is the drawn height, never past it.
        let mut app = app;
        let mut term = Terminal::new(TestBackend::new(80, 20)).unwrap();
        term.draw(|f| draw(f, &app)).unwrap();
        assert_eq!(app.content_h.get(), cap);
        app.key(KeyCode::Char('G'));
        assert_eq!(app.scroll, usize::from(cap - app.view_h.get()));
    }

    #[test]
    fn connect_confirmation_draws_the_exact_quoted_names() {
        let server = "Team \u{200b}界";
        let tool = "write  \u{200b}界";
        let msgs = translate(&json!("x"), "t", None);
        let mut app = App::new(Palette::preset(Preset::Terminal), server, &msgs).unwrap();
        app.items.push(Item {
            label: tool.into(),
            kind: ItemKind::Tool { read_only: false, app: false },
        });
        app.confirm_call(0);
        let expected = r#"Run "Team \u{200b}\u{754c}" "write  \u{200b}\u{754c}"?"#;
        let mut term = Terminal::new(TestBackend::new(40, 20)).unwrap();
        term.draw(|f| draw(f, &app)).unwrap();
        let buffer = term.backend().buffer();
        // This popup wraps the first line at 34 cells. Read both rows back
        // with their spaces intact.
        let first = buffer.content.iter().position(|cell| cell.symbol() == "R").unwrap();
        let actual: String = buffer.content[first..first + 34]
            .iter()
            .chain(&buffer.content[first + 40..first + 40 + expected.len() - 34])
            .map(|cell| cell.symbol())
            .collect();
        assert_eq!(actual, expected);

        let mut short = Terminal::new(TestBackend::new(40, 5)).unwrap();
        short.draw(|f| draw(f, &app)).unwrap();
        assert!(app.key(KeyCode::Char('y')).is_none());
        assert!(app.confirm.is_some());
    }

    #[test]
    fn connect_confirmation_ignores_typeahead_until_the_question_has_been_shown() {
        let msgs = translate(&json!("x"), "t", None);
        let mut app = App::new(Palette::preset(Preset::Terminal), "server", &msgs).unwrap();
        app.items.push(Item {
            label: "write".into(),
            kind: ItemKind::Tool { read_only: false, app: false },
        });
        assert!(matches!(app.key(KeyCode::Enter), Some(Action::Call(0))));
        app.confirm_call(0);
        assert!(app.key(KeyCode::Char('y')).is_none());
        let mut term = Terminal::new(TestBackend::new(64, 12)).unwrap();
        term.draw(|f| draw(f, &app)).unwrap();
        app.confirm_written();
        assert!(app.key(KeyCode::Char('y')).is_none(), "a queued y approved the call");
        app.key(KeyCode::Char('n'));
        assert!(app.confirm.is_some(), "a queued n cancelled the call");
        app.confirm_review.shown = Some(Instant::now() - crate::dash::command::GUARD);
        assert!(matches!(app.key(KeyCode::Char('Y')), Some(Action::Confirmed(0))));
    }

    #[test]
    fn connect_confirmation_can_be_declined_when_it_does_not_fit() {
        let mut app = App::new(Palette::preset(Preset::Terminal), "server", &[]).unwrap();
        app.items.push(Item {
            label: "write".into(),
            kind: ItemKind::Tool { read_only: false, app: false },
        });
        app.confirm_call(0);
        let mut term = Terminal::new(TestBackend::new(40, 5)).unwrap();
        term.draw(|f| draw(f, &app)).unwrap();
        app.confirm_written();
        assert!(!app.confirm_fits.get());
        assert!(app.key(KeyCode::Char('n')).is_none());
        assert!(app.confirm.is_some(), "a queued n cancelled the question");
        if let Some(shown) = &mut app.confirm_review.shown {
            *shown -= crate::dash::command::GUARD;
        }
        assert!(app.key(KeyCode::Char('y')).is_none(), "the question did not fit");
        assert!(app.key(KeyCode::Char('n')).is_none());
        assert!(app.confirm.is_none(), "n did not cancel the question after the wait");
    }

    #[test]
    fn connect_confirmation_shows_the_shared_wait_hint_for_early_answers() {
        let mut app = App::new(Palette::preset(Preset::Terminal), "server", &[]).unwrap();
        app.items.push(Item {
            label: "write".into(),
            kind: ItemKind::Tool { read_only: false, app: false },
        });
        let mut term = Terminal::new(TestBackend::new(64, 12)).unwrap();
        for answer in ['y', 'n'] {
            app.confirm_call(0);
            term.draw(|f| draw(f, &app)).unwrap();
            app.confirm_written();
            let hint = app.confirm_review.too_soon().unwrap();
            assert!(app.key(KeyCode::Char(answer)).is_none());
            assert!(app.confirm.is_some());
            term.draw(|f| draw(f, &app)).unwrap();
            let screen: String = term.backend().buffer().content.iter().map(|cell| cell.symbol()).collect();
            assert!(screen.contains(hint), "early {answer} did not show the shared wait hint: {screen}");
        }
    }

    #[test]
    fn confirm_keys() {
        let msgs = translate(&json!("x"), "t", None);
        let mut app = App::new(Palette::preset(Preset::Terminal), "t", &msgs).unwrap();
        app.items = vec![Item {
            label: "delete_note".into(),
            kind: ItemKind::Tool {
                read_only: false,
                app: false,
            },
        }];
        assert!(matches!(app.key(KeyCode::Enter), Some(Action::Call(0))));
        app.confirm_call(0);
        assert!(app.key(KeyCode::Char('q')).is_none());
        assert!(!app.quit, "q in the confirm box cancels, it does not quit");
        app.confirm_call(0);
        let mut term = Terminal::new(TestBackend::new(64, 12)).unwrap();
        term.draw(|f| draw(f, &app)).unwrap();
        app.confirm_written();
        app.confirm_review.shown = Some(Instant::now() - crate::dash::command::GUARD);
        assert!(matches!(
            app.key(KeyCode::Char('y')),
            Some(Action::Confirmed(0))
        ));
    }
}
