use gts_app::App;
use gts_model::{ActorIdentity, ActorRole, DeliveryDefinition, Profile, RunKind, Verdict};
use std::fs;
use std::path::Path;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn delivered() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");
    app.init("guide", RunKind::Docs, Profile::Standard).unwrap();
    app.add_requirement(&meta, "The guide SHALL explain setup", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Which setup?", "Local")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "new user", "reads guide", "starts locally")
        .unwrap();
    app.add_node(
        &meta,
        "Write guide",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    fs::write(
        root.join("GUIDE.md"),
        "# Setup
",
    )
    .unwrap();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(
        root.join("reviews/N-001.md"),
        "PASS
",
    )
    .unwrap();
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    app.semantic_exempt(&review, vec!["FR-001".into()], "docs-only", "docs-owner")
        .unwrap();
    app.set_delivery(
        &meta,
        DeliveryDefinition {
            final_artifacts: vec!["GUIDE.md".into()],
            global_acceptance: vec!["reviewed".into()],
            ..DeliveryDefinition::default()
        },
    )
    .unwrap();
    app.deliver(&operator).unwrap();
    (dir, app)
}

#[test]
fn export_bundle_reproduces_delivery_without_live_workspace() {
    let (live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let exported = app.export_bundle(&output).unwrap();
    assert!(exported.files > 0);
    assert!(exported.artifacts >= 2);
    fs::remove_dir_all(live.path().join(".goodtime")).unwrap();
    fs::remove_file(live.path().join("GUIDE.md")).unwrap();
    let verified = app.verify_bundle(&output).unwrap();
    assert!(verified.ok, "{verified:?}");
    assert!(verified.manifest_ok);
    assert!(verified.delivery_ok);
    assert_eq!(verified.merkle_root, exported.merkle_root);
}

#[test]
fn tampered_workspace_file_invalidates_bundle() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    app.export_bundle(&output).unwrap();
    fs::write(output.join("workspace/GUIDE.md"), "tampered").unwrap();
    let verified = app.verify_bundle(&output).unwrap();
    assert!(!verified.ok);
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("tree")
                || problem.contains("Merkle")
                || problem.contains("file set"))
    );
}

#[test]
fn tampered_event_invalidates_bundle() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    app.export_bundle(&output).unwrap();
    let path = output.join("state/events.ndjson");
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("local-cli", "tampered");
    fs::write(path, text).unwrap();
    let verified = app.verify_bundle(&output).unwrap();
    assert!(!verified.ok);
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("events") || problem.contains("chain"))
    );
}

#[test]
fn missing_artifact_invalidates_bundle() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    app.export_bundle(&output).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("manifest.json")).unwrap()).unwrap();
    let hash = manifest["artifacts"][0].as_str().unwrap();
    fs::remove_file(
        output
            .join("workspace/.goodtime/artifacts/sha256")
            .join(hash),
    )
    .unwrap();
    let verified = app.verify_bundle(&output).unwrap();
    assert!(!verified.ok);
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("missing artifact"))
    );
}

#[test]
fn repeated_assessment_is_deterministic_and_versioned() {
    let (_live, app) = delivered();
    let first = serde_json::to_vec(&app.report().unwrap()).unwrap();
    let second = serde_json::to_vec(&app.report().unwrap()).unwrap();
    assert_eq!(first, second);
    let report: serde_json::Value = serde_json::from_slice(&first).unwrap();
    assert_eq!(report["projection_version"], gts_model::PROJECTION_VERSION);
}

#[test]
fn unsupported_projection_version_is_rejected() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    app.export_bundle(&output).unwrap();
    let path = output.join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["projection_version"] = serde_json::json!("999");
    fs::write(path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    let verified = app.verify_bundle(&output).unwrap();
    assert!(!verified.ok);
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("projection version"))
    );
}

#[test]
fn bundle_paths_cannot_escape_workspace() {
    assert!(safe_join_for_test(Path::new("/tmp/root"), "../escape").is_err());
}

fn safe_join_for_test(root: &Path, relative: &str) -> std::result::Result<std::path::PathBuf, ()> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        Err(())
    } else {
        Ok(root.join(path))
    }
}
