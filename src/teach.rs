use anyhow::Result;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lesson {
    samples: Vec<Value>,
    watch: Vec<Watch>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Watch {
    title: String,
    readings: Vec<Option<u64>>,
    warn: Option<u64>,
}

fn compile(_lesson: &Lesson) -> Result<String> {
    anyhow::bail!("not yet matched")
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
        })).unwrap();
        assert!(compile(&lesson).is_err());
        lesson.watch[0].readings[3] = Some(9);
        let board = compile(&lesson).unwrap();
        assert!(board.contains("value = \"b\""));
        assert!(board.contains("warn = 7"));
    }
}
