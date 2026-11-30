use gts_model::{ActorIdentity, ActorRole, EventBody, Profile, Run, RunGraph, RunKind, now};
use gts_store::{ArtifactGcRequest, Store, StoreError};
use std::collections::BTreeSet;

fn initial() -> RunGraph {
    RunGraph::new(Run {
        id: "001-retention".into(),
        name: "initial".into(),
        kind: RunKind::Docs,
        profile: Profile::Light,
        workspace: ".".into(),
        created: now(),
    })
}

fn actor() -> ActorIdentity {
    ActorIdentity {
        role: ActorRole::Operator,
        session: "operator-1".into(),
    }
}

fn artifact(root: &std::path::Path, bytes: &[u8]) -> String {
    let hash = gts_model::sha256_hex(bytes);
    let dir = root.join(".goodtime/artifacts/sha256");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(&hash), bytes).unwrap();
    hash
}

#[test]
fn stale_artifact_gc_cannot_delete_or_append_an_event() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let mut graph = initial();
    store.init(&graph).unwrap();
    let snapshot = store.load().unwrap();
    let hash = artifact(dir.path(), b"orphan");
    graph.run.name = "concurrent-change".into();
    store.commit(&graph, &snapshot.events).unwrap();

    let operator = actor();
    let expected = snapshot.fingerprint().unwrap();
    let candidates = BTreeSet::from([hash.clone()]);
    let result = store.commit_artifact_gc(
        ArtifactGcRequest {
            graph: &snapshot.graph,
            expected: &expected,
            actor: &operator,
            operation_id: Some("gc-stale".into()),
            reason: "gc",
            candidates: &candidates,
        },
        |_, _| Ok(BTreeSet::new()),
    );
    assert!(matches!(result, Err(StoreError::Conflict)));
    assert!(
        dir.path()
            .join(".goodtime/artifacts/sha256")
            .join(&hash)
            .exists()
    );
    assert!(
        !store
            .load()
            .unwrap()
            .events
            .events
            .iter()
            .any(|event| matches!(event.body, EventBody::ArtifactsPruned { .. }))
    );
}

#[test]
fn artifact_gc_commits_exact_pruned_fact() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let graph = initial();
    store.init(&graph).unwrap();
    let snapshot = store.load().unwrap();
    let hash = artifact(dir.path(), b"orphan");

    let operator = actor();
    let expected = snapshot.fingerprint().unwrap();
    let candidates = BTreeSet::from([hash.clone()]);
    let receipt = store
        .commit_artifact_gc(
            ArtifactGcRequest {
                graph: &graph,
                expected: &expected,
                actor: &operator,
                operation_id: Some("gc-1".into()),
                reason: "gc",
                candidates: &candidates,
            },
            |_, _| Ok(BTreeSet::new()),
        )
        .unwrap();
    let event = receipt.event;
    assert_eq!(event.seq, 1);
    assert!(matches!(
        event.body,
        EventBody::ArtifactsPruned {
            hashes,
            reason,
            ..
        } if hashes == vec![hash.clone()] && reason == "gc"
    ));
    assert!(
        !dir.path()
            .join(".goodtime/artifacts/sha256")
            .join(&hash)
            .exists()
    );
    assert_eq!(store.load().unwrap().events.events.len(), 1);
    let current = store.load().unwrap();
    let current_expected = current.fingerprint().unwrap();
    let duplicate = store.commit_artifact_gc(
        ArtifactGcRequest {
            graph: &graph,
            expected: &current_expected,
            actor: &operator,
            operation_id: Some("gc-1".into()),
            reason: "gc",
            candidates: &BTreeSet::new(),
        },
        |_, _| Ok(BTreeSet::new()),
    );
    assert!(matches!(duplicate, Err(StoreError::Conflict)));
}
