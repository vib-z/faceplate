use super::{Counts, Frame};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

#[derive(Deserialize)]
struct Snapshot {
    updated: u64,
    agents: Option<Agents>,
    sources: Vec<Source>,
}

#[derive(Deserialize)]
struct Source {
    id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    error: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct Agents {
    sessions: Option<Vec<Session>>,
    inbox: Option<Vec<Inbox>>,
    coverage: Option<Coverage>,
}

#[derive(Deserialize)]
struct Coverage {
    read_errors: u64,
    omitted: u64,
    unknown: u64,
}

#[derive(Deserialize)]
struct Session {
    state: String,
    guess: bool,
}

#[derive(Deserialize)]
struct Inbox {
    priority: String,
}

pub(super) fn project(line: &[u8], start: &mut Option<u64>) -> Result<Frame> {
    let snapshot: Snapshot = serde_json::from_slice(line).map_err(|_| {
        anyhow::anyhow!(
            "expected one full JSON object per line from faceplate --json --follow agents"
        )
    })?;
    ensure!(
        snapshot.sources.len() == 1 && snapshot.sources[0].id == "agents",
        "expected the agents board"
    );
    let at = snapshot
        .updated
        .checked_sub(*start.get_or_insert(snapshot.updated))
        .and_then(|n| u32::try_from(n).ok())
        .context("invalid elapsed time")?;
    let screen = if snapshot.sources[0].error.is_some() {
        None
    } else {
        snapshot.agents.context("missing agent data")?.counts()?
    };
    Ok(Frame {
        at,
        screen,
        voice: None,
    })
}

impl Agents {
    fn counts(self) -> Result<Option<Counts>> {
        if self
            .coverage
            .is_some_and(|c| c.read_errors > 0 || c.unknown > 0 || c.omitted > 0)
        {
            return Ok(None);
        }
        let mut c = Counts {
            needs: 0,
            possible: 0,
            waiting: 0,
        };
        match (self.sessions, self.inbox) {
            (Some(rows), None) if rows.len() <= 200 => {
                for row in rows {
                    match (row.state.as_str(), row.guess) {
                        ("needs you", false) => c.needs += 1,
                        ("needs you", true) => c.possible += 1,
                        ("waiting for you", false) => c.waiting += 1,
                        ("working" | "idle", false) => {}
                        _ => bail!("unexpected session state"),
                    }
                }
            }
            (None, Some(rows)) if rows.len() <= 200 => {
                for row in rows {
                    match row.priority.as_str() {
                        "needs_you" => c.needs += 1,
                        "possible" => c.possible += 1,
                        "waiting" => c.waiting += 1,
                        _ => bail!("unexpected inbox priority"),
                    }
                }
            }
            _ => bail!("expected one list of up to 200 sessions or inbox items"),
        }
        Ok(Some(c))
    }
}
