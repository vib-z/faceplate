#[path = "support/home.rs"]
mod home;

use home::Home;
use serde_json::Value;

#[test]
fn inspection_explains_the_spec_without_reading_sources() {
    let home = Home::new("inspect");
    let out = home
        .faceplate()
        .args([
            "--json",
            "dash",
            "--inspect",
            "tests/fixtures/dash_local.toml",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let plan: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(plan["title"], "Shop, live");
    assert_eq!(plan["sources"][0]["kind"], "file");
    assert_eq!(plan["sources"][2]["kind"], "exec");
    assert_eq!(plan["sources"][2]["refresh_every"], 30);
    assert_eq!(plan["panels"][3]["source_id"], "listing");
    assert_eq!(plan["actions"].as_array().unwrap().len(), 0);
    assert!(plan["panels"][0].get("data").is_none());
    assert_eq!(std::fs::read_dir(&home.0).unwrap().count(), 0);
}

fn inspect(home: &Home, name: &str, json: bool) -> String {
    let mut cmd = home.faceplate();
    if json {
        cmd.arg("--json");
    }
    let out = cmd.args(["dash", "--inspect", name]).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn gallery_board_describes_commands_and_input_without_arguments() {
    let home = Home::new("inspect-gallery");
    let text = inspect(&home, "gallery/herdr.toml", false);
    assert!(text.contains("runs local program hc") && text.contains("every 5s"));
    assert!(text.contains("Answer (needs + input)"));
    assert!(!text.contains("--force"));
    let plan: Value = serde_json::from_str(&inspect(&home, "gallery/herdr.toml", true)).unwrap();
    assert_eq!(plan["actions"][0]["panel_id"], "needs");
    assert_eq!(plan["actions"][0]["input"], true);
    assert_eq!(plan["actions"][2]["kind"], "exec");
    assert_eq!(std::fs::read_dir(&home.0).unwrap().count(), 0);
}

#[test]
fn saved_name_preserves_legacy_folders_and_prefers_current_library() {
    let home = Home::new("inspect-saved");
    let legacy = home.0.join(".config/rex-mcp-view");
    let cache = home.0.join(".cache/rex-mcp-view");
    let current = home.0.join(".config/faceplate");
    std::fs::create_dir_all(&cache).unwrap();
    for (dir, title) in [(&legacy, "Old"), (&current, "New")] {
        std::fs::create_dir_all(dir.join("dashboards")).unwrap();
        std::fs::write(
            dir.join("dashboards/inspect.toml"),
            format!("title = '{title}'\n[[panel]]\ntitle = 'Now'\nkind = 'clock'"),
        )
        .unwrap();
        let plan: Value = serde_json::from_str(&inspect(&home, "inspect", true)).unwrap();
        assert_eq!(plan["title"], title);
        assert!(plan["panels"][0]["source_id"].is_null());
        assert_eq!(current.exists(), dir == &current);
        assert!(!legacy.is_symlink() && !cache.is_symlink());
        assert!(!home.0.join(".cache/faceplate").exists());
    }
}

#[test]
fn every_transport_is_described_without_starting_it_or_exposing_values() {
    let home = Home::new("inspect-effects");
    let path = home.0.join("board.toml");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let stub = home.0.join("probe");
        std::fs::write(&stub, "#!/bin/sh\necho ran > \"$HOME/started\"\n").unwrap();
        std::fs::set_permissions(stub, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    std::fs::write(
        &path,
        r#"
title = "Local\u001b[31m\nBoard"
refresh_every = "2s"
[[source]]
id = "disk"
file = "missing.json"
[[source]]
id = "process"
exec = ["./probe", "private-exec"]
[[source]]
id = "sessions"
builtin = "agents"
since = "2h"
[[source]]
id = "mail"
connector = "Gmail"
tool = "list_threads"
args = { query = "private-query" }
[[source]]
id = "pipe"
command = ["./probe", "private-flag"]
tool = "list_tasks"
[[source]]
id = "web"
url = "https://example.invalid/private-path?q=private-query#private-fragment"
tool = "list_items"
[[panel]]
id = "items"
title = "List\u0007"
source = "web"
kind = "a2ui"
[[action]]
key = "a"
label = "Select"
panel = "items"
on = "choose"
source = "web"
tool = "choose_item"
args = { data = "private-action" }
[[action]]
key = "b"
label = "Send"
source = "mail"
tool = "send_mail"
[[action]]
key = "c"
label = "Close"
command = ["./probe", "private-action-flag"]
tool = "close_task"
[[action]]
key = "d"
label = "Execute"
exec = ["./probe", "private-value"]
confirm = "private-confirm"
"#,
    )
    .unwrap();
    let name = path.to_str().unwrap();
    let json = inspect(&home, name, true);
    let text = inspect(&home, name, false);
    for output in [&json, &text] {
        assert!(!output.contains("private-"));
        assert!(!output.contains(['\x1b', '\x07']));
        for expected in [
            "missing.json",
            "Claude Code and Codex",
            "Gmail",
            "local MCP server probe",
            "example.invalid",
            "choose_item",
            "approvals checked",
        ] {
            assert!(
                output.to_lowercase().contains(&expected.to_lowercase()),
                "{expected}: {output}"
            );
        }
    }
    let plan: Value = serde_json::from_str(&json).unwrap();
    assert!(
        !plan["title"]
            .as_str()
            .unwrap()
            .chars()
            .any(char::is_control)
    );
    assert_eq!(plan["sources"][3]["refresh_every"], 300);
    assert_eq!(plan["actions"][0]["on"], "choose");
    for (i, kind) in ["mcp_http", "connector", "mcp_stdio", "exec"]
        .iter()
        .enumerate()
    {
        assert_eq!(plan["actions"][i]["kind"], *kind);
    }
    assert!(!home.0.join("started").exists());
}

#[test]
fn invalid_specs_and_flag_combinations_fail_closed() {
    let home = Home::new("inspect-invalid");
    let path = home.0.join("bad.toml");
    for bad in [
        "title = 'private-bad",
        "title = 'x'\n[[source]]\nid = 'bad'\nurl = 'https://private-user:private-pass@example.invalid'\ntool = 'list'\n[[panel]]\ntitle = 'Now'\nkind = 'clock'",
    ] {
        std::fs::write(&path, bad).unwrap();
        let out = home
            .faceplate()
            .args(["--json", "dash", "--inspect"])
            .arg(&path)
            .output()
            .unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private-"));
    }
    for args in [
        "",
        "check board",
        "save board file",
        "board --replace",
        "board --seed s=data",
        "board --follow",
    ] {
        let out = home
            .faceplate()
            .args(["dash", "--inspect"])
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args}");
    }
}
