use gts_model::{Profile, Run, RunGraph, RunKind, now};
use gts_store::Store;

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().expect("root argument");
    let store = Store::new(root);
    let mut snapshot = match store.load() {
        Ok(snapshot) => snapshot,
        Err(_) => {
            let graph = RunGraph::new(Run {
                id: "001-crash".into(),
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
    snapshot.graph.run.name = "committed-after-crash".into();
    store
        .commit(&snapshot.graph, &snapshot.events)
        .expect("commit");
}
