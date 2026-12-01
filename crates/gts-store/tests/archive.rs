use gts_model::{Profile, Run, RunGraph, RunKind, now};
use gts_store::Store;

#[test]
fn backup_paths_are_unique_for_repeated_migrations() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let graph = RunGraph::new(Run {
        id: "001-demo".into(),
        name: "Demo".into(),
        kind: RunKind::Docs,
        profile: Profile::Standard,
        workspace: ".".into(),
        created: now(),
    });
    store.init(&graph).unwrap();
    let run = gts_nexus::serialize(&graph).unwrap();
    let events = gts_store::serialize_events(&gts_model::EventLog::empty(&graph.run.id)).unwrap();
    let first = store.backup(&graph.run.id, &run, &events).unwrap();
    let second = store.backup(&graph.run.id, &run, &events).unwrap();
    assert_ne!(first, second);
    assert!(first.join("run.nexus").is_file());
    assert!(second.join("events.ndjson").is_file());
}

#[test]
fn archive_paths_are_unique_for_repeated_close_attempts() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let graph = RunGraph::new(Run {
        id: "001-demo".into(),
        name: "Demo".into(),
        kind: RunKind::Docs,
        profile: Profile::Standard,
        workspace: ".".into(),
        created: now(),
    });
    store.init(&graph).unwrap();
    let run = gts_nexus::serialize(&graph).unwrap();
    let events = gts_store::serialize_events(&gts_model::EventLog::empty(&graph.run.id)).unwrap();
    let first = store.archive(&graph.run.id, &run, &events).unwrap();
    let second = store.archive(&graph.run.id, &run, &events).unwrap();
    assert_ne!(first, second);
    assert!(first.join("run.nexus").is_file());
    assert!(second.join("run.nexus").is_file());
}
