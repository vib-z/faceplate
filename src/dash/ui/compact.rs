//! Sizes and compact forms: how tall each kind likes to be, and what it draws
//! when it gets less room than its full form needs. A new kind gets sensible
//! defaults from the `_` arms; give it its own arms to do better.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use serde_json::Value;

use super::{Dash, Hit};
use crate::dash::mapping::{Format, NumFmt, display, fmt_num, to_number};
use crate::dash::model::PanelData;
use crate::dash::spec::Kind;

/// How wide a panel's summary is: the line a 160-column pane draws.
pub const SUMMARY_WIDTH: u16 = 160;

/// Eighth blocks from low to high.
const SPARKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// The last `width` values as one row of eighth blocks.
pub fn spark(values: &[f64], width: usize) -> String {
    let shown = &values[values.len().saturating_sub(width)..];
    let (lo, hi) = shown
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    shown
        .iter()
        .map(|v| {
            let t = if hi > lo { (v - lo) / (hi - lo) } else { 0.5 };
            SPARKS[((t * 7.0).round() as usize).min(7)]
        })
        .collect()
}

/// As `spark`, with a gap drawn blank where a sample is missing, so each
/// sample keeps its place.
pub fn spark_gaps(values: &[Option<f64>], width: usize) -> String {
    let shown = &values[values.len().saturating_sub(width)..];
    let (lo, hi) = shown.iter().flatten().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    shown
        .iter()
        .map(|v| match v {
            Some(v) => {
                let t = if hi > lo { (v - lo) / (hi - lo) } else { 0.5 };
                SPARKS[((t * 7.0).round() as usize).min(7)]
            }
            None => ' ',
        })
        .collect()
}

