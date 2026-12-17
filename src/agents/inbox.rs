use super::{Pane, Scan, State, Turn, View, line, s};
use serde::Serialize;
use serde_json::Value;
use std::hash::{BuildHasher, RandomState};
use std::sync::LazyLock;

#[derive(Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum Priority {
    NeedsYou,
    Possible,
    Waiting,
}

#[derive(Serialize)]
struct Item<'a> {
    id: String,
    project: String,
    display: String,
    tool: &'a str,
    priority: Priority,
    label: &'static str,
    age: &'a str,
    reason: &'a str,
    signal: &'a str,
    guess: bool,
    active_at: i64,
}

pub(super) fn reason(turn: &Turn, signal: &str, pane: Option<&Pane>, guess: bool) -> &'static str {
    if signal == "rex" {
        return match pane.map(|p| p.state.as_str()) {
            Some("blocked") => "Rex reports blocked",
            Some("error") => "Rex reports error",
            Some("done") => "Rex reports done",
            _ => "Rex reports idle",
        };
    }
    match turn {
        Turn::Tool { .. } if guess => "Quiet tool, no result",
        Turn::Tool { approval: true, .. } => "Approval requested",
        Turn::Tool { name, .. } if name == "ExitPlanMode" => "Plan review requested",
        Turn::Tool { .. } => "Question pending",
        Turn::Replied => "Turn ended",
        _ => "No recent activity",
    }
}

// One seed across refresh threads. No registry of past sessions or aliases.
static ALIASES: LazyLock<RandomState> = LazyLock::new(RandomState::new);

pub(super) fn project(document: &Value, view: View, scan: Option<&Scan>) -> Value {
    let sessions = document["sessions"].as_array().unwrap();
    let mut items = Vec::new();
    for row in sessions {
        let guess = row["guess"] == true;
        let priority = if row["state"] == State::NeedsYou.word() {
            if guess { Priority::Possible } else { Priority::NeedsYou }
        } else if row["state"] == State::Waiting.word() {
            Priority::Waiting
        } else {
            continue;
        };
        let label = match priority {
            Priority::NeedsYou => "Needs you",
            Priority::Possible => "Possible",
            Priority::Waiting => "Waiting",
        };
        let signal = s(&row["signal"]);
        let reason = match (signal, &priority) {
            ("demo", Priority::NeedsYou) => "Sample prompt",
            ("demo", _) => "Sample turn ended",
            _ => s(&row["reason"]),
        };
        let tool = s(&row["tool"]);
        let id = s(&row["id"]);
        let project = s(&row["project"]);
        let (id, project) = if view == View::RedactedInbox {
            (
                format!("s-{:016x}", ALIASES.hash_one(("session", tool, id))),
                format!("p-{:016x}", ALIASES.hash_one(("project", project))),
            )
        } else {
            (line(id, 128), line(project, 64))
        };
        items.push(Item {
            id,
            display: project.clone(),
            project,
            tool,
            priority,
            label,
            age: s(&row["age"]),
            reason,
            signal,
            guess,
            active_at: row["active_at"].as_i64().unwrap_or_default(),
        });
    }
    items.sort_by(|a, b| {
        (&a.priority, a.active_at, &a.id, a.tool, &a.project)
            .cmp(&(&b.priority, b.active_at, &b.id, b.tool, &b.project))
    });
    // Number namesakes by projected identity, independent of priority and age.
    let mut groups = std::collections::HashMap::new();
    for item in &mut items {
        groups.entry(item.project.clone()).or_insert_with(Vec::new).push(item);
    }
    for group in groups.values_mut().filter(|g| g.len() > 1) {
        group.sort_by(|a, b| (&a.id, a.tool).cmp(&(&b.id, b.tool)));
        for (i, item) in group.iter_mut().enumerate() {
            item.display = format!("#{} {}", i + 1, item.project);
        }
    }

    let note = if sessions.is_empty() {
        "No sessions seen.\nTry --since 7d or --demo."
    } else if items.is_empty() {
        "Nothing pending.\nSessions are working or idle."
    } else {
        "Possible is a guess.\nAgo is time since last activity."
    };
    let mut doc = serde_json::json!({"inbox": items, "note": note});
    if let Some(scan) = scan {
        let scanned = scan.files.len();
        let omitted = scan.omitted;
        doc["coverage"] = serde_json::json!({ "scanned": scanned, "omitted": omitted });
        if omitted > 0 {
            let hint = if scanned < 200 { "Raise --limit (max 200)." } else { "At the 200-file limit." };
            doc["note"] = format!("{scanned} scanned, {omitted} omitted.\n{hint}").into();
        }
    }
    if view == View::RedactedInbox {
        doc["redacted"] = Value::Bool(true);
    }
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_group_projects_and_survive_refresh_without_clipping_ids() {
        let mut demo = crate::agents::demo(1_800_000_000);
        let prefix = "private".repeat(24);
        for i in 0..2 {
            let row = &mut demo["sessions"][i];
            row["id"] = format!("{prefix}{i}").into();
            row["project"] = "same".into();
            row["tool"] = "Codex".into();
        }
        let first = project(&demo, View::RedactedInbox, None);
        let items = &first["inbox"];
        assert_eq!(items[0]["project"], items[1]["project"]);
        assert_ne!(items[0]["id"], items[1]["id"]);
        assert!(!first.to_string().contains("private"));
        assert!(!first.to_string().contains("same"));
        demo["sessions"].as_array_mut().unwrap().remove(0);
        let refreshed = project(&demo, View::RedactedInbox, None);
        assert_ne!(items[0]["display"], items[1]["display"]);
        assert_eq!(items[1]["id"], refreshed["inbox"][0]["id"]);
        assert_eq!(items[1]["project"], refreshed["inbox"][0]["display"]);
    }

    #[test]
    fn narrow_inbox_explains_the_guess_and_the_clock() {
        use crate::agents::stock_board;
        use crate::dash::ui::{Dash, Fetched};
        use crate::theme::{Palette, Preset};

        let board = stock_board(None, true, View::Inbox, super::super::CAP).unwrap();
        let mut d = Dash::new(board, Palette::preset(Preset::Terminal), vec![]);
        let doc = project(&crate::agents::demo(1_800_000_000), View::Inbox, None);
        d.set_fetched(0, Fetched {
            at: crate::views::now(),
            result: serde_json::json!({"content": [{"type": "text", "text": doc.to_string()}]}),
        });
        for width in [36, 40, 48, 54, 80] {
            let text = crate::dash::print(&d, width);
            assert!(text.contains("Possible") && text.contains("guess"), "{text}");
            assert!(text.contains("last activity"), "{text}");
        }
    }

    #[test]
    fn inbox_demo_explains_only_the_two_sessions_that_need_a_look() {
        let demo = crate::agents::demo(1_800_000_000);
        let view = project(&demo, View::Inbox, None);
        let items = view["inbox"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["project"], "billing-api");
        assert_eq!(items[0]["priority"], "needs_you");
        assert_eq!(items[1]["project"], "web-app");
        assert_eq!(items[1]["priority"], "waiting");
        for item in items {
            assert!(item["reason"].as_str().is_some_and(|s| !s.is_empty()));
            assert_eq!(item["signal"], "demo");
            assert_eq!(item["guess"], false);
        }
        assert!(view.get("calls").is_none());
        assert!(!view.to_string().contains("Migrate invoices"));
    }
}
