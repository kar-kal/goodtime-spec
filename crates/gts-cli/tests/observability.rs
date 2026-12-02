use gts_kernel::{App, WorkerGrantRequest};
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
fn audit_and_journal_commands_export_observability() {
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

    let worker = gts_identity::generate_keys().unwrap();
    app.enroll_worker(
        &meta,
        WorkerGrantRequest {
            principal: "worker@example".into(),
            worker_public_key: worker.public_pem.clone(),
            actions: vec!["command".into()],
            run_id: None,
            node: None,
            ttl_seconds: 3600,
        },
    )
    .unwrap();
    let registry = run(&root, &["--json", "workers"]);
    assert_eq!(registry["workers"][0]["principal"], "worker@example");
    assert_eq!(registry["workers"][0]["status"], "active");
    assert!(registry["authority"]["current_public_key"].is_string());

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

    let journal = dir.path().join("journal");
    fs::create_dir_all(&journal).unwrap();
    fs::write(journal.join("1.response.json"), b"{}").unwrap();
    fs::write(journal.join("2.started"), b"payload").unwrap();
    fs::write(journal.join("3.expired"), b"payload").unwrap();
    fs::write(journal.join(".4.tmp"), b"partial").unwrap();
    let status = run(
        &root,
        &["--json", "journal", "--dir", journal.to_str().unwrap()],
    );
    assert_eq!(status["responses"], 1);
    assert_eq!(status["started"], 1);
    assert_eq!(status["expired"], 1);
    assert_eq!(status["temporary"], 1);
    assert_eq!(status["newest_response_id"], 1);
}