/// Spans cut to `width` characters, the last one ending in `…` when cut.
fn fit(spans: Vec<Span<'static>>, width: usize) -> Line<'static> {
    let mut out = vec![];
    let mut used = 0;
    for s in spans {
        let n = s.content.chars().count();
        if used + n <= width {
            used += n;
            out.push(s);
            continue;
        }
        let room = width.saturating_sub(used);
        if room > 0 {
            let mut t: String = s.content.chars().take(room.saturating_sub(1)).collect();
            t.push('…');
            out.push(Span::styled(t, s.style));
        }
        break;
    }
    Line::from(out)
}

impl Dash {
    /// A number panel: in a tight pane it moves into the one-line strip.
    pub(super) fn is_number(&self, i: usize) -> bool {
        matches!(self.dash.panels[i].kind, Kind::Kpi | Kind::Odometer | Kind::Gauge | Kind::StatCard)
    }

    /// The fewest rows the panel's full form is comfortable in (the layout
    /// shrinks panels to this before it collapses or folds any).
    pub(super) fn min_height(&self, i: usize) -> u16 {
        let p = &self.dash.panels[i];
        let min = match p.kind {
            Kind::Kpi | Kind::Odometer | Kind::Gauge => 3,
            Kind::Sparkline => 4,
            Kind::Line => 8,
            Kind::Pie => 7,
            Kind::Table => 6,
            k if k.is_card() => self.card_min(i),
            _ => 5,
        };
        // A spec's height is where the box starts, not a floor: it shrinks
        // like any other box before it folds to a line.
        p.height.map_or(min, |h| min.min(h.max(1)))
    }

    /// The most rows the panel can use when the screen has room to spare.
    pub(super) fn max_height(&self, i: usize) -> u16 {
        let p = &self.dash.panels[i];
        if let Some(h) = p.height {
            return h.max(1);
        }
        let n = self.len(i) as u16;
        match p.kind {
            Kind::Sparkline => 8,
            Kind::Line => 30,
            // A box that scrolls grows while it has more lines to show.
            Kind::Log | Kind::Diff => (n + 2).clamp(6, 60).max(self.natural_height(i)),
            Kind::Feed => (n + 4).clamp(6, 60).max(self.natural_height(i)),
            Kind::Calls => (n * 3 + 2).clamp(6, 60).max(self.natural_height(i)),
            Kind::Bar => (n + 2).clamp(5, 40),
            Kind::Pie => (n + 2).clamp(9, 18),
            Kind::Table => (n + 3).clamp(6, 60),
            Kind::List => (n + 2).clamp(5, 60),
            // Text grows like a log: a line a row, while it has more to show.
            Kind::Text | Kind::Typewriter => match &self.panels[i].data {
                Ok(PanelData::Text(t)) => (super::markdown::height(t).min(u16::MAX as usize - 2) as u16 + 2)
                    .clamp(5, 60)
                    .max(self.natural_height(i)),
                _ => self.natural_height(i),
            },
            k if k.is_card() => self.card_max(i),
            _ => self.natural_height(i),
        }
    }

    /// Rows that show every item (border included); fewer cut some, so
    /// these boxes get spare rows first. 0 for a kind that does not cut.
    pub(super) fn whole_height(&self, i: usize) -> u16 {
        let p = &self.dash.panels[i];
        let n = self.len(i).min(u16::MAX as usize - 3) as u16;
        match p.kind {
            Kind::Bar if crate::dash::charts_model::is_multi(p) => 0,
            Kind::List | Kind::Bar | Kind::Log | Kind::Diff => n + 2,
            Kind::Table => n + 3,
            // Every level, the header, the spread and the border.
            Kind::Orderbook => n + 4,
            Kind::Notifications => 2 * n + 2,
            Kind::Text | Kind::Typewriter => match &self.panels[i].data {
                Ok(PanelData::Text(t)) => super::markdown::height(t).min(u16::MAX as usize - 2) as u16 + 2,
                _ => 0,
            },
            _ => 0,
        }
    }

    /// Whether `h` rows (border included) still draw the full form readably;
    /// below this the panel draws its compact form.
    pub(super) fn full_form_fits(&self, i: usize, h: u16) -> bool {
        h >= match self.dash.panels[i].kind {
            Kind::Line => 6,
            // An ask, the spread and a bid.
            Kind::Orderbook => 5,
            Kind::Notifications => 4,
            Kind::Pie | Kind::Table | Kind::Bar | Kind::List => 4,
            k if k.is_card() => self.card_fits(i),
            _ => 3,
        }
    }

    /// The panel in one line: its key number, top items or trend, as text an
    /// agent can read in a capture. This is the compact-form hook: a new kind
    /// adds an arm (the `_` arm prints the first item's caption).
    pub fn compact_line(&self, i: usize, width: u16) -> Line<'static> {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let ps = &self.panels[i];
        let w = width as usize;
        let color = self.panel_color(i);
        let strong = Style::default().fg(color).add_modifier(Modifier::BOLD);
        let data = match &ps.data {
            Ok(d) => d,
            Err(e) => {
                let refreshing = p.source.is_some_and(|s| self.sources[s].refreshing);
                let (t, c) = match p.source.and_then(|s| self.sources[s].error.as_ref()) {
                    Some(err) => (format!("✕ {err}"), pal.bad),
                    None if refreshing => ("loading…".into(), pal.muted),
                    None if e == "no data yet" => ("no data yet: press r".into(), pal.muted),
                    None => (format!("✕ {e}"), pal.bad),
                };
                return fit(vec![Span::styled(t, self.st(c))], w);
            }
        };
        if let Some(spans) = self.block_line(i, data, w) {
            return fit(spans, w);
        }
        if let Some(spans) = self.chart_line(i, data, w) {
            return fit(spans, w);
        }
        if let PanelData::Card(c) = data {
            return fit(self.card_line(i, c, w), w);
        }
        #[allow(unreachable_patterns)] // new kinds land in the last arm
        let spans: Vec<Span<'static>> = match data {
            PanelData::Kpi(v) => {
                let exact = match to_number(v) {
                    Some(n) => fmt_num(n, &p.fmt),
                    None => display(v, &p.fmt),
                };
                let n = exact.chars().count();
                let mut s = vec![Span::styled(exact, strong)];
                let change = self.change_line(i, to_number(v), width.saturating_sub(n as u16 + 1));
                if change.width() > 0 {
                    s.push(Span::raw(" "));
                    s.extend(change.spans);
                }
                s
            }
            PanelData::Gauge { value, max } => {
                let ratio = if *max > 0.0 {
                    (value / max).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let text = format!("{} of {}", fmt_num(*value, &p.fmt), fmt_num(*max, &p.fmt));
                let pct = format!(" {:.0}%", ratio * 100.0);
                let bar = w
                    .saturating_sub(text.chars().count() + pct.len() + 1)
                    .min(20);
                let filled = (ratio * bar as f64).round() as usize;
                vec![
                    Span::styled(text, strong),
                    Span::raw(" "),
                    Span::styled("━".repeat(filled), self.st(color)),
                    Span::styled("─".repeat(bar - filled), self.st(pal.line)),
                    Span::styled(pct, self.st(pal.muted)),
                ]
            }
            PanelData::Series(pts) if pts.is_empty() => {
                vec![Span::styled("nothing to show", self.st(pal.muted))]
            }
            PanelData::Series(pts) if matches!(p.kind, Kind::Line | Kind::Sparkline) => {
                let last = fmt_num(pts[pts.len() - 1].value, &p.fmt);
                let room = w.saturating_sub(last.chars().count() + 1).min(40);
                let values: Vec<f64> = pts.iter().map(|x| x.value).collect();
                vec![
                    Span::styled(spark(&values, room), self.st(color)),
                    Span::raw(" "),
                    Span::styled(last, strong),
                ]
            }
            PanelData::Series(pts) => {
                let total: f64 = pts.iter().map(|x| x.value.max(0.0)).sum();
                let mut s = vec![];
                let mut used = 0;
                for (k, x) in pts.iter().enumerate() {
                    let v = if p.kind == Kind::Pie && total > 0.0 {
                        crate::dash::charts_model::share_text(x.value, total)
                    } else {
                        fmt_num(x.value, &p.fmt)
                    };
                    let item = format!("{} {v}", x.label);
                    let rest = pts.len() - k;
                    let more = if rest > 1 {
                        format!(" · +{}", rest - 1).len()
                    } else {
                        0
                    };
                    let sep = if k > 0 { 3 } else { 0 };
                    if k > 0 && used + sep + item.chars().count() + more > w {
                        s.push(Span::styled(format!(" · +{rest}"), self.st(pal.muted)));
                        break;
                    }
                    if k > 0 {
                        s.push(Span::styled(" · ", self.st(pal.line)));
                    }
                    used += sep + item.chars().count();
                    s.push(Span::styled(format!("{} ", x.label), self.st(pal.text)));
                    s.push(Span::styled(v, strong));
                }
                s
            }
            PanelData::Table { .. } if self.is_grouped(i) => self.group_line(i, w).unwrap_or_default(),
            PanelData::Table { cells, rows, .. } => {
                let row = if self.picked(i) { ps.selected } else { 0 };
                let mut s = vec![Span::styled(
                    format!("{} rows", cells.len()),
                    self.st(pal.muted),
                )];
                if let Some(c) = cells.get(row) {
                    s.push(Span::styled(" · ", self.st(pal.line)));
                    s.push(Span::styled(c.join(" · "), self.st(pal.text)));
                }
                s.extend(self.row_sparks(i, rows.get(row)));
                s.extend(self.data_line(i));
                s
            }
            PanelData::List(items) => {
                let row = if self.picked(i) { ps.selected } else { 0 };
                let mut s = vec![Span::styled(
                    format!("{} items", items.len()),
                    self.st(pal.muted),
                )];
                if let Some((label, detail, _)) = items.get(row) {
                    s.push(Span::styled(" · ", self.st(pal.line)));
                    s.push(Span::styled(label.clone(), self.st(pal.text)));
                    if !detail.is_empty() {
                        s.push(Span::styled(format!(" {detail}"), self.st(pal.muted)));
                    }
                }
                s
            }
            PanelData::Text(t) => {
                let first = crate::translate::clean(t)
                    .lines()
                    .filter(|l| !l.trim_start().starts_with("```"))
                    .map(super::markdown::plain)
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or_default();
                vec![Span::styled(first, self.st(pal.text))]
            }
            PanelData::Collab(c) => self.collab_line(c, w, crate::views::now()),
            PanelData::Motion(items) if p.kind == Kind::Stepper => self.stepper_line(i, items, w),
            PanelData::Motion(items) if p.kind == Kind::Marquee => self.marquee_line(i, items, w),
            PanelData::Motion(items) => self.motion_line(i, items, w),
            PanelData::Motion2(d) => self.motion2_line(i, d, w),
            other => vec![Span::styled(
                other
                    .caption(0, &p.fmt)
                    .unwrap_or_else(|| format!("{} items", other.len())),
                self.st(pal.text),
            )],
        };
        fit(spans, w)
    }

    /// What the panel says in one line, for `--json`: its compact line at
    /// rest and `SUMMARY_WIDTH` wide, as text. A line prints its numbers and
    /// its states as glyph plus word, so the text carries what colour shows.
    pub fn panel_summary(&self, i: usize) -> String {
        let clock = self.clock.get();
        self.clock.set(super::motion::Clock { still: true, ..clock });
        let line = self.compact_line(i, SUMMARY_WIDTH);
        self.clock.set(clock);
        line.spans.iter().map(|s| s.content.as_ref()).collect::<String>().trim().to_string()
    }

    /// A number panel as a strip pair: its label, value and change mark.
    pub(super) fn strip_pair(&self, i: usize) -> (String, Vec<Span<'static>>) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let label: String = {
            let t = display(&Value::String(p.title.clone()), &NumFmt::default());
            if t.chars().count() > 16 {
                t.chars().take(15).chain(['…']).collect()
            } else {
                t
            }
        };
        let strong = Style::default()
            .fg(self.panel_color(i))
            .add_modifier(Modifier::BOLD);
        let value = match &self.panels[i].data {
            Ok(PanelData::Kpi(v)) => match to_number(v) {
                Some(n) => {
                    let exact = fmt_num(n, &p.fmt);
                    let short = if exact.chars().count() > 9 {
                        let money = p.fmt.format == Format::Money;
                        fmt_num(
                            n,
                            &NumFmt {
                                format: Format::Compact,
                                prefix: p.fmt.prefix.clone().or(money.then(|| "$".into())),
                                suffix: p.fmt.suffix.clone(),
                            },
                        )
                    } else {
                        exact
                    };
                    let mut s = vec![Span::styled(short, strong)];
                    if let Some(prev) = self.panels[i]
                        .prev_number
                        .filter(|x| x.abs() > f64::EPSILON)
                        && (n - prev).abs() > f64::EPSILON
                    {
                        let up = n > prev;
                        s.push(Span::styled(
                            format!(
                                " {}{:.0}%",
                                if up { "▲" } else { "▼" },
                                ((n - prev) / prev.abs() * 100.0).abs()
                            ),
                            self.st(if up { pal.good } else { pal.bad }),
                        ));
                    }
                    s
                }
                None => vec![Span::styled(display(v, &p.fmt), strong)],
            },
            Ok(PanelData::Gauge { value, max }) => vec![Span::styled(
                format!("{}/{}", fmt_num(*value, &p.fmt), fmt_num(*max, &p.fmt)),
                strong,
            )],
            Ok(PanelData::Card(c)) => self.card_strip(i, c),
            Ok(d @ PanelData::Bullets(_)) => self
                .chart_line(i, d, 12)
                .unwrap_or_default()
                .into_iter()
                .take(1)
                .collect(),
            Ok(_) => vec![Span::styled("—", self.st(pal.muted))],
            Err(_) if p.source.is_some_and(|s| self.sources[s].error.is_some()) => {
                vec![Span::styled("✕", self.st(pal.bad))]
            }
            Err(_) => vec![Span::styled("…", self.st(pal.muted))],
        };
        (label, value)
    }

    /// A panel with no border (one or two rows, or too narrow for one): the
    /// title, then its compact line beside or below it.
    pub(super) fn draw_line_form(&self, f: &mut Frame, i: usize, r: Rect) {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let focused = i == self.slot(self.focus);
        // No room at all: nothing to draw, and nothing to click.
        if r.is_empty() {
            return;
        }
        self.hit(r, Hit::Panel(i));
        self.hit(Rect::new(r.x, r.y, r.width, 1), Hit::Title(i));
        let title = display(&Value::String(p.title.clone()), &NumFmt::default());
        let mark = if focused { "▸ " } else { "  " };
        let ts = Style::default()
            .fg(if focused { pal.accent } else { pal.text })
            .add_modifier(Modifier::BOLD);
        // Refreshing, failed or stale: the short form follows the title.
        let (tail, tail_color) = match self.freshness(i) {
            Some(fr) if !fr.short.is_empty() => (format!(" {}", fr.short), fr.color),
            _ => (String::new(), pal.muted),
        };
        if r.height >= 2 {
            f.render_widget(
                Paragraph::new(fit(
                    vec![
                        Span::styled(mark, self.st(pal.accent)),
                        Span::styled(title, ts),
                        Span::styled(tail, self.st(tail_color)),
                    ],
                    r.width as usize,
                )),
                Rect::new(r.x, r.y, r.width, 1),
            );
            let line = self.compact_line(i, r.width.saturating_sub(2));
            f.render_widget(
                Paragraph::new(line),
                Rect::new(r.x + 2.min(r.width), r.y + 1, r.width.saturating_sub(2), 1),
            );
            return;
        }
        // One row: the title in a column (aligned across the stacked lines),
        // then the summary.
        let tw = (self.line_title_w.get().max(1) as usize)
            .min(r.width as usize * 2 / 5)
            .max(4);
        let shown = fit(vec![Span::styled(title, ts)], tw);
        let pad = tw.saturating_sub(shown.width());
        let used = 2 + tw + 2;
        let mut spans = vec![Span::styled(mark, self.st(pal.accent))];
        spans.extend(shown.spans);
        spans.push(Span::raw(" ".repeat(pad + 2)));
        spans.extend(
            self.compact_line(
                i,
                r.width
                    .saturating_sub(used as u16 + tail.chars().count() as u16),
            )
            .spans,
        );
        spans.push(Span::styled(tail, self.st(tail_color)));
        f.render_widget(Paragraph::new(fit(spans, r.width as usize)), r);
    }

    /// Inside a border too short for the full form: a series draws its
    /// trend over `last now · low to high`; anything else its compact line
    /// on the middle row.
    pub(super) fn draw_compact_inner(&self, f: &mut Frame, i: usize, inner: Rect) {
        if self.motion2_compact(f, i, inner) {
            return;
        }
        let p = &self.dash.panels[i];
        if let Ok(PanelData::Series(pts)) = &self.panels[i].data
            && matches!(p.kind, Kind::Line | Kind::Sparkline)
            && inner.height >= 2
            && !pts.is_empty()
        {
            let chart = Rect::new(inner.x, inner.y, inner.width, inner.height - 1);
            if chart.height == 1 {
                // One row: scale between the low and the high, not from zero.
                let values: Vec<f64> = pts.iter().map(|x| x.value).collect();
                f.render_widget(
                    Paragraph::new(spark(&values, chart.width as usize))
                        .style(self.st(self.panel_color(i))),
                    chart,
                );
            } else {
                self.draw_sparkline(f, i, chart, pts, self.panel_color(i));
            }
            let (lo, hi) = pts.iter().fold((f64::MAX, f64::MIN), |(a, b), x| {
                (a.min(x.value), b.max(x.value))
            });
            let n = |v: f64| fmt_num(v, &p.fmt);
            let line = fit(
                vec![
                    Span::styled(
                        n(pts[pts.len() - 1].value),
                        Style::default()
                            .fg(self.panel_color(i))
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!(" now · {} to {}", n(lo), n(hi)),
                        self.st(self.palette.muted),
                    ),
                ],
                inner.width as usize,
            );
            f.render_widget(
                Paragraph::new(line),
                Rect::new(inner.x, inner.bottom() - 1, inner.width, 1),
            );
            return;
        }
        let y = inner.y + inner.height.saturating_sub(1) / 2;
        f.render_widget(
            Paragraph::new(self.compact_line(i, inner.width)),
            Rect::new(inner.x, y, inner.width, 1),
        );
    }
}

