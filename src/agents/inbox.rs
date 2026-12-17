use super::{Pane, State, Turn, s};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum Priority {
    NeedsYou,
    Possible,
    Waiting,
}

#[derive(Serialize)]
struct Item<'a> {
    id: &'a str,
    project: &'a str,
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

pub(super) fn project(document: &Value) -> Value {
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
        items.push(Item {
            id: s(&row["id"]),
            project: s(&row["project"]),
            tool: s(&row["tool"]),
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
        (&a.priority, a.active_at, a.id, a.tool, a.project)
            .cmp(&(&b.priority, b.active_at, b.id, b.tool, b.project))
    });
    let note = if sessions.is_empty() {
        "No sessions seen.\nTry --since 7d or --demo."
    } else if items.is_empty() {
        "Nothing pending.\nSessions are working or idle."
    } else {
        "Possible is a guess.\nAgo is time since last activity."
    };
    serde_json::json!({"inbox": items, "note": note})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_inbox_explains_the_guess_and_the_clock() {
        use crate::agents::{View, stock_board};
        use crate::dash::ui::{Dash, Fetched};
        use crate::theme::{Palette, Preset};

        let board = stock_board(None, true, View::Inbox).unwrap();
        let mut d = Dash::new(board, Palette::preset(Preset::Terminal), vec![]);
        let doc = project(&crate::agents::demo(1_800_000_000));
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
        let view = project(&demo);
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
