//! Each panel's freshness in words: how old its data is, whether a fetch is
//! running or failed. The data stays on screen through all of it; a stale
//! panel's values dim.

use ratatui::style::Color;

use super::Dash;

/// A panel's freshness tag: the words for a roomy title, a shorter form for
/// a tight one (empty when there is nothing to warn about), its colour, and
/// whether the values dim.
pub(super) struct Fresh {
    pub long: String,
    pub short: String,
    pub color: Color,
    pub dim: bool,
}

/// "just now", "20s", "3m", "2h", "4d": an age in ten-second steps under a
/// minute, so the tag changes at most every ten seconds.
pub(super) fn age(secs: u64) -> String {
    match secs {
        s if s < 10 => "just now".into(),
        s if s < 60 => format!("{}s", s / 10 * 10),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

impl Dash {
    /// Stale from twice a live source's interval, bad from five times; a
    /// source without one goes stale at the dashboard's `stale_after`.
    pub(super) fn freshness(&self, i: usize) -> Option<Fresh> {
        let s = self.dash.panels[i].source?;
        let st = &self.sources[s];
        let pal = &self.palette;
        if st.refreshing && !st.live {
            let g = self.spinner();
            return Some(Fresh {
                long: format!("{g} refreshing"),
                short: g,
                color: pal.accent,
                dim: false,
            });
        }
        if st.error.is_some() {
            return Some(Fresh {
                // With no data, the panel itself says why and that R retries.
                long: if st.now.is_some() { "✕ failed · R retries" } else { "✕ failed" }.into(),
                short: "✕ failed".into(),
                color: pal.bad,
                dim: st.now.is_some(),
            });
        }
        let secs = (crate::views::now() - st.now.as_ref()?.at).max(0) as u64;
        let base = self.dash.sources[s].every;
        let (warn, bad) = match base {
            Some(e) => (2 * e, 5 * e),
            None => (self.dash.stale_after_secs, 5 * self.dash.stale_after_secs),
        };
        let a = age(secs);
        // A stale age has its number, however young: "stale 4s".
        let old = if secs < 60 {
            format!("{secs}s")
        } else {
            a.clone()
        };
        Some(if secs >= bad {
            Fresh {
                long: format!("✕ stale {old}"),
                short: "✕ stale".into(),
                color: pal.bad,
                dim: true,
            }
        } else if secs >= warn {
            Fresh {
                long: format!("stale {old}"),
                short: "stale".into(),
                color: pal.warn,
                dim: true,
            }
        } else {
            Fresh {
                long: if secs < 10 { a } else { format!("{a} ago") },
                short: String::new(),
                color: pal.muted,
                dim: false,
            }
        })
    }
}

impl Dash {
    /// The marks in a panel's top-right corner, most important first. A
    /// warning (stale, failed, refreshing), the zoom and motion's blocked
    /// mark may shorten the title to 8 characters; a ping or a plain age
    /// only takes room the title leaves.
    /// Cells the top-right marks of a box `width` wide take, the gap
    /// before the corner and one gap between marks included; 0 when none.
    /// Without `age`, a plain age (not stale, not failed) is left out.
    pub(super) fn corner_span(&self, i: usize, width: u16, age: bool) -> u16 {
        let title = self.dash.panels[i].title.chars().count() as u16;
        let fresh = self.freshness(i);
        let plain = fresh
            .as_ref()
            .filter(|f| f.short.is_empty())
            .map(|f| f.long.clone());
        self.corner_marks(i, fresh.as_ref(), width, title)
            .iter()
            .filter(|(t, _)| age || Some(t) != plain.as_ref())
            .map(|(t, _)| t.chars().count() as u16 + 3)
            .sum()
    }

    /// The header's age already says how old panel `i` is: every panel
    /// reads one source, or its source's age reads the same as the header's
    /// ("just now" twice). A panel then shows its own age only when it
    /// differs, is stale or failed.
    fn age_in_header(&self, i: usize) -> bool {
        let Some(s) = self.dash.panels[i].source else { return true };
        let mut used = self.dash.panels.iter().filter_map(|p| p.source);
        let ago = |t: i64| crate::views::ago(crate::views::now() - t);
        let mine = self.sources[s].now.as_ref().map(|f| ago(f.at));
        used.all(|o| o == s) || mine.is_some() && mine == self.oldest().map(ago)
    }

    pub(super) fn corner_marks(
        &self,
        i: usize,
        fresh: Option<&Fresh>,
        width: u16,
        title: u16,
    ) -> Vec<(String, Color)> {
        let pal = &self.palette;
        let warns = fresh.is_some_and(|f| !f.short.is_empty());
        // A panel with no data to show draws the failure in its body
        // ("✕ refresh failed", why, and the key): the corner says it once more.
        let failed_in_body = self.panels[i].data.is_err()
            && self.dash.panels[i].source.is_some_and(|s| self.sources[s].error.is_some());
        let mut want: Vec<(String, Color, bool)> = vec![];
        if let Some(f) = fresh.filter(|_| warns && !failed_in_body) {
            want.push((f.long.clone(), f.color, true));
        }
        if self.zoom && i == self.focus {
            want.push(("zoom · Esc to go back".into(), pal.muted, true));
        }
        if let Some((m, c)) = self.motion2_mark(i) {
            want.push((m, c, true));
        }
        if let Some(b) = self.blocked_mark(i) {
            want.push((b.to_string(), pal.warn, true));
        } else if let Some(g) = self.ping(i) {
            want.push((g.to_string(), pal.accent, false));
        }
        if let Some(f) = fresh.filter(|_| !warns && !self.age_in_header(i)) {
            want.push((f.long.clone(), f.color, false));
        }
        let spare = width.saturating_sub(title + 6);
        let squeeze = width.saturating_sub(title.min(8) + 6);
        let mut used = 0;
        let mut out = vec![];
        for (k, (text, color, important)) in want.into_iter().enumerate() {
            let w = text.chars().count() as u16 + 2;
            if used + w <= if important { squeeze } else { spare } {
                used += w;
                out.push((text, color));
            } else if k == 0 && warns {
                let short = fresh.map(|f| f.short.clone()).unwrap_or_default();
                used += short.chars().count() as u16 + 2;
                out.push((short, color));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_step_by_ten_seconds_then_by_the_unit() {
        assert_eq!(age(3), "just now");
        assert_eq!(age(27), "20s");
        assert_eq!(age(125), "2m");
        assert_eq!(age(7300), "2h");
        assert_eq!(age(200_000), "2d");
    }
}
