use gts_capability::CapabilityKind;
use gts_kernel::App;
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind, Verdict};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn fixture() -> (tempfile::TempDir, App, ActorIdentity, ActorIdentity) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    app.init("guide", RunKind::Docs, Profile::Standard).unwrap();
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
    (dir, app, meta, review)
}

#[test]
fn review_capability_is_single_use_and_exactly_bound() {
    let (_dir, app, _meta, review) = fixture();
    let tree =
        gts_evidence::capture_tree_scoped(&app.root, &app.snapshot().unwrap().graph.scope).unwrap();
    let token = app
        .issue_capability(
            &review,
            CapabilityKind::Review,
            Some("N-001"),
            Some(1),
            Some(&tree.tree_sha256),
            Some("reviews/N-001.md"),
            "review",
            "N-001",
        )
        .unwrap();
    app.review_with_capability(
        &review,
        Some(&token),
        "N-001",
        Verdict::Pass,
        "reviews/N-001.md",
    )
    .unwrap();
    let error = app
        .review_with_capability(
            &review,
            Some(&token),
            "N-001",
            Verdict::Pass,
            "reviews/N-001.md",
        )
        .unwrap_err();
    assert!(error.to_string().contains("consumed"));
    let state = fs::read_to_string(app.root.join(".goodtime/events.ndjson")).unwrap();
    assert!(!state.contains(&token));
}

#[test]
fn wrong_reviewer_and_wrong_node_are_rejected() {
    let (_dir, app, _meta, review) = fixture();
    let tree =
        gts_evidence::capture_tree_scoped(&app.root, &app.snapshot().unwrap().graph.scope).unwrap();
    let token = app
        .issue_capability(
            &review,
            CapabilityKind::Review,
            Some("N-001"),
            Some(1),
            Some(&tree.tree_sha256),
            Some("reviews/N-001.md"),
            "review",
            "N-001",
        )
        .unwrap();
    let other = actor(ActorRole::Review, "review-2");
    let error = app
        .review_with_capability(
            &other,
            Some(&token),
            "N-001",
            Verdict::Pass,
            "reviews/N-001.md",
        )
        .unwrap_err();
    assert!(error.to_string().contains("actor"));
    let error = app
        .review_with_capability(
            &review,
            Some(&token),
            "N-002",
            Verdict::Pass,
            "reviews/N-001.md",
        )
        .unwrap_err();
    assert!(error.to_string().contains("request"));
}

#[test]
fn approval_challenge_is_exact_single_use_and_tree_bound() {
    let (_dir, app, meta, _review) = fixture();
    app.add_gate(&meta, "N-001", "publish", "production")
        .unwrap();
    let operator = actor(ActorRole::Operator, "operator-1");
    let challenge = app.approval_challenge(&operator, "G-001").unwrap();
    app.approve_with_capability(
        &operator,
        Some(&challenge.token),
        &challenge.details,
        "G-001",
        "operator-1",
    )
    .unwrap();
    let error = app
        .approve_with_capability(
            &operator,
            Some(&challenge.token),
            &challenge.details,
            "G-001",
            "operator-1",
        )
        .unwrap_err();
    assert!(error.to_string().contains("consumed"));

    let challenge = app.approval_challenge(&operator, "G-001").unwrap();
    fs::write(
        app.root.join("GUIDE.md"),
        "# Guide changed
",
    )
    .unwrap();
    let error = app
        .approve_with_capability(
            &operator,
            Some(&challenge.token),
            &challenge.details,
            "G-001",
            "operator-1",
        )
        .unwrap_err();
    assert!(error.to_string().contains("details"));
}
