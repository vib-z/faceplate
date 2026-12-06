//! A motion panel in one line, for core's compact form. The panel's title
//! already sits in the label column beside this line, so the line never
//! repeats it: it shows what the panel shows (a glyph, a bar, a word, an
//! age), not an item's caption.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;

use super::{Item, Tick, width};
use crate::dash::mapping::fmt_num;
use crate::dash::spec::Kind;
use crate::dash::ui::Dash;

/// Widest bar or graphic in a one-line form.
const GRAPHIC: usize = 16;

impl Dash {
    pub(in crate::dash::ui) fn motion_line(&self, i: usize, items: &[Item], w: usize) -> Vec<Span<'static>> {
        let color = self.panel_color(i);
        let tick = self.tick();
        if items.is_empty() {
            return vec![Span::styled("nothing to show", self.st(self.palette.muted))];
        }
        match self.dash.panels[i].kind {
            Kind::Level => self.level_line(i, items, color, tick, w),
            Kind::Tape => self.tape_line(i, items, color, w),
            _ if items.len() == 1 => self.item_line(i, &items[0], color, tick, w),
            _ => self.summary(i, items, color, tick, w).spans,
        }
    }

    /// One item as its row draws it: glyph, graphic, words. Its label only
    /// when it is not the panel's title.
    fn item_line(&self, i: usize, it: &Item, color: Color, tick: Tick, w: usize) -> Vec<Span<'static>> {
        let part = self.parts(i, it, tick, color);
        let mut out: Vec<Span<'static>> = vec![];
        if it.label != self.dash.panels[i].title {
            out.push(Span::styled(format!("{} ", it.label), part.label));
        }
        if let Some(g) = part.glyph.filter(|g| !g.content.trim().is_empty()) {
            out.push(g);
            out.push(Span::raw(" "));
        }
        let mut text: Vec<Span<'static>> = part.text.into_iter().filter(|s| !s.content.trim().is_empty()).collect();
        if let Some(first) = text.first_mut() {
            first.content = first.content.trim_start().to_string().into();
        }
        if let Some(last) = text.last_mut() {
            last.content = last.content.trim_end().to_string().into();
        }
        if part.graphic {
            let room = w.saturating_sub(width(&out) + width(&text) + 1).min(GRAPHIC);
            if room >= 3 {
                let mut g = self.graphic(i, it, tick, room, color);
                if let Some(last) = g.last_mut() {
                    last.content = last.content.trim_end().to_string().into();
                }
                out.extend(g);
                out.push(Span::raw(" "));
            }
        }
        out.extend(text);
        out
    }

    /// The latest samples as a spark, then the newest value and its word.
    fn level_line(&self, i: usize, items: &[Item], color: Color, tick: Tick, w: usize) -> Vec<Span<'static>> {
        let p = &self.dash.panels[i];
        let (now, was) = self.newest(i, items);
        let v = now.unwrap_or(0.0);
        let tone = self.tone(i, v);
        let al = self.alarm(i, now, was, tick);
        let c = tone.map_or(color, |t| t.0);
        let mut tail = vec![Span::styled(fmt_num(v, &p.fmt), Style::default().fg(c).add_modifier(Modifier::BOLD | al))];
        if let Some((tc, word)) = tone {
            tail.push(Span::styled(format!(" {word}"), self.st(tc).add_modifier(al)));
        }
        let room = w.saturating_sub(width(&tail) + 1).min(24);
        let values: Vec<f64> = items.iter().filter_map(|x| x.value).collect();
        let recent = &values[values.len().saturating_sub(room)..];
        let mut out = vec![];
        if room >= 3 {
            out.push(Span::styled(crate::dash::ui::compact::spark(recent, room), self.st(c)));
            out.push(Span::raw(" "));
        }
        out.extend(tail);
        out
    }

    /// The tape's entries side by side, as many as fit, then "+N".
    fn tape_line(&self, i: usize, items: &[Item], color: Color, w: usize) -> Vec<Span<'static>> {
        let pal = &self.palette;
        let p = &self.dash.panels[i];
        let mut out: Vec<Span<'static>> = vec![];
        for (k, it) in items.iter().enumerate() {
            let value = it.value.map_or_else(|| it.state.clone(), |v| fmt_num(v, &p.fmt));
            let delta = it.other.or_else(|| Some(it.value? - self.before(i, &it.label)?.value?));
            let (mark, mc) = match delta {
                Some(d) if d > 0.0 => (format!(" ▲{}", fmt_num(d, &p.fmt)), pal.good),
                Some(d) if d < 0.0 => (format!(" ▼{}", fmt_num(-d, &p.fmt)), pal.bad),
                _ => (String::new(), pal.muted),
            };
            let entry = vec![
                Span::styled(format!("{} ", it.label), Style::default().fg(color).add_modifier(Modifier::BOLD)),
                Span::styled(value, self.st(pal.text)),
                Span::styled(mark, self.st(mc)),
            ];
            let rest = items.len() - k;
            let more = if rest > 1 { format!(" · +{}", rest - 1).len() } else { 0 };
            let sep = if k > 0 { 3 } else { 0 };
            if k > 0 && width(&out) + sep + width(&entry) + more > w {
                out.push(Span::styled(format!(" · +{rest}"), self.st(pal.muted)));
                break;
            }
            if k > 0 {
                out.push(Span::styled(" · ", self.st(pal.line)));
            }
            out.extend(entry);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::load;
    use crate::dash::model::PanelData;

    /// Every motion panel's one-line form, by title.
    fn lines(path: &str) -> Vec<(String, String)> {
        let d = load(path, 30, &[]);
        d.hold_still();
        (0..d.dash.panels.len())
            .filter(|&i| matches!(d.panels[i].data, Ok(PanelData::Motion(_))))
            .map(|i| (d.dash.panels[i].title.clone(), d.compact_line(i, 60).to_string()))
            .collect()
    }

    #[test]
    fn one_line_forms_never_repeat_the_title_or_show_an_index_or_a_timestamp() {
        let all: Vec<(String, String)> = [lines("gallery/motion.toml"), lines("gallery/gallery.toml")].concat();
        assert!(all.len() > 20, "{all:?}");
        for (title, line) in &all {
            assert!(!line.contains(&format!("{title} ·")), "{title:?} repeats its title: {line:?}");
            let bare = line.split(" · ").next().is_some_and(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_digit()));
            assert!(!bare, "{title:?} starts with a bare index: {line:?}");
            assert!(!line.contains("UTC") && !line.contains("at the fetch"), "{title:?} prints a raw time: {line:?}");
            assert!(!line.trim().is_empty(), "{title:?} is empty");
        }
        let by = |t: &str| all.iter().find(|x| x.0 == t).map(|x| x.1.clone()).unwrap_or_else(|| panic!("no {t}"));
        // What each kind shows instead of its caption.
        for (title, want) in [
            ("Build", "17%"),
            ("Last deploy", "✕ ERROR"),
            ("Requests a second", "150.1 bad"),
            ("Email queue", "28 · 3.5/s"),
            ("Focus", "8:20 left"),
            ("research", "ago"),
            ("CPU", "%"),
            ("Sync", "↑"),
            ("Voice note", "● ▁"),
            ("Agents", "2 blocked"),
            ("Last activity", "fresh"),
            ("Markets", "ACME 176.83 ▼2.53"),
        ] {
            assert!(by(title).contains(want), "{title}: {:?} lacks {want:?}", by(title));
        }
    }
}
