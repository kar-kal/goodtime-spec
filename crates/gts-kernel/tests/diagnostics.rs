use gts_kernel::App;
use gts_model::{ActorIdentity, ActorRole, DeliveryDefinition, Profile, RunKind, Verdict};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[test]
fn next_never_recommends_delivery_while_check_fails() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    app.init("empty", RunKind::Code, Profile::Standard).unwrap();
    let report = app.report().unwrap();
    assert!(!report.ok);
    let next = app.next().unwrap();
    assert!(!next.delivery_ok);
    assert!(
        !next
            .actions
            .iter()
            .any(|action| action.command.starts_with("gts deliver"))
    );
}

#[test]
fn docs_report_and_next_share_current_assessment() {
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
    assert!(app.check().unwrap().ok);
    app.deliver(&operator).unwrap();

    let report = app.report().unwrap();
    assert!(report.ok);
    assert_eq!(report.nodes["N-001"], gts_workflow::NodeStatus::Passed);
    assert_eq!(report.semantics.len(), 1);
    assert!(report.semantics[0].current);
    assert_eq!(
        report.semantics[0].strength,
        gts_model::EvidenceStrength::Attested
    );
    let proof = app.proof_report().unwrap();
    assert_eq!(proof.exemptions.len(), 1);
    assert_eq!(proof.exemptions[0].reason, "docs-only");
    assert_eq!(proof.exemptions[0].owner, "docs-owner");
    let next = app.next().unwrap();
    assert!(next.delivery_ok);
    assert_eq!(next.actions[0].command, "none: delivery is current");

    fs::write(
        root.join("GUIDE.md"),
        "# Setup changed
",
    )
    .unwrap();
    let stale = app.report().unwrap();
    assert!(!stale.ok);
    assert!(!stale.semantics[0].current);
    let next = app.next().unwrap();
    assert!(!next.delivery_ok);
    assert!(
        next.actions
            .iter()
            .any(|action| action.command.starts_with("gts semantic exempt"))
    );
    assert!(
        !next
            .actions
            .iter()
            .any(|action| action.command.starts_with("gts reopen"))
    );
    assert!(
        !next
            .actions
            .iter()
            .any(|action| action.command.starts_with("gts deliver"))
    );
}

#[test]
fn doctor_separates_gate_warnings_from_structural_problems() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    app.init("empty", RunKind::Code, Profile::Standard).unwrap();
    let doctor = app.doctor().unwrap();
    assert!(doctor.ok);
    assert!(doctor.problems.is_empty());
    assert!(
        doctor
            .warnings
            .iter()
            .any(|warning| warning.contains("gate failure"))
    );

    fs::write(dir.path().join(".goodtime/run.nexus"), "not valid nexus").unwrap();
    let doctor = app.doctor().unwrap();
    assert!(!doctor.ok);
    assert!(!doctor.problems.is_empty());
}

#[test]
fn reopened_run_can_deliver_after_evidence_refresh_without_new_work_event() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");
    app.init("guide", RunKind::Docs, Profile::Light).unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "What?", "A guide")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "nothing", "delivered", "guide exists")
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
        "# Guide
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
    app.reopen(&meta, "scope changed").unwrap();
    assert!(app.check().unwrap().ok);
    app.deliver(&operator).unwrap();
    assert_eq!(app.status().unwrap()["run_status"], "delivered");
}
