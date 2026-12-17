use serde_json::Value;
use std::process::Command;

#[test]
fn redacted_demo_hides_projects_and_ids_at_the_cli_boundary() {
    let home = std::env::temp_dir().join(format!("faceplate-redact-{}", std::process::id()));
    std::fs::create_dir(&home).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_faceplate"))
            .env("HOME", &home)
            .env("CODEX_HOME", home.join("codex"))
            .env("CLAUDE_CONFIG_DIR", home.join("claude"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env_remove("REX_BLOCK")
            .env_remove("REX_SERVER")
            .args(args)
            .output()
            .unwrap()
    };
    let redacted = || {
        let out = run(&["--json", "agents", "--demo", "--inbox", "--redact"]);
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{err}");
        let text = String::from_utf8(out.stdout).unwrap();
        for name in ["billing-api", "web-app", "demo-0", "demo-1"] {
            assert!(!text.contains(name) && !err.contains(name), "{name} is still visible");
        }
        let board: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(board["agents"]["redacted"], true);
        board["agents"]["inbox"].clone()
    };
    let rows = redacted();
    assert_eq!(rows.as_array().unwrap().len(), 2);
    assert_eq!(rows[0]["priority"], "needs_you");
    let next = redacted();
    for key in ["project", "id"] {
        assert_ne!(rows[0][key], next[0][key]);
    }
    let plain = run(&["--json", "agents", "--demo", "--inbox"]);
    assert!(plain.status.success());
    let board: Value = serde_json::from_slice(&plain.stdout).unwrap();
    assert!(board["agents"].get("redacted").is_none());
    assert_eq!(board["agents"]["inbox"][0]["project"], "billing-api");
    let invalid = run(&["agents", "--demo", "--redact"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("--inbox"));
    std::fs::remove_dir_all(home).unwrap();
}
