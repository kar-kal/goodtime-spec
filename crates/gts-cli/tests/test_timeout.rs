use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn gts() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gts"))
}

fn output(root: &Path, args: &[&str]) -> Output {
    Command::new(gts())
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

fn run(root: &Path, args: &[&str]) -> Value {
    let output = output(root, args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn test_timeout_defaults_propagates_and_rejects_zero_without_mutation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    run(root, &["init", "--name", "timeout-cli", "--kind", "code"]);
    run(
        root,
        &[
            "req",
            "add",
            "--text",
            "Tests SHALL declare a timeout",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    run(
        root,
        &[
            "node",
            "add",
            "--text",
            "Declare timeout",
            "--implements",
            "FR-001",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    let default = run(
        root,
        &[
            "test",
            "add",
            "--text",
            "default timeout",
            "--node",
            "N-001",
            "--verifies",
            "FR-001",
            "--runner",
            "unittest",
            "--file",
            "tests/test_default.py",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    assert_eq!(default["timeout_secs"], 600);
    let explicit = run(
        root,
        &[
            "test",
            "add",
            "--text",
            "explicit timeout",
            "--node",
            "N-001",
            "--verifies",
            "FR-001",
            "--runner",
            "unittest",
            "--file",
            "tests/test_explicit.py",
            "--timeout",
            "17",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    assert_eq!(explicit["timeout_secs"], 17);

    let events = std::fs::read_to_string(root.join(".goodtime/events.ndjson")).unwrap();
    let before = events.lines().count();
    let rejected = output(
        root,
        &[
            "test",
            "add",
            "--text",
            "zero timeout",
            "--node",
            "N-001",
            "--verifies",
            "FR-001",
            "--runner",
            "unittest",
            "--file",
            "tests/test_zero.py",
            "--timeout",
            "0",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("timeout_secs must be positive"));
    let events = std::fs::read_to_string(root.join(".goodtime/events.ndjson")).unwrap();
    assert_eq!(events.lines().count(), before);
    let graph = std::fs::read_to_string(root.join(".goodtime/run.nexus")).unwrap();
    assert!(!graph.contains("zero timeout"));
}
