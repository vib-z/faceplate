use super::Dash;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) fn snapshot(d: &Dash, view: &Value) -> Option<Vec<Value>> {
    let rows = view["agents"]["inbox"].as_array()?;
    if !crate::agents::stock(&d.dash) {
        return None;
    }
    let mut rows = rows.clone();
    for row in &mut rows {
        if let Some(fields) = row.as_object_mut() {
            fields.remove("age");
            fields.remove("display");
        }
    }
    Some(rows)
}

type Key<'a> = (&'a str, &'a str);

fn index(rows: &[Value]) -> Option<BTreeMap<Key<'_>, &Value>> {
    let mut by_key = BTreeMap::new();
    for row in rows {
        let tool = row["tool"].as_str()?;
        let id = row["id"].as_str()?;
        if tool.trim().is_empty()
            || id.trim().is_empty()
            || by_key.insert((tool, id), row).is_some()
        {
            return None;
        }
    }
    Some(by_key)
}

pub(super) fn changes(before: Option<&[Value]>, after: &[Value]) -> Value {
    let (Some(old), Some(new)) = (before.and_then(index), index(after)) else {
        return json!({"resync": true, "entered": [], "changed": [], "left": []});
    };
    let mut entered = vec![];
    let mut changed = vec![];
    let mut left = vec![];
    for (&(tool, id), &row) in &new {
        match old.get(&(tool, id)) {
            None => entered.push(json!({ "tool": tool, "id": id })),
            Some(&previous) if previous != row => changed.push(json!({ "tool": tool, "id": id })),
            _ => {}
        }
    }
    for &(tool, id) in old.keys() {
        if !new.contains_key(&(tool, id)) {
            left.push(json!({ "tool": tool, "id": id }));
        }
    }
    json!({"entered": entered, "changed": changed, "left": left})
}

#[cfg(test)]
mod tests {
    use super::super::line;
    use crate::dash::{
        spec::Dashboard,
        ui::{Dash, Fetched},
    };
    use crate::theme::{Palette, Preset};
    use serde_json::{Value, json};

    fn board() -> Dash {
        let stock = crate::agents::board(None, true).unwrap();
        let mut board = Dashboard::parse(include_str!("../../agents-inbox.toml")).unwrap();
        board.sources = stock.sources;
        board.spec = stock.spec;
        Dash::new(board, Palette::preset(Preset::Terminal), vec![])
    }

    fn item(id: &str) -> Value {
        json!({"id": id, "tool": "Codex", "age": "12s", "active_at": 100,
               "label": "Needs you", "priority": "needs_you", "reason": "Question pending",
               "project": "app", "signal": "file", "guess": false})
    }

    fn fetch(d: &mut Dash, rows: Value, note: &str) {
        fetch_doc(d, json!({"inbox": rows, "note": note}));
    }

    fn fetch_doc(d: &mut Dash, doc: Value) {
        d.set_fetched(
            0,
            Fetched {
                at: 100,
                result: json!({"content": [{"type": "text", "text": doc.to_string()}]}),
            },
        );
    }

    #[test]
    fn scanned_count_alone_updates_coverage_without_row_or_panel_changes() {
        let mut d = board();
        let mut seen = None;
        let mut doc = json!({
            "inbox": [item("a")], "note": "note",
            "coverage": {"scanned": 2, "omitted": 0, "unknown": 0, "read_errors": 0}
        });
        fetch_doc(&mut d, doc.clone());
        assert_eq!(line(&d, &mut seen).unwrap()["event"], "full");
        doc["coverage"]["scanned"] = json!(1);
        fetch_doc(&mut d, doc.clone());
        let update = line(&d, &mut seen).expect("coverage changed");
        assert_eq!(update["event"], "change");
        assert_eq!(update["agents"], doc);
        assert_eq!(update["panels"], json!([]));
        assert_eq!(
            update["inbox_changes"],
            json!({"entered": [], "changed": [], "left": []})
        );
        fetch_doc(&mut d, doc);
        assert!(line(&d, &mut seen).is_none());
    }

    #[test]
    fn age_alone_does_not_wake_a_supervisor() {
        let mut d = board();
        let mut seen = None;
        let mut row = item("a");
        fetch(&mut d, json!([row]), "note");
        let first = line(&d, &mut seen).unwrap();
        assert_eq!(first["event"], "full");
        assert_eq!(first["agents"]["inbox"][0], row);
        assert!(first.get("inbox_changes").is_none());
        for age in ["14s", "1m", "1h"] {
            row["age"] = json!(age);
            fetch(&mut d, json!([row]), "note");
            assert!(line(&d, &mut seen).is_none(), "age tick {age}");
        }
    }

    #[test]
    fn display_alone_does_not_wake_a_supervisor() {
        let mut d = board();
        let mut seen = None;
        let mut row = item("b");
        fetch(&mut d, json!([row]), "note");
        line(&d, &mut seen).unwrap();
        row["display"] = json!("app");
        fetch(&mut d, json!([row]), "note");
        assert!(line(&d, &mut seen).is_none());
    }

