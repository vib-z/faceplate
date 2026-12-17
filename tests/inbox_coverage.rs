#[path = "support/home.rs"]
mod home;

use home::Home;
use serde_json::{Value, json};
use std::fs;
use std::time::{Duration, SystemTime};

#[test]
fn the_default_scan_warns_when_a_question_could_be_out_of_view() {
    let home = Home::new("coverage");
    let root = home.0.join("codex/sessions");
    fs::create_dir_all(&root).unwrap();
    let now = SystemTime::now();
    for n in 0..41 {
        let path = root.join(format!("rollout-{n}.jsonl"));
        let question = n == 40;
        let name = if question {
            "request_user_input"
        } else {
            "exec_command"
        };
        let session =
            json!({"type":"session_meta","payload":{"id":format!("s-{n}"),"cwd":"/example/shop"}});
        let call = json!({"type":"response_item","payload":{"type":"function_call","call_id":"q","name":name,"arguments":"{}"}});
        fs::write(&path, format!("{session}\n{call}\n")).unwrap();
        fs::File::open(&path)
            .unwrap()
            .set_modified(now - Duration::from_secs(if question { 32 } else { 2 }))
            .unwrap();
    }

    let read = |options: &[&str]| {
        let out = home
            .faceplate()
            .args(["--json", "agents", "--inbox"])
            .args(options)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["agents"].clone()
    };
    let limited = read(&[]);
    assert_eq!(limited["coverage"]["scanned"], 40);
    assert_eq!(limited["coverage"]["omitted"], 1);
    assert!(
        !limited["note"]
            .as_str()
            .unwrap()
            .contains("Nothing pending")
    );
    assert_eq!(
        read(&["--since", "25s"])["coverage"],
        json!({"scanned":40,"omitted":0,"unknown":0,"read_errors":0})
    );
    let wider = read(&["--limit", "50"]);
    assert_eq!(
        wider["coverage"],
        json!({"scanned":41,"omitted":0,"unknown":0,"read_errors":0})
    );
    assert_eq!(read(&["--limit", "200"])["coverage"], wider["coverage"]);
    assert_eq!(wider["inbox"][0]["id"], "s-40");
    assert_eq!(wider["inbox"][0]["priority"], "needs_you");
}

#[test]
fn limit_only_accepts_one_to_two_hundred_for_local_inboxes() {
    let home = Home::new("limit");
    for args in [
        &["--limit", "5"][..],
        &["--inbox", "--demo", "--limit", "5"],
        &["--inbox", "--limit", "0"],
        &["--inbox", "--limit", "201"],
        &["--inbox", "--limit", "abc"],
    ] {
        let out = home.faceplate().arg("agents").args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("--limit"));
    }
    for args in [&["--demo", "--inbox"][..], &[]] {
        let out = home
            .faceplate()
            .args(["--json", "agents"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success());
        let board: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert!(board["agents"].get("coverage").is_none());
    }
}

#[test]
fn tied_sessions_have_distinct_project_labels_even_when_redacted() {
    let home = Home::new("namesakes");
    let root = home.0.join("codex/sessions");
    fs::create_dir_all(&root).unwrap();
    let modified = SystemTime::now() - Duration::from_secs(15);
    let id = |n| format!("019db30b-b130-7534-b2d2-{n:012}");
    for n in (0..8).rev() {
        let path = root.join(format!("rollout-{n}.jsonl"));
        let session = json!({"type":"session_meta","payload":{"id":id(n),"cwd":"/example/shop"}});
        let call = json!({"type":"response_item","payload":{"type":"function_call","call_id":"q","name":"request_user_input","arguments":"{}"}});
        fs::write(&path, format!("{session}\n{call}\n")).unwrap();
        fs::File::open(path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
    }
    let run = |mode: &[&str], options: &[&str]| {
        let out = home
            .faceplate()
            .args(mode)
            .args(["agents", "--inbox"])
            .args(options)
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out.stderr);
        String::from_utf8(out.stdout).unwrap()
    };
    let single: Value = serde_json::from_str(&run(&["--json"], &["--limit", "1"])).unwrap();
    assert_eq!(single["agents"]["inbox"][0]["id"], id(0));
    assert_eq!(single["agents"]["inbox"][0]["display"], "shop");
    for args in [&[][..], &["--redact"]] {
        let output = run(&["--json"], args);
        let board: Value = serde_json::from_str(&output).unwrap();
        let items = board["agents"]["inbox"].as_array().unwrap();
        assert_eq!(items.len(), 8);
        if !args.is_empty() {
            assert!(!output.contains("shop") && !output.contains("019db30b"));
        }
        let mut marks = std::collections::HashSet::new();
        for (n, item) in items.iter().enumerate() {
            if args.is_empty() {
                assert_eq!(item["id"], id(n));
                assert_eq!(item["project"], "shop");
            }
            let project = item["project"].as_str().unwrap();
            let display = item["display"].as_str().unwrap();
            let mark = display.strip_suffix(&format!(" {project}")).unwrap();
            assert!(mark.starts_with('#') && mark.len() <= 11);
            assert!(marks.insert(mark));
        }
        let text = run(
            &["--print", "--width", "36"],
            &[args, &["--limit", "7"]].concat(),
        );
        assert!(
            text.contains("7 scanned, 1 omitted") && text.contains("--limit"),
            "{text}"
        );
        let visible: std::collections::HashSet<_> = text
            .lines()
            .filter(|line| line.contains("Needs you"))
            .map(|line| {
                line.split_once('#')
                    .unwrap()
                    .1
                    .split_whitespace()
                    .next()
                    .unwrap()
            })
            .collect();
        assert_eq!(visible.len(), 7, "{text}");
        assert!(visible.iter().all(|mark| !mark.contains('…')), "{text}");
        if args.is_empty() {
            assert!(
                visible
                    .iter()
                    .all(|mark| marks.contains(format!("#{mark}").as_str()))
            );
        } else {
            assert!(!text.contains("shop") && !text.contains("019db30b"));
        }
    }
}