/// Prose cut to `w` characters at a word end when one is near, ending in
/// … when cut.
pub(super) fn cut_words(s: &str, w: usize) -> String {
    if s.chars().count() <= w {
        return s.to_string();
    }
    if w == 0 {
        return String::new();
    }
    let head: String = s.chars().take(w - 1).collect();
    let next = s.chars().nth(w - 1);
    let at_word_end = next == Some(' ');
    let cut = match head.rfind(' ') {
        Some(b) if !at_word_end && head[..b].chars().count() * 3 >= (w - 1) * 2 => &head[..b],
        _ => head.as_str(),
    };
    format!("{}…", cut.trim_end().trim_end_matches('·').trim_end())
}

#[cfg(test)]
mod tests {
    #[test]
    fn prose_is_cut_at_a_word_end_with_an_ellipsis() {
        let s = "warning · queue is degraded · for 3m";
        assert_eq!(cut_words(s, 40), s);
        assert_eq!(cut_words(s, 32), "warning · queue is degraded…");
        assert_eq!(cut_words(s, 12), "warning…");
        assert_eq!(cut_words("abcdefgh", 4), "abc…");
    }

    use super::*;
    use crate::dash::ui::Fetched;
    use crate::dash::ui::body::tests::screen;
    use crate::theme::{Palette, Preset};
    use serde_json::json;

