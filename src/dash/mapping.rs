//! The mapping language: paths into a tool result, aggregation, number
//! formats, and the evaluation of one panel into the data it draws. Pure.
//!
//! A path is keys joined by dots; `[]` walks every item of an array and `[N]`
//! takes one (`data[].customer.name`, `threads[].messages[0].subject`). The
//! first `[]` of a panel's paths marks its rows: every path in the panel walks
//! the same rows. `a ?? b` takes the first that has a value; `| day` and the
//! other transforms change the value after that.

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Key(String),
    Each,
    Index(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    /// "2026-12-07T09:30:00Z" -> "2026-12-07"
    Date,
    /// -> "Mon 7 Dec"
    Day,
    /// -> "Mon"
    Weekday,
    /// -> "2026-12"
    Month,
    /// length of a string or array
    Len,
    /// "2026-12-07T09:30:00Z" or epoch -> "09:30" (as written, or UTC)
    Time,
    /// "2026-12-07T09:30:00Z" -> "09" (the hour as written; epochs in UTC)
    Hour,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub alts: Vec<Path>,
    /// A literal after the last `??` (`count ?? 0`): used when no path matches.
    pub fallback: Option<Value>,
    pub transforms: Vec<Transform>,
    pub src: String,
}

impl Path {
    pub fn parse(s: &str) -> Result<Path> {
        let s = s.trim();
        if s.is_empty() {
            bail!("empty path");
        }
        let mut steps = vec![];
        for (i, part) in s.split('.').enumerate() {
            let (name, mut rest) = match part.find('[') {
                Some(b) => (&part[..b], &part[b..]),
                None => (part, ""),
            };
            if name.is_empty() && !(i == 0 && !rest.is_empty()) {
                bail!("empty key in path {s:?}");
            }
            if name.contains(|c: char| c == ']' || c.is_whitespace()) {
                bail!("bad key {name:?} in path {s:?}");
            }
            if !name.is_empty() {
                steps.push(Step::Key(name.to_string()));
            }
            while !rest.is_empty() {
                let close = rest
                    .find(']')
                    .with_context(|| format!("unclosed [ in path {s:?}"))?;
                if !rest.starts_with('[') {
                    bail!("unexpected {rest:?} in path {s:?}");
                }
                let inner = rest[1..close].trim();
                steps.push(if inner.is_empty() {
                    Step::Each
                } else {
                    Step::Index(
                        inner
                            .parse()
                            .with_context(|| format!("[{inner}] is not an index in {s:?}"))?,
                    )
                });
                rest = &rest[close + 1..];
            }
        }
        Ok(Path { steps })
    }

    /// The steps up to and including the first `[]`: the panel's rows.
    pub fn rows_prefix(&self) -> Option<&[Step]> {
        let i = self.steps.iter().position(|s| *s == Step::Each)?;
        Some(&self.steps[..=i])
    }
}

