use gts_kernel::App;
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
fn blocked_node_can_be_retried_after_cancellation() {
    let (_dir, app, _meta, object) = base();
    app.start(&object, "N-001").unwrap();
    app.cancel_session(
        &actor(ActorRole::Meta, "meta-1"),
        "object-1",
        "operator cancelled",
    )
    .unwrap();
    assert_eq!(app.status().unwrap()["nodes"]["N-001"], "blocked");
    app.retry(&object, "N-001").unwrap();
    assert_eq!(app.status().unwrap()["nodes"]["N-001"], "producing");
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

#[test]
fn closed_run_renews_atomically_and_preserves_archive_bytes() {
    let (dir, app, _meta, _object) = base();
    let operator = actor(ActorRole::Operator, "operator-1");
    let closed = app.cycle_close(&operator, "cycle complete").unwrap();
    let EventBody::CycleClosed { archive, .. } = closed.body else {
        panic!("expected cycle close")
    };
    let archive_run = std::fs::read(Path::new(&archive).join("run.nexus")).unwrap();
    let archive_events = std::fs::read(Path::new(&archive).join("events.ndjson")).unwrap();
    let closed_run = std::fs::read(dir.path().join(".goodtime/run.nexus")).unwrap();
    let closed_events = std::fs::read(dir.path().join(".goodtime/events.ndjson")).unwrap();

    let challenge = app
        .cycle_renewal_challenge(
            &operator,
            "second milestone",
            RunKind::Code,
            Profile::Standard,
        )
        .unwrap();
    let renewed = app
        .cycle_renew_with_capability(
            &operator,
            &challenge.token,
            &challenge.details,
            "second milestone",
            RunKind::Code,
            Profile::Standard,
        )
        .unwrap();
    assert_eq!(renewed.run.id, "002-second-milestone");
    let snapshot = app.snapshot().unwrap();
    assert_eq!(snapshot.graph.run.id, "002-second-milestone");
    assert!(snapshot.events.events.is_empty());
    assert_eq!(app.status().unwrap()["run_status"], "active");
    assert_ne!(
        std::fs::read(dir.path().join(".goodtime/run.nexus")).unwrap(),
        closed_run
    );
    assert_ne!(
        std::fs::read(dir.path().join(".goodtime/events.ndjson")).unwrap(),
        closed_events
    );
    assert_eq!(
        std::fs::read(Path::new(&archive).join("run.nexus")).unwrap(),
        archive_run
    );
    assert_eq!(
        std::fs::read(Path::new(&archive).join("events.ndjson")).unwrap(),
        archive_events
    );
}

#[test]
fn active_run_cannot_be_overwritten_by_renewal() {
    let (dir, app, _meta, _object) = base();
    let run = std::fs::read(dir.path().join(".goodtime/run.nexus")).unwrap();
    let events = std::fs::read(dir.path().join(".goodtime/events.ndjson")).unwrap();
    assert!(
        app.cycle_renewal_challenge(
            &actor(ActorRole::Operator, "operator-1"),
            "replacement",
            RunKind::Docs,
            Profile::Light,
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read(dir.path().join(".goodtime/run.nexus")).unwrap(),
        run
    );
    assert_eq!(
        std::fs::read(dir.path().join(".goodtime/events.ndjson")).unwrap(),
        events
    );
}

#[test]
fn missing_cycle_archive_blocks_renewal_without_changing_state() {
    let (dir, app, _meta, _object) = base();
    let operator = actor(ActorRole::Operator, "operator-1");
    let closed = app.cycle_close(&operator, "cycle complete").unwrap();
    let EventBody::CycleClosed { archive, .. } = closed.body else {
        panic!("expected cycle close")
    };
    std::fs::remove_dir_all(&archive).unwrap();
    let run = std::fs::read(dir.path().join(".goodtime/run.nexus")).unwrap();
    let events = std::fs::read(dir.path().join(".goodtime/events.ndjson")).unwrap();
    assert!(
        app.cycle_renewal_challenge(
            &actor(ActorRole::Operator, "operator-1"),
            "replacement",
            RunKind::Docs,
            Profile::Light,
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read(dir.path().join(".goodtime/run.nexus")).unwrap(),
        run
    );
    assert_eq!(
        std::fs::read(dir.path().join(".goodtime/events.ndjson")).unwrap(),
        events
    );
}

#[test]
fn truncated_cycle_archive_blocks_renewal() {
    let (_dir, app, _meta, _object) = base();
    let operator = actor(ActorRole::Operator, "operator-1");
    let closed = app.cycle_close(&operator, "cycle complete").unwrap();
    let EventBody::CycleClosed { archive, .. } = closed.body else {
        panic!("expected cycle close")
    };
    let event_path = Path::new(&archive).join("events.ndjson");
    let text = std::fs::read_to_string(&event_path).unwrap();
    let header = text.lines().next().unwrap();
    std::fs::write(event_path, header.to_string() + "\n").unwrap();
    let before = app.snapshot().unwrap();
    let error = app
        .cycle_renewal_challenge(&operator, "replacement", RunKind::Docs, Profile::Light)
        .unwrap_err();
    assert!(error.to_string().contains("prefix"));
    assert_eq!(app.snapshot().unwrap().graph, before.graph);
    assert_eq!(app.snapshot().unwrap().events, before.events);
}

#[cfg(unix)]
#[test]
fn symlinked_cycle_archive_files_are_rejected() {
    use std::os::unix::fs::symlink;
    let (dir, app, _meta, _object) = base();
    let operator = actor(ActorRole::Operator, "operator-1");
    let closed = app.cycle_close(&operator, "cycle complete").unwrap();
    let EventBody::CycleClosed { archive, .. } = closed.body else {
        panic!("expected cycle close")
    };
    let archive = Path::new(&archive);
    for file in ["run.nexus", "events.ndjson"] {
        std::fs::remove_file(archive.join(file)).unwrap();
        symlink(dir.path().join(".goodtime").join(file), archive.join(file)).unwrap();
    }
    let before = app.snapshot().unwrap();
    let error = app
        .cycle_renewal_challenge(&operator, "replacement", RunKind::Docs, Profile::Light)
        .unwrap_err();
    assert!(error.to_string().contains("regular files"));
    assert_eq!(app.snapshot().unwrap().graph, before.graph);
    assert_eq!(app.snapshot().unwrap().events, before.events);
}

#[cfg(unix)]
#[test]
fn archive_creation_rejects_a_symlinked_archive_root() {
    use std::os::unix::fs::symlink;
    let (dir, app, _meta, _object) = base();
    let external = tempfile::tempdir().unwrap();
    symlink(external.path(), dir.path().join(".goodtime/archive")).unwrap();
    let error = app
        .cycle_close(&actor(ActorRole::Operator, "operator-1"), "complete")
        .unwrap_err();
    assert!(error.to_string().contains("non-symlink directory"));
    assert_eq!(std::fs::read_dir(external.path()).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn precreated_archive_symlinks_do_not_redirect_close() {
    use std::os::unix::fs::symlink;
    let (dir, app, _meta, _object) = base();
    let external = tempfile::tempdir().unwrap();
    let archive_root = dir.path().join(".goodtime/archive");
    std::fs::create_dir_all(&archive_root).unwrap();
    let now = time::OffsetDateTime::now_utc();
    for offset in 0..10 {
        let stamp = gts_model::format_time(now + time::Duration::seconds(offset));
        symlink(
            external.path(),
            archive_root.join(format!("001-demo-{stamp}")),
        )
        .unwrap();
    }
    let closed = app
        .cycle_close(&actor(ActorRole::Operator, "operator-1"), "complete")
        .unwrap();
    let EventBody::CycleClosed { archive, .. } = closed.body else {
        panic!("expected cycle close")
    };
    assert!(Path::new(&archive).join("run.nexus").is_file());
    assert_eq!(std::fs::read_dir(external.path()).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn renewal_rejects_a_symlinked_archive_root() {
    use std::os::unix::fs::symlink;
    let (dir, app, _meta, _object) = base();
    let operator = actor(ActorRole::Operator, "operator-1");
    let closed = app.cycle_close(&operator, "complete").unwrap();
    let EventBody::CycleClosed { archive, .. } = closed.body else {
        panic!("expected cycle close")
    };
    let external = tempfile::tempdir().unwrap();
    let moved = external.path().join("archive");
    std::fs::rename(&archive, &moved).unwrap();
    std::fs::remove_dir(dir.path().join(".goodtime/archive")).unwrap();
    symlink(&moved, dir.path().join(".goodtime/archive")).unwrap();
    let before = app.snapshot().unwrap();
    let error = app
        .cycle_renewal_challenge(&operator, "replacement", RunKind::Docs, Profile::Light)
        .unwrap_err();
    assert!(error.to_string().contains("non-symlink directory"));
    assert_eq!(app.snapshot().unwrap().graph, before.graph);
    assert_eq!(app.snapshot().unwrap().events, before.events);
}

#[test]
fn cycle_close_must_be_the_terminal_event_for_renewal() {
    let (dir, app, meta, _object) = base();
    let operator = actor(ActorRole::Operator, "operator-1");
    app.cycle_close(&operator, "cycle complete").unwrap();
    let run_id = app.snapshot().unwrap().graph.run.id;
    let event_path = dir.path().join(".goodtime/events.ndjson");
    let text = std::fs::read_to_string(&event_path).unwrap();
    let mut events = gts_store::parse_events(&text, &run_id).unwrap();
    events
        .append(
            meta,
            EventBody::DeclarationMutated {
                summary: "post-close mutation".into(),
            },
        )
        .unwrap();
    std::fs::write(event_path, gts_store::serialize_events(&events).unwrap()).unwrap();
    assert_eq!(app.status().unwrap()["run_status"], "closed");
    let error = app
        .cycle_renewal_challenge(&operator, "replacement", RunKind::Docs, Profile::Light)
        .unwrap_err();
    assert!(error.to_string().contains("terminal cycle-close"));
}

#[test]
fn renewal_capability_binds_actor_parameters_and_archive_hashes() {
    let (dir, app, _meta, _object) = base();
    let operator = actor(ActorRole::Operator, "operator-1");
    let meta = actor(ActorRole::Meta, "meta-1");
    let closed = app.cycle_close(&operator, "cycle complete").unwrap();
    let EventBody::CycleClosed { archive, .. } = closed.body else {
        panic!("expected cycle close")
    };
    let challenge = app
        .cycle_renewal_challenge(&operator, "replacement", RunKind::Docs, Profile::Light)
        .unwrap();
    let error = app
        .cycle_renew_with_capability(
            &meta,
            &challenge.token,
            &challenge.details,
            "replacement",
            RunKind::Docs,
            Profile::Light,
        )
        .unwrap_err();
    assert!(error.to_string().contains("actor"));
    let error = app
        .cycle_renew_with_capability(
            &operator,
            &challenge.token,
            &challenge.details,
            "replacement",
            RunKind::Code,
            Profile::Strict,
        )
        .unwrap_err();
    assert!(error.to_string().contains("details"));

    let run_path = Path::new(&archive).join("run.nexus");
    let original = std::fs::read(&run_path).unwrap();
    std::fs::write(&run_path, [original.as_slice(), b"\n"].concat()).unwrap();
    let error = app
        .cycle_renew_with_capability(
            &operator,
            &challenge.token,
            &challenge.details,
            "replacement",
            RunKind::Docs,
            Profile::Light,
        )
        .unwrap_err();
    assert!(error.to_string().contains("details"));
    std::fs::write(run_path, original).unwrap();

    let renewed = app
        .cycle_renew_with_capability(
            &operator,
            &challenge.token,
            &challenge.details,
            "replacement",
            RunKind::Docs,
            Profile::Light,
        )
        .unwrap();
    assert_eq!(renewed.run.id, "002-replacement");
    assert!(dir.path().join(".goodtime/run.nexus").exists());
}

#[test]
fn concurrent_close_cannot_delete_the_committed_archive() {
    use std::sync::{Arc, Barrier};
    use std::thread;
    let (dir, app, _meta, _object) = base();
    let other = App::open(dir.path());
    let barrier = Arc::new(Barrier::new(2));
    let left_barrier = Arc::clone(&barrier);
    let left = thread::spawn(move || {
        left_barrier.wait();
        app.cycle_close(&actor(ActorRole::Operator, "operator-1"), "left close")
    });
    let right_barrier = Arc::clone(&barrier);
    let right = thread::spawn(move || {
        right_barrier.wait();
        other.cycle_close(&actor(ActorRole::Operator, "operator-2"), "right close")
    });
    let results = [left.join().unwrap(), right.join().unwrap()];
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(results.iter().filter(|result| result.is_err()).count(), 1);
    let closed = results.into_iter().find_map(Result::ok).unwrap();
    let EventBody::CycleClosed { archive, .. } = closed.body else {
        panic!("expected cycle close")
    };
    assert!(Path::new(&archive).join("run.nexus").is_file());
    assert_eq!(
        App::open(dir.path()).status().unwrap()["run_status"],
        "closed"
    );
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
