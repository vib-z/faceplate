use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::io::BufRead;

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
    screen: Option<Counts>,
    voice: Option<Voice>,
}

#[derive(Debug, Serialize)]
struct Replay {
    frames: Vec<Frame>,
    focus: usize,
}

fn read(_input: impl BufRead, _clip: bool) -> Result<Replay> {
    anyhow::bail!("replay pending")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_to_speech_that_disagrees_even_if_later_frames_are_clear() {
        let clip = br#"{"at":0,"screen":{"needs":0,"possible":0,"waiting":0}}
{"at":5,"screen":{"needs":1,"possible":0,"waiting":0},"voice":"clear"}
{"at":8,"screen":{"needs":0,"possible":1,"waiting":0}}"#;
        let replay = read(&clip[..], true).unwrap();
        assert_eq!(replay.focus, 1);
        assert_eq!(replay.frames[replay.focus].at, 5);
    }
}
