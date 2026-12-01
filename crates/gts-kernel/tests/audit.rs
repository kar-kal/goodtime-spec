use gts_kernel::App;
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[test]
fn audit_report_summarizes_actors_operations_and_artifacts() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("reviews")).unwrap();
    fs::write(dir.path().join("GUIDE.md"), "# Guide\n").unwrap();
    fs::write(dir.path().join("reviews/N-001.md"), "PASS\n").unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    app.init("audit", RunKind::Docs, Profile::Standard).unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();
    app.add_node(
        &meta,
        "Write guide",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    app.set_operation_id(Some("op-audit-1".into()));
    app.start(&object, "N-001").unwrap();
    app.set_operation_id(None);
    app.produce(&object, "N-001").unwrap();
    app.review(
        &review,
        "N-001",
        gts_model::Verdict::Pass,
        "reviews/N-001.md",
    )
    .unwrap();

    let report = app.audit_report().unwrap();
    assert_eq!(report.run, "001-audit");
    assert!(report.event_head.is_some());
    assert!(report.events.iter().any(|event| event.kind == "started"));
    assert!(report.events.iter().any(|event| event.kind == "review"));
    assert!(report.actors.contains_key("meta:meta-1"));
    assert!(report.actors.contains_key("object:object-1"));
    assert!(report.operation_ids.contains(&"op-audit-1".to_string()));
    assert!(report.artifacts.contains(&gts_model::sha256_hex(b"PASS\n")));
    assert_eq!(report.status, app.check().unwrap().run_status);
}
