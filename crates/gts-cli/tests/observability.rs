use gts_kernel::App;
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
fn audit_command_exports_observability() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("run");
    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(root.join("GUIDE.md"), "# Guide\n").unwrap();
    fs::write(root.join("reviews/N-001.md"), "PASS\n").unwrap();
    let app = App::open(&root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    app.init("obs", RunKind::Docs, Profile::Standard).unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();
    app.add_node(
        &meta,
        "Write guide",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    app.review(
        &review,
        "N-001",
        gts_model::Verdict::Pass,
        "reviews/N-001.md",
    )
    .unwrap();

    let audit_path = root.join("evidence/audit.json");
    let summary = run(
        &root,
        &["--json", "audit", "--output", audit_path.to_str().unwrap()],
    );
    assert_eq!(summary["path"], audit_path.display().to_string());
    let audit: Value = serde_json::from_slice(&fs::read(&audit_path).unwrap()).unwrap();
    assert_eq!(audit["run"], "001-obs");
    assert!(audit["events"].as_array().unwrap().len() >= 3);
    assert!(audit["actors"].get("meta:meta-1").is_some());
}