    /// A dashboard of `panels` over one file source holding `data`.
    fn fed(panels: &str, data: serde_json::Value) -> Dash {
        let spec = format!("title = \"t\"\n[[source]]\nid = \"s\"\nfile = \"s.json\"\n{panels}");
        let spec = crate::dash::spec::Dashboard::parse(&spec).unwrap();
        let mut d = Dash::new(spec, Palette::preset(Preset::Terminal), vec![]);
        let result = json!({"content": [{"type": "text", "text": data.to_string()}]});
        d.set_fetched(
            0,
            Fetched {
                at: crate::views::now(),
                result,
            },
        );
        // At rest, past the first data's entrance.
        d.panels.iter_mut().for_each(|p| p.changed = None);
        d
    }

    fn lines(n: usize) -> serde_json::Value {
        let lines: Vec<String> = (0..n)
            .map(|k| format!("04:{:02}:00 INFO  job {k} finished", k % 60))
            .collect();
        json!({ "n": 7, "lines": lines })
    }

    #[test]
    fn a_spec_height_shrinks_like_any_box_before_it_folds() {
        let d = fed(
            "[[panel]]\ntitle = \"Count\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n\
             [[panel]]\ntitle = \"Newest lines\"\nsource = \"s\"\nkind = \"log\"\nitems = \"lines\"\nsize = \"full\"\nheight = 18\n",
            lines(40),
        );
        let s = screen(&d, 80, 16);
        assert!(s.contains("╭ Newest lines "), "{s}");
        assert!(s.contains("job 39 finished"), "{s}");
    }

