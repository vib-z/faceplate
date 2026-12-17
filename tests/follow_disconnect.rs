#![cfg(any(target_os = "macos", target_os = "linux"))]

#[path = "support/home.rs"]
mod home;

use home::Home;
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Follow(Child);

impl Drop for Follow {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_quiet_inbox_stops_when_its_reader_closes_the_pipe() {
    let home = Home::new("follow-disconnect");
    let child = home
        .faceplate()
        .args(["--json", "--follow", "agents", "--inbox", "--redact"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = Follow(child);
    let pipe = child.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(pipe);
        let mut line = String::new();
        let result = reader.read_line(&mut line);
        drop(reader);
        let _ = tx.send(result.map(|_| line));
    });
    let first = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("no full event")
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_secs(3) {
            panic!("follow kept scanning after its only reader disconnected");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "{status}");
    let event: serde_json::Value = serde_json::from_str(&first).unwrap();
    assert_eq!(event["event"], "full");
    assert_eq!(event["agents"]["inbox"], serde_json::json!([]));
}
