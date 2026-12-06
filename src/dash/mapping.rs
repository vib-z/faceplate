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
                    other => bail!(
                        "unknown transform {other:?} in {s:?}: use date, day, weekday, month or len"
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

/// Numbers, and strings that hold one ("12", "1,204.5").
pub fn to_number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', "").parse().ok(),
        _ => None,
    }
}

fn ymd(s: &str) -> Option<(i32, u32, u32)> {
    let d = s.get(..10)?;
    let b = d.as_bytes();
    if b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    Some((
        d[..4].parse().ok()?,
        d[5..7].parse().ok()?,
        d[8..10].parse().ok()?,
    ))
}

fn weekday(y: i32, m: u32, d: u32) -> &'static str {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let w =
        (y + y / 4 - y / 100 + y / 400 + T[(m as usize).clamp(1, 12) - 1] + d as i32).rem_euclid(7);
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][w as usize]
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
        Transform::Len => unreachable!(),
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

fn group(int: u64) -> String {
    let s = int.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn fixed(n: f64, decimals: usize, trim: bool) -> String {
    let s = format!("{:.*}", decimals, n.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = group(int.parse().unwrap_or(0));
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
    let body = match f.format {
        Format::Number => fixed(n, 2, true),
        Format::Int => fixed(n.round(), 0, true),
        Format::Money => fixed(n, 2, false),
        Format::Percent => format!("{}%", fixed(n, 1, true)),
        Format::Compact => {
            let a = n.abs();
            match [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "k")]
                .iter()
                .find(|(t, _)| a >= *t)
            {
                Some((t, unit)) => format!("{}{unit}", fixed(a / t, 1, true)),
                None => fixed(a, 1, true),
            }
        }
    };
    let prefix = f.prefix.clone().unwrap_or_else(|| {
        if f.format == Format::Money {
            "$".into()
        } else {
            String::new()
        }
    });
    let sign = if n < 0.0 && body.chars().any(|c| c.is_ascii_digit() && c != '0') {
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

/// What a panel's paths read: `structuredContent`, else the text content
/// parsed as JSON when it is JSON (as `render` does), else the text itself.
pub fn data_root(result: &Value) -> Value {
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
        many => Value::Array(many.iter().map(|t| parse(t)).collect()),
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
}