    #[test]
    fn losing_a_namesake_does_not_change_the_surviving_session() {
        let mut d = board();
        let mut seen = None;
        let mut survivor = item("b");
        survivor["display"] = json!("#co-b app");
        fetch(&mut d, json!([item("a"), survivor]), "note");
        line(&d, &mut seen).unwrap();
        survivor["display"] = json!("app");
        fetch(&mut d, json!([survivor]), "note");
        let next = line(&d, &mut seen).unwrap();
        assert_eq!(
            next["inbox_changes"],
            json!({"entered": [], "changed": [], "left": [{"tool": "Codex", "id": "a"}]})
        );
        assert_eq!(next["agents"]["inbox"][0]["display"], "app");
    }

    #[test]
    fn burst_tracks_pairs_and_preserves_current_order() {
        let mut d = board();
        let mut seen = None;
        let mut other = item("a");
        other["tool"] = json!("Claude Code");
        fetch(&mut d, json!([item("a"), other, item("b")]), "note");
        line(&d, &mut seen).unwrap();
        let mut a = item("a");
        a["active_at"] = json!(101);
        other["age"] = json!("1m");
        let rows = json!([item("c"), other, a]);
        fetch(&mut d, rows.clone(), "note");
        let next = line(&d, &mut seen).unwrap();
        assert_eq!(next["event"], "change");
        assert_eq!(next["agents"]["inbox"], rows);
        assert_eq!(
            next["inbox_changes"],
            json!({
                "entered":[{"tool":"Codex","id":"c"}],
                "changed":[{"tool":"Codex","id":"a"}],
                "left":[{"tool":"Codex","id":"b"}]
            })
        );
        fetch(&mut d, json!([a, other, item("c")]), "note");
        let ordered = line(&d, &mut seen).unwrap();
        assert_eq!(ordered["panels"][0]["id"], "inbox");
        assert_eq!(
            ordered["inbox_changes"],
            json!({"entered":[],"changed":[],"left":[]})
        );
        fetch(&mut d, json!([]), "empty");
        let empty = line(&d, &mut seen).unwrap();
        assert_eq!(empty["inbox_changes"]["left"].as_array().unwrap().len(), 3);
        assert_eq!(empty["agents"]["inbox"], json!([]));
        fetch(&mut d, json!([]), "no sessions");
        let note = line(&d, &mut seen).unwrap();
        assert_eq!(note["panels"].as_array().unwrap().len(), 1);
        assert_eq!(note["agents"]["note"], "no sessions");
    }

    #[test]
    fn each_evidence_change_is_news() {
        let mut d = board();
        let mut seen = None;
        let mut a = item("a");
        fetch(&mut d, json!([a]), "note");
        line(&d, &mut seen).unwrap();
        for (key, value) in [
            ("priority", json!("possible")),
            ("guess", json!(true)),
            ("signal", json!("rex")),
            ("reason", json!("Blocked")),
            ("project", json!("new")),
        ] {
            a[key] = value;
            fetch(&mut d, json!([a]), "note");
            let update = line(&d, &mut seen).unwrap();
            assert_eq!(
                update["inbox_changes"]["changed"],
                json!([{"tool":"Codex","id":"a"}])
            );
        }
    }

    #[test]
    fn ambiguous_either_side_requires_resync() {
        let mut d = board();
        let mut seen = None;
        fetch(&mut d, json!([]), "note");
        line(&d, &mut seen).unwrap();
        for rows in [
            json!([item("a"), item("a")]),
            json!([item(" ")]),
            json!([{"tool":"Codex"}]),
            json!([item("a")]),
        ] {
            fetch(&mut d, rows.clone(), "note");
            let update = line(&d, &mut seen).unwrap();
            assert_eq!(update["agents"]["inbox"], rows);
            assert_eq!(
                update["inbox_changes"],
                json!({"resync":true,"entered":[],"changed":[],"left":[]})
            );
            assert!(line(&d, &mut seen).is_none());
        }
    }

    #[test]
    fn stale_rows_survive_errors_and_recovery() {
        let mut d = board();
        let mut seen = None;
        let rows = json!([item("a")]);
        fetch(&mut d, rows.clone(), "note");
        line(&d, &mut seen).unwrap();
        d.panels[0].data = Err("panel failed".into());
        let failed = line(&d, &mut seen).unwrap();
        assert_eq!(failed["panels"][0]["error"], "panel failed");
        d.set_failed(0, "source failed".into());
        let stale = line(&d, &mut seen).unwrap();
        assert_eq!(stale["sources"][0]["error"], "source failed");
        assert_eq!(stale["agents"]["inbox"], rows);
        assert_eq!(stale["inbox_changes"]["left"], json!([]));
        assert!(line(&d, &mut seen).is_none());
        fetch(&mut d, rows, "note");
        let recovery = line(&d, &mut seen).unwrap();
        assert_eq!(recovery["sources"][0]["error"], Value::Null);
        assert_eq!(recovery["panels"][0]["error"], Value::Null);
        assert_eq!(
            recovery["inbox_changes"],
            json!({"entered":[],"changed":[],"left":[]})
        );
    }
}
