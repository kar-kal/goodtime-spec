use gts_app::App;
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn legacy_fixture() -> (tempfile::TempDir, App, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    app.init("demo", RunKind::Code, Profile::Standard).unwrap();
    app.add_requirement(&meta, "System SHALL work", "P1")
        .unwrap();
    app.add_node(&meta, "Work", vec!["FR-001".into()], None, vec![])
        .unwrap();
    // No tests are bound to this node, so start is allowed.
    app.start(&object, "N-001").unwrap();
    let run = fs::read_to_string(root.join(".goodtime/run.nexus")).unwrap();
    let events = fs::read_to_string(root.join(".goodtime/events.ndjson")).unwrap();
    let legacy_run = run
        .replace("goodtime-spec/run/v1", "goodtime-spec/run/v0")
        .lines()
        .filter(|line| !line.starts_with("policy ") && !line.starts_with("scope "))
        .collect::<Vec<_>>()
        .join(
            "
",
        );
    let legacy_events = events.lines().skip(1).collect::<Vec<_>>().join(
        "
",
    );
    fs::write(root.join(".goodtime/run.nexus"), &legacy_run).unwrap();
    fs::write(root.join(".goodtime/events.ndjson"), &legacy_events).unwrap();
    (dir, app, legacy_run, legacy_events)
}

#[test]
fn normal_load_rejects_legacy_schema_until_migrate() {
    let (_dir, app, _run, _events) = legacy_fixture();
    assert!(app.snapshot().is_err());
}

#[test]
fn dry_run_is_byte_identical_and_apply_preserves_event_rows() {
    let (dir, app, legacy_run, legacy_events) = legacy_fixture();
    let root = dir.path();
    let run_path = root.join(".goodtime/run.nexus");
    let events_path = root.join(".goodtime/events.ndjson");
    let before_run = fs::read(&run_path).unwrap();
    let before_events = fs::read(&events_path).unwrap();

    let dry = app.migrate(true, true).unwrap();
    assert!(dry.changed);
    assert!(dry.dry_run);
    assert!(dry.backup.is_none());
    assert_eq!(fs::read(&run_path).unwrap(), before_run);
    assert_eq!(fs::read(&events_path).unwrap(), before_events);

    let applied = app.migrate(false, true).unwrap();
    assert!(applied.changed);
    assert!(!applied.dry_run);
    let backup = applied.backup.unwrap();
    assert_eq!(
        fs::read_to_string(format!("{backup}/run.nexus")).unwrap(),
        legacy_run
    );
    assert_eq!(
        fs::read_to_string(format!("{backup}/events.ndjson")).unwrap(),
        legacy_events
    );

    let snapshot = app.snapshot().unwrap();
    assert!(!snapshot.graph.policy.allow_custom_runner);
    assert_eq!(snapshot.graph.scope.include, vec!["*"]);
    let migrated_events = fs::read_to_string(events_path).unwrap();
    let rows = migrated_events.lines().skip(1).collect::<Vec<_>>();
    assert_eq!(rows, legacy_events.lines().collect::<Vec<_>>());
    let header: serde_json::Value =
        serde_json::from_str(migrated_events.lines().next().unwrap()).unwrap();
    assert_eq!(header["schema"], "goodtime-spec/events/v2");
    assert_eq!(header["run_id"], "001-demo");
}

#[test]
fn current_schema_migration_is_a_noop() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    app.init("demo", RunKind::Docs, Profile::Light).unwrap();
    let report = app.migrate(false, true).unwrap();
    assert!(!report.changed);
    assert!(report.backup.is_none());
    assert_eq!(report.labels, vec!["schema current"]);
}

#[test]
fn event_v1_header_migrates_to_v2_without_rewriting_rows() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    app.init("demo", RunKind::Docs, Profile::Light).unwrap();
    let events_path = root.join(".goodtime/events.ndjson");
    let current = fs::read_to_string(&events_path).unwrap();
    let legacy = current.replace("goodtime-spec/events/v2", "goodtime-spec/events/v1");
    fs::write(&events_path, &legacy).unwrap();
    assert!(app.snapshot().is_err());
    let report = app.migrate(false, false).unwrap();
    assert!(report.changed);
    let migrated = fs::read_to_string(events_path).unwrap();
    assert_eq!(
        migrated.lines().skip(1).collect::<Vec<_>>(),
        legacy.lines().skip(1).collect::<Vec<_>>()
    );
    assert!(app.snapshot().is_ok());
}

#[test]
fn unknown_schema_is_rejected_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    app.init("demo", RunKind::Docs, Profile::Light).unwrap();
    let run_path = root.join(".goodtime/run.nexus");
    let original = fs::read(&run_path).unwrap();
    let text = fs::read_to_string(&run_path)
        .unwrap()
        .replace("goodtime-spec/run/v1", "goodtime-spec/run/v99");
    fs::write(&run_path, text).unwrap();
    let before = fs::read(&run_path).unwrap();
    let error = app.migrate(false, true).unwrap_err();
    assert!(error.to_string().contains("unsupported run schema"));
    assert_eq!(fs::read(run_path).unwrap(), before);
    assert_ne!(before, original);
}
