//! Compare recorded outcomes. This command never checks out code or runs probes.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::io::{self, IsTerminal, Read, Write};

const DEMO: &[u8] = include_bytes!("demo.json");
const MAX_INPUT: u64 = 256 * 1024;

#[derive(clap::Args)]
pub struct Args {
    /// Use recorded results from three local changes to a sample pickup flow.
    #[arg(long)]
    demo: bool,
    /// Write a standalone interactive report to stdout. Contains the supplied readings.
    #[arg(long)]
    html: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    changes: Vec<String>,
    #[serde(default)]
    commits: Vec<String>,
    runs: Vec<Run>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    mask: usize,
    expected: Option<String>,
    observed: Option<String>,
    issue: Option<Issue>,
}

#[derive(Deserialize, Clone, Copy, Serialize, Debug)]
#[serde(rename_all = "lowercase")]
enum Issue {
    Overlap,
    Timeout,
    Probe,
    Unreadable,
}

#[derive(Serialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum State {
    Match,
    Different,
    Unstable,
    Unknown,
}

impl State {
    fn label(self) -> &'static str {
        match self {
            Self::Match => "match",
            Self::Different => "different",
            Self::Unstable => "unstable",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Serialize)]
struct Case<'a> {
    mask: usize,
    attempts: usize,
    state: State,
    observed: Option<&'a str>,
    issues: Vec<Issue>,
}

#[derive(Serialize)]
struct Report<'a> {
    changes: &'a [String],
    commits: &'a [String],
    expected: Option<&'a str>,
    cases: Vec<Case<'a>>,
    minimal: Vec<usize>,
    demo: bool,
}

fn printable(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 120 && s.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
}

fn analyse(batch: &Batch, demo: bool) -> Result<Report<'_>> {
    let n = batch.changes.len();
    ensure!((2..=4).contains(&n), "compare two to four changes");
    for (i, s) in batch.changes.iter().enumerate() {
        ensure!(
            !s.is_empty()
                && s.len() <= 40
                && s.as_bytes()[0].is_ascii_alphanumeric()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._/-".contains(&c))
                && !batch.changes[..i].contains(s),
            "use distinct, short branch names"
        );
    }
    ensure!(
        batch.commits.is_empty()
            || (batch.commits.len() == n + 1
                && batch
                    .commits
                    .iter()
                    .all(|id| matches!(id.len(), 40 | 64)
                        && id.bytes().all(|b| b.is_ascii_hexdigit()))),
        "supply the base and one full commit ID per change"
    );
    ensure!(batch.runs.len() <= 512, "at most 512 observations");
    let mut groups = vec![Vec::new(); 1 << n];
    let mut expected = None;
    for r in &batch.runs {
        ensure!(
            r.mask < groups.len(),
            "combination outside the supplied changes"
        );
        if let Some(s) = r.expected.as_deref() {
            ensure!(
                printable(s) && expected.is_none_or(|v| v == s),
                "use one constant expected value across the trial"
            );
            expected = Some(s);
        }
        ensure!(
            r.observed.as_deref().is_none_or(printable),
            "use short, printable readings"
        );
        ensure!(
            r.issue.is_none() || (r.expected.is_none() && r.observed.is_none()),
            "an unavailable run cannot carry readings"
        );
        groups[r.mask].push(r);
    }
    let mut cases = Vec::new();
    for (mask, runs) in groups.into_iter().enumerate() {
        let first = runs.iter().find_map(|r| r.observed.as_deref());
        let state = if runs
            .iter()
            .filter_map(|r| r.observed.as_deref())
            .any(|v| Some(v) != first)
        {
            State::Unstable
        } else if runs.len() < 2
            || runs
                .iter()
                .any(|r| r.observed.is_none() || r.expected.is_none())
        {
            State::Unknown
        } else if first == expected {
            State::Match
        } else {
            State::Different
        };
        cases.push(Case {
            mask,
            attempts: runs.len(),
            state,
            observed: if matches!(state, State::Match | State::Different) {
                first
            } else {
                None
            },
            issues: runs.iter().filter_map(|r| r.issue).collect(),
        });
    }
    // Do not assume monotonicity. A larger combination can hide a smaller failure.
    // Every proper subset, including the baseline, must have a repeatable match.
    let minimal = cases
        .iter()
        .skip(1)
        .filter(|row| row.state == State::Different)
        .filter(|row| {
            cases[..row.mask]
                .iter()
                .all(|sub| sub.mask & row.mask != sub.mask || sub.state == State::Match)
        })
        .map(|row| row.mask)
        .collect();
    Ok(Report {
        changes: &batch.changes,
        commits: &batch.commits,
        expected,
        cases,
        minimal,
        demo,
    })
}

impl Report<'_> {
    fn names(&self, mask: usize) -> String {
        if mask == 0 {
            return "base".into();
        }
        self.changes
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>()
            .join(" + ")
    }

    fn show(&self, out: &mut impl Write) -> Result<()> {
        let suffix = if self.demo {
            "  /  recorded sample"
        } else {
            ""
        };
        writeln!(out, "Faceplate Rehearsal{suffix}")?;
        writeln!(out, "Expected  {}\n", self.expected.unwrap_or("(missing)"))?;
        for row in &self.cases {
            let mark = if self.minimal.contains(&row.mask) {
                "*"
            } else {
                " "
            };
            write!(
                out,
                "{mark} {:9}  {:2} runs  {}",
                row.state.label(),
                row.attempts,
                self.names(row.mask)
            )?;
            if let Some(value) = row.observed {
                write!(out, "  ->  {value}")?;
            }
            if let Some(reason) = row.issues.first() {
                write!(out, "  ({reason:?})")?;
            }
            writeln!(out)?;
        }
        if self.cases[0].state != State::Match {
            writeln!(
                out,
                "\nCheck the baseline before attributing any differences."
            )?;
        } else if self.minimal.is_empty() {
            if self.cases.iter().all(|c| c.state == State::Match) {
                writeln!(out, "\nEvery recorded combination matched.")?;
            } else {
                writeln!(out, "\nInsufficient evidence to isolate the difference.")?;
            }
        } else {
            writeln!(out, "\nMinimal failing sets (all smaller subsets matched)")?;
            for &mask in &self.minimal {
                writeln!(out, "* {}", self.names(mask))?;
            }
        }
        Ok(())
    }
}

pub fn run(args: &Args, json: bool, follow: bool) -> Result<()> {
    ensure!(!follow, "rehearse reads one complete trial");
    ensure!(!(args.html && json), "choose --html or --json");
    let mut bytes = Vec::new();
    let input = if args.demo {
        DEMO
    } else {
        ensure!(
            !io::stdin().is_terminal(),
            "try faceplate rehearse --demo or pipe a trial on stdin"
        );
        io::stdin()
            .lock()
            .take(MAX_INPUT + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX_INPUT, "trial exceeds 256 KiB");
        &bytes
    };
    let batch: Batch = serde_json::from_slice(input).map_err(|e| {
        anyhow::anyhow!(
            "invalid trial at line {}, column {}. See docs/REHEARSE.md",
            e.line(),
            e.column()
        )
    })?;
    let report = analyse(&batch, args.demo)?;
    let mut out = io::stdout().lock();
    if args.html {
        let payload = serde_json::to_string(&report)?.replace('<', "\\u003c");
        out.write_all(
            include_str!("report.html")
                .replacen("__REPORT__", &payload, 1)
                .as_bytes(),
        )?;
    } else if json {
        serde_json::to_writer(&mut out, &report)?;
        writeln!(out)?;
    } else {
        report.show(&mut out)?;
    }
    Ok(())
}
