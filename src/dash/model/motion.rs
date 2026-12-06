//! Motion panels evaluated: one item per row (or one for the whole result),
//! each with its number, its scale, a state word and an exact caption. Pure:
//! anything that depends on the clock (ages, time left) is drawn, not stored.

use serde_json::Value;

use super::super::mapping::{Agg, Expr, NumFmt, aggregate, display, fmt_num, to_number};
use super::super::spec::{Kind, Max, Panel};
use super::{PanelData, reduce, series};

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub label: String,
    /// The number drawn: done, reading, backlog, sample, price, up. For a
    /// heartbeat or countdown, the Unix time it names.
    pub value: Option<f64>,
    /// Its scale: progress and meter max, countdown span, queue capacity,
    /// transfer max.
    pub max: Option<f64>,
    /// A second number: transfer's down, a tape's change, a queue's rate; for
    /// a heartbeat or countdown given as seconds, the age or time left.
    pub other: Option<f64>,
    /// The value as a word (status, steps), or as text when not a number.
    pub state: String,
    /// The exact value, for the caption and an agent's capture.
    pub caption: String,
    pub row: Value,
    /// A Unix time the item names: a recording's start.
    pub at: Option<f64>,
}

/// Where an item's paths read: one row, or every row reduced to one value.
#[derive(Clone, Copy)]
enum Src<'a> {
    Row(&'a Value),
    All(&'a [&'a Value]),
}

impl Src<'_> {
    /// The first path's value: per row, or reduced like a KPI.
    fn main(self, panel: &Panel, e: &Expr, skip: usize) -> Value {
        match self {
            Src::Row(r) => e.at(r, skip),
            Src::All(rows) => reduce(panel, e, rows, skip),
        }
    }

    /// Any other path's value: per row, or reduced (a path that ends at the
    /// rows counts them; others take the panel's agg, else sum or first).
    fn other(self, panel: &Panel, e: &Option<Expr>, skip: usize) -> Value {
        let Some(e) = e else { return Value::Null };
        match self {
            Src::Row(r) => e.at(r, skip),
            Src::All(rows) => {
                let values: Vec<Value> = rows
                    .iter()
                    .map(|r| e.at(r, skip))
                    .filter(|v| !v.is_null())
                    .collect();
                let agg = match &panel.rows {
                    Some(_) if e.is_rows(skip) => Agg::Count,
                    Some(_) => panel.agg.unwrap_or(Agg::Sum),
                    None => Agg::First,
                };
                aggregate(agg, &values).unwrap_or(Value::Null)
            }
        }
    }

    fn row(self) -> Value {
        match self {
            Src::Row(r) => r.clone(),
            Src::All([one]) => (*one).clone(),
            Src::All(rows) => Value::Array(rows.iter().map(|r| (*r).clone()).collect()),
        }
    }
}

pub fn evaluate(panel: &Panel, rows: &[&Value], skip: usize) -> PanelData {
    let limit = |n: usize| panel.limit.map_or(n, |l| l.min(n));
    if panel.kind == Kind::Level {
        let mut pts = series(panel, rows, skip);
        // Level shows the latest samples: keep the last N, not the first.
        if let Some(l) = panel.limit {
            pts.drain(..pts.len().saturating_sub(l));
        }
        return PanelData::Motion(
            pts.into_iter()
                .map(|p| Item {
                    caption: format!("{} · {}", p.label, fmt_num(p.value, &panel.fmt)),
                    label: p.label,
                    value: Some(p.value),
                    max: None,
                    other: None,
                    state: String::new(),
                    row: match p.rows.as_slice() {
                        [one] => one.clone(),
                        many => Value::Array(many.to_vec()),
                    },
                    at: None,
                })
                .collect(),
        );
    }
    let whole = panel.rows.is_none()
        || (panel.agg.is_some()
            && matches!(
                panel.kind,
                Kind::Progress | Kind::Meter | Kind::Queue | Kind::Transfer
            ));
    let items = if whole {
        let label = panel
            .label
            .as_ref()
            .map(|l| display(&Src::All(rows).main(panel, l, skip), &NumFmt::default()))
            .filter(|l| l != "—")
            .unwrap_or_else(|| panel.title.clone());
        vec![item(panel, label, Src::All(rows), skip)]
    } else {
        rows[..limit(rows.len())]
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let label = panel.label.as_ref().map_or_else(
                    || (i + 1).to_string(),
                    |l| display(&l.at(r, skip), &NumFmt::default()),
                );
                item(panel, label, Src::Row(r), skip)
            })
            .collect()
    };
    PanelData::Motion(items)
}

