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
fn checked_commit_validates_before_replacing_state() {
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
    graph.run.name = "checked writer".into();
    let error = store
        .commit_expected_checked::<StoreError>(&graph, &snapshot.events, &expected, || {
            Err(StoreError::Io("validation failed".into()))
        })
        .unwrap_err();
    assert!(error.to_string().contains("validation failed"));
    assert_eq!(store.load().unwrap().graph.run.name, "Demo");

    let mut checked = false;
    store
        .commit_expected_checked(&graph, &snapshot.events, &expected, || {
            checked = true;
            Ok::<(), StoreError>(())
        })
        .unwrap();
    assert!(checked);
    assert_eq!(store.load().unwrap().graph.run.name, "checked writer");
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
