use gts_kernel::App;
use gts_model::{
    ActorIdentity, ActorRole, DeliveryDefinition, EventBody, Profile, RunKind, Verdict,
};
use std::fs;
use std::path::Path;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn start_with_work_lease(app: &App, meta: &ActorIdentity, object: &ActorIdentity, node: &str) {
    let worker = gts_identity::generate_keys().unwrap();
    let lease = app
        .issue_work_lease(
            meta,
            gts_kernel::WorkLeaseRequest {
                node: node.into(),
                worker: "worker@example".into(),
                worker_session: object.session.clone(),
                worker_public_key: worker.public_pem,
                actions: vec!["start".into(), "produce".into()],
                ttl_seconds: 3600,
            },
        )
        .unwrap();
    let signing = gts_identity::signing_key_from_pem(&worker.private_pem).unwrap();
    let proof = gts_identity::sign_work_lease_use(&signing, &lease, &gts_model::now()).unwrap();
    app.start_with_lease(
        object,
        node,
        gts_kernel::WorkLeaseExecution { lease, proof },
    )
    .unwrap();
}

fn signed_review(
    app: &App,
    root: &Path,
    reviewer: &ActorIdentity,
    principal: &str,
    node: &str,
    verdict: Verdict,
    report: &str,
) {
    let report_bytes = fs::read(root.join(report)).unwrap();
    let snapshot = app.snapshot().unwrap();
    let workflow = gts_workflow::project(&snapshot.graph, &snapshot.events).unwrap();
    let round = workflow.rounds.get(node).copied().unwrap_or(0);
    let tree_sha256 = app.check().unwrap().tree_sha256;
    let keys = gts_identity::generate_keys().unwrap();
    let signing = gts_identity::signing_key_from_pem(&keys.private_pem).unwrap();
    let claim = gts_identity::ReviewClaim {
        principal: principal.into(),
        node: node.into(),
        round,
        verdict: match verdict {
            Verdict::Pass => "pass".into(),
            Verdict::Fail => "fail".into(),
        },
        report_sha256: gts_model::sha256_hex(&report_bytes),
        tree_sha256,
        issued_at: "2026-12-01T00:00:00Z".into(),
    };
    let attestation = gts_identity::sign_review(&signing, claim).unwrap();
    app.review_with_attestation(reviewer, None, node, verdict, report, &attestation)
        .unwrap();
}

#[test]
fn strict_dual_review_requires_every_current_report_artifact() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review1 = actor(ActorRole::Review, "review-1");
    let review2 = actor(ActorRole::Review, "review-2");
    let operator = actor(ActorRole::Operator, "operator-1");

    app.init("strict quorum", RunKind::Docs, Profile::Strict)
        .unwrap();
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
    fs::write(root.join("GUIDE.md"), "# Guide\n").unwrap();
    start_with_work_lease(&app, &meta, &object, "N-001");
    app.produce(&object, "N-001").unwrap();

    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(root.join("reviews/r1.md"), "PASS one\n").unwrap();
    fs::write(root.join("reviews/r2.md"), "PASS two\n").unwrap();
    signed_review(
        &app,
        root,
        &review1,
        "reviewer-one@example",
        "N-001",
        Verdict::Pass,
        "reviews/r1.md",
    );
    signed_review(
        &app,
        root,
        &review2,
        "reviewer-two@example",
        "N-001",
        Verdict::Pass,
        "reviews/r2.md",
    );
    app.semantic_exempt(&review1, vec!["FR-001".into()], "docs-only", "docs-owner")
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

    assert!(app.check().unwrap().ok, "fixture should start green");

    let review_hash = app
        .snapshot()
        .unwrap()
        .events
        .events
        .iter()
        .find_map(|event| match &event.body {
            EventBody::Review {
                report,
                report_sha256,
                ..
            } if report == "reviews/r1.md" => Some(report_sha256.clone()),
            _ => None,
        })
        .expect("review-1 hash");
    fs::remove_file(root.join("reviews/r1.md")).unwrap();
    fs::remove_file(root.join(".goodtime/artifacts/sha256").join(&review_hash)).unwrap();

    let report = app.check().unwrap();
    assert!(!report.ok, "missing reviewer artifact must block");
    assert!(
        report
            .failures
            .iter()
            .any(|failure| failure.rule == "R8" && failure.detail.contains("unreadable")),
        "unexpected failures: {:?}",
        report.failures
    );
    assert!(app.deliver(&operator).is_err());
}

