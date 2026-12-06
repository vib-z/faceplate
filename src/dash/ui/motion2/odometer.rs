//! Odometer: a KPI whose digits roll. When the value changes, each changed
//! digit of the big three-row digits rolls through the digits between old
//! and new, up for a rise and down for a fall, in four steps within 300 ms;
//! digits left of the change hold still, and the change line updates once
//! the roll ends. On the first data the digits roll up from zero. The rest
//! frame is the KPI's, so `--print` never shows a half-rolled digit.

use ratatui::{Frame, layout::Rect, style::Color};
use serde_json::Value;

use super::super::{Dash, Hit, big_text};
use crate::dash::mapping::{fmt_num, to_number};
use crate::dash::model::PanelData;
use crate::dash::spec::Kind;
use crate::dash::ui::motion::moves;

impl Dash {
    pub(in crate::dash::ui) fn draw_odometer(&self, f: &mut Frame, i: usize, r: Rect, v: &Value, color: Color) {
        self.draw_kpi(f, i, r, v, color);
        // Hovering the number gives the exact value and the one before.
        self.hit(r, Hit::Item(i, 0));
    }

    /// `new` in big digits for KPI panel `i`; an odometer's changed digits
    /// roll from the value before (written by `form`, the same way).
    pub(in crate::dash::ui) fn big_rows(&self, i: usize, new: &str, form: &dyn Fn(f64) -> String) -> Vec<String> {
        let rest = || big_text(new).to_vec();
        // A plain KPI rolls in on its entrance too; its updates settle.
        let kind = self.dash.panels[i].kind;
        if !matches!(kind, Kind::Odometer | Kind::Kpi) {
            return rest();
        }
        let Some(s) = self.since(i, self.tick()) else { return rest() };
        let now = match &self.panels[i].data {
            Ok(PanelData::Kpi(v)) => to_number(v),
            _ => None,
        };
        let (old, up) = match (&self.panels[i].before, now) {
            // The wheels turn by the digits' size: -19 to -11 turns down,
            // through -17, never past -10. A change of sign snaps.
            (Some(PanelData::Kpi(b)), Some(n)) if kind == Kind::Odometer => match to_number(b) {
                Some(b) if (b < 0.0) == (n < 0.0) => (form(b), n.abs() >= b.abs()),
                _ => return rest(),
            },
            // The entrance: every digit rolls up from zero, on the entrance clock.
            (None, Some(_)) => {
                let Some(e) = self.entry(i) else { return rest() };
                let zeros: String = new.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
                return moves::rolled_big(&zeros, new, true, Some(e)).to_vec();
            }
            _ => return rest(),
        };
        // Digits line up from the right, so a change of decimal places snaps.
        let places = |t: &str| t.rsplit_once('.').map_or(0, |(_, f)| f.len());
        if places(&old) != places(new) {
            return rest();
        }
        moves::rolled_big(&old, new, up, Some(s)).to_vec()
    }

    /// An odometer whose digits are still rolling.
    pub(in crate::dash::ui) fn rolling(&self, i: usize) -> bool {
        self.dash.panels[i].kind == Kind::Odometer && self.since(i, self.tick()).is_some_and(|s| s + 1 < moves::STEPS)
    }