    #[test]
    fn spare_rows_go_to_a_box_with_more_lines_to_show() {
        let d = fed(
            "[[panel]]\ntitle = \"Count\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n\
             [[panel]]\ntitle = \"Newest lines\"\nsource = \"s\"\nkind = \"log\"\nitems = \"lines\"\nsize = \"full\"\n",
            lines(80),
        );
        let s = screen(&d, 200, 50);
        let rows: Vec<&str> = s.lines().collect();
        assert!(
            rows[48].starts_with('╰'),
            "no blank rows above the footer:\n{s}"
        );
    }

    #[test]
    fn spare_rows_go_to_a_text_box_with_more_lines_to_show() {
        let note: Vec<String> = (0..80)
            .map(|k| format!("note {k}: called the printer"))
            .collect();
        for kind in ["text", "typewriter"] {
            let d = fed(
                &format!(
                    "[[panel]]\ntitle = \"Count\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"n\"\n\
                     [[panel]]\ntitle = \"Notes\"\nsource = \"s\"\nkind = \"{kind}\"\nvalue = \"note\"\nsize = \"large\"\n"
                ),
                json!({"n": 7, "note": note.join("\n")}),
            );
            d.hold_still();
            let s = screen(&d, 200, 50);
            let rows: Vec<&str> = s.lines().collect();
            assert!(
                rows[48].starts_with('╰'),
                "{kind}: no blank rows above the footer:\n{s}"
            );
        }
    }

