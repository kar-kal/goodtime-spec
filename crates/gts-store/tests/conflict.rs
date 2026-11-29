use gts_model::{Profile, Run, RunGraph, RunKind, now};
use gts_store::{Store, StoreError};

#[test]
fn stale_writer_cannot_overwrite_a_newer_commit() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let mut graph = RunGraph::new(Run {
        id: "001-demo".into(),
        name: "Demo".into(),
        kind: RunKind::Code,
        profile: Profile::Standard,
        workspace: ".".into(),
        created: now(),
    });
    store.init(&graph).unwrap();
    let snapshot = store.load().unwrap();
    let expected = snapshot.fingerprint().unwrap();
    graph.run.name = "first writer".into();
    store
        .commit_expected(&graph, &snapshot.events, &expected)
        .unwrap();
    graph.run.name = "stale writer".into();
    let error = store
        .commit_expected(&graph, &snapshot.events, &expected)
        .unwrap_err();
    assert!(matches!(error, StoreError::Conflict));
    assert_eq!(store.load().unwrap().graph.run.name, "first writer");
}

#[test]
fn invalid_transaction_leaves_both_files_byte_identical() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let mut graph = RunGraph::new(Run {
        id: "001-demo".into(),
        name: "Demo".into(),
        kind: RunKind::Code,
        profile: Profile::Standard,
        workspace: ".".into(),
        created: now(),
    });
    store.init(&graph).unwrap();
    let (run_path, events_path, _) = store.paths();
    let before_run = std::fs::read(&run_path).unwrap();
    let before_events = std::fs::read(&events_path).unwrap();
    graph.run.name.clear();
    assert!(store.commit(&graph, &store.load().unwrap().events).is_err());
    assert_eq!(std::fs::read(run_path).unwrap(), before_run);
    assert_eq!(std::fs::read(events_path).unwrap(), before_events);
}