impl Expr {
    pub fn parse(s: &str) -> Result<Expr> {
        let mut parts = s.split('|');
        let mut alts: Vec<&str> = parts.next().unwrap_or("").split("??").collect();
        let literal = |t: &str| {
            let t = t.trim();
            (t.starts_with('"') || t.parse::<f64>().is_ok())
                .then(|| serde_json::from_str::<Value>(t).ok())
                .flatten()
        };
        let fallback = match alts.as_slice() {
            [.., last] if alts.len() > 1 => literal(last),
            _ => None,
        };
        if fallback.is_some() {
            alts.pop();
        }
        let alts = alts
            .into_iter()
            .map(Path::parse)
            .collect::<Result<Vec<_>>>()?;
        let transforms = parts
            .map(|t| {
                Ok(match t.trim() {
                    "date" => Transform::Date,
                    "day" => Transform::Day,
                    "weekday" => Transform::Weekday,
                    "month" => Transform::Month,
                    "len" => Transform::Len,
                    "time" => Transform::Time,
                    "hour" => Transform::Hour,
                    other => bail!(
                        "unknown transform {other:?} in {s:?}: use date, day, weekday, month, time, hour or len"
                    ),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let e = Expr {
            alts,
            fallback,
            transforms,
            src: s.trim().to_string(),
        };
        let first = e.prefix();
        if e.alts.iter().any(|a| a.rows_prefix() != first.as_deref()) {
            bail!(
                "every alternative in {s:?} must walk the same rows (the same path up to its first [])"
            );
        }
        Ok(e)
    }

    pub fn prefix(&self) -> Option<Vec<Step>> {
        self.alts[0].rows_prefix().map(<[Step]>::to_vec)
    }

    /// The value for one row (`skip` = the length of the rows prefix), or for
    /// the whole result when the panel has no rows. Null when nothing matches.
    pub fn at(&self, row: &Value, skip: usize) -> Value {
        let mut found = Value::Null;
        for alt in &self.alts {
            let rest = alt.steps.get(skip..).unwrap_or(&[]);
            let mut out = vec![];
            walk(rest, row, &mut out);
            let v = if rest.contains(&Step::Each) {
                if out.is_empty() {
                    Value::Null
                } else {
                    Value::Array(out.into_iter().cloned().collect())
                }
            } else {
                out.first().map_or(Value::Null, |v| (*v).clone())
            };
            if !v.is_null() {
                found = v;
                break;
            }
        }
        if found.is_null() {
            found = self.fallback.clone().unwrap_or(Value::Null);
        }
        self.transforms.iter().fold(found, |v, t| transform(*t, v))
    }

    /// The path ends at the rows themselves (`threads[]`): its values are rows.
    pub fn is_rows(&self, skip: usize) -> bool {
        self.alts.iter().all(|a| a.steps.len() == skip)
    }
}

pub fn walk<'a>(steps: &[Step], v: &'a Value, out: &mut Vec<&'a Value>) {
    match steps.split_first() {
        None => out.push(v),
        Some((Step::Key(k), rest)) => {
            if let Some(x) = v.get(k) {
                walk(rest, x, out)
            }
        }
        Some((Step::Index(i), rest)) => {
            if let Some(x) = v.get(*i) {
                walk(rest, x, out)
            }
        }
        Some((Step::Each, rest)) => {
            for x in v.as_array().into_iter().flatten() {
                walk(rest, x, out)
            }
        }
    }
}

/// Why a path finds nothing: the first step that fails and what is there instead.
pub fn hint(path: &Path, root: &Value) -> String {
    let mut v = root;
    let mut at = String::from("the result");
    for step in &path.steps {
        let next = match step {
            Step::Key(k) => v.get(k),
            Step::Index(i) => v.get(*i),
            Step::Each => v.as_array().and_then(|a| a.first()),
        };
        match next {
            Some(n) => {
                v = n;
                at = match step {
                    Step::Key(k) if at == "the result" => k.clone(),
                    Step::Key(k) => format!("{at}.{k}"),
                    Step::Index(i) => format!("{at}[{i}]"),
                    Step::Each => format!("{at}[]"),
                };
            }
            None => {
                let what = match step {
                    Step::Key(k) => format!("no key {k:?}"),
                    Step::Index(i) => format!("no item [{i}]"),
                    Step::Each => "no items to walk with []".to_string(),
                };
                let there = match v {
                    Value::Object(o) => format!(
                        "keys there: {}",
                        o.keys().take(20).cloned().collect::<Vec<_>>().join(", ")
                    ),
                    Value::Array(a) => format!("an array of {} items", a.len()),
                    Value::String(_) => "a string".into(),
                    Value::Number(_) => "a number".into(),
                    Value::Bool(_) => "a boolean".into(),
                    Value::Null => "null".into(),
                };
                return format!("{at} has {what} ({there})");
            }
        }
    }
    format!("{at} matched")
}

// ---------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------

/// Numbers, and strings that hold one ("12", "1,204.5", "1.27%"). A comma
/// is a thousands separator only, in groups of three: "2,5" (a decimal
/// comma) is no number rather than 25. "NaN" and "inf" parse, so callers
/// can say a value is not finite.
pub fn to_number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => number_text(s).and_then(|t| t.parse().ok()),
        _ => None,
    }
}

/// A string's number as plain digits, its separators checked and gone.
pub fn number_text(s: &str) -> Option<String> {
    let t = s.trim().trim_end_matches('%');
    if !t.contains(',') {
        return Some(t.to_string());
    }
    // Grouped: the mantissa's whole part is digits in threes after a lead
    // of one to three; the fraction and the exponent have no commas.
    let mantissa = t.split(['e', 'E']).next().unwrap_or(t);
    let rest = &t[mantissa.len()..];
    let (whole, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let mut groups = whole.trim_start_matches(['-', '+']).split(',');
    let first = groups.next().unwrap_or("");
    let digits = |g: &str| g.bytes().all(|b| b.is_ascii_digit());
    let ok = (1..=3).contains(&first.len()) && digits(first) && groups.all(|g| g.len() == 3 && digits(g));
    (ok && !frac.contains(',') && !rest.contains(',')).then(|| t.replace(',', ""))
}

fn ymd(s: &str) -> Option<(i32, u32, u32)> {
    let d = s.get(..10)?;
    let b = d.as_bytes();
    if b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, m, day) = (d[..4].parse().ok()?, d[5..7].parse().ok()?, d[8..10].parse().ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&day)).then_some((y, m, day))
}

/// A date with a time after it: "2026-12-07T09:30" or "2026-12-07 09:30".
fn stamp(s: &str) -> bool {
    ymd(s).is_some() && matches!(s.as_bytes().get(10), Some(b'T' | b' '))
}

