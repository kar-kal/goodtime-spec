use gts_app::App;
use gts_model::{ActorIdentity, ActorRole, Event, EventBody, EventLog, Profile, RunKind};
use sha2::Digest;
use std::fs;

fn old_event_hash(event: &Event, prev: &str) -> String {
    #[derive(serde::Serialize)]
    struct Chain<'a> {
        prev: &'a str,
        seq: u64,
        at: &'a str,
        actor: &'a ActorIdentity,
        body: &'a EventBody,
        operation_id: &'a Option<String>,
    }
    let bytes = serde_json::to_vec(&Chain {
        prev,
        seq: event.seq,
        at: &event.at,
        actor: &event.actor,
        body: &event.body,
        operation_id: &event.operation_id,
    })
    .unwrap();
    format!("{:x}", sha2::Sha256::digest(bytes))
}

fn downgrade_to_v2(log: &mut EventLog) {
    log.schema = gts_model::EVENT_SCHEMA_V2.into();
    let mut prev = String::new();
    for event in &mut log.events {
        let hash = old_event_hash(event, &prev);
        event.hash = hash.clone();
        prev = hash;
    }
}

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
    let mut parsed = gts_store::parse_events(&events, "001-demo").unwrap();
    downgrade_to_v2(&mut parsed);
    let events = gts_store::serialize_events(&parsed).unwrap();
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
fn dry_run_is_byte_identical_and_apply_rewrites_hashes_for_v3() {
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
    let legacy = gts_store::parse_legacy_events(&legacy_events, "001-demo").unwrap();
    let migrated = gts_store::parse_events(&migrated_events, "001-demo").unwrap();
    assert_eq!(legacy.events.len(), migrated.events.len());
    for (old, new) in legacy.events.iter().zip(&migrated.events) {
        assert_eq!(old.seq, new.seq);
        assert_eq!(old.at, new.at);
        assert_eq!(old.actor, new.actor);
        assert_eq!(old.body, new.body);
        assert_ne!(old.hash, new.hash);
    }
    let header: serde_json::Value =
        serde_json::from_str(migrated_events.lines().next().unwrap()).unwrap();
    assert_eq!(header["schema"], "goodtime-spec/events/v3");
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
fn event_v1_header_migrates_to_v3() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    app.init("demo", RunKind::Docs, Profile::Light).unwrap();
    let events_path = root.join(".goodtime/events.ndjson");
    let current = fs::read_to_string(&events_path).unwrap();
    let legacy = current.replace("goodtime-spec/events/v3", "goodtime-spec/events/v1");
    fs::write(&events_path, &legacy).unwrap();
    assert!(app.snapshot().is_err());
    let report = app.migrate(false, false).unwrap();
    assert!(report.changed);
    let migrated = fs::read_to_string(events_path).unwrap();
    let header: serde_json::Value = serde_json::from_str(migrated.lines().next().unwrap()).unwrap();
    assert_eq!(header["schema"], "goodtime-spec/events/v3");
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