#[test]
fn short_ids_are_readable_at_36_columns() {
    let home = Home::new("short-marks");
    let root = home.0.join("codex/sessions");
    fs::create_dir_all(&root).unwrap();
    for id in ["s-1", "s-1234"] {
        let path = root.join(format!("rollout-{id}.jsonl"));
        let session = json!({"type":"session_meta","payload":{"id":id,"cwd":"/example/shop"}});
        let call = json!({"type":"response_item","payload":{"type":"function_call","call_id":"q","name":"request_user_input","arguments":"{}"}});
        fs::write(&path, format!("{session}\n{call}\n")).unwrap();
        fs::File::open(path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(15))
            .unwrap();
    }
    let out = home
        .faceplate()
        .args(["--print", "--width", "36", "agents", "--inbox"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("#co-s-1 ") && text.contains("#co-s-1234 "),
        "{text}"
    );
}

#[test]
fn unknown_files_count_inside_the_limit_and_leave_complete_calls_intact() {
    let home = Home::new("unknown-coverage");
    let root = home.0.join("codex/sessions");
    fs::create_dir_all(&root).unwrap();
    let now = SystemTime::now();
    for n in 0..201 {
        let path = root.join(format!("rollout-{n}.jsonl"));
        let content = if n == 1 {
            let call = json!({"type":"response_item","payload":{"type":"function_call","call_id":"q","name":"request_user_input"}});
            format!("{call}\n{{\"type\":")
        } else {
            "malformed\n".into()
        };
        fs::write(&path, content).unwrap();
        fs::File::open(path)
            .unwrap()
            .set_modified(now - Duration::from_secs(30 + n))
            .unwrap();
    }
    for limit in [1, 40, 200] {
        let run = |args: &[&str]| {
            let out = home
                .faceplate()
                .args(args)
                .args([
                    "agents",
                    "--inbox",
                    "--redact",
                    "--limit",
                    &limit.to_string(),
                ])
                .output()
                .unwrap();
            assert!(out.status.success());
            String::from_utf8(out.stdout).unwrap()
        };
        let board: Value = serde_json::from_str(&run(&["--json"])).unwrap();
        let doc = &board["agents"];
        let known = usize::from(limit > 1);
        assert_eq!(
            doc["coverage"],
            json!({"scanned":limit,"unknown":limit-known,"omitted":201-limit,"read_errors":0})
        );
        assert_eq!(doc["inbox"].as_array().unwrap().len(), known);
        if known > 0 {
            assert_eq!(doc["inbox"][0]["reason"], "Question pending");
        }
        let text = run(&["--print", "--width", "36"]);
        for line in doc["note"].as_str().unwrap().lines() {
            assert!(text.contains(line), "{text}");
        }
        assert!(
            text.contains("unknown") && text.contains("omitted"),
            "{text}"
        );
        assert!(!text.contains("rollout-"));
    }
}

#[test]
fn a_bad_session_root_warns_without_hiding_usable_rows() {
    let home = Home::new("bad-root");
    let run = |args: &[&str]| {
        let out = home
            .faceplate()
            .args(args)
            .args(["agents", "--inbox", "--redact", "--limit", "2"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        for secret in [
            "bad-root",
            "private-team",
            "private-id",
            "Not a directory",
            "rollout-",
        ] {
            assert!(!text.contains(secret), "{text}");
        }
        text
    };
    let read = || serde_json::from_str::<Value>(&run(&["--json"])).unwrap()["agents"].clone();
    fs::create_dir_all(home.0.join("claude")).unwrap();
    fs::write(home.0.join("claude/projects"), "not a directory").unwrap();
    let bad = read();
    assert_eq!(bad["coverage"]["read_errors"], 1);
    assert!(bad["note"].as_str().unwrap().contains("incomplete"));
    let root = home.0.join("codex/sessions");
    fs::create_dir_all(&root).unwrap();
    let session =
        json!({"type":"session_meta","payload":{"id":"private-id","cwd":"/private-team"}});
    let call = json!({"type":"response_item","payload":{"type":"function_call","call_id":"q","name":"request_user_input"}});
    let now = SystemTime::now();
    for (n, content) in [
        format!("{session}\n{call}\n"),
        String::new(),
        "partial".into(),
    ]
    .iter()
    .enumerate()
    {
        let path = root.join(format!("rollout-{n}.jsonl"));
        fs::write(&path, content).unwrap();
        fs::File::open(path)
            .unwrap()
            .set_modified(now - Duration::from_secs(20 + n as u64))
            .unwrap();
    }
    std::os::unix::fs::symlink(root.join("missing"), root.join("rollout-link.jsonl")).unwrap();
    let partial = read();
    assert_eq!(
        partial["coverage"],
        json!({"scanned":2,"omitted":1,"unknown":1,"read_errors":1})
    );
    assert_eq!(partial["inbox"][0]["reason"], "Question pending");
    let text = run(&["--print", "--width", "36"]);
    for expected in ["incomplete", "1 read error", "1 unknown", "1 omitted"] {
        assert!(text.contains(expected), "{text}");
    }
}
