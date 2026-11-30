use gts_model::{ActorIdentity, ActorRole, EventBody, Profile, Run, RunGraph, RunKind, now};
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
    snapshot.graph.run.name =
        std::env::var("GTS_HELPER_NAME").unwrap_or_else(|_| "committed-after-crash".into());
    snapshot
        .events
        .append(
            ActorIdentity {
                role: ActorRole::Meta,
                session: "fault-helper".into(),
            },
            EventBody::DeclarationMutated {
                summary: "helper commit".into(),
            },
        )
        .expect("append helper event");
    if let Err(error) = store.commit(&snapshot.graph, &snapshot.events) {
        eprintln!("{error}");
        std::process::exit(2);
    }
}
