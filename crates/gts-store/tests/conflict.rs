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
