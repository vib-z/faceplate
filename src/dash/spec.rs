//! A dashboard spec (`~/.config/rex-mcp-view/dashboards/NAME.toml`): parse,
//! validate, and compile paths and colours once, so drawing never re-parses.

use anyhow::{Result, bail};
use ratatui::style::Color;
use serde::Deserialize;
use serde_json::{Value, json};

use super::mapping::{Agg, Expr, Format, NumFmt, Path, Step};
use crate::mcp::Target;
use crate::theme::{ThemeSpec, parse_color};
use crate::views;

fn empty() -> Value {
    json!({})
}

fn default_stale() -> String {
    "30m".into()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub title: String,
    #[serde(default = "default_stale")]
    pub stale_after: String,
    #[serde(default, rename = "source")]
    pub sources: Vec<SourceSpec>,
    #[serde(default, rename = "panel")]
    pub panels: Vec<PanelSpec>,
    #[serde(default, rename = "action")]
    pub actions: Vec<ActionSpec>,
    #[serde(default)]
    pub theme: ThemeSpec,
    /// `motion = false` rests every animation on its still frame.
    pub motion: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSpec {
    pub id: String,
    pub connector: Option<String>,
    pub command: Option<Vec<String>>,
    pub url: Option<String>,
    pub tool: String,
    #[serde(default = "empty")]
    pub args: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Kpi,
    Bar,
    Line,
    Sparkline,
    Table,
    List,
    Text,
    Gauge,
    Pie,
    // Motion kinds, drawn in ui/motion.rs.
    Progress,
    Steps,
    Meter,
    Heartbeat,
    Status,
    Queue,
    Transfer,
    Level,
    Tape,
    Countdown,
    Typewriter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    Small,
    Medium,
    Large,
    Full,
}

impl Size {
    /// Width in twelfths of the screen.
    pub fn span(self) -> u16 {
        match self {
            Size::Small => 3,
            Size::Medium => 4,
            Size::Large => 6,
            Size::Full => 12,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    Desc,
    Asc,
    Label,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ColumnSpec {
    Path(String),
    Full {
        path: String,
        title: Option<String>,
        format: Option<Format>,
        prefix: Option<String>,
        suffix: Option<String>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum MaxSpec {
    Number(f64),
    Path(String),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelSpec {
    pub id: Option<String>,
    pub title: String,
    pub source: Option<String>,
    pub kind: Kind,
    pub value: Option<String>,
    pub label: Option<String>,
    pub group_by: Option<String>,
    pub agg: Option<Agg>,
    #[serde(default)]
    pub columns: Vec<ColumnSpec>,
    pub max: Option<MaxSpec>,
    pub text: Option<String>,
    pub format: Option<Format>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub sort: Option<Sort>,
    pub limit: Option<usize>,
    pub size: Option<Size>,
    pub height: Option<u16>,
    pub color: Option<String>,
    /// Meter and level: a reading at or past `warn` (or `bad`) takes that tone.
    pub warn: Option<f64>,
    pub bad: Option<f64>,
    /// Heartbeat: how old the last ping may be before it is stale ("5m").
    pub stale: Option<String>,
    /// Tape: each item's change.
    pub delta: Option<String>,
    /// Queue: items processed a second.
    pub rate: Option<String>,
    /// Transfer: the two directions.
    pub up: Option<String>,
    pub down: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionSpec {
    pub key: String,
    pub label: String,
    pub connector: Option<String>,
    pub command: Option<Vec<String>>,
    pub url: Option<String>,
    /// Reuse a source's server (connector, command or URL).
    pub source: Option<String>,
    pub tool: String,
    #[serde(default = "empty")]
    pub args: Value,
    /// The panel whose selected row fills `{path}` templates in `args`.
    pub panel: Option<String>,
    pub confirm: Option<String>,
}

// ---------------------------------------------------------------------------
// Compiled
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Via {
    Connector(String),
    Mcp(Target),
}

impl Via {
    pub fn describe(&self, tool: &str) -> String {
        match self {
            Via::Connector(server) => {
                format!("{server} {tool} (claude.ai connector, via claude -p)")
            }
            Via::Mcp(Target::Stdio { command }) => format!("{tool} on {}", command.join(" ")),
            Via::Mcp(Target::Http { url }) => format!("{tool} on {url}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Source {
    pub id: String,
    pub via: Via,
    pub tool: String,
    pub args: Value,
}

#[derive(Debug, Clone)]
pub struct Column {
    pub expr: Expr,
    pub title: String,
    pub fmt: NumFmt,
}

#[derive(Debug, Clone)]
pub enum Max {
    Number(f64),
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub struct Panel {
    pub id: Option<String>,
    pub title: String,
    pub source: Option<usize>,
    pub kind: Kind,
    pub value: Option<Expr>,
    pub label: Option<Expr>,
    pub group_by: Option<Expr>,
    pub agg: Option<Agg>,
    pub columns: Vec<Column>,
    pub max: Option<Max>,
    pub text: Option<String>,
    pub fmt: NumFmt,
    pub sort: Option<Sort>,
    pub limit: Option<usize>,
    pub size: Size,
    pub height: Option<u16>,
    pub color: Option<Color>,
    /// The rows every path of this panel walks (up to the first `[]`).
    pub rows: Option<Vec<Step>>,
    pub warn: Option<f64>,
    pub bad: Option<f64>,
    pub stale_secs: Option<u64>,
    pub delta: Option<Expr>,
    pub rate: Option<Expr>,
    pub up: Option<Expr>,
    pub down: Option<Expr>,
}

#[derive(Debug, Clone)]
pub struct Action {
    pub key: char,
    pub label: String,
    pub via: Via,
    pub tool: String,
    pub args: Value,
    pub panel: Option<usize>,
    pub confirm: String,
}

#[derive(Debug, Clone)]
pub struct Dashboard {
    pub title: String,
    pub stale_after_secs: u64,
    pub sources: Vec<Source>,
    pub panels: Vec<Panel>,
    pub actions: Vec<Action>,
    pub theme: ThemeSpec,
    /// False rests every animation on its still frame (`motion = false`).
    pub motion: bool,
}

/// Keys the dashboard uses itself; actions may not take them.
pub const RESERVED_KEYS: &str = "qrR?jkhl";

fn via(
    what: &str,
    connector: &Option<String>,
    command: &Option<Vec<String>>,
    url: &Option<String>,
) -> Result<Via> {
    Ok(match (connector, command, url) {
        (Some(c), None, None) => Via::Connector(c.clone()),
        (None, Some(cmd), None) if !cmd.is_empty() => Via::Mcp(Target::Stdio {
            command: cmd.clone(),
        }),
        (None, None, Some(u)) => Via::Mcp(Target::Http { url: u.clone() }),
        _ => bail!("{what}: give exactly one of connector, command or url"),
    })
}

fn no_secrets(what: &str, via: &Via, args: &Value) -> Result<()> {
    let mut strings = vec![args.to_string()];
    match via {
        Via::Connector(s) => strings.push(s.clone()),
        Via::Mcp(Target::Stdio { command }) => strings.extend(command.iter().cloned()),
        Via::Mcp(Target::Http { url }) => {
            if views::url_has_userinfo(url) {
                bail!("{what}: the URL has credentials in it; spec files never hold secrets");
            }
            strings.push(url.clone());
        }
    }
    if let Some(s) = strings.iter().find(|s| views::looks_secret(s)) {
        bail!("{what}: {s:?} looks like it holds a secret, and spec files never hold secrets");
    }
    Ok(())
}

/// `{path}` templates in a string, as (start, end, path) byte ranges.
fn templates(s: &str) -> Result<Vec<(usize, usize, Path)>> {
    let mut out = vec![];
    let mut i = 0;
    while let Some(open) = s[i..].find('{') {
        let open = i + open;
        let close = s[open..]
            .find('}')
            .map(|c| open + c)
            .ok_or_else(|| anyhow::anyhow!("unclosed {{ in {s:?}"))?;
        out.push((open, close + 1, Path::parse(&s[open + 1..close])?));
        i = close + 1;
    }
    Ok(out)
}

fn walk_templates(v: &Value, f: &mut impl FnMut(&str) -> Result<()>) -> Result<()> {
    match v {
        Value::String(s) => f(s),
        Value::Array(a) => a.iter().try_for_each(|x| walk_templates(x, f)),
        Value::Object(o) => o.values().try_for_each(|x| walk_templates(x, f)),
        _ => Ok(()),
    }
}

/// An action's arguments with `{path}` filled from `row`. A string that is one
/// template keeps the value's own type; inside text, values are displayed.
pub fn fill(args: &Value, row: Option<&Value>) -> Result<Value> {
    Ok(match args {
        Value::String(s) => {
            let ts = templates(s)?;
            if ts.is_empty() {
                return Ok(args.clone());
            }
            let row = row.ok_or_else(|| anyhow::anyhow!("select a row first"))?;
            let get = |p: &Path| {
                let mut out = vec![];
                super::mapping::walk(&p.steps, row, &mut out);
                out.first()
                    .filter(|v| !v.is_null())
                    .map(|v| (*v).clone())
                    .ok_or_else(|| anyhow::anyhow!("the selected row has no {}", s))
            };
            if ts.len() == 1 && ts[0].0 == 0 && ts[0].1 == s.len() {
                get(&ts[0].2)?
            } else {
                let mut out = String::new();
                let mut last = 0;
                for (a, b, p) in &ts {
                    out.push_str(&s[last..*a]);
                    out.push_str(&super::mapping::display(&get(p)?, &NumFmt::default()));
                    last = *b;
                }
                out.push_str(&s[last..]);
                Value::String(out)
            }
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| fill(x, row)).collect::<Result<_>>()?),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| Ok((k.clone(), fill(x, row)?)))
                .collect::<Result<_>>()?,
        ),
        other => other.clone(),
    })
}

impl Dashboard {
    /// Parse and validate a spec; every problem is listed, not just the first.
    pub fn parse(text: &str) -> Result<Dashboard> {
        let spec: Spec =
            toml::from_str(text).map_err(|e| anyhow::anyhow!("not a valid spec: {e}"))?;
        let mut problems: Vec<String> = vec![];
        let mut note = |r: Result<()>| {
            if let Err(e) = r {
                problems.push(format!("{e:#}"));
            }
        };

        if spec.title.trim().is_empty() {
            note(Err(anyhow::anyhow!("title is empty")));
        }
        let stale_after_secs = views::parse_duration(&spec.stale_after).unwrap_or_else(|e| {
            note(Err(e));
            1800
        });
        if let Err(e) = crate::theme::Palette::resolve(None, &[&spec.theme], false) {
            note(Err(e.context("[theme]")));
        }

        let mut sources: Vec<Source> = vec![];
        for s in &spec.sources {
            let what = format!("source {:?}", s.id);
            let r = (|| {
                if !views::valid_name(&s.id) {
                    bail!("{what}: id must be 1-64 letters, digits, - or _");
                }
                if sources.iter().any(|o| o.id == s.id) {
                    bail!("{what}: the id is used twice");
                }
                if views::write_verb(&s.tool) {
                    bail!(
                        "{what}: {} looks like a tool that writes or sends; sources only read (use an [[action]])",
                        s.tool
                    );
                }
                if !s.args.is_object() {
                    bail!("{what}: args must be a table");
                }
                let v = via(&what, &s.connector, &s.command, &s.url)?;
                no_secrets(&what, &v, &s.args)?;
                sources.push(Source {
                    id: s.id.clone(),
                    via: v,
                    tool: s.tool.clone(),
                    args: s.args.clone(),
                });
                Ok(())
            })();
            note(r);
        }

        let mut panels: Vec<Panel> = vec![];
        for (i, p) in spec.panels.iter().enumerate() {
            match compile_panel(i, p, &sources, &panels) {
                Ok(panel) => panels.push(panel),
                Err(e) => note(Err(e)),
            }
        }

        let mut actions: Vec<Action> = vec![];
        for a in &spec.actions {
            let what = format!("action {:?}", a.label);
            let r = (|| {
                let mut chars = a.key.chars();
                let key = match (chars.next(), chars.next()) {
                    (Some(c), None) if !c.is_whitespace() && !c.is_control() => c,
                    _ => bail!("{what}: key must be one character"),
                };
                if RESERVED_KEYS.contains(key) {
                    bail!("{what}: key {key:?} is taken (q r R ? j k h l are the dashboard's own)");
                }
                if actions.iter().any(|o| o.key == key) {
                    bail!("{what}: key {key:?} is used twice");
                }
                let v = match &a.source {
                    Some(id) if a.connector.is_none() && a.command.is_none() && a.url.is_none() => {
                        sources
                            .iter()
                            .find(|s| &s.id == id)
                            .map(|s| s.via.clone())
                            .ok_or_else(|| anyhow::anyhow!("{what}: no source {id:?}"))?
                    }
                    Some(_) => bail!("{what}: give one of connector, command, url or source"),
                    None => via(&what, &a.connector, &a.command, &a.url)?,
                };
                if !a.args.is_object() {
                    bail!("{what}: args must be a table");
                }
                no_secrets(&what, &v, &a.args)?;
                let mut uses_row = false;
                walk_templates(&a.args, &mut |s| {
                    uses_row |= !templates(s)?.is_empty();
                    Ok(())
                })?;
                let panel = match &a.panel {
                    Some(id) => Some(
                        panels
                            .iter()
                            .position(|p| p.id.as_deref() == Some(id))
                            .ok_or_else(|| anyhow::anyhow!("{what}: no panel with id {id:?}"))?,
                    ),
                    None if uses_row => {
                        bail!("{what}: args use {{fields}}, so name the panel whose row fills them")
                    }
                    None => None,
                };
                actions.push(Action {
                    key,
                    label: a.label.clone(),
                    via: v,
                    tool: a.tool.clone(),
                    args: a.args.clone(),
                    panel,
                    confirm: a
                        .confirm
                        .clone()
                        .unwrap_or_else(|| format!("Run {}?", a.label)),
                });
                Ok(())
            })();
            note(r);
        }

        if !problems.is_empty() {
            bail!(
                "{} problem{} in the spec:\n- {}",
                problems.len(),
                if problems.len() == 1 { "" } else { "s" },
                problems.join("\n- ")
            );
        }
        Ok(Dashboard {
            title: spec.title,
            stale_after_secs,
            sources,
            panels,
            actions,
            theme: spec.theme,
            motion: spec.motion.unwrap_or(true),
        })
    }
}

fn compile_panel(i: usize, p: &PanelSpec, sources: &[Source], earlier: &[Panel]) -> Result<Panel> {
    let what = format!("panel {} {:?}", i + 1, p.title);
    let expr = |s: &Option<String>| -> Result<Option<Expr>> {
        s.as_deref()
            .map(Expr::parse)
            .transpose()
            .map_err(|e| e.context(what.clone()))
    };
    if let Some(id) = &p.id {
        if !views::valid_name(id) {
            bail!("{what}: id must be 1-64 letters, digits, - or _");
        }
        if earlier.iter().any(|o| o.id.as_deref() == Some(id)) {
            bail!("{what}: id {id:?} is used twice");
        }
    }
    let source = match &p.source {
        Some(id) => Some(
            sources
                .iter()
                .position(|s| &s.id == id)
                .ok_or_else(|| anyhow::anyhow!("{what}: no source {id:?}"))?,
        ),
        None if p.kind == Kind::Text && p.text.is_some() => None,
        None if p.kind == Kind::Typewriter && p.text.is_some() => None,
        None => bail!("{what}: needs a source"),
    };
    let value = expr(&p.value)?;
    let label = expr(&p.label)?;
    let group_by = expr(&p.group_by)?;
    let delta = expr(&p.delta)?;
    let rate = expr(&p.rate)?;
    let up = expr(&p.up)?;
    let down = expr(&p.down)?;
    let stale_secs = p
        .stale
        .as_deref()
        .map(views::parse_duration)
        .transpose()
        .map_err(|e| e.context(what.clone()))?;
    let fmt = NumFmt {
        format: p.format.unwrap_or_default(),
        prefix: p.prefix.clone(),
        suffix: p.suffix.clone(),
    };
    let columns = p
        .columns
        .iter()
        .map(|c| {
            let (path, title, format, prefix, suffix) = match c {
                ColumnSpec::Path(path) => (path, None, None, None, None),
                ColumnSpec::Full {
                    path,
                    title,
                    format,
                    prefix,
                    suffix,
                } => (path, title.clone(), *format, prefix.clone(), suffix.clone()),
            };
            let e = Expr::parse(path).map_err(|e| e.context(what.clone()))?;
            let title = title.unwrap_or_else(|| match e.alts[0].steps.last() {
                Some(Step::Key(k)) => k.clone(),
                _ => path.clone(),
            });
            Ok(Column {
                expr: e,
                title,
                fmt: NumFmt {
                    format: format.unwrap_or(fmt.format),
                    prefix: prefix.or_else(|| fmt.prefix.clone()),
                    suffix: suffix.or_else(|| fmt.suffix.clone()),
                },
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let max = match &p.max {
        None => None,
        Some(MaxSpec::Number(n)) => Some(Max::Number(*n)),
        // A countdown's whole span may be written as a duration: max = "25m".
        Some(MaxSpec::Path(s))
            if p.kind == Kind::Countdown && views::parse_duration(s).is_ok() =>
        {
            views::parse_duration(s).ok().map(|n| Max::Number(n as f64))
        }
        Some(MaxSpec::Path(s)) => Some(Max::Expr(
            Expr::parse(s).map_err(|e| e.context(what.clone()))?,
        )),
    };

    let need = |ok: bool, msg: &str| {
        if ok {
            Ok(())
        } else {
            Err(anyhow::anyhow!("{what}: {msg}"))
        }
    };
    match p.kind {
        Kind::Kpi => need(value.is_some(), "a kpi needs value")?,
        Kind::Gauge => need(
            value.is_some() && max.is_some(),
            "a gauge needs value and max",
        )?,
        Kind::Bar | Kind::Line | Kind::Sparkline | Kind::Pie => need(
            value.is_some() || group_by.is_some(),
            "needs value (one bar or point per row) or group_by",
        )?,
        Kind::Table => need(!columns.is_empty(), "a table needs columns")?,
        Kind::List => need(label.is_some(), "a list needs label")?,
        Kind::Text => need(
            p.text.is_some() || value.is_some(),
            "a text panel needs text or value",
        )?,
        Kind::Typewriter => need(
            p.text.is_some() || value.is_some(),
            "a typewriter needs text or value",
        )?,
        Kind::Steps => need(
            value.is_some() && label.is_some(),
            "steps need label (each step's name) and value (its state or 0-1 progress)",
        )?,
        Kind::Transfer => need(
            up.is_some() && down.is_some(),
            "a transfer needs up and down",
        )?,
        Kind::Progress
        | Kind::Meter
        | Kind::Heartbeat
        | Kind::Status
        | Kind::Queue
        | Kind::Level
        | Kind::Tape
        | Kind::Countdown => need(value.is_some(), "needs value")?,
    }
    if p.agg.is_some()
        && !matches!(
            p.kind,
            Kind::Kpi
                | Kind::Gauge
                | Kind::Bar
                | Kind::Line
                | Kind::Sparkline
                | Kind::Pie
                | Kind::Progress
                | Kind::Meter
                | Kind::Queue
                | Kind::Transfer
        )
    {
        bail!(
            "{what}: agg works on kpi, gauge, bar, line, sparkline, pie, progress, meter, queue and transfer panels"
        );
    }

    let mut all: Vec<&Expr> = [&value, &label, &group_by].into_iter().flatten().collect();
    all.extend(columns.iter().map(|c| &c.expr));
    all.extend([&delta, &rate, &up, &down].into_iter().flatten());
    if let Some(Max::Expr(e)) = &max {
        all.push(e);
    }
    let rows = all.first().and_then(|e| e.prefix());
    if let Some(e) = all.iter().find(|e| e.prefix() != rows) {
        bail!(
            "{what}: every path in a panel walks the same rows; {:?} does not match {:?}",
            e.src,
            all[0].src
        );
    }
    if (group_by.is_some()
        || matches!(
            p.kind,
            Kind::Table | Kind::List | Kind::Steps | Kind::Level | Kind::Tape
        ))
        && rows.is_none()
    {
        bail!("{what}: needs rows: put [] in the paths, e.g. issues[].status");
    }
    let color = p
        .color
        .as_deref()
        .map(parse_color)
        .transpose()
        .map_err(|e| e.context(what.clone()))?;
    let size = p.size.unwrap_or(match p.kind {
        Kind::Kpi | Kind::Gauge => Size::Small,
        Kind::Sparkline | Kind::Pie => Size::Medium,
        Kind::Tape => Size::Full,
        Kind::Steps | Kind::Level | Kind::Transfer => Size::Medium,
        Kind::Progress
        | Kind::Meter
        | Kind::Heartbeat
        | Kind::Status
        | Kind::Queue
        | Kind::Countdown => {
            if rows.is_some() {
                Size::Medium
            } else {
                Size::Small
            }
        }
        _ => Size::Large,
    });
    Ok(Panel {
        id: p.id.clone(),
        title: p.title.clone(),
        source,
        kind: p.kind,
        value,
        label,
        group_by,
        agg: p.agg,
        columns,
        max,
        text: p.text.clone(),
        fmt,
        // Pies read largest slice first unless the spec says otherwise.
        sort: p.sort.or((p.kind == Kind::Pie).then_some(Sort::Desc)),
        limit: p.limit,
        size,
        height: p.height,
        color,
        rows,
        warn: p.warn,
        bad: p.bad,
        stale_secs,
        delta,
        rate,
        up,
        down,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const SAMPLE: &str = r##"
title = "Sales"
stale_after = "2h"

[[source]]
id = "stripe"
command = ["stripe-mcp"]
tool = "list_charges"
args = { limit = 50 }

[[source]]
id = "mail"
connector = "Gmail"
tool = "search_threads"
args = { query = "is:unread" }

[[panel]]
title = "Revenue"
source = "stripe"
kind = "kpi"
value = "data[].amount"
format = "money"

[[panel]]
id = "charges"
title = "Charges"
source = "stripe"
kind = "table"
columns = ["data[].customer.name", { path = "data[].amount", title = "Amount", format = "money" }]

[[panel]]
title = "Notes"
kind = "text"
text = "# Hello"

[[action]]
key = "e"
label = "Email receipt"
connector = "Gmail"
tool = "send_message"
panel = "charges"
args = { to = "{customer.email}", subject = "Receipt for {amount}" }
"##;

    #[test]
    fn parses_a_spec() {
        let d = Dashboard::parse(SAMPLE).unwrap();
        assert_eq!(d.stale_after_secs, 7200);
        assert_eq!(d.sources[1].via, Via::Connector("Gmail".into()));
        assert_eq!(d.panels[0].size, Size::Small);
        assert_eq!(d.panels[1].columns[0].title, "name");
        assert_eq!(d.panels[1].columns[1].fmt.format, Format::Money);
        assert_eq!(d.panels[1].rows.as_ref().unwrap().len(), 2);
        assert_eq!(d.panels[2].source, None);
        assert_eq!(d.actions[0].key, 'e');
        assert_eq!(d.actions[0].panel, Some(1));
        assert_eq!(d.actions[0].confirm, "Run Email receipt?");
    }

    #[test]
    fn lists_every_problem() {
        let bad = r#"
title = ""
stale_after = "3w"

[[source]]
id = "a"
connector = "Gmail"
tool = "send_message"

[[source]]
id = "b"
url = "https://user:pw@example.com/mcp"
tool = "list"

[[source]]
id = "c"
command = ["srv"]
tool = "list"

[[source]]
id = "d"
command = ["srv", "--api-key", "x"]
tool = "list"

[[panel]]
title = "Mixed"
source = "c"
kind = "table"
columns = ["a[].x", "b[].y"]

[[panel]]
title = "Nowhere"
source = "zzz"
kind = "kpi"
value = "x"

[[panel]]
title = "No rows"
source = "c"
kind = "bar"
group_by = "status"

[[action]]
key = "q"
label = "Quit?"
connector = "Gmail"
tool = "x"

[[action]]
key = "x"
label = "Needs a row"
connector = "Gmail"
tool = "create_draft"
args = { to = "{sender}" }
"#;
        let err = Dashboard::parse(bad).unwrap_err().to_string();
        for want in [
            "title is empty",
            "bad duration unit",
            "looks like a tool that writes",
            "credentials",
            "looks like it holds a secret",
            "walks the same rows",
            "no source \"zzz\"",
            "needs rows",
            "key 'q' is taken",
            "name the panel",
        ] {
            assert!(err.contains(want), "missing {want:?} in:\n{err}");
        }
        assert!(
            Dashboard::parse("title = \"x\"\nbogus = 1")
                .unwrap_err()
                .to_string()
                .contains("bogus")
        );
    }

    #[test]
    fn fills_action_templates_from_the_row() {
        let row = json!({"customer": {"email": "ana@example.com"}, "amount": 12.5, "tags": ["x"]});
        let args = json!({"to": "{customer.email}", "subject": "Receipt for {amount}", "tags": "{tags}", "n": 3});
        let filled = fill(&args, Some(&row)).unwrap();
        assert_eq!(
            filled,
            json!({"to": "ana@example.com", "subject": "Receipt for 12.5", "tags": ["x"], "n": 3})
        );
        assert!(fill(&args, None).is_err(), "templates need a selected row");
        assert!(fill(&json!({"x": "{missing}"}), Some(&row)).is_err());
        assert_eq!(
            fill(&json!({"x": "plain"}), None).unwrap(),
            json!({"x": "plain"})
        );
    }
}