fn item(panel: &Panel, label: String, from: Src, skip: usize) -> Item {
    let f = &panel.fmt;
    let num = |v: &Value| to_number(v);
    let raw = panel
        .value
        .as_ref()
        .map_or(Value::Null, |e| from.main(panel, e, skip));
    let max = match &panel.max {
        Some(Max::Number(n)) => Some(*n),
        Some(Max::Expr(e)) => num(&from.other(panel, &Some(e.clone()), skip)),
        None => None,
    };
    let mut it = Item {
        label,
        value: num(&raw),
        max,
        other: None,
        state: display(&raw, f),
        caption: String::new(),
        row: from.row(),
        at: None,
    };
    let l = it.label.clone();
    if matches!(panel.kind, Kind::Progress | Kind::Steps) {
        it.other = seconds(&from.other(panel, &panel.elapsed, skip));
    }
    // "took" belongs to a finished item only.
    let done = match (panel.kind, it.value, it.max) {
        (Kind::Progress, Some(v), Some(m)) => m > 0.0 && v >= m,
        (Kind::Steps, Some(v), _) if !it.state.chars().any(char::is_alphabetic) => v >= 1.0,
        (Kind::Steps, _, _) => matches!(
            it.state.trim().to_ascii_lowercase().as_str(),
            "done" | "ok" | "success" | "succeeded" | "complete" | "completed" | "passed" | "finished"
        ),
        _ => false,
    };
    let took = match it.other {
        Some(t) if done => format!(" · took {}s", fmt_num(t, &NumFmt::default())),
        _ => String::new(),
    };
    it.caption = match panel.kind {
        Kind::Progress | Kind::Meter => match it.value {
            Some(v) => {
                // No max: a fraction when it is at most 1, else a percent.
                let m = it.max.unwrap_or(if v.abs() <= 1.0 { 1.0 } else { 100.0 });
                it.max = Some(m);
                let pct = if m > 0.0 { v / m * 100.0 } else { 0.0 };
                if panel.max.is_some() {
                    format!("{l} · {} of {} · {pct:.0}%{took}", fmt_num(v, f), fmt_num(m, f))
                } else {
                    format!("{l} · {pct:.0}%{took}")
                }
            }
            None => format!("{l} · {} (not a number)", it.state),
        },
        Kind::Steps => match it.value {
            Some(v) if v.abs() <= 1.0 => format!("{l} · {:.0}%{took}", v * 100.0),
            _ => format!("{l} · {}{took}", it.state),
        },
        Kind::Status => format!("{l} · {}", it.state),
        Kind::Heartbeat | Kind::Countdown => {
            let (at, secs) = time_of(&raw);
            it.value = at;
            it.other = secs;
            let what = if panel.kind == Kind::Heartbeat {
                "last ping"
            } else {
                "due"
            };
            match (at, secs) {
                (Some(t), _) => format!("{l} · {what} {}", utc(t)),
                (None, Some(s)) if panel.kind == Kind::Heartbeat => {
                    format!("{l} · last ping {s:.0}s before the fetch")
                }
                (None, Some(s)) => format!("{l} · {s:.0}s left at the fetch"),
                (None, None) => format!("{l} · {} (not a time)", it.state),
            }
        }
        Kind::Queue => {
            it.other = num(&from.other(panel, &panel.rate, skip));
            let backlog = it.value.map_or_else(|| it.state.clone(), |v| fmt_num(v, f));
            match it.other {
                Some(r) => format!("{l} · {backlog} queued · {}/s", fmt_num(r, &NumFmt::default())),
                None => format!("{l} · {backlog} queued"),
            }
        }
        Kind::Transfer => {
            let up = from.other(panel, &panel.up, skip);
            let down = from.other(panel, &panel.down, skip);
            it.value = num(&up);
            it.other = num(&down);
            it.state = String::new();
            let of = it
                .max
                .map(|m| format!(" of {}", fmt_num(m, f)))
                .unwrap_or_default();
            format!("{l} · up {}{of} · down {}{of}", display(&up, f), display(&down, f))
        }
        Kind::Tape => {
            it.other = num(&from.other(panel, &panel.delta, skip));
            let price = it.value.map_or_else(|| it.state.clone(), |v| fmt_num(v, f));
            match it.other {
                Some(d) => format!("{l} · {price} · {}{}", if d > 0.0 { "+" } else { "" }, fmt_num(d, f)),
                None => format!("{l} · {price}"),
            }
        }
        Kind::Toggle => match switch(&raw) {
            Some(on) => {
                it.value = Some(if on { 1.0 } else { 0.0 });
                it.state = word(on).into();
                // What a flip sets, for the panel's action: {to} or {to_word}.
                let mut row = match std::mem::take(&mut it.row) {
                    Value::Object(m) => m,
                    other => serde_json::Map::from_iter([("value".to_string(), other)]),
                };
                row.insert("to".into(), (!on).into());
                row.insert("to_word".into(), word(!on).into());
                it.row = Value::Object(row);
                format!("{l} · {}", it.state)
            }
            None => format!("{l} · {} (not on or off)", it.state),
        },
        Kind::Listening => {
            // A number is a level (a fraction, of max, or a percent) while
            // recording; a word or a bool says whether it records.
            let recording = match &raw {
                Value::Number(_) => true,
                v => switch(v).unwrap_or(false),
            };
            if let Some(v) = it.value.filter(|_| matches!(raw, Value::Number(_))) {
                it.max = Some(it.max.unwrap_or(if v.abs() <= 1.0 { 1.0 } else { 100.0 }));
            } else {
                it.value = None;
            }
            let t = from.other(panel, &panel.elapsed, skip);
            let (at, secs) = time_of(&t);
            it.at = at;
            it.other = secs.or_else(|| seconds(&t));
            it.state = (if recording { "recording" } else { "idle" }).into();
            let level = match (it.value, it.max) {
                (Some(v), Some(m)) if m > 0.0 => format!(" · level {:.0}%", v / m * 100.0),
                _ => String::new(),
            };
            let time = match (it.at, it.other) {
                (Some(t), _) => format!(" · since {}", utc(t)),
                (None, Some(s)) => format!(" · {}s at the fetch", fmt_num(s, &NumFmt::default())),
                _ => String::new(),
            };
            format!("{l} · {}{level}{time}", it.state)
        }
        _ => format!("{l} · {}", it.state),
    };
    it
}