    #[test]
    fn a_list_cut_short_says_how_many_more_and_gets_spare_rows_first() {
        // Made-up issues shaped like triage's: one state, two statuses, one
        // project, so the boxes above have little to show.
        let mine: Vec<_> = (0..4)
            .map(|k| {
                let status = ["Doing", "Review"][k % 2];
                json!({"title": format!("Issue {k}"), "status": status, "state": "started", "project": "P0", "priority": "High"})
            })
            .collect();
        let urgent: Vec<_> = (0..4)
            .map(|k| json!({"title": format!("Urgent issue {k}"), "status": "Todo"}))
            .collect();
        let d = fed(
            "[[panel]]\ntitle = \"Assigned\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"mine[]\"\n\
             [[panel]]\ntitle = \"Urgent\"\nsource = \"s\"\nkind = \"kpi\"\nvalue = \"urgent[]\"\n\
             [[panel]]\ntitle = \"By state\"\nsource = \"s\"\nkind = \"waffle\"\ngroup_by = \"mine[].state\"\n\
             [[panel]]\ntitle = \"By status\"\nsource = \"s\"\nkind = \"bar\"\ngroup_by = \"mine[].status\"\n\
             [[panel]]\ntitle = \"By project\"\nsource = \"s\"\nkind = \"stacked\"\ngroup_by = \"mine[].project\"\nsplit_by = \"mine[].priority\"\nsize = \"full\"\n\
             [[panel]]\ntitle = \"Board\"\nsource = \"s\"\nkind = \"kanban\"\nitems = \"mine\"\nsize = \"full\"\n\
             [[panel]]\ntitle = \"Urgent issues\"\nsource = \"s\"\nkind = \"list\"\nlabel = \"urgent[].title\"\nvalue = \"urgent[].status\"\nsize = \"large\"\n",
            json!({"mine": mine, "urgent": urgent}),
        );
        d.hold_still();
        // The spare row goes to the list that cuts an issue, not to a box
        // with nothing more to show.
        let s = screen(&d, 80, 24);
        assert!(s.contains("Urgent issue 3"), "{s}");
        // A row shorter, the list says what it leaves out.
        let s = screen(&d, 80, 23);
        let list: Vec<&str> = s
            .lines()
            .skip_while(|l| !l.contains("Urgent issues"))
            .collect();
        assert!(list.iter().any(|l| l.contains("+2 more")), "{s}");
    }

