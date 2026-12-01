use gts_app::App;
use gts_model::{
    ActorIdentity, ActorRole, DeliveryDefinition, EventBody, Profile, RunKind, Verdict,
};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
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
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();

    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(root.join("reviews/r1.md"), "PASS one\n").unwrap();
    fs::write(root.join("reviews/r2.md"), "PASS two\n").unwrap();
    app.review(&review1, "N-001", Verdict::Pass, "reviews/r1.md")
        .unwrap();
    app.review(&review2, "N-001", Verdict::Pass, "reviews/r2.md")
        .unwrap();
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
