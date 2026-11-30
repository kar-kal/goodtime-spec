use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn gts() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gts"))
}

fn run(root: &Path, args: &[&str]) -> Value {
    let output = Command::new(gts())
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn relative_workspace_root_can_close_and_renew() {
    let current = std::env::current_dir().unwrap();
    let dir = tempfile::tempdir_in(&current).unwrap();
    let relative = dir.path().strip_prefix(&current).unwrap();
    run(
        relative,
        &[
            "init",
            "--name",
            "first",
            "--kind",
            "docs",
            "--profile",
            "standard",
        ],
    );
    run(
        relative,
        &[
            "cycle",
            "close",
            "--reason",
            "first cycle complete",
            "--actor",
            "operator",
            "--actor-session",
            "operator-1",
        ],
    );
    let renewed = run(
        relative,
        &[
            "cycle",
            "renew",
            "--name",
            "second",
            "--kind",
            "code",
            "--profile",
            "standard",
            "--actor",
            "operator",
            "--actor-session",
            "operator-1",
        ],
    );
    assert_eq!(renewed["run"]["id"], "002-second");
    assert!(dir.path().join(".goodtime/run.nexus").exists());
    assert!(dir.path().join(".goodtime/archive").is_dir());
}