/// Two ASCII digits at `at` below `max`, by checked access: data can hold
/// a wide character anywhere.
fn two_digits(s: &str, at: usize, max: u32) -> Option<u32> {
    let p = s.get(at..at + 2)?;
    p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok()).flatten().filter(|n| *n < max)
}

/// The first second of year 10000: later epochs are not dates.
const EPOCH_END: f64 = 253_402_300_800.0;

fn weekday(y: i32, m: u32, d: u32) -> &'static str {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let w =
        (y + y / 4 - y / 100 + y / 400 + T[(m as usize).clamp(1, 12) - 1] + d as i32).rem_euclid(7);
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][w as usize]
}

/// UTC calendar date of a Unix time in seconds (from `epoch_secs`).
fn epoch_date(secs: f64) -> String {
    // Howard Hinnant's civil_from_days.
    let z = (secs / 86_400.0).floor() as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn transform(t: Transform, v: Value) -> Value {
    if t == Transform::Len {
        return match &v {
            Value::String(s) => Value::from(s.chars().count()),
            Value::Array(a) => Value::from(a.len()),
            Value::Object(o) => Value::from(o.len()),
            _ => Value::Null,
        };
    }
    // Epoch numbers (seconds, or milliseconds past 1e11) read in UTC. One too
    // large to be a date is a missing value, never a cast that overflows.
    let secs = v.as_f64().filter(|n| *n > 1e9).map(|n| if n > 1e11 { n / 1000.0 } else { n });
    if secs.is_some_and(|s| s >= EPOCH_END) {
        return Value::Null;
    }
    if t == Transform::Time {
        if let Some(secs) = secs {
            let secs = secs.floor() as i64;
            return Value::String(format!("{:02}:{:02}", secs.rem_euclid(86_400) / 3600, secs.rem_euclid(3600) / 60));
        }
        // A timestamp's time as written; a malformed one is missing. Other
        // words pass through ("all day").
        return match v.as_str() {
            Some(s) if stamp(s) => match (two_digits(s, 11, 24), s.as_bytes().get(13), two_digits(s, 14, 60)) {
                (Some(h), Some(b':'), Some(m)) => Value::String(format!("{h:02}:{m:02}")),
                _ => Value::Null,
            },
            _ => v,
        };
    }
    if t == Transform::Hour {
        if let Some(secs) = secs {
            return Value::String(format!("{:02}", (secs / 3600.0).floor().rem_euclid(24.0) as u8));
        }
        return match v.as_str() {
            Some(s) if stamp(s) => two_digits(s, 11, 24).map_or(Value::Null, |h| Value::String(format!("{h:02}"))),
            _ => v,
        };
    }
    let v = match secs {
        Some(secs) => Value::String(epoch_date(secs)),
        None => v,
    };
    let Some(s) = v.as_str() else { return v };
    let Some((y, m, d)) = ymd(s) else { return v };
    Value::String(match t {
        Transform::Date => s[..10].to_string(),
        Transform::Day => format!(
            "{} {d} {}",
            weekday(y, m, d),
            MONTHS[(m as usize).clamp(1, 12) - 1]
        ),
        Transform::Weekday => weekday(y, m, d).to_string(),
        Transform::Month => s[..7].to_string(),
        Transform::Len | Transform::Time | Transform::Hour => unreachable!(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Agg {
    Sum,
    Count,
    Avg,
    Min,
    Max,
    First,
    Last,
}

pub fn aggregate(agg: Agg, values: &[Value]) -> Option<Value> {
    let nums = || values.iter().filter_map(to_number);
    let n = |x: f64| serde_json::Number::from_f64(x).map(Value::Number);
    match agg {
        Agg::Count => Some(Value::from(values.len())),
        Agg::First => values.first().cloned(),
        Agg::Last => values.last().cloned(),
        Agg::Sum => nums().reduce(|a, b| a + b).and_then(n),
        Agg::Avg => {
            let all: Vec<f64> = nums().collect();
            (!all.is_empty())
                .then(|| all.iter().sum::<f64>() / all.len() as f64)
                .and_then(n)
        }
        Agg::Min => nums().reduce(f64::min).and_then(n),
        Agg::Max => nums().reduce(f64::max).and_then(n),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// 1,234.5
    #[default]
    Number,
    /// 1,235
    Int,
    /// 1.2k, 3.4M
    Compact,
    /// $1,234.50 (prefix sets the symbol)
    Money,
    /// 42% (the value as given), 42.5%
    Percent,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NumFmt {
    pub format: Format,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
}

/// "1234567" -> "1,234,567", on the digits as written: no integer to overflow.
fn group(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn fixed(n: f64, decimals: usize, trim: bool) -> String {
    let s = format!("{:.*}", decimals, n.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = group(int);
    let frac = if trim {
        frac.trim_end_matches('0')
    } else {
        frac
    };
    if !frac.is_empty() {
        out.push('.');
        out.push_str(frac);
    }
    out
}

pub fn fmt_num(n: f64, f: &NumFmt) -> String {
    if n.is_nan() {
        return "—".into();
    }
    let a = n.abs();
    // Past 1e15 an f64 has no exact digits left to group: 1e30 reads 1.0e30.
    let body = if a >= 1e15 {
        let s = if a.is_infinite() { "∞".to_string() } else { format!("{a:.1e}") };
        if f.format == Format::Percent { format!("{s}%") } else { s }
    } else {
        match f.format {
            Format::Number => fixed(n, 2, true),
            Format::Int => fixed(n.round(), 0, true),
            Format::Money => fixed(n, 2, false),
            Format::Percent => format!("{}%", fixed(n, 1, true)),
            Format::Compact => {
                match [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "k")]
                    .iter()
                    .find(|(t, _)| a >= *t)
                {
                    Some((t, unit)) => format!("{}{unit}", fixed(a / t, 1, true)),
                    None => fixed(a, 1, true),
                }
            }
        }
    };
    // Too small for its places, a number is not zero: 1e-308 reads 1.0e-308.
    // An integer format asked for the rounding.
    let zero = !body.chars().any(|c| c.is_ascii_digit() && c != '0');
    let body = if zero && a > 0.0 && f.format != Format::Int {
        let s = format!("{a:.1e}");
        if f.format == Format::Percent { format!("{s}%") } else { s }
    } else {
        body
    };
    let prefix = f.prefix.clone().unwrap_or_else(|| {
        if f.format == Format::Money {
            "$".into()
        } else {
            String::new()
        }
    });
    let sign = if n < 0.0 && (a.is_infinite() || body.chars().any(|c| c.is_ascii_digit() && c != '0')) {
        "-"
    } else {
        ""
    };
    format!("{sign}{prefix}{body}{}", f.suffix.as_deref().unwrap_or(""))
}

/// A cell or label: strings as they are, numbers formatted, objects by name.
pub fn display(v: &Value, f: &NumFmt) -> String {
    let s = match v {
        Value::Null => "—".to_string(),
        Value::Bool(b) => if *b { "yes" } else { "no" }.to_string(),
        Value::Number(_) => fmt_num(to_number(v).unwrap_or(0.0), f),
        // A number sent as a string ("1374") takes a format the spec asked for.
        Value::String(s) if *f != NumFmt::default() => match to_number(v) {
            Some(n) if n.is_finite() => fmt_num(n, f),
            _ => s.clone(),
        },
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| display(x, f))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(o) => ["name", "title", "displayName", "summary", "email", "id"]
            .iter()
            .find_map(|k| o.get(*k).and_then(Value::as_str))
            .map_or_else(|| "{…}".to_string(), str::to_string),
    };
    crate::translate::clean(&s).replace('\n', " ")
}

#[cfg(test)]
thread_local! {
    /// How many results `data_root` parsed, for the refresh test.
    pub static PARSED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What a panel's paths read: `structuredContent`, else the text content
/// parsed as JSON when it is JSON (as `render` does), else the text itself.
pub fn data_root(result: &Value) -> Value {
    #[cfg(test)]
    PARSED.with(|n| n.set(n.get() + 1));
    let mut v = raw_root(result);
    text_tables(&mut v);
    v
}

/// `data_root`, parsed once a result: a refresh evaluates every panel, and
/// every range window, over the same result. The last few results stay.
// ponytail: four results, FIFO; a board refreshing more sources at once re-parses.
pub fn shared_root(result: &Value) -> std::rc::Rc<Value> {
    use std::{cell::RefCell, collections::VecDeque, rc::Rc};
    thread_local! {
        static ROOTS: RefCell<VecDeque<(Value, Rc<Value>)>> = const { RefCell::new(VecDeque::new()) };
    }
    ROOTS.with(|roots| {
        let mut roots = roots.borrow_mut();
        if let Some((_, root)) = roots.iter().find(|(raw, _)| raw == result) {
            return root.clone();
        }
        let root = Rc::new(data_root(result));
        if roots.len() == 4 {
            roots.pop_front();
        }
        roots.push_back((result.clone(), root.clone()));
        root
    })
}

/// Text tables some servers send ("day|views\n2026-12-01|40", or Markdown
/// pipes) become arrays of row objects, so `results[].views` walks them.
fn text_tables(v: &mut Value) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(text_tables),
        Value::Object(o) => o.values_mut().for_each(text_tables),
        Value::String(s) => {
            // Some servers nest JSON as a string inside their JSON (Meta Ads
            // sends "ad_entities": "[{...}]"): walk into it like any JSON.
            if let Some(mut inner) = crate::translate::parse_json(s) {
                text_tables(&mut inner);
                *v = inner;
            } else if let Some(rows) = parse_text_table(s) {
                *v = Value::Array(rows);
            }
        }
        _ => {}
    }
}

fn parse_text_table(s: &str) -> Option<Vec<Value>> {
    let cells = |l: &str| -> Vec<String> {
        let l = l.trim();
        let l = l.strip_prefix('|').unwrap_or(l);
        let l = l.strip_suffix('|').unwrap_or(l);
        l.split('|').map(|c| c.trim().to_string()).collect()
    };
    let mut lines = s.lines().filter(|l| !l.trim().is_empty());
    let head = cells(lines.next()?);
    if head.len() < 2 || head.iter().any(|h| h.is_empty() || h.contains(' ')) {
        return None;
    }
    let mut rows = vec![];
    for l in lines {
        let c = cells(l);
        if c.len() != head.len() {
            return None;
        }
        if c.iter().all(|x| !x.is_empty() && x.chars().all(|ch| matches!(ch, '-' | ':'))) {
            continue; // Markdown's |---|---| rule
        }
        let row = head.iter().zip(c).map(|(h, x)| {
            let n = x.parse::<f64>().ok().filter(|n| n.is_finite());
            (h.clone(), n.map_or(Value::String(x), Value::from))
        });
        rows.push(Value::Object(row.collect()));
    }
    (!rows.is_empty()).then_some(rows)
}

fn raw_root(result: &Value) -> Value {
    if let Some(s) = result.get("structuredContent").filter(|s| !s.is_null()) {
        return s.clone();
    }
    let Some(content) = result.get("content").and_then(Value::as_array) else {
        return result.clone();
    };
    let texts: Vec<&str> = content
        .iter()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect();
    let parse =
        |t: &str| crate::translate::parse_json(t).unwrap_or_else(|| Value::String(t.into()));
    match texts.as_slice() {
        [] => Value::Null,
        [one] => parse(one),
        many => {
            // Servers often follow the data with a note in prose: when one
            // block holds JSON, that block is the data.
            let all: Vec<Value> = many.iter().map(|t| parse(t)).collect();
            let json: Vec<&Value> = all.iter().filter(|v| v.is_object() || v.is_array()).collect();
            match json.as_slice() {
                [one] => (*one).clone(),
                _ => Value::Array(all),
            }
        }
    }
}

/// The text of an error result, for the panel.
pub fn error_text(result: &Value) -> Option<String> {
    (result["isError"] == true).then(|| {
        let t = result["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let t = crate::translate::clean(&t).replace('\n', " ");
        let t: String = t.chars().take(300).collect();
        if t.is_empty() {
            "the tool returned an error".to_string()
        } else {
            format!("the tool returned an error: {t}")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Verify round, new finding 4: "1,2e3" read as 12,000.
    #[test]
    fn grouped_text_is_digits_in_threes_and_the_exponent_stands_apart() {
        let n = |s: &str| to_number(&json!(s));
        assert_eq!(n("1,2e3"), None);
        assert_eq!(n("1,2E3"), None);
        assert_eq!(n("1,23e"), None);
        assert_eq!(n("1,234e3"), Some(1_234_000.0));
        assert_eq!(n("-1,234.5e-1"), Some(-123.45));
        assert_eq!(n("1,234,567"), Some(1_234_567.0));
        assert_eq!(n("1,234.56%"), Some(1234.56));
        assert_eq!(n("1e3"), Some(1000.0));
        assert_eq!(n("2,5"), None);
        assert_eq!(n("1,234e1,000"), None);
        assert_eq!(n("1,234.5,6"), None);
    }

    fn fixture() -> Value {
        json!({"data": [
            {"amount": 1200, "status": "paid", "customer": {"name": "Ana"}, "created": "2026-12-07T09:00:00Z"},
            {"amount": "300.5", "status": "open", "customer": {"name": "Raj"}, "created": "2026-12-07T15:00:00Z"},
            {"amount": 99, "status": "paid", "customer": {"name": "Sam"}, "day": "2026-12-08"},
            {"status": "void", "customer": null}
        ], "total": 4, "tags": ["a", "b"]})
    }

    #[test]
    fn paths_parse_and_walk() {
        let p = Path::parse("data[].customer.name").unwrap();
        assert_eq!(
            p.steps,
            [
                Step::Key("data".into()),
                Step::Each,
                Step::Key("customer".into()),
                Step::Key("name".into())
            ]
        );
        assert_eq!(p.rows_prefix().unwrap().len(), 2);
        assert_eq!(Path::parse("[]").unwrap().steps, [Step::Each]);
        assert_eq!(
            Path::parse("a[0][]").unwrap().steps,
            [Step::Key("a".into()), Step::Index(0), Step::Each]
        );
        for bad in ["", "a..b", "a[x]", "a[", "a]b", "a b"] {
            assert!(Path::parse(bad).is_err(), "{bad:?}");
        }
        let root = fixture();
        let mut out = vec![];
        walk(
            &Path::parse("data[].customer.name").unwrap().steps,
            &root,
            &mut out,
        );
        assert_eq!(out, [&json!("Ana"), &json!("Raj"), &json!("Sam")]);
    }

    #[test]
    fn expressions_per_row_with_fallback_and_transforms() {
        let root = fixture();
        let e = Expr::parse("data[].created ?? data[].day | day").unwrap();
        let skip = e.prefix().unwrap().len();
        let mut rows = vec![];
        walk(&e.prefix().unwrap(), &root, &mut rows);
        let got: Vec<Value> = rows.iter().map(|r| e.at(r, skip)).collect();
        assert_eq!(
            got,
            [
                json!("Mon 7 Dec"),
                json!("Mon 7 Dec"),
                json!("Tue 8 Dec"),
                Value::Null
            ]
        );
        assert_eq!(Expr::parse("total").unwrap().at(&root, 0), json!(4));
        assert_eq!(Expr::parse("tags | len").unwrap().at(&root, 0), json!(2));
        assert_eq!(
            Expr::parse("data[0].created | month").unwrap().at(&root, 0),
            json!("2026-12")
        );
        assert_eq!(
            Expr::parse("data[0].created | weekday")
                .unwrap()
                .at(&root, 0),
            json!("Mon")
        );
        assert_eq!(Expr::parse("missing ?? 0").unwrap().at(&root, 0), json!(0));
        assert_eq!(Expr::parse("total ?? 0").unwrap().at(&root, 0), json!(4));
        assert_eq!(
            Expr::parse("missing ?? \"none\"").unwrap().at(&root, 0),
            json!("none")
        );
        assert!(Expr::parse("a | shout").is_err());
        assert!(
            Expr::parse("a[].x ?? b[].x").is_err(),
            "alternatives must share rows"
        );
        assert!(Expr::parse("data[]").unwrap().is_rows(2));
    }

    #[test]
    fn aggregation() {
        let vals = [json!(1200), json!("300.5"), json!(99), json!("n/a")];
        assert_eq!(aggregate(Agg::Sum, &vals), Some(json!(1599.5)));
        assert_eq!(aggregate(Agg::Count, &vals), Some(json!(4)));
        assert_eq!(
            aggregate(Agg::Avg, &vals[..3]),
            Some(json!(533.1666666666666))
        );
        assert_eq!(aggregate(Agg::Min, &vals), Some(json!(99.0)));
        assert_eq!(aggregate(Agg::Max, &vals), Some(json!(1200.0)));
        assert_eq!(aggregate(Agg::First, &vals), Some(json!(1200)));
        assert_eq!(aggregate(Agg::Last, &vals), Some(json!("n/a")));
        assert_eq!(aggregate(Agg::Sum, &[json!("x")]), None);
    }

    #[test]
    fn number_formats() {
        let f = |format, n| {
            fmt_num(
                n,
                &NumFmt {
                    format,
                    ..Default::default()
                },
            )
        };
        assert_eq!(f(Format::Number, 1234567.891), "1,234,567.89");
        assert_eq!(f(Format::Number, 12.0), "12");
        assert_eq!(f(Format::Int, 1234.5), "1,235");
        assert_eq!(f(Format::Compact, 15300.0), "15.3k");
        assert_eq!(f(Format::Compact, 2_000_000.0), "2M");
        assert_eq!(f(Format::Money, -1234.5), "-$1,234.50");
        assert_eq!(f(Format::Percent, 42.26), "42.3%");
        let gbp = NumFmt {
            format: Format::Money,
            prefix: Some("£".into()),
            suffix: Some(" /mo".into()),
        };
        assert_eq!(fmt_num(9.5, &gbp), "£9.50 /mo");
        assert_eq!(
            display(&json!({"name": "Ana", "id": 1}), &NumFmt::default()),
            "Ana"
        );
        assert_eq!(display(&json!(["a", 2]), &NumFmt::default()), "a, 2");
        // A number in a string takes an explicit format; without one, or
        // when it is not a number, the string stays as written.
        let money = NumFmt {
            format: Format::Money,
            ..Default::default()
        };
        assert_eq!(display(&json!("1374"), &money), "$1,374.00");
        assert_eq!(display(&json!("n/a"), &money), "n/a");
        assert_eq!(display(&json!("inf"), &money), "inf");
        assert_eq!(display(&json!("007"), &NumFmt::default()), "007");
    }

    #[test]
    fn data_root_reads_structured_then_json_text() {
        let structured = json!({"content": [{"type": "text", "text": "{\"x\":1}"}], "structuredContent": {"x": 2}});
        assert_eq!(data_root(&structured), json!({"x": 2}));
        let text = json!({"content": [{"type": "text", "text": "{\"x\":1}"}]});
        assert_eq!(data_root(&text), json!({"x": 1}));
        let prose = json!({"content": [{"type": "text", "text": "# Hi"}]});
        assert_eq!(data_root(&prose), json!("# Hi"));
        assert_eq!(
            data_root(&json!({"x": 3})),
            json!({"x": 3}),
            "a bare JSON value is the data"
        );
        let err = json!({"isError": true, "content": [{"type": "text", "text": "rate\nlimited"}]});
        assert_eq!(
            error_text(&err).unwrap(),
            "the tool returned an error: rate limited"
        );
    }

    #[test]
    fn hints_name_the_failing_step() {
        let root = fixture();
        let h = hint(&Path::parse("data[].customer.email").unwrap(), &root);
        assert_eq!(h, "data[].customer has no key \"email\" (keys there: name)");
        let h = hint(&Path::parse("items[].x").unwrap(), &root);
        assert!(
            h.starts_with("the result has no key \"items\" (keys there: data, total, tags)"),
            "{h}"
        );
    }

    #[test]
    fn text_tables_epoch_dates_and_a_trailing_note() {
        let r = json!({"content": [
            {"type": "text", "text": "{\"results\": \"day|n\\n2026-12-01|4\\n2026-12-02|5\"}"},
            {"type": "text", "text": "A note after the data."}
        ]});
        let root = data_root(&r);
        assert_eq!(root["results"][1]["day"], "2026-12-02");
        assert_eq!(root["results"][1]["n"], json!(5.0));
        let md = parse_text_table("| a | b |\n|---|---|\n| x | 1 |").unwrap();
        assert_eq!(md, vec![json!({"a": "x", "b": 1.0})]);
        assert!(parse_text_table("not | a table").is_none());
        assert_eq!(epoch_date(1_796_466_796.994), "2026-12-05");
        assert_eq!(transform(Transform::Date, json!(1_796_466_796_994_i64)), json!("2026-12-05"));
        assert_eq!(epoch_date(951_782_400.0), "2000-02-29");
    }

    #[test]
    fn json_inside_a_string_and_percent_strings() {
        let r = json!({"content": [{"type": "text", "text":
            "{\"ad_entities\": \"[{\\\"name\\\": \\\"A\\\", \\\"ctr\\\": \\\"1.27%\\\"}]\"}"}]});
        let root = data_root(&r);
        assert_eq!(root["ad_entities"][0]["name"], "A");
        assert_eq!(to_number(&root["ad_entities"][0]["ctr"]), Some(1.27));
        assert_eq!(to_number(&json!("12%")), Some(12.0));
        assert_eq!(to_number(&json!("%")), None);
    }

    #[test]
    fn time_of_day() {
        let t = |v: Value| transform(Transform::Time, v);
        assert_eq!(t(json!("2026-12-07T09:30:00Z")), json!("09:30"));
        assert_eq!(t(json!(1_796_500_000)), json!("19:46"));
        assert_eq!(t(json!(1_796_500_000_000_i64)), json!("19:46"));
        assert_eq!(t(json!("2026-12-07")), json!("2026-12-07"));
        assert!(Expr::parse("a[].b | time").is_ok());
    }

    /// Review finding 11: a KPI of 1e30 printed "0" (the digits overflowed a
    /// u64). Text and value must agree at every size, in every format.
    #[test]
    fn large_and_odd_numbers_print_what_they_are() {
        let f = |format, n| fmt_num(n, &NumFmt { format, ..Default::default() });
        assert_eq!(f(Format::Number, 1e30), "1.0e30");
        assert_eq!(f(Format::Money, -2.5e20), "-$2.5e20");
        assert_eq!(f(Format::Number, 999_999_999_999_999.0), "999,999,999,999,999");
        assert_eq!(f(Format::Number, f64::NAN), "—");
        assert_eq!(f(Format::Int, f64::INFINITY), "∞");
        assert_eq!(f(Format::Int, f64::NEG_INFINITY), "-∞");
        // Too small for its places is still not zero; Int asked to round.
        assert_eq!(f(Format::Number, 1e-308), "1.0e-308");
        assert_eq!(f(Format::Money, -0.001), "-$1.0e-3");
        assert_eq!(f(Format::Percent, 0.04), "4.0e-2%");
        assert_eq!(f(Format::Compact, 0.04), "4.0e-2");
        assert_eq!(f(Format::Number, 0.004), "4.0e-3");
        assert_eq!(f(Format::Number, 0.005), "0.01");
        assert_eq!(f(Format::Number, -0.0), "0");
        assert_eq!(f(Format::Int, 0.4), "0");
        let back = |s: &str| s.trim_start_matches('-').trim_start_matches('$').trim_end_matches(['%', 'k', 'M', 'B', 'T']).replace(',', "").parse::<f64>().unwrap();
        let unit = |s: &str| match s.chars().last() {
            Some('k') => 1e3, Some('M') => 1e6, Some('B') => 1e9, Some('T') => 1e12, _ => 1.0,
        };
        let mut n = 1.0_f64;
        while n.is_finite() {
            for x in [n, -n, n * 3.7, -n * 3.7].into_iter().filter(|x| x.is_finite()) {
                for format in [Format::Number, Format::Int, Format::Compact, Format::Money, Format::Percent] {
                    let s = f(format, x);
                    let got = back(&s) * unit(&s) * if s.starts_with('-') { -1.0 } else { 1.0 };
                    assert!((got - x).abs() <= x.abs() * 0.05 + 0.5, "{format:?} {x:e} printed {s}");
                }
            }
            n *= 10.0;
        }
    }

    const ALL: [Transform; 7] = [
        Transform::Date,
        Transform::Day,
        Transform::Weekday,
        Transform::Month,
        Transform::Len,
        Transform::Time,
        Transform::Hour,
    ];

    /// Review finding 7: a tool result once crashed `| time` (a wide
    /// character at byte 16) and `| date` (1e30 overflowed the epoch cast).
    /// Malformed timestamps and out-of-range epochs are a missing value.
    #[test]
    fn malformed_times_and_huge_epochs_are_missing_not_a_crash() {
        assert_eq!(transform(Transform::Time, json!("2026-12-06T12:3界")), Value::Null);
        assert_eq!(transform(Transform::Hour, json!("2026-12-06T界")), Value::Null);
        for t in [Transform::Date, Transform::Day, Transform::Weekday, Transform::Month, Transform::Time, Transform::Hour] {
            assert_eq!(transform(t, json!(1e30)), Value::Null, "{t:?} of 1e30");
            assert_eq!(transform(t, json!(f64::MAX)), Value::Null, "{t:?} of f64::MAX");
        }
        // The last millisecond of year 9999 still reads; the next does not.
        assert_eq!(transform(Transform::Date, json!(253_402_300_799_999_i64)), json!("9999-12-31"));
        assert_eq!(transform(Transform::Date, json!(253_402_300_800_000_i64)), Value::Null);
        // Words that are not timestamps pass through, as recipes rely on
        // (`start ?? "all day" | time`).
        assert_eq!(transform(Transform::Time, json!("all day")), json!("all day"));
    }

    /// Every transform over odd inputs: no panic, and the result is the input
    /// unchanged, a missing value, or (for len) a count, never a wrong date.
    #[test]
    fn every_transform_survives_odd_inputs() {
        let base = "2026-12-06T12:34:56Z";
        let mut inputs: Vec<Value> = vec![
            json!(null), json!(true), json!(""), json!(" "), json!("NaN"), json!("inf"), json!("-inf"),
            json!("1e30"), json!("-1"), json!("界"), json!("😀😀😀😀😀😀😀😀😀😀😀😀"), json!("2026-12-0"),
            json!("2026-12-06"), json!("2026-13-45"), json!("0000-00-00T00:00"), json!("-001-01-01"),
            json!([]), json!([1, 2]), json!({}), json!({"a": 1}),
            json!(0), json!(-1), json!(-1e30), json!(1e9), json!(1e9 + 1.0), json!(1e11), json!(1e11 + 1.0),
            json!(2.6e14), json!(1e30), json!(f64::MAX), json!(f64::MIN), json!(f64::MIN_POSITIVE),
            json!(i64::MAX), json!(i64::MIN), json!(u64::MAX),
        ];
        // A wide, an accented and an astral character at every position of a timestamp.
        for wide in ["界", "é", "😀"] {
            for i in 0..=base.len() {
                inputs.push(json!(format!("{}{wide}{}", &base[..i], &base[i..])));
                if i < base.len() {
                    inputs.push(json!(format!("{}{wide}{}", &base[..i], &base[i + 1..])));
                }
            }
        }
        for v in &inputs {
            for t in ALL {
                let out = transform(t, v.clone());
                match (t, &out) {
                    (Transform::Len, _) => assert!(out.is_null() || out.is_u64(), "{t:?} {v} -> {out}"),
                    (_, Value::Null) => {}
                    (_, o) if o == v => {}
                    (Transform::Time, Value::String(s)) => assert!(
                        s.len() == 5 && s.as_bytes()[2] == b':' && s.bytes().filter(u8::is_ascii_digit).count() == 4,
                        "{v} -> {s}"
                    ),
                    (Transform::Hour, Value::String(s)) => {
                        assert!(s.len() == 2 && s.parse::<u8>().is_ok_and(|h| h < 24), "{v} -> {s}")
                    }
                    (_, Value::String(s)) => assert!(!s.is_empty(), "{t:?} {v} -> empty"),
                    _ => panic!("{t:?} {v} -> {out}"),
                }
            }
        }
    }
}
