use gts_kernel::{App, StorePort};
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind};
use gts_remote::remote_store::{PostgresRemoteBackend, RemoteStore};
use gts_store::StoreError;
use std::sync::Arc;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[test]
fn postgres_backend_persists_isolates_and_rejects_stale_commits() {
    let Ok(url) = std::env::var("GTS_POSTGRES_URL") else {
        eprintln!("GTS_POSTGRES_URL is not set; skipping Postgres integration test");
        return;
    };
    let backend = Arc::new(PostgresRemoteBackend::new(&url).unwrap());
    let tenant = format!("gts-test-{}-{}", std::process::id(), gts_model::now());
    let store = RemoteStore::new(backend.clone(), tenant.clone()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path()).with_store(Arc::new(store.clone()));
    let meta = actor(ActorRole::Meta, "meta-1");
    app.init("postgres", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();

    let snapshot = store.load().unwrap();
    assert_eq!(snapshot.graph.run.name, "postgres");
    assert_eq!(snapshot.events.events.len(), 1);
    let fingerprint = snapshot.fingerprint().unwrap();

    let other = RemoteStore::new(backend.clone(), format!("{tenant}-other")).unwrap();
    assert!(other.load().is_err());

    let stale = RemoteStore::new(backend.clone(), tenant.clone()).unwrap();
    let old = stale.load().unwrap();
    let old_fingerprint = old.fingerprint().unwrap();
    app.add_requirement(&meta, "A second requirement", "P1")
        .unwrap();
    let error = stale
        .commit_expected(&old.graph, &old.events, &old_fingerprint)
        .unwrap_err();
    assert!(matches!(error, StoreError::Conflict), "{error}");
    let current = store.load().unwrap().fingerprint().unwrap();
    assert_ne!(old_fingerprint, current);
    assert_eq!(old_fingerprint, fingerprint);

    backend.delete_tenant(&tenant).unwrap();
    backend.delete_tenant(&format!("{tenant}-other")).unwrap();
}