fn strict_fixture(root: &std::path::Path) -> App {
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    app.init("strict quorum", RunKind::Docs, Profile::Strict)
        .unwrap();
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
    fs::write(root.join("GUIDE.md"), "# Guide\n").unwrap();
    start_with_work_lease(&app, &meta, &object, "N-001");
    app.produce(&object, "N-001").unwrap();
    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(root.join("reviews/r1.md"), "PASS one\n").unwrap();
    fs::write(root.join("reviews/r2.md"), "PASS two\n").unwrap();
    app
}

fn finish_strict(app: &App) {
    let review = actor(ActorRole::Review, "review-1");
    let meta = actor(ActorRole::Meta, "meta-1");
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
}

#[test]
fn strict_review_requires_a_principal_attestation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = strict_fixture(root);
    let review = actor(ActorRole::Review, "review-1");
    app.review(&review, "N-001", Verdict::Pass, "reviews/r1.md")
        .unwrap();
    finish_strict(&app);

    let report = app.check().unwrap();
    assert!(!report.ok);
    assert!(
        report.failures.iter().any(|failure| failure.rule == "R8"
            && failure
                .detail
                .contains("must carry a principal attestation")),
        "unexpected failures: {:?}",
        report.failures
    );
}

#[test]
fn strict_quorum_counts_principals_not_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = strict_fixture(root);
    let review1 = actor(ActorRole::Review, "review-1");
    let review2 = actor(ActorRole::Review, "review-2");
    signed_review(
        &app,
        root,
        &review1,
        "shared-reviewer@example",
        "N-001",
        Verdict::Pass,
        "reviews/r1.md",
    );
    signed_review(
        &app,
        root,
        &review2,
        "shared-reviewer@example",
        "N-001",
        Verdict::Pass,
        "reviews/r2.md",
    );
    finish_strict(&app);

    let report = app.check().unwrap();
    assert!(!report.ok);
    assert!(
        report.failures.iter().any(|failure| failure.rule == "R8"
            && failure
                .detail
                .contains("lacks enough current-tree passing reviews")),
        "unexpected failures: {:?}",
        report.failures
    );
    let proof = app.proof_report().unwrap();
    assert_eq!(proof.nodes[0].current_reviewers.len(), 1);
    assert_eq!(
        proof.nodes[0].current_reviewers[0],
        "shared-reviewer@example"
    );
}

#[test]
fn signed_review_rejects_a_claim_for_a_different_tree() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = strict_fixture(root);
    let review = actor(ActorRole::Review, "review-1");
    let report_bytes = fs::read(root.join("reviews/r1.md")).unwrap();
    let snapshot = app.snapshot().unwrap();
    let workflow = gts_workflow::project(&snapshot.graph, &snapshot.events).unwrap();
    let keys = gts_identity::generate_keys().unwrap();
    let signing = gts_identity::signing_key_from_pem(&keys.private_pem).unwrap();
    let claim = gts_identity::ReviewClaim {
        principal: "reviewer@example".into(),
        node: "N-001".into(),
        round: workflow.rounds["N-001"],
        verdict: "pass".into(),
        report_sha256: gts_model::sha256_hex(&report_bytes),
        tree_sha256: "0".repeat(64),
        issued_at: "2026-12-01T00:00:00Z".into(),
    };
    let attestation = gts_identity::sign_review(&signing, claim).unwrap();
    let error = app
        .review_with_attestation(
            &review,
            None,
            "N-001",
            Verdict::Pass,
            "reviews/r1.md",
            &attestation,
        )
        .unwrap_err();
    assert!(
        error.to_string().contains("does not match"),
        "unexpected error: {error}"
    );
}
