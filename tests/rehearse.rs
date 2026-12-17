use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_faceplate"))
        .arg("rehearse")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !input.is_empty() {
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    }
    child.wait_with_output().unwrap()
}

fn report(v: &Value) -> Value {
    let result = run(&["--json"], &v.to_string());
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn isolates_two_changes_despite_the_third() {
    let result = run(&["--json", "--demo"], "");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let data: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(data["minimal"], json!([3]));
    assert_eq!(data["cases"][3]["state"], "different");
    assert_eq!(data["cases"][7]["state"], "different");
    assert_eq!(data["cases"][3]["observed"], "North Pier");
    assert_eq!(data["cases"][3]["attempts"], 2);
    assert_eq!(data["cases"][0]["state"], "match");
    assert_eq!(data["cases"][4]["state"], "match");
    let text = run(&["--demo"], "");
    assert!(
        String::from_utf8(text.stdout)
            .unwrap()
            .contains("background-save + quick-confirm")
    );
}

#[test]
fn leaves_unknown_or_inconsistent_subsets_unresolved() {
    let mut v = json!({"changes":["a","b"],"runs":[]});
    for mask in [0, 1, 3] {
        for _ in 0..2 {
            v["runs"]
                .as_array_mut()
                .unwrap()
                .push(json!({"mask":mask,"expected":"a","observed":if mask==3{"b"}else{"a"}}));
        }
    }
    assert_eq!(report(&v)["minimal"], json!([]));
    let pair = json!({"mask":2,"expected":"a","observed":"a"});
    v["runs"].as_array_mut().unwrap().push(pair.clone());
    assert_eq!(report(&v)["cases"][2]["state"], "unknown");
    v["runs"].as_array_mut().unwrap().push(pair);
    assert_eq!(report(&v)["minimal"], json!([3]));
    v["runs"][7]["observed"] = json!("b");
    assert_eq!(report(&v)["cases"][2]["state"], "unstable");
    assert_eq!(report(&v)["minimal"], json!([]));
    v["runs"][6]["observed"] = json!("b");
    assert_eq!(report(&v)["minimal"], json!([2]));
    v["runs"][0]["observed"] = json!("b");
    v["runs"][1]["observed"] = json!("b");
    assert_eq!(report(&v)["minimal"], json!([]));
}
