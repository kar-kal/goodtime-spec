use gts_app::App;
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn gts() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gts"))
}

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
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
fn checkpoint_create_and_verify_bind_the_event_head() {
    let dir = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    app.init("checkpoint cli", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();
    let checkpoint_path = state.path().join("checkpoint.json");
    let created = run(
        root,
        &[
            "--json",
            "checkpoint",
            "create",
            "--output",
            checkpoint_path.to_str().unwrap(),
        ],
    );
    assert_eq!(created["run_id"], "001-checkpoint-cli");
    assert_eq!(created["seq"], 1);
    let checkpoint: Value = serde_json::from_slice(&fs::read(&checkpoint_path).unwrap()).unwrap();
    assert_eq!(checkpoint["schema"], "goodtime-spec/checkpoint/v1");

    let authority = root.join(".goodtime/authority.spki.pem");
    let verified = run(
        root,
        &[
            "--json",
            "checkpoint",
            "verify",
            checkpoint_path.to_str().unwrap(),
            "--authority-key",
            authority.to_str().unwrap(),
        ],
    );
    assert_eq!(verified["ok"], true);
    assert_eq!(verified["seq"], 1);

    let mut tampered = checkpoint;
    tampered["claim"]["event_head"] = Value::String("d".repeat(64));
    let tampered_path = state.path().join("tampered.json");
    fs::write(
        &tampered_path,
        serde_json::to_vec_pretty(&tampered).unwrap(),
    )
    .unwrap();
    let output = Command::new(gts())
        .arg("--root")
        .arg(root)
        .args(["checkpoint", "verify", tampered_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("FAIL"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
