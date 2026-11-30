use gts_model::{ActorIdentity, ActorRole, Profile, Run, RunGraph, RunKind, now};
use gts_store::{ArtifactGcRequest, Store};
use std::collections::BTreeSet;

fn main() {
    let root = std::env::args().nth(1).expect("root argument");
    let store = Store::new(root);
    let snapshot = match store.load() {
        Ok(snapshot) => snapshot,
        Err(_) => {
            let graph = RunGraph::new(Run {
                id: "001-gc-fault".into(),
                name: "initial".into(),
                kind: RunKind::Docs,
                profile: Profile::Light,
                workspace: ".".into(),
                created: now(),
            });
            store.init(&graph).expect("init");
            store.load().expect("load after init")
        }
    };
    let bytes = b"gc fault evidence";
    let hash = gts_model::sha256_hex(bytes);
    let artifact_root = store.root.join(".goodtime/artifacts/sha256");
    std::fs::create_dir_all(&artifact_root).expect("artifact dir");
    std::fs::write(artifact_root.join(&hash), bytes).expect("artifact write");
    let actor = ActorIdentity {
        role: ActorRole::Operator,
        session: "operator-gc".into(),
    };
    let candidates = BTreeSet::from([hash]);
    let expected = snapshot.fingerprint().expect("fingerprint");
    if let Err(error) = store.commit_artifact_gc(
        ArtifactGcRequest {
            graph: &snapshot.graph,
            expected: &expected,
            actor: &actor,
            operation_id: Some("gc-fault".into()),
            reason: "fault injection",
            candidates: &candidates,
        },
        |_, _| Ok(BTreeSet::new()),
    ) {
        eprintln!("{error}");
        std::process::exit(2);
    }
}