fn word(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// On or off from data: a bool, a number (0 is off) or a word.
pub fn switch(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_f64().map(|n| n != 0.0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "on" | "true" | "yes" | "1" | "enabled" | "enable" | "active" | "recording" | "live" => Some(true),
            "off" | "false" | "no" | "0" | "disabled" | "disable" | "inactive" | "idle" | "stopped"
            | "paused" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// Seconds: a number, or text like "3.1s", "4m" or "2h".
fn seconds(v: &Value) -> Option<f64> {
    if let Some(n) = to_number(v) {
        return Some(n);
    }
    let s = v.as_str()?.trim();
    let (n, unit) = s.split_at(s.find(|c: char| c.is_alphabetic())?);
    let n: f64 = n.trim().parse().ok()?;
    Some(match unit {
        "s" => n,
        "m" => n * 60.0,
        "h" => n * 3600.0,
        "ms" => n / 1000.0,
        _ => return None,
    })
}

/// A timestamp as Unix seconds, or a plain number of seconds (an age, or time
/// left). Epoch numbers are seconds, or milliseconds past 1e11.
pub fn time_of(v: &Value) -> (Option<f64>, Option<f64>) {
    if let Value::String(s) = v
        && let Some(t) = parse_iso(s.trim())
    {
        return (Some(t), None);
    }
    match to_number(v) {
        Some(n) if n > 1e11 => (Some(n / 1000.0), None),
        Some(n) if n > 1e9 => (Some(n), None),
        Some(n) => (None, Some(n)),
        None => (None, None),
    }
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's days_from_civil).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// ISO 8601: "2026-12-06", "2026-12-06T10:04", "2026-12-06 10:04:05.5Z",
/// "2026-12-06T10:04:05+05:30". No offset means UTC.
pub fn parse_iso(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let day = days_from_civil(
        s[..4].parse().ok()?,
        s[5..7].parse().ok()?,
        s[8..10].parse().ok()?,
    );
    let mut t = (day * 86_400) as f64;
    let rest = &s[10..];
    if rest.is_empty() {
        return Some(t);
    }
    let rest = rest.strip_prefix(['T', 't', ' '])?;
    if rest.as_bytes().get(2) != Some(&b':') {
        return None;
    }
    let h: f64 = rest.get(..2)?.parse().ok()?;
    let m: f64 = rest.get(3..5)?.parse().ok()?;
    t += h * 3600.0 + m * 60.0;
    let mut tz = &rest[5..];
    if let Some(sec) = tz.strip_prefix(':') {
        let end = sec
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(sec.len());
        t += sec[..end].parse::<f64>().ok()?;
        tz = &sec[end..];
    }
    let offset = match tz {
        "" | "Z" | "z" => 0.0,
        _ => {
            let sign = match tz.as_bytes()[0] {
                b'+' => 1.0,
                b'-' => -1.0,
                _ => return None,
            };
            let hm = tz[1..].replace(':', "");
            let oh: f64 = hm.get(..2)?.parse().ok()?;
            let om: f64 = hm.get(2..4).map_or(Some(0.0), |x| x.parse().ok())?;
            sign * (oh * 3600.0 + om * 60.0)
        }
    };
    Some(t - offset)
}

/// "2026-12-06 10:04:05 UTC".
pub fn utc(secs: f64) -> String {
    let s = secs.floor() as i64;
    let (days, rem) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::model::evaluate;
    use crate::dash::spec::Dashboard;
    use serde_json::json;

    fn panel(body: &str) -> Panel {
        let text = format!(
            "title = \"Jobs\"\n[[source]]\nid = \"s\"\ncommand = [\"x\"]\ntool = \"list\"\n[[panel]]\ntitle = \"Jobs\"\nsource = \"s\"\n{body}"
        );
        Dashboard::parse(&text).unwrap().panels.remove(0)
    }

    fn items(body: &str, data: Value) -> Vec<Item> {
        let result = json!({"content": [], "structuredContent": data});
        match evaluate(&panel(body), Some(&result)).unwrap() {
            PanelData::Motion(items) => items,
            other => panic!("{other:?}"),
        }
    }

    fn data() -> Value {
        json!({
            "jobs": [
                {"name": "build", "done": 132, "total": 200, "state": "running", "seen": "2026-12-06T10:04:05Z"},
                {"name": "test", "done": 40, "total": 40, "state": "done", "seen": 1_796_551_445_000_i64},
                {"name": "deploy", "done": 0, "total": 10, "state": "queued", "seen": 90}
            ],
            "cpu": 0.34,
            "backlog": 42, "per_sec": 3.5,
            "sync": {"sent": 1.2, "got": 2.8, "size": 3.5}
        })
    }

    #[test]
    fn progress_is_one_item_per_row_or_one_reduced() {
        let per_row = items(
            "kind = \"progress\"\nlabel = \"jobs[].name\"\nvalue = \"jobs[].done\"\nmax = \"jobs[].total\"",
            data(),
        );
        assert_eq!(per_row.len(), 3);
        assert_eq!(per_row[0].caption, "build · 132 of 200 · 66%");
        assert_eq!(per_row[1].row["name"], "test");
        let whole = items(
            "kind = \"progress\"\nvalue = \"jobs[].done\"\nmax = \"jobs[].total\"\nagg = \"sum\"",
            data(),
        );
        assert_eq!(whole.len(), 1);
        assert_eq!(whole[0].caption, "Jobs · 172 of 250 · 69%");
        let fraction = items("kind = \"meter\"\nvalue = \"cpu\"", data());
        assert_eq!((fraction[0].value, fraction[0].max), (Some(0.34), Some(1.0)));
        assert_eq!(fraction[0].caption, "Jobs · 34%");
    }

    #[test]
    fn states_times_rates_and_directions() {
        let st = items("kind = \"status\"\nlabel = \"jobs[].name\"\nvalue = \"jobs[].state\"", data());
        assert_eq!(st.iter().map(|i| i.state.as_str()).collect::<Vec<_>>(), ["running", "done", "queued"]);
        assert_eq!(st[2].caption, "deploy · queued");
        let hb = items("kind = \"heartbeat\"\nlabel = \"jobs[].name\"\nvalue = \"jobs[].seen\"\nstale = \"5m\"", data());
        assert_eq!(hb[0].value, Some(1_796_551_445.0));
        assert_eq!(hb[0].caption, "build · last ping 2026-12-06 10:04:05 UTC");
        assert_eq!(hb[1].value, Some(1_796_551_445.0), "milliseconds");
        assert_eq!((hb[2].value, hb[2].other), (None, Some(90.0)), "an age in seconds");
        let q = items("kind = \"queue\"\nvalue = \"backlog\"\nrate = \"per_sec\"\nmax = 12", data());
        assert_eq!((q[0].value, q[0].other, q[0].max), (Some(42.0), Some(3.5), Some(12.0)));
        assert_eq!(q[0].caption, "Jobs · 42 queued · 3.5/s");
        let t = items("kind = \"transfer\"\nup = \"sync.sent\"\ndown = \"sync.got\"\nmax = \"sync.size\"", data());
        assert_eq!((t[0].value, t[0].other, t[0].max), (Some(1.2), Some(2.8), Some(3.5)));
        assert_eq!(t[0].caption, "Jobs · up 1.2 of 3.5 · down 2.8 of 3.5");
        let cd = items("kind = \"countdown\"\nvalue = \"jobs[0].seen\"\nmax = \"25m\"", data());
        assert_eq!(cd[0].max, Some(1500.0), "a duration for the whole span");
    }

    #[test]
    fn level_keeps_the_latest_samples() {
        let v = json!({"samples": [1, 2, 3, 4, 5, 6]});
        let l = items("kind = \"level\"\nvalue = \"samples[]\"\nlimit = 4", v);
        assert_eq!(l.iter().map(|i| i.value.unwrap()).collect::<Vec<_>>(), [3.0, 4.0, 5.0, 6.0]);
    }

    #[test]
    fn iso_times_and_utc_round_trip() {
        assert_eq!(parse_iso("1970-01-01"), Some(0.0));
        assert_eq!(parse_iso("2026-12-06T10:04:05Z"), Some(1_796_551_445.0));
        assert_eq!(parse_iso("2026-12-06T15:34:05+05:30"), Some(1_796_551_445.0));
        assert_eq!(parse_iso("2026-12-06 10:04"), Some(1_796_551_440.0));
        assert_eq!(parse_iso("2026-12-06T10:04:05.5-0100"), Some(1_796_555_045.5));
        assert_eq!(parse_iso("next tuesday"), None);
        assert_eq!(utc(1_796_551_445.0), "2026-12-06 10:04:05 UTC");
        assert_eq!(utc(951_782_400.0), "2000-02-29 00:00:00 UTC");
    }

    #[test]
    fn toggles_read_on_and_off_and_say_what_a_flip_sets() {
        let flags = json!({"flags": [
            {"name": "a", "on": true}, {"name": "b", "on": "disabled"}, {"name": "c", "on": 0}, {"name": "d", "on": "maybe"}
        ]});
        let it = items("kind = \"toggle\"\nlabel = \"flags[].name\"\nvalue = \"flags[].on\"", flags);
        let got: Vec<(Option<f64>, &str, &str)> =
            it.iter().map(|x| (x.value, x.state.as_str(), x.caption.as_str())).collect();
        assert_eq!(
            got,
            [
                (Some(1.0), "on", "a · on"),
                (Some(0.0), "off", "b · off"),
                (Some(0.0), "off", "c · off"),
                (None, "maybe", "d · maybe (not on or off)"),
            ]
        );
        assert_eq!((it[0].row["to"].clone(), it[0].row["to_word"].clone()), (json!(false), json!("off")));
        assert_eq!(it[1].row["to_word"], json!("on"));
    }

    #[test]
    fn listening_reads_a_level_or_a_word_and_its_time() {
        let body = "kind = \"listening\"\nvalue = \"voice.level\"\nelapsed = \"voice.t\"";
        let rec = items(body, json!({"voice": {"level": 0.42, "t": 75}}));
        assert_eq!((rec[0].state.as_str(), rec[0].value, rec[0].max, rec[0].other), ("recording", Some(0.42), Some(1.0), Some(75.0)));
        assert_eq!(rec[0].caption, "Jobs · recording · level 42% · 75s at the fetch");
        let pct = items(body, json!({"voice": {"level": 64, "t": "2m"}}));
        assert_eq!((pct[0].max, pct[0].other), (Some(100.0), Some(120.0)));
        let since = items(body, json!({"voice": {"level": true, "t": "2026-12-06T10:04:05Z"}}));
        assert_eq!((since[0].state.as_str(), since[0].value), ("recording", None));
        assert_eq!(since[0].caption, "Jobs · recording · since 2026-12-06 10:04:05 UTC");
        let idle = items(body, json!({"voice": {"level": null, "t": 90}}));
        assert_eq!((idle[0].state.as_str(), idle[0].value), ("idle", None));
    }

}
