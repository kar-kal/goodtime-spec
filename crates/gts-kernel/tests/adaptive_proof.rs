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
fn fragile_node_escalates_to_dual_review_and_exports_proof_report() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review1 = actor(ActorRole::Review, "review-1");
    let review2 = actor(ActorRole::Review, "review-2");
    let operator = actor(ActorRole::Operator, "operator-1");

    app.init("adaptive demo", RunKind::Operation, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Change SHALL be audited", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Scope?", "Single marker")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "prepared", "reviewed", "delivered")
        .unwrap();
    app.add_node(
        &meta,
        "Apply change",
        vec!["FR-001".into()],
        Some("marker.txt".into()),
        vec![],
    )
    .unwrap();
    app.add_gate(&meta, "N-001", "approval", "Approve change")
        .unwrap();

    // Round 1 fails review -> marks N-001 as fragile.
    app.start(&object, "N-001").unwrap();
    fs::write(dir.path().join("preflight.json"), r#"{"ok":true}"#).unwrap();
    fs::write(dir.path().join("marker.txt"), "draft\n").unwrap();
    app.produce(&object, "N-001").unwrap();
    fs::create_dir_all(dir.path().join("reviews")).unwrap();
    fs::write(dir.path().join("reviews/N-001-r1.md"), "FAIL\n").unwrap();
    app.review(&review1, "N-001", Verdict::Fail, "reviews/N-001-r1.md")
        .unwrap();

    // Retry round 2: one passing reviewer is no longer enough in Standard!
    app.retry(&object, "N-001").unwrap();
    fs::write(dir.path().join("marker.txt"), "fixed\n").unwrap();
    app.produce(&object, "N-001").unwrap();
    fs::write(dir.path().join("reviews/N-001-r2-a.md"), "PASS A\n").unwrap();
    app.review(&review1, "N-001", Verdict::Pass, "reviews/N-001-r2-a.md")
        .unwrap();
    app.attest_snapshot(&review1, "N-001", "preflight.json", "preflight")
        .unwrap();
    app.approve(&operator, "G-001", "operator-1").unwrap();
    app.set_delivery(
        &meta,
        DeliveryDefinition {
            final_artifacts: vec!["marker.txt".into()],
            global_acceptance: vec!["audited".into()],
            non_goals: vec![],
            constraints: vec![],
            reversibility: vec!["rm marker.txt".into()],
        },
    )
    .unwrap();

    // Only 1 reviewer -> R8 blocks delivery!
    let one_reviewer_check = app.check().unwrap();
    assert!(!one_reviewer_check.ok);
    assert!(
        one_reviewer_check
            .failures
            .iter()
            .any(|f| f.rule == "R8" && f.detail.contains("lacks enough"))
    );
    assert!(app.deliver(&operator).is_err());

    // Second distinct reviewer unblocks delivery.
    fs::write(dir.path().join("reviews/N-001-r2-b.md"), "PASS B\n").unwrap();
    app.review(&review2, "N-001", Verdict::Pass, "reviews/N-001-r2-b.md")
        .unwrap();

    // Also attach a prepared + executed Effect Proxy receipt.
    let eff = app
        .prepare_effect(
            &object,
            "N-001",
            vec!["sh".into(), "-c".into(), "true".into()],
            "noop",
            600,
        )
        .unwrap();
    app.execute_effect(&operator, &eff.id, &eff.effect_sha256, "G-001")
        .unwrap();

    let proof = app.proof_report().unwrap();
    assert!(proof.delivery_ok);
    assert_eq!(proof.baseline_profile, Profile::Standard);
    assert_eq!(proof.nodes.len(), 1);
    assert!(proof.nodes[0].escalated);
    assert_eq!(proof.nodes[0].effective_profile, Profile::Strict);
    assert_eq!(
        proof.nodes[0].current_reviewers,
        vec!["review-1".to_string(), "review-2".to_string()]
    );
    assert_eq!(
        proof.nodes[0].external_snapshots,
        vec!["preflight.json".to_string()]
    );
    assert_eq!(proof.effects.len(), 1);
    assert_eq!(proof.effects[0].id, "EFF-001");
    assert_eq!(proof.effects[0].executed_gate.as_deref(), Some("G-001"));

    app.deliver(&operator).unwrap();
}
