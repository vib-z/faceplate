//! Drawing timeline, uptime, map and flow (their data is in dash/plots.rs).

mod flow;
mod geo;
mod timeline;
mod uptime;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::Dash;
use crate::dash::collab::State;
use crate::dash::model::PanelData;
use crate::dash::plots::{Plot, state_counts};

/// The first form that fits `w`, longest first, so words drop whole.
fn ladder(forms: Vec<Vec<Span<'static>>>, w: usize) -> Vec<Span<'static>> {
    let last = forms.len().saturating_sub(1);
    forms
        .into_iter()
        .enumerate()
        .find(|(k, f)| *k == last || f.iter().map(Span::width).sum::<usize>() <= w)
        .map(|(_, f)| f)
        .unwrap_or_default()
}

impl Dash {
    pub(super) fn draw_plot(&self, f: &mut Frame, i: usize, r: Rect, p: &Plot, color: Color, hovered: Option<usize>) {
        if r.width < 4 || r.height == 0 {
            return;
        }
        if r.height == 1 {
            let line = Line::from(self.plot_line(i, p, r.width as usize));
            return f.render_widget(Paragraph::new(line), r);
        }
        match p {
            Plot::Spans(s) => self.draw_spans(f, i, r, s, color, hovered),
            Plot::Uptime(u) => self.draw_uptime(f, i, r, u, hovered),
            Plot::Map(ps) => self.draw_map(f, i, r, ps, color, hovered),
            Plot::Flow(fl) => self.draw_flow(f, i, r, fl, hovered),
        }
    }

    /// The panel as one line of text: the compact-form hook's answer.
    pub(super) fn plot_line(&self, i: usize, p: &Plot, w: usize) -> Vec<Span<'static>> {
        match p {
            Plot::Spans(s) => self.spans_line(i, s, w),
            Plot::Uptime(u) => self.uptime_line(i, u, w),
            Plot::Map(ps) => self.map_line(i, ps, w),
            Plot::Flow(fl) => self.flow_line(i, fl, w),
        }
    }

    /// Rows the full form likes, border included.
    pub(super) fn plot_height(&self, i: usize) -> u16 {
        match self.panels[i].data.as_ref().ok() {
            Some(PanelData::Plot(Plot::Spans(s))) => {
                let rows = if s.lanes.is_empty() { s.spans.len() } else { s.lanes.len() };
                rows.saturating_add(4).clamp(5, 30) as u16
            }
            Some(PanelData::Plot(Plot::Uptime(u))) => u.services.len().saturating_add(3).clamp(4, 24) as u16,
            Some(PanelData::Plot(Plot::Map(_))) => 20,
            Some(PanelData::Plot(Plot::Flow(fl))) => {
                let most = fl.layers.iter().map(Vec::len).max().unwrap_or(1);
                most.saturating_mul(4).saturating_add(2).clamp(6, 30) as u16
            }
            _ => 8,
        }
    }

    /// States as glyph, count and word, worst first: "✕ 1 error · ◐ 1 working".
    fn state_spans(&self, states: impl Iterator<Item = Option<State>>) -> Vec<Span<'static>> {
        let mut out = vec![];
        for (k, (s, n)) in state_counts(states).into_iter().enumerate() {
            if k > 0 {
                out.push(Span::styled(" · ", self.st(self.palette.line)));
            }
            let (g, c) = self.collab_glyph(s);
            out.push(Span::styled(format!("{g} "), self.st(c)));
            out.push(Span::styled(format!("{n} {}", s.word()), self.st(self.palette.text)));
        }
        out
    }

    /// "a 1 · b 2 · +3": names and values while they fit `w`, then the rest counted.
    fn named_values(&self, list: Vec<(String, String, Style)>, w: usize) -> Vec<Span<'static>> {
        let mut out = vec![];
        let mut used = 0;
        for (k, (name, v, vs)) in list.iter().enumerate() {
            let item = super::charts::cells(name) + 1 + super::charts::cells(v);
            let rest = list.len() - k;
            let more = if rest > 1 { format!(" · +{}", rest - 1).len() } else { 0 };
            let sep = if k > 0 { 3 } else { 0 };
            if k > 0 && used + sep + item + more > w {
                out.push(Span::styled(format!(" · +{rest}"), self.st(self.palette.muted)));
                break;
            }
            if k > 0 {
                out.push(Span::styled(" · ", self.st(self.palette.line)));
            }
            used += sep + item;
            out.push(Span::styled(format!("{name} "), self.st(self.palette.text)));
            out.push(Span::styled(v.clone(), *vs));
        }
        out
    }

    fn strong(&self, i: usize) -> Style {
        Style::default().fg(self.panel_color(i)).add_modifier(Modifier::BOLD)
    }
}
