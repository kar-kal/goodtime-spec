use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gts"))
}

fn run(root: &PathBuf, args: &[&str]) -> Output {
    Command::new(binary())
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn report_and_next_are_read_only_and_exit_zero() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    assert!(run(&root, &["init", "--name", "demo"]).status.success());
    let run_path = root.join(".goodtime/run.nexus");
    let events_path = root.join(".goodtime/events.ndjson");
    let before_run = fs::read(&run_path).unwrap();
    let before_events = fs::read(&events_path).unwrap();
    for command in ["report", "next"] {
        let output = run(&root, &[command, "--json"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert_eq!(fs::read(run_path).unwrap(), before_run);
    assert_eq!(fs::read(events_path).unwrap(), before_events);
}

#[test]
fn doctor_warns_on_gate_failure_but_fails_on_damaged_state() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    assert!(run(&root, &["init", "--name", "demo"]).status.success());
    let healthy = run(&root, &["doctor", "--json"]);
    assert!(healthy.status.success());
    let body = String::from_utf8_lossy(&healthy.stdout);
    assert!(body.contains("gate failure"));

    fs::write(root.join(".goodtime/run.nexus"), "broken").unwrap();
    let damaged = run(&root, &["doctor", "--json"]);
    assert_eq!(damaged.status.code(), Some(1));
}
