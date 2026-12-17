//! A local, count-only replay. Recordings stay outside this command.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, IsTerminal, Read};

const DEMO: &[u8] = include_bytes!("demo.jsonl");
const MAX_LINE: u64 = 2 * 1024 * 1024;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_FRAMES: usize = 3600;

#[derive(clap::Args)]
pub struct Args {
    /// Replay a narrated synthetic handoff. No input or account required.
    #[arg(long, conflicts_with_all = ["clip", "take", "follow"])]
    demo: bool,
    /// Read timed screen counts and speech labels as JSON lines, not a media file.
    #[arg(long, conflicts_with = "follow")]
    clip: bool,
    /// Render an offline interactive page on stdout. Redirect to a new HTML file.
    #[arg(long, conflicts_with = "json")]
    html: bool,
    /// Stop after N observations (1 to 3600) or at end of input.
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..=3600), conflicts_with = "follow")]
    take: Option<u16>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Counts {
    needs: u16,
    possible: u16,
    waiting: u16,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Voice {
    Clear,
    Needs,
    Unsure,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    at: u32,
    #[serde(deserialize_with = "Option::deserialize")]
    screen: Option<Counts>,
    voice: Option<Voice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum Finding {
    Disagreement,
    Request,
    Unknown,
    Possible,
    Waiting,
    NoRequest,
}

impl Frame {
    fn finding(&self) -> Finding {
        let Some(c) = &self.screen else {
            return Finding::Unknown;
        };
        if (self.voice == Some(Voice::Clear) && c.needs > 0)
            || (self.voice == Some(Voice::Needs) && c.needs == 0 && c.possible == 0)
        {
            Finding::Disagreement
        } else if c.needs > 0 {
            Finding::Request
        } else if c.possible > 0 {
            Finding::Possible
        } else if c.waiting > 0 {
            Finding::Waiting
        } else {
            Finding::NoRequest
        }
    }
}

impl Finding {
    fn label(self) -> &'static str {
        match self {
            Self::Disagreement => "Speech and screen disagree",
            Self::Request => "Reply requested",
            Self::Unknown => "Incomplete view",
            Self::Possible => "Possible prompt",
            Self::Waiting => "Turn ended",
            Self::NoRequest => "No request shown",
        }
    }
}

#[derive(Serialize)]
struct Replay {
    source: &'static str,
    frames: Vec<Frame>,
    focus: usize,
    findings: Vec<Finding>,
}

fn read(input: impl BufRead, clip: bool, take: Option<u16>) -> Result<Replay> {
    let mut input = input;
    let mut frames: Vec<Frame> = Vec::new();
    let mut start = None;
    let mut buf = Vec::new();
    let mut bytes = 0;
    while take.is_none_or(|n| frames.len() < usize::from(n)) {
        buf.clear();
        let n = input
            .by_ref()
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        bytes += n;
        ensure!(
            n as u64 <= MAX_LINE && bytes <= MAX_BYTES,
            "input exceeds 2 MiB per line or 64 MiB total"
        );
        ensure!(
            frames.len() < MAX_FRAMES,
            "too many samples, use --take 3600 or less"
        );
        let line = frames.len() + 1;
        // Never include provider errors, raw JSON or user-controlled labels in diagnostics.
        let f: Frame = if clip {
            serde_json::from_slice(&buf)
                .map_err(|_| anyhow::anyhow!("invalid clip observation on line {line}"))?
        } else {
            stream::project(&buf, &mut start)
                .with_context(|| format!("invalid agents line {line}"))?
        };
        ensure!(f.at <= 86400, "time beyond 24h on line {line}");
        ensure!(
            frames.last().is_none_or(|prev| f.at >= prev.at),
            "time went backwards on line {line}"
        );
        if let Some(c) = &f.screen {
            ensure!(
                u32::from(c.needs) + u32::from(c.possible) + u32::from(c.waiting) <= 200,
                "over 200 rows on line {line}"
            );
        }
        frames.push(f);
    }
    let findings: Vec<_> = frames.iter().map(Frame::finding).collect();
    let focus = findings
        .iter()
        .enumerate()
        .min_by_key(|(_, f)| *f)
        .context("no observations, try faceplate replay --demo")?
        .0;
    Ok(Replay {
        source: if clip { "clip" } else { "agents" },
        frames,
        focus,
        findings,
    })
}

mod stream;

impl Replay {
    fn text(&self) -> String {
        use std::fmt::Write;
        let mut out = format!(
            "Faceplate Replay / {} / {} samples\n",
            self.source,
            self.frames.len()
        );
        let _ = writeln!(
            out,
            "Check +{}s  {}\n",
            self.frames[self.focus].at,
            self.findings[self.focus].label()
        );
        out.push_str("   time    needs  possible  waiting   speech      finding\n");
        for (i, f) in self.frames.iter().enumerate() {
            let cursor = if i == self.focus { ">" } else { " " };
            let numbers = match &f.screen {
                Some(c) => format!("{:>5} {:>9} {:>8}", c.needs, c.possible, c.waiting),
                None => "    ?         ?        ?".into(),
            };
            let voice = match f.voice {
                Some(Voice::Clear) => "no request",
                Some(Voice::Needs) => "request",
                Some(Voice::Unsure) => "uncertain",
                None => "-",
            };
            let _ = writeln!(
                out,
                "{cursor} {:>7}  {numbers}   {voice:<10}  {}",
                format!("+{}s", f.at),
                self.findings[i].label()
            );
        }
        out.push_str("\nSampled counts. Check the original session before acting.\n");
        out
    }

    fn html(&self) -> Result<String> {
        let data = serde_json::to_string(self)?.replace('<', "\\u003c");
        Ok(include_str!("player.html").replacen("REPLAY_DATA", &data, 1))
    }
}

pub fn run(args: &Args, json: bool, follow: bool) -> Result<()> {
    ensure!(
        !follow,
        "pass --follow to agents, then pipe to replay --take N"
    );
    let replay = if args.demo {
        Replay {
            source: "demo",
            ..read(DEMO, true, None)?
        }
    } else {
        if io::stdin().is_terminal() {
            bail!("pipe agent JSON lines to replay or try faceplate replay --demo");
        }
        read(io::stdin().lock(), args.clip, args.take)?
    };
    if json {
        println!("{}", serde_json::to_string(&replay)?);
    } else if args.html {
        print!("{}", replay.html()?);
    } else {
        print!("{}", replay.text());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_to_speech_that_disagrees_even_if_later_frames_are_clear() {
        let clip = br#"{"at":0,"screen":{"needs":0,"possible":0,"waiting":0}}
{"at":5,"screen":{"needs":1,"possible":0,"waiting":0},"voice":"clear"}
{"at":8,"screen":{"needs":0,"possible":1,"waiting":0}}"#;
        let replay = read(&clip[..], true, None).unwrap();
        assert_eq!(replay.focus, 1);
        assert_eq!(replay.frames[replay.focus].at, 5);
    }

    #[test]
    fn fixture_is_in_sync_with_the_published_replay() {
        let r = Replay {
            source: "demo",
            ..read(DEMO, true, None).unwrap()
        };
        assert_eq!(r.frames[r.focus].at, 5);
        assert_eq!(
            r.findings,
            [
                Finding::NoRequest,
                Finding::Request,
                Finding::Disagreement,
                Finding::Possible,
                Finding::Waiting,
            ]
        );
        assert_eq!(
            r.html().unwrap().trim(),
            include_str!("../../docs/site/replay.html").trim()
        );
    }

    #[test]
    fn uncertainty_is_never_a_conflict_or_a_clear_screen() {
        let rows = br#"{"at":1,"screen":null,"voice":"needs"}
{"at":2,"screen":{"needs":0,"possible":1,"waiting":0},"voice":"needs"}
{"at":3,"screen":{"needs":0,"possible":0,"waiting":1},"voice":"needs"}"#;
        let r = read(&rows[..], true, None).unwrap();
        assert_eq!(
            r.findings,
            [Finding::Unknown, Finding::Possible, Finding::Disagreement]
        );
        assert_eq!(r.focus, 2);
        assert_eq!(read(&rows[..], true, Some(1)).unwrap().frames.len(), 1);
    }

    #[test]
    fn malformed_rows_and_excess_input_fail_without_echoing_private_data() {
        for s in [
            "",
            "PRIVATE",
            r#"{"at":0}"#,
            r#"{"at":-2,"screen":null}"#,
            r#"{"at":86401,"screen":null}"#,
            r#"{"at":0,"screen":null,"voice":"PRIVATE"}"#,
            r#"{"at":0,"screen":null,"PRIVATE":"secret"}"#,
            r#"{"at":0,"screen":{"needs":200,"possible":0,"waiting":1}}"#,
            "{\"at\":9,\"screen\":null}\n{\"at\":1,\"screen\":null}",
            &"a".repeat(MAX_LINE as usize + 1),
            &"{\"at\":0,\"screen\":null}\n".repeat(MAX_FRAMES + 1),
        ] {
            let error = read(s.as_bytes(), true, None).err().unwrap();
            assert!(!format!("{error:#}").contains("PRIVATE"));
        }
    }

    #[test]
    fn project_only_counts_and_relative_time() {
        let stream = br#"{"updated":1700000000,"sources":[{"id":"agents","error":null}],"agents":{"sessions":[{"state":"needs you","guess":true,"title":"PRIVATE</script>"},{"state":"needs you","guess":false},{"state":"waiting for you","guess":false}],"looked_in":["PRIVATE"]}}
{"updated":1700000003,"sources":[{"id":"agents","error":"PRIVATE"}],"agents":{"sessions":[]}}"#;
        let r = read(&stream[..], false, None).unwrap();
        assert_eq!(
            r.frames[0].screen,
            Some(Counts {
                needs: 1,
                possible: 1,
                waiting: 1
            })
        );
        assert_eq!(r.findings, [Finding::Request, Finding::Unknown]);
        assert_eq!((r.frames[0].at, r.frames[1].at), (0, 3));
        for s in [
            r.text(),
            r.html().unwrap(),
            serde_json::to_string(&r).unwrap(),
        ] {
            assert!(!s.contains("PRIVATE") && !s.contains("1700000000"));
        }
    }

    #[test]
    fn inbox_coverage_gaps_and_bad_rows_never_imply_no_requests() {
        let board = |items: &str| {
            format!(
                r#"{{"updated":1,"sources":[{{"id":"agents","error":null}}],"agents":{items}}}"#
            )
        };
        let bad = board(r#"{"sessions":[{"state":"needs you"}]}"#);
        assert!(read(bad.as_bytes(), false, None).is_err());
        for key in ["read_errors", "omitted", "unknown"] {
            let mut coverage = serde_json::json!({"read_errors":0,"omitted":0,"unknown":0});
            coverage[key] = 1.into();
            let line = board(&serde_json::json!({"inbox":[],"coverage":coverage}).to_string());
            assert_eq!(
                read(line.as_bytes(), false, None).unwrap().findings,
                [Finding::Unknown]
            );
        }
        let inbox = board(
            r#"{"inbox":[{"priority":"needs_you"},{"priority":"waiting"},{"priority":"possible"}]}"#,
        );
        assert_eq!(
            read(inbox.as_bytes(), false, None).unwrap().frames[0].screen,
            Some(Counts {
                needs: 1,
                possible: 1,
                waiting: 1
            })
        );
    }
}
