use gts_kernel::App;
use gts_model::{
    ActorIdentity, ActorRole, DeliveryDefinition, EventBody, EvidenceSubjectKind, Profile, RunKind,
    Verdict,
};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[test]
fn research_run_attests_snapshot_detects_staleness_and_delivers() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");

    app.init("market research", RunKind::Research, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Research SHALL cite verified sources", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Format?", "JSON snapshot + report")
        .unwrap();
    app.add_scenario(
        &meta,
        "FR-001",
        "sources collected",
        "snapshot attested",
        "deliverable passes",
    )
    .unwrap();
    app.add_node(
        &meta,
        "Synthesize research report",
        vec!["FR-001".into()],
        Some("REPORT.md".into()),
        vec![],
    )
    .unwrap();

    app.start(&object, "N-001").unwrap();
    fs::write(dir.path().join("sources.json"), r#"{"sources": 12}"#).unwrap();
    fs::write(dir.path().join("REPORT.md"), "# Market Report\n").unwrap();
    app.produce(&object, "N-001").unwrap();

    // Object role cannot attest external snapshots.
    let denied = app
        .attest_snapshot(&object, "N-001", "sources.json", "12 public sources")
        .unwrap_err();
    assert!(denied.to_string().contains("cannot attestsnapshot"));

    // Review attests the external snapshot.
    let report = app
        .attest_snapshot(&review, "N-001", "sources.json", "12 public sources")
        .unwrap();
    assert_eq!(report.subject_kind, EvidenceSubjectKind::ExternalSnapshot);

    fs::create_dir_all(dir.path().join("reviews")).unwrap();
    fs::write(dir.path().join("reviews/N-001.md"), "PASS\n").unwrap();
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    app.set_delivery(
        &meta,
        DeliveryDefinition {
            final_artifacts: vec!["REPORT.md".into()],
            global_acceptance: vec!["research verified".into()],
            non_goals: vec![],
            constraints: vec![],
            reversibility: vec![],
        },
    )
    .unwrap();

    let check = app.check().unwrap();
    assert!(check.ok, "unexpected failures: {:?}", check.failures);

    // Modifying the attested snapshot makes evidence stale and blocks delivery.
    fs::write(dir.path().join("sources.json"), r#"{"sources": 13}"#).unwrap();
    let stale_check = app.check().unwrap();
    assert!(!stale_check.ok);
    assert!(app.deliver(&operator).is_err());

    // Re-attesting snapshot + refreshing review restores delivery.
    app.attest_snapshot(&review, "N-001", "sources.json", "13 public sources")
        .unwrap();
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    app.deliver(&operator).unwrap();

    let snap = app.snapshot().unwrap();
    assert!(snap.events.events.iter().any(|event| matches!(
        &event.body,
        EventBody::SnapshotAttested {
            subject_kind: EvidenceSubjectKind::ExternalSnapshot,
            snapshot_path,
            ..
        } if snapshot_path == "sources.json"
    )));
}

#[test]
fn research_bundle_verifies_with_an_out_of_scope_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");

    app.init("bundle research", RunKind::Research, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Research SHALL bundle its snapshot", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Format?", "JSON")
        .unwrap();
    app.add_scenario(
        &meta,
        "FR-001",
        "sources collected",
        "attested",
        "delivered",
    )
    .unwrap();
    app.add_node(
        &meta,
        "Write report",
        vec!["FR-001".into()],
        Some("REPORT.md".into()),
        vec![],
    )
    .unwrap();

    fs::create_dir_all(root.join("dist")).unwrap();
    fs::write(root.join("dist/snapshot.json"), r#"{"sources":2}"#).unwrap();
    fs::write(root.join("REPORT.md"), "# Report\n").unwrap();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    app.attest_snapshot(&review, "N-001", "dist/snapshot.json", "two sources")
        .unwrap();
    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(root.join("reviews/N-001.md"), "PASS\n").unwrap();
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    app.set_delivery(
        &meta,
        DeliveryDefinition {
            final_artifacts: vec!["REPORT.md".into()],
            global_acceptance: vec!["snapshot bundled".into()],
            ..DeliveryDefinition::default()
        },
    )
    .unwrap();
    assert!(app.check().unwrap().ok);
    app.deliver(&operator).unwrap();

    let output = dir.path().join("proof");
    app.export_bundle(&output).unwrap();
    let verified = app.verify_bundle(&output).unwrap();
    assert!(
        verified.ok,
        "bundle should verify with its attested snapshot: {verified:?}"
    );

    fs::remove_dir_all(root.join(".goodtime")).unwrap();
    fs::remove_dir_all(root.join("dist")).unwrap();
    fs::remove_file(root.join("REPORT.md")).unwrap();
    let offline = app.verify_bundle(&output).unwrap();
    assert!(
        offline.ok,
        "bundle should verify without live workspace files: {offline:?}"
    );
}

#[test]
fn operation_run_requires_preflight_snapshot_and_approved_gate() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");

    app.init("db migration", RunKind::Operation, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Migration SHALL be reversible", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Target?", "staging")
        .unwrap();
    app.add_scenario(
        &meta,
        "FR-001",
        "preflight captured",
        "gate approved",
        "migration applied",
    )
    .unwrap();
    app.add_node(
        &meta,
        "Apply staging migration",
        vec!["FR-001".into()],
        Some("MIGRATION_LOG.md".into()),
        vec![],
    )
    .unwrap();

    app.start(&object, "N-001").unwrap();
    fs::write(
        dir.path().join("preflight.json"),
        r#"{"rollback":"down.sql"}"#,
    )
    .unwrap();
    fs::write(dir.path().join("MIGRATION_LOG.md"), "applied\n").unwrap();
    app.produce(&object, "N-001").unwrap();
    fs::create_dir_all(dir.path().join("reviews")).unwrap();
    fs::write(dir.path().join("reviews/N-001.md"), "PASS\n").unwrap();
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    app.set_delivery(
        &meta,
        DeliveryDefinition {
            final_artifacts: vec!["MIGRATION_LOG.md".into()],
            global_acceptance: vec!["staging migrated".into()],
            non_goals: vec![],
            constraints: vec![],
            reversibility: vec!["down.sql".into()],
        },
    )
    .unwrap();

    // Missing both preflight snapshot and gate -> check fails.
    let no_gate_check = app.check().unwrap();
    assert!(!no_gate_check.ok);
    assert!(
        no_gate_check
            .failures
            .iter()
            .any(|f| f.rule == "R17" && f.detail.contains("approval gate"))
    );
    assert!(
        no_gate_check
            .failures
            .iter()
            .any(|f| f.rule == "R16" && f.detail.contains("preflight snapshot"))
    );

    // Add gate and attest preflight snapshot, but gate is still unapproved.
    app.add_gate(&meta, "N-001", "approval", "Approve staging migration")
        .unwrap();
    app.attest_snapshot(&review, "N-001", "preflight.json", "preflight + rollback")
        .unwrap();
    assert!(!app.check().unwrap().ok);
    assert!(app.deliver(&operator).is_err());

    // Approve gate -> check passes and delivery succeeds.
    app.approve(&operator, "G-001", "operator-1").unwrap();
    let final_check = app.check().unwrap();
    assert!(
        final_check.ok,
        "unexpected failures: {:?}",
        final_check.failures
    );
    app.deliver(&operator).unwrap();
}
