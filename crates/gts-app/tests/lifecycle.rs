use gts_app::App;
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind};

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn base() -> (tempfile::TempDir, App, ActorIdentity, ActorIdentity) {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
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
    (dir, app, meta, object)
}

#[test]
fn worker_session_can_be_cancelled_and_timeout_is_terminal() {
    let (_dir, app, meta, object) = base();
    app.start(&object, "N-001").unwrap();
    assert_eq!(
        app.session_wait("object-1").unwrap().status,
        gts_workflow::SessionStatus::Active
    );
    app.cancel_session(&meta, "object-1", "operator cancelled")
        .unwrap();
    assert_eq!(
        app.session_wait("object-1").unwrap().status,
        gts_workflow::SessionStatus::Cancelled
    );
    assert_eq!(app.status().unwrap()["nodes"]["N-001"], "blocked");
    assert!(app.timeout_session(&meta, "object-1", "late").is_err());
}

#[test]
fn worker_session_timeout_blocks_node() {
    let (_dir, app, meta, object) = base();
    app.start(&object, "N-001").unwrap();
    app.timeout_session(&meta, "object-1", "deadline exceeded")
        .unwrap();
    assert_eq!(
        app.session_wait("object-1").unwrap().status,
        gts_workflow::SessionStatus::TimedOut
    );
    assert_eq!(app.status().unwrap()["nodes"]["N-001"], "blocked");
}

#[test]
fn escalation_resolution_requires_approval_then_plan_revision() {
    let (_dir, app, meta, object) = base();
    let operator = actor(ActorRole::Operator, "operator-1");
    let escalated = app
        .escalate(
            &meta,
            "N-001",
            "blocked",
            "delivery risk",
            vec!["retry".into(), "descope".into()],
        )
        .unwrap();
    let EventBody::Escalated { id, .. } = escalated.body else {
        panic!("expected escalation")
    };
    assert_eq!(app.status().unwrap()["nodes"]["N-001"], "unmet");
    let challenge = app.escalation_challenge(&operator, &id, "retry").unwrap();
    app.resolve_escalation_with_capability(
        &operator,
        Some(&challenge.token),
        &challenge.details,
        &id,
        "retry",
    )
    .unwrap();
    let report = app.check().unwrap();
    assert!(
        report
            .failures
            .iter()
            .any(|item| item.detail.contains("plan revision"))
    );
    app.revise_plan(
        &meta,
        "retry after escalation",
        "retry N-001 with a new session",
    )
    .unwrap();
    assert!(
        !app.check()
            .unwrap()
            .failures
            .iter()
            .any(|item| item.detail.contains("plan revision"))
    );
    app.retry(&object, "N-001").unwrap();
    assert_eq!(app.status().unwrap()["nodes"]["N-001"], "producing");
}

#[test]
fn cycle_close_requires_exact_approval_and_archives_state() {
    let (dir, app, _meta, _object) = base();
    let operator = actor(ActorRole::Operator, "operator-1");
    let challenge = app
        .cycle_close_challenge(&operator, "cycle complete")
        .unwrap();
    let event = app
        .cycle_close_with_capability(
            &operator,
            Some(&challenge.token),
            &challenge.details,
            "cycle complete",
        )
        .unwrap();
    let EventBody::CycleClosed { archive, .. } = event.body else {
        panic!("expected cycle close")
    };
    assert!(Path::new(&archive).join("run.nexus").exists());
    assert!(Path::new(&archive).join("events.ndjson").exists());
    assert_eq!(app.status().unwrap()["run_status"], "closed");
    assert!(!app.check().unwrap().ok);
    assert!(app.deliver(&operator).is_err());
    assert!(
        app.start(&actor(ActorRole::Object, "object-2"), "N-001")
            .is_err()
    );
    assert!(dir.path().join(".goodtime/run.nexus").exists());
}

use gts_model::EventBody;
use std::path::Path;

#[test]
fn external_worker_and_review_sessions_are_bound_and_completed_atomically() {
    let (dir, app, meta, _object) = base();
    let root = dir.path();
    std::fs::write(root.join("GUIDE.md"), "# Guide\n").unwrap();
    app.spawn_session_for_role(
        &meta,
        ActorRole::Object,
        "N-001",
        "opencode-object-1",
        "meta-1",
    )
    .unwrap();
    app.start(&object_with("opencode-object-1"), "N-001")
        .unwrap();
    app.produce(&object_with("opencode-object-1"), "N-001")
        .unwrap();
    assert_eq!(
        app.session_wait("opencode-object-1").unwrap().status,
        gts_workflow::SessionStatus::Completed
    );

    app.spawn_session_for_role(
        &meta,
        ActorRole::Review,
        "N-001",
        "opencode-review-1",
        "meta-1",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("reviews")).unwrap();
    std::fs::write(root.join("reviews/N-001.md"), "节点: N-001\n结论: PASS\n").unwrap();
    let review = actor(ActorRole::Review, "opencode-review-1");
    let hash = gts_model::sha256_hex("节点: N-001\n结论: PASS\n".as_bytes());
    app.review_attested(
        &review,
        "N-001",
        gts_model::Verdict::Pass,
        "reviews/N-001.md",
        &hash,
    )
    .unwrap();
    assert_eq!(
        app.session_wait("opencode-review-1").unwrap().status,
        gts_workflow::SessionStatus::Completed
    );
    assert_eq!(app.status().unwrap()["nodes"]["N-001"], "passed");
}

#[test]
fn external_session_cannot_escape_parent_or_node_binding() {
    let (_dir, app, meta, _object) = base();
    app.add_node(
        &meta,
        "Write more docs",
        vec!["FR-001".into()],
        Some("MORE.md".into()),
        vec![],
    )
    .unwrap();
    app.spawn_session_for_role(
        &meta,
        ActorRole::Object,
        "N-001",
        "opencode-object-1",
        "meta-1",
    )
    .unwrap();
    assert!(
        app.start(&object_with("opencode-object-1"), "N-002")
            .is_err()
    );
    assert!(
        app.cancel_session(
            &actor(ActorRole::Meta, "other-parent"),
            "opencode-object-1",
            "wrong parent",
        )
        .is_err()
    );
}

fn object_with(session: &str) -> ActorIdentity {
    actor(ActorRole::Object, session)
}
