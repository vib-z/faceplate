//! Each panel's freshness in words: how old its data is, whether a fetch is
//! running or failed. The data stays on screen through all of it; a stale
//! panel's values dim.

use ratatui::style::Color;

use super::Dash;
use crate::dash::Freshness;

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
    pub(super) fn freshness(&self, i: usize) -> Option<Fresh> {
        let s = self.dash.panels[i].source?;
        let (state, secs) = self.sources[s].health(
            crate::views::now(),
            self.dash.sources[s].every,
            self.dash.stale_after_secs,
        );
        let pal = &self.palette;
        Some(match state {
            Freshness::Missing => return None,
            Freshness::Refreshing => {
                let g = self.spinner();
                Fresh {
                    long: format!("{g} refreshing"),
                    short: g,
                    color: pal.accent,
                    dim: false,
                }
            }
            Freshness::Failed => Fresh {
                // With no data, the panel itself says why and that R retries.
                long: if secs.is_some() { "✕ failed · R retries" } else { "✕ failed" }.into(),
                short: "✕ failed".into(),
                color: pal.bad,
                dim: secs.is_some(),
            },
            Freshness::Stale | Freshness::VeryStale => {
                let secs = secs?;
                let old = if secs < 60 { format!("{secs}s") } else { age(secs) };
                let (tag, color) = if state == Freshness::VeryStale {
                    ("✕ stale", pal.bad)
                } else {
                    ("stale", pal.warn)
                };
                Fresh {
                    long: format!("{tag} {old}"),
                    short: tag.into(),
                    color,
                    dim: true,
                }
            }
            Freshness::Fresh => {
                let secs = secs?;
                let a = age(secs);
                Fresh {
                    long: if secs < 10 { a } else { format!("{a} ago") },
                    short: String::new(),
                    color: pal.muted,
                    dim: false,
                }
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
        let ago = |t: i64| crate::views::ago(crate::views::now().saturating_sub(t));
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
    fn freshness_changes_at_each_threshold() {
        use crate::dash::ui::{Fetched, SourceState};
        use Freshness::*;

        let mut st = SourceState::default();
        assert_eq!(st.health(0, None, 10), (Missing, None));
        st.now = Some(Fetched { at: 0, result: serde_json::Value::Null });
        for (every, warn) in [(Some(10), 20), (None, 10)] {
            assert_eq!(st.health(warn - 1, every, 10).0, Fresh);
            assert_eq!(st.health(warn, every, 10).0, Stale);
            assert_eq!(st.health(49, every, 10).0, Stale);
            assert_eq!(st.health(50, every, 10).0, VeryStale);
        }
        st.now.as_mut().unwrap().at = i64::MIN;
        assert_eq!(st.health(i64::MAX, Some(u64::MAX), 10), (Fresh, Some(u64::MAX)));
        assert_eq!(st.health(i64::MAX, None, u64::MAX).0, Stale);
    }

    #[test]
    fn a_live_fetch_keeps_the_warning_and_a_manual_retry_shows_the_spinner() {
        let mut d = crate::dash::ui::blocks::tests::fed(
            r#"[[panel]]
title = "Count"
source = "s"
kind = "kpi"
value = "count"
"#,
            serde_json::json!({"count": 1}),
            0,
        );
        d.sources[0].now.as_mut().unwrap().at = 0;
        assert_eq!(d.freshness(0).unwrap().short, "✕ stale");
        d.set_failed(0, "offline".into());
        d.start_live(&[0]);
        let failed = d.freshness(0).unwrap();
        assert_eq!(failed.long, "✕ failed · R retries");
        assert!(failed.dim);
        d.set_failed(0, "offline".into());
        d.start_refresh(&[0]);
        let retry = d.freshness(0).unwrap();
        assert!(retry.long.ends_with(" refreshing"));
        assert!(!retry.dim);
    }

    #[test]
    fn ages_step_by_ten_seconds_then_by_the_unit() {
        assert_eq!(age(3), "just now");
        assert_eq!(age(27), "20s");
        assert_eq!(age(125), "2m");
        assert_eq!(age(7300), "2h");
        assert_eq!(age(200_000), "2d");
    }
}
