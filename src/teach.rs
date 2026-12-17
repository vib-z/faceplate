//! Learn a read-only Faceplate board from observed readings and local snapshots.
//! Nothing in a recording can supply a file name, expression, tool or action.
mod signals;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use signals::{MAX_VALUE, Signals};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::io::{self, IsTerminal, Read};
use std::path::Path;
use std::time::Duration;

const MAX_BYTES: u64 = 2 * 1024 * 1024;
const DEMO: &str = include_str!("teach/demo.json");
const NEW_DATA: &str = include_str!("teach/future.json");

#[derive(clap::Args)]
pub struct Args {
    /// Try the six snapshots and three spoken requests from the sample recording.
    #[arg(long, conflicts_with_all=["capture","from_files"])]
    demo: bool,
    /// Print a fresh sample for the demo board (1 to 4) as JSON.
    #[arg(long, requires="demo", conflicts_with="toml",value_parser=clap::value_parser!(u8).range(1..=4))]
    tick: Option<u8>,
    /// Print a file-backed dashboard instead of the evidence. Review before use.
    #[arg(long, conflicts_with_all=["json","capture"])]
    toml: bool,
    /// Read samples.json and watch.json in this folder instead of one JSON object on stdin.
    #[arg(long, conflicts_with = "capture")]
    from_files: bool,
    /// Sample live.json every five seconds, print a private JSON array after N samples.
    #[arg(long,value_parser=clap::value_parser!(u8).range(3..=60))]
    capture: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lesson {
    samples: Vec<Signals>,
    watch: Vec<Watch>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choices {
    watch: Vec<Watch>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Watch {
    title: String,
    readings: Vec<Option<u64>>,
    warn: Option<u64>,
}

#[derive(Serialize, Debug)]
struct Match {
    title: String,
    path: String,
    warn: Option<u64>,
    candidates: Vec<usize>,
}

#[derive(Serialize)]
struct Board {
    samples: usize,
    fields: usize,
    matches: Vec<Match>,
    toml: String,
}

type Columns = BTreeMap<String, Vec<u64>>;

fn columns(samples: &[Signals]) -> Result<Columns> {
    ensure!(
        (3..=60).contains(&samples.len()),
        "provide 3 to 60 snapshots"
    );
    let mut columns = Columns::new();
    for (index, sample) in samples.iter().enumerate() {
        let fields = sample.flatten()?;
        if index != 0 {
            ensure!(
                columns.keys().eq(fields.keys()),
                "the available fields changed at sample {}",
                index + 1
            );
        }
        for (key, v) in fields {
            columns.entry(key).or_default().push(v);
        }
    }
    Ok(columns)
}

fn fit(watch: &Watch, samples: usize, columns: &Columns) -> Result<Match> {
    let label = &watch.title;
    ensure!(
        !label.trim().is_empty()
            && label.trim() == label
            && label.len() <= 40
            && label
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b" _-()%".contains(&c)),
        "panel titles need 1 to 40 plain letters, numbers, spaces or _-()%"
    );
    ensure!(
        watch.warn.is_none_or(|n| n <= MAX_VALUE),
        "warning threshold out of range"
    );
    ensure!(
        watch.readings.len() == samples,
        "expected one reading per sample, use null for an unreadable dial"
    );
    let mut remaining: Vec<_> = columns.iter().collect();
    let mut counts = Vec::new();
    let mut values = BTreeSet::new();
    let mut seen = 0;
    for (index, reading) in watch.readings.iter().enumerate() {
        if let Some(value) = reading {
            values.insert(*value);
            seen += 1;
            remaining.retain(|(_, series)| series[index] == *value);
            ensure!(
                !remaining.is_empty(),
                "no field still matches at sample {}, check the reading and timing",
                index + 1
            );
        }
        counts.push(remaining.len());
    }
    ensure!(
        seen >= 3 && values.len() >= 2,
        "need at least three observations and a change"
    );
    if remaining.len() > 1 {
        let split = watch
            .readings
            .iter()
            .enumerate()
            .filter(|(_, n)| n.is_none())
            .map(|(i, _)| {
                (
                    i,
                    remaining
                        .iter()
                        .map(|(_, v)| v[i])
                        .collect::<BTreeSet<_>>()
                        .len(),
                )
            })
            .max_by_key(|(_, n)| *n);
        if let Some((i, n)) = split
            && n > 1
        {
            bail!(
                "{} fields match. Recheck sample {} to distinguish {} readings",
                remaining.len(),
                i + 1,
                n
            );
        }
        bail!(
            "{} fields match. Capture another sample where they differ",
            remaining.len()
        );
    }
    Ok(Match {
        title: label.clone(),
        path: remaining[0].0.clone(),
        warn: watch.warn,
        candidates: counts,
    })
}

fn infer(lesson: &Lesson) -> Result<Board> {
    let samples = lesson.samples.len();
    let data = columns(&lesson.samples)?;
    ensure!(
        (1..=12).contains(&lesson.watch.len()),
        "request 1 to 12 panels"
    );
    let mut matches = Vec::<Match>::new();
    for (i, watch) in lesson.watch.iter().enumerate() {
        let m = fit(watch, samples, &data).with_context(|| format!("panel {}", i + 1))?;
        ensure!(
            !matches
                .iter()
                .any(|prev| prev.path == m.path || prev.title.eq_ignore_ascii_case(&m.title)),
            "panel {} repeats a title or a matched field",
            i + 1
        );
        matches.push(m);
    }
    let mut toml = String::from(
        "title = \"Taught board\"\nrefresh_every = \"2s\"\n\n[[source]]\nid = \"live\"\nfile = \"live.json\"\n",
    );
    for m in &matches {
        writeln!(
            toml,
            "\n[[panel]]\ntitle = \"{}\"\nkind = \"kpi\"\nsource = \"live\"\nvalue = \"{}\"",
            m.title, m.path
        )?;
        if let Some(n) = m.warn {
            writeln!(toml, "warn = {n}")?;
        }
        writeln!(toml, "size = \"small\"")?;
    }
    Ok(Board {
        samples,
        fields: data.len(),
        matches,
        toml,
    })
}

impl Board {
    fn describe(&self) -> Result<String> {
        let mut out = format!(
            "Faceplate Teach   {} samples   {} numeric fields\n\n",
            self.samples, self.fields
        );
        for m in &self.matches {
            let left = m
                .candidates
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(" > ");
            writeln!(out, "{}  ->  {}", m.title, m.path)?;
            write!(out, "  matches  {left}")?;
            if let Some(n) = m.warn {
                write!(out, "    warn at {n}")?;
            }
            out.push('\n');
        }
        out.push_str(
            "\nCheck these paths. Use --toml for a board that reads live.json every 2s.\n",
        );
        Ok(out)
    }
}

fn local(name: &str) -> Result<String> {
    crate::dash::read_file(
        Path::new(name),
        name,
        Some((Path::new("."), "Teach inputs")),
        MAX_BYTES,
        "Teach inputs are limited to",
    )
}

fn parse<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    ensure!(bytes.len() as u64 <= MAX_BYTES, "input exceeds 2 MiB");
    serde_json::from_slice(bytes).map_err(|e|anyhow::anyhow!(
        "invalid Teach input at line {}, column {}. Use nested unsigned counters and distinct plain keys. See docs/TEACH.md", e.line(),e.column()))
}

fn capture(n: u8) -> Result<()> {
    ensure!(
        !io::stdout().is_terminal(),
        "redirect private samples to a new samples.json file"
    );
    let mut sampled = Vec::new();
    let mut size = 2;
    for i in 1..=n {
        if i > 1 {
            std::thread::sleep(Duration::from_secs(5));
        }
        let snapshot: Signals = parse(local("live.json")?.as_bytes())?;
        snapshot.flatten()?;
        size += serde_json::to_vec(&snapshot)?.len() + 1;
        ensure!(size <= MAX_BYTES as usize, "capture exceeds 2 MiB");
        sampled.push(snapshot);
        eprintln!("Recorded sample {i} of {n}");
    }
    columns(&sampled)?;
    println!("{}", serde_json::to_string(&sampled)?);
    Ok(())
}

pub fn run(args: &Args, json: bool, follow: bool) -> Result<()> {
    ensure!(!follow, "use --follow with the resulting board");
    if let Some(tick) = args.tick {
        let data: Vec<Signals> = parse(NEW_DATA.as_bytes())?;
        println!("{}", serde_json::to_string(&data[usize::from(tick) - 1])?);
        return Ok(());
    }
    if let Some(n) = args.capture {
        return capture(n);
    }
    let lesson: Lesson = if args.demo {
        parse(DEMO.as_bytes())?
    } else if args.from_files {
        let choices: Choices = parse(local("watch.json")?.as_bytes())?;
        Lesson {
            samples: parse(local("samples.json")?.as_bytes())?,
            watch: choices.watch,
        }
    } else {
        ensure!(
            !io::stdin().is_terminal(),
            "try faceplate teach --demo, --from-files or pipe a lesson on stdin"
        );
        let mut buf = Vec::new();
        io::stdin()
            .lock()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut buf)?;
        parse(&buf)?
    };
    let board = infer(&lesson)?;
    if json {
        println!("{}", serde_json::to_string(&board)?);
    } else if args.toml {
        print!("{}", board.toml);
    } else {
        print!("{}", board.describe()?);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn do_not_guess_which_of_two_dials_a_speaker_meant() {
        let mut lesson: Lesson = serde_json::from_value(json!({
            "samples": [{"a":1,"b":1},{"a":5,"b":5},{"a":8,"b":8},{"a":6,"b":9}],
            "watch": [{"title":"Queue","readings":[1,5,8,null],"warn":7}]
        }))
        .unwrap();
        assert!(format!("{:#}", infer(&lesson).err().unwrap()).contains("Recheck sample 4"));
        lesson.watch[0].readings[3] = Some(9);
        let board = infer(&lesson).unwrap().toml;
        assert!(board.contains("value = \"b\""));
        assert!(board.contains("warn = 7"));
    }

    #[test]
    fn clip_is_resolved_by_changes_and_not_by_matching_titles() {
        let mut lesson: Lesson = parse(DEMO.as_bytes()).unwrap();
        lesson.watch[0].title = "Queue".into();
        let board = infer(&lesson).unwrap();
        assert_eq!(board.fields, 72);
        assert_eq!(board.matches[0].path, "cedar.depth");
        assert_eq!(board.matches[0].candidates, [9, 6, 4, 3, 1, 1]);
        assert_eq!(board.matches[1].path, "cedar.rejected");
        assert_eq!(board.matches[2].path, "cedar.recent");
        let next: Vec<Signals> = parse(NEW_DATA.as_bytes()).unwrap();
        let columns = columns(&next).unwrap();
        assert_eq!(columns[&board.matches[0].path], [20, 10, 13, 27]);
        assert_eq!(columns[&board.matches[1].path], [4, 4, 2, 4]);
        assert_eq!(columns[&board.matches[2].path], [14, 10, 11, 10]);
    }

    #[test]
    fn input_cannot_change_the_source_or_inject_actions() {
        for invalid in [
            r#"{"a":1,"a":2}"#,
            r#"{"a.b":2}"#,
            r#"{"a":{"b":2,"b":1}}"#,
            r#"{"a":9007199254740992}"#,
            r#"{"a":-1}"#,
            r#"{"b":[1]}"#,
            r#"{"x":{}}"#,
        ] {
            assert!(parse::<Signals>(invalid.as_bytes()).is_err());
        }
        let mut demo: Lesson = parse(DEMO.as_bytes()).unwrap();
        for bad in ["", "x\"\ncommand = \"x", "x\r", "  a", "x\u{1b}"] {
            demo.watch[0].title = bad.to_owned();
            assert!(infer(&demo).is_err());
        }
        let err = parse::<Signals>(br#"{"PRIVATE":"not an integer"}"#)
            .err()
            .unwrap();
        assert!(!err.to_string().contains("PRIVATE"));
    }

    #[test]
    fn insufficient_or_contradictory_observations_leave_no_board() {
        let mut demo: Lesson = parse(DEMO.as_bytes()).unwrap();
        demo.watch[1].title = "backlog".into();
        assert!(infer(&demo).is_err());
        demo.watch[1].title = "Another".into();
        demo.watch[1].readings = demo.watch[0].readings.clone();
        assert!(infer(&demo).is_err());
        demo.watch.pop();
        demo.watch.pop();
        for seq in [
            vec![Some(20), None, None, None, None, Some(23)],
            vec![Some(20); 6],
            vec![Some(20)],
            vec![Some(1234); 6],
        ] {
            demo.watch[0].readings = seq;
            assert!(infer(&demo).is_err());
        }
        let mut demo: Lesson = parse(DEMO.as_bytes()).unwrap();
        demo.samples[1] = parse(br#"{"counter":3}"#).unwrap();
        assert!(infer(&demo).is_err());
        let constant: Lesson = parse(
            br#"{"samples":[{"a":3},{"a":3},{"a":3}],"watch":[{"title":"A","readings":[3,3,3]}]}"#,
        )
        .unwrap();
        assert!(infer(&constant).is_err());
    }
}
