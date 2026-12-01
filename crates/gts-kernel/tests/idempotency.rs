use gts_kernel::App;
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind, Verdict};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn fixture() -> (
    tempfile::TempDir,
    App,
    ActorIdentity,
    ActorIdentity,
    ActorIdentity,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    app.init("demo", RunKind::Docs, Profile::Standard).unwrap();
    app.add_requirement(&meta, "The docs SHALL exist", "P1")
        .unwrap();
    app.add_node(
        &meta,
        "Write docs",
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
    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(
        root.join("reviews/N-001.md"),
        "PASS
",
    )
    .unwrap();
    (dir, app, meta, object, review)
}

#[test]
fn same_event_operation_returns_original_without_duplicate() {
    let (_dir, app, _meta, object, review) = fixture();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    app.set_operation_id(Some("op-review-1".into()));
    let first = app
        .review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    let count = app.snapshot().unwrap().events.events.len();
    let second = app
        .review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    assert_eq!(first.hash, second.hash);
    assert_eq!(app.snapshot().unwrap().events.events.len(), count);
}

#[test]
fn same_operation_id_with_different_payload_is_rejected() {
    let (_dir, app, _meta, object, review) = fixture();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    app.set_operation_id(Some("op-review-1".into()));
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    let error = app
        .review(&review, "N-001", Verdict::Fail, "reviews/N-001.md")
        .unwrap_err();
    assert!(error.to_string().contains("different mutation"));
}

#[test]
fn declaration_operation_cannot_apply_twice() {
    let (_dir, app, meta, _object, _review) = fixture();
    app.set_operation_id(Some("op-req-1".into()));
    app.add_requirement(&meta, "System SHALL second", "P2")
        .unwrap();
    let count = app.snapshot().unwrap().events.events.len();
    let error = app
        .add_requirement(&meta, "System SHALL duplicate", "P2")
        .unwrap_err();
    assert!(error.to_string().contains("already applied"));
    assert_eq!(app.snapshot().unwrap().graph.requirements.len(), 2);
    assert_eq!(app.snapshot().unwrap().events.events.len(), count);
}

#[test]
fn multi_event_start_replays_as_one_unit() {
    let (_dir, app, _meta, object, _review) = fixture();
    app.set_operation_id(Some("op-start-1".into()));
    let first = app.start(&object, "N-001").unwrap();
    let count = app.snapshot().unwrap().events.events.len();
    let second = app.start(&object, "N-001").unwrap();
    assert_eq!(first.hash, second.hash);
    assert_eq!(app.snapshot().unwrap().events.events.len(), count);
    assert_eq!(
        app.snapshot()
            .unwrap()
            .events
            .events
            .iter()
            .filter(|event| event.operation_id.as_deref() == Some("op-start-1"))
            .count(),
        2
    );
}
