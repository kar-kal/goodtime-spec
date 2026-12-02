use gts_kernel::App;
use gts_kernel::StorePort;
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind};
use gts_remote::remote_store::{
    InMemoryRemoteBackend, RemoteObject, RemoteStore, RemoteStoreBackend,
};
use gts_store::StoreError;
use std::sync::Arc;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[test]
fn remote_store_isolates_tenants_and_rejects_stale_commits() {
    let backend = Arc::new(InMemoryRemoteBackend::default());
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let store_a = RemoteStore::new(backend.clone(), "tenant-a").unwrap();
    let store_b = RemoteStore::new(backend.clone(), "tenant-b").unwrap();
    let app_a = App::open(dir_a.path()).with_store(Arc::new(store_a.clone()));
    let app_b = App::open(dir_b.path()).with_store(Arc::new(store_b.clone()));
    let meta = actor(ActorRole::Meta, "meta-1");
    app_a
        .init("Tenant A", RunKind::Docs, Profile::Standard)
        .unwrap();
    app_a.add_requirement(&meta, "Tenant A only", "P1").unwrap();
    app_b
        .init("Tenant B", RunKind::Docs, Profile::Standard)
        .unwrap();

    let snapshot_a = app_a.snapshot().unwrap();
    let snapshot_b = app_b.snapshot().unwrap();
    assert_eq!(snapshot_a.graph.run.name, "Tenant A");
    assert_eq!(snapshot_b.graph.run.name, "Tenant B");
    assert_eq!(snapshot_a.events.events.len(), 1);
    assert!(snapshot_b.events.events.is_empty());
    assert_eq!(store_a.load().unwrap().graph.run.name, "Tenant A");
    assert_eq!(store_b.load().unwrap().graph.run.name, "Tenant B");

    let stale = RemoteStore::new(backend.clone(), "tenant-a").unwrap();
    let old = stale.load().unwrap();
    let old_fingerprint = old.fingerprint().unwrap();
    app_a
        .add_requirement(&meta, "Tenant A second", "P1")
        .unwrap();
    let error = stale
        .commit_expected(&old.graph, &old.events, &old_fingerprint)
        .unwrap_err();
    assert!(matches!(error, StoreError::Conflict), "{error}");

    assert!(RemoteStore::new(backend.clone(), "").is_err());
    assert!(RemoteStore::new(backend.clone(), "../escape").is_err());
    assert!(
        RemoteStore::new(backend, "tenant-missing")
            .unwrap()
            .load()
            .is_err()
    );
}

#[test]
fn remote_store_persists_a_kernel_run_and_verifiable_bundle() {
    let backend = Arc::new(InMemoryRemoteBackend::default());
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("GUIDE.md"), "# Guide\n").unwrap();
    std::fs::create_dir_all(root.path().join("reviews")).unwrap();
    std::fs::write(root.path().join("reviews/N-001.md"), "PASS\n").unwrap();
    let store = RemoteStore::new(backend.clone(), "run-1").unwrap();
    let app = App::open(root.path()).with_store(Arc::new(store.clone()));
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    app.init("remote store", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();
    app.add_node(
        &meta,
        "Write guide",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    app.review(
        &review,
        "N-001",
        gts_model::Verdict::Pass,
        "reviews/N-001.md",
    )
    .unwrap();

    let reopened = RemoteStore::new(backend, "run-1").unwrap();
    let snapshot = reopened.load().unwrap();
    assert_eq!(snapshot.graph.run.name, "remote store");
    assert!(
        snapshot
            .events
            .events
            .iter()
            .any(|event| matches!(&event.body, gts_model::EventBody::Review { .. }))
    );

    let proof = root.path().join("proof");
    app.export_bundle(&proof).unwrap();
    let report = gts_verify::Verifier::new(root.path())
        .verify(&proof, None)
        .unwrap();
    assert!(report.manifest_ok, "{report:?}");
    assert!(report.problems.is_empty(), "{report:?}");
}

struct TamperingBackend {
    inner: Arc<InMemoryRemoteBackend>,
}

impl RemoteStoreBackend for TamperingBackend {
    fn get(&self, tenant: &str, key: &str) -> Result<Option<RemoteObject>, StoreError> {
        let mut object = self.inner.get(tenant, key)?;
        if key == "state.json" {
            if let Some(object) = object.as_mut() {
                let mut value: serde_json::Value = serde_json::from_slice(&object.bytes).unwrap();
                value["events"] = serde_json::Value::String("tampered\n".into());
                object.bytes = serde_json::to_vec(&value).unwrap();
            }
        }
        Ok(object)
    }

    fn put(
        &self,
        tenant: &str,
        key: &str,
        bytes: &[u8],
        expected: Option<u64>,
    ) -> Result<u64, StoreError> {
        self.inner.put(tenant, key, bytes, expected)
    }

    fn list(&self, tenant: &str, prefix: &str) -> Result<Vec<String>, StoreError> {
        self.inner.list(tenant, prefix)
    }
}

#[test]
fn remote_store_rejects_tampered_state() {
    let backend = Arc::new(InMemoryRemoteBackend::default());
    let root = tempfile::tempdir().unwrap();
    let store = RemoteStore::new(backend.clone(), "tamper").unwrap();
    let app = App::open(root.path()).with_store(Arc::new(store));
    app.init("tamper", RunKind::Docs, Profile::Standard)
        .unwrap();
    let tampered =
        RemoteStore::new(Arc::new(TamperingBackend { inner: backend }), "tamper").unwrap();
    assert!(tampered.load().is_err());
}