    /// The hovered number's caption: "12,873.50 · was 12,861.00".
    pub(in crate::dash::ui) fn motion2_caption(&self, i: usize, d: &PanelData, item: usize) -> Option<String> {
        let p = &self.dash.panels[i];
        match d {
            PanelData::Motion2(crate::dash::motion2::Data::Thought(t)) if item == 0 => Some(self.thought_caption(t)),
            PanelData::Motion2(crate::dash::motion2::Data::Globe(g)) => self.globe_caption(i, g, item),
            PanelData::Motion(items) if p.kind == Kind::Marquee => self.marquee_caption(i, items),
            // Only under the pointer: the focused number already shows itself.
            PanelData::Kpi(_) if p.kind == Kind::Odometer && !matches!(self.hover, Some(Hit::Item(h, _)) if h == i) => {
                None
            }
            PanelData::Kpi(v) if p.kind == Kind::Odometer => {
                let n = to_number(v)?;
                let was = self.panels[i].prev_number.map(|b| format!(" · was {}", fmt_num(b, &p.fmt))).unwrap_or_default();
                Some(format!("{}{was}", fmt_num(n, &p.fmt)))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::kit::*;
    use crate::dash::ui::big_text;

    const ODO: &str = "kind = \"odometer\"\nvalue = \"n\"";

    /// The three rows of big digits in a capture: the rows holding `row0`.
    fn digits(s: &str, at: &str) -> String {
        let y = row_of(s, at) as usize;
        s.lines().skip(y).take(3).map(|l| l.trim_matches(|c| c == '│' || c == ' ')).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn digits_roll_up_from_zero_then_rest_on_the_kpi() {
        let mut d = board(ODO);
        feed(&mut d, 0, json!({"n": 1234}));
        let rest = big_text("1,234");
        let first = shot(&d, 0, 40, 8);
        assert!(!first.contains(&rest[0]), "frame 0 rolls:\n{first}");
        let done = shot(&d, 5, 40, 8);
        assert!(done.contains(&rest[0]) && done.contains(&rest[2]), "{done}");
        let mut still = board(ODO);
        still.hold_still();
        feed(&mut still, 0, json!({"n": 1234}));
        assert_eq!(shot(&still, 0, 40, 8), done, "reduced motion draws the rest frame at once");
    }

    #[test]
    fn a_rise_rolls_only_the_changed_digits_and_the_change_line_waits() {
        let mut d = board(ODO);
        feed(&mut d, 0, json!({"n": 129}));
        feed(&mut d, 100, json!({"n": 131}));
        let head = &big_text("1")[0];
        let frames: Vec<String> = (100..105).map(|f| shot(&d, f, 40, 8)).collect();
        let rows: Vec<String> = frames.iter().map(|s| digits(s, &head.clone())).collect();
        for r in &rows {
            assert!(r.starts_with(head.as_str()), "the leading 1 holds:\n{r}");
        }
        assert!(rows.windows(2).take(3).all(|w| w[0] != w[1]), "four distinct steps:\n{}", rows.join("\n--\n"));
        assert!(frames[4].contains(&big_text("131")[0]), "{}", frames[4]);
        assert!(!frames[1].contains("▲ +2"), "the change line waits for the roll:\n{}", frames[1]);
        assert!(frames[4].contains("▲ +2"), "{}", frames[4]);
    }

    #[test]
    fn a_negative_number_rolls_through_the_values_between() {
        let mut d = board(ODO);
        feed(&mut d, 0, json!({"n": -19}));
        feed(&mut d, 100, json!({"n": -11}));
        let form = |v: f64| format!("{v}");
        let frames: Vec<[String; 3]> = (100..104).map(|f| {
            at(&d, f);
            d.big_rows(0, "-11", &form).try_into().unwrap()
        }).collect();
        // -19 to -11 shrinks: the units wheel turns down, never through -10.
        assert_eq!(frames, ["-17", "-15", "-13", "-11"].map(big_text), "{:#?}", frames);
        // A change of sign snaps to the new value.
        feed(&mut d, 200, json!({"n": 3}));
        at(&d, 200);
        assert_eq!(d.big_rows(0, "3", &form), big_text("3").to_vec());
        // So does a change of decimal places.
        feed(&mut d, 300, json!({"n": 1.5}));
        feed(&mut d, 400, json!({"n": 1.25}));
        at(&d, 401);
        assert_eq!(d.big_rows(0, "1.25", &form), big_text("1.25").to_vec());
    }

    #[test]
    fn odd_values_draw_like_a_kpi() {
        let mut d = board(ODO);
        d.hold_still();
        for (k, v) in [json!(null), json!("ERROR"), json!(1e30), json!(-42.5)].into_iter().enumerate() {
            feed(&mut d, k as u64, json!({"n": v}));
            let s = shot(&d, k as u64, 40, 8);
            assert!(s.lines().count() == 8, "{s}");
        }
        assert!(shot(&d, 3, 40, 8).contains(&big_text("-42.5")[0]));
        for (w, h) in [(30, 6), (60, 20), (160, 40)] {
            assert_eq!(shot(&d, 3, w, h).lines().count(), h as usize);
        }
    }

    #[test]
    fn hovering_gives_the_exact_value_and_the_one_before() {
        let mut d = board(ODO);
        feed(&mut d, 0, json!({"n": 1261}));
        feed(&mut d, 100, json!({"n": 1284}));
        let rest = shot(&d, 110, 40, 8);
        assert!(!rest.contains("was"), "no caption until hovered:\n{rest}");
        d.hover = Some(crate::dash::ui::Hit::Item(0, 0));
        let hovered = shot(&d, 110, 40, 8);
        assert!(hovered.contains("1,284 · was 1,261"), "{hovered}");
    }
}