    #[test]
    fn bars_that_do_not_fit_say_how_many_more() {
        let mut d = fed(
            "[[panel]]\ntitle = \"Stages\"\nsource = \"s\"\nkind = \"bar\"\nlabel = \"r[].k\"\nvalue = \"r[].v\"\n",
            json!({"r": (1..=7).map(|v| json!({"k": format!("stage{v}"), "v": v})).collect::<Vec<_>>()}),
        );
        let s = screen(&d, 60, 8);
        assert!(
            s.contains("+4 more") && s.contains("stage3") && !s.contains("stage4"),
            "{s}"
        );
        d.select(0, 6);
        let s = screen(&d, 60, 8);
        assert!(s.contains("+4 above") && s.contains("stage7"), "{s}");
    }

    #[test]
    fn sparks_scale_between_the_lowest_and_highest() {
        assert_eq!(spark(&[1.0, 2.0, 3.0], 10), "▁▅█");
        assert_eq!(spark(&[5.0, 5.0], 10), "▅▅", "flat data sits in the middle");
        assert_eq!(
            spark(&[1.0, 2.0, 3.0, 4.0], 2),
            "▁█",
            "only the last values that fit"
        );
        assert_eq!(spark(&[], 4), "");
    }

    #[test]
    fn fit_cuts_with_an_ellipsis() {
        let l = fit(vec![Span::raw("Revenue "), Span::raw("$1,692.00")], 12);
        assert_eq!(l.to_string(), "Revenue $1,…");
        assert_eq!(fit(vec![Span::raw("ok")], 12).to_string(), "ok");
    }
}
