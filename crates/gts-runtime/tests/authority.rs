use gts_kernel::WorkerGrantRequest;
use gts_model::{ActorIdentity, ActorRole, EventBody, Profile, RunKind};
use gts_runtime::authority::MultiRunAuthority;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[test]
fn multi_run_authority_isolates_runs_and_shares_an_anchor() {
    let dir = tempfile::tempdir().unwrap();
    let authority = MultiRunAuthority::open(dir.path()).unwrap();
    assert!(authority.public_key_path().is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(authority.private_key_path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    let tenant_a = authority
        .create_run("Tenant A", RunKind::Docs, Profile::Standard)
        .unwrap();
    let tenant_b = authority
        .create_run("Tenant B", RunKind::Docs, Profile::Standard)
        .unwrap();
    assert_ne!(tenant_a.root, tenant_b.root);

    let app_a = authority.open_run(&tenant_a.slug).unwrap();
    let meta = actor(ActorRole::Meta, "meta-1");
    app_a.add_requirement(&meta, "Tenant A only", "P1").unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    app_a
        .enroll_worker(
            &meta,
            WorkerGrantRequest {
                principal: "worker-a@example".into(),
                worker_public_key: worker.public_pem.clone(),
                actions: vec!["command".into()],
                run_id: None,
                node: None,
                ttl_seconds: 3600,
            },
        )
        .unwrap();

    let app_b = authority.open_run(&tenant_b.slug).unwrap();
    let snapshot_a = app_a.snapshot().unwrap();
    let snapshot_b = app_b.snapshot().unwrap();
    assert_ne!(snapshot_a.graph.run.id, snapshot_b.graph.run.id);
    assert!(
        snapshot_a
            .events
            .events
            .iter()
            .any(|event| matches!(&event.body, EventBody::DeclarationMutated { .. }))
    );
    assert!(snapshot_b.events.events.is_empty());

    let proof = tenant_a.root.join("proof");
    app_a.export_bundle(&proof).unwrap();
    let report = gts_verify::Verifier::new(&tenant_a.root)
        .verify_trusted(&proof, None, authority.public_key_path())
        .unwrap();
    assert!(report.manifest_ok, "{report:?}");
    assert_eq!(report.authority_ok, Some(true));
    assert!(report.problems.is_empty(), "{report:?}");

    let runs = authority.list_runs().unwrap();
    assert_eq!(runs.len(), 2);
    assert!(authority.open_run("../tenant-b").is_err());
    assert!(authority.open_run("missing").is_err());
}

#[cfg(unix)]
#[test]
fn multi_run_authority_rejects_duplicate_names_and_symlinked_runs() {
    let dir = tempfile::tempdir().unwrap();
    let authority = MultiRunAuthority::open(dir.path()).unwrap();
    let run = authority
        .create_run("Alpha", RunKind::Docs, Profile::Standard)
        .unwrap();
    assert!(
        authority
            .create_run("Alpha", RunKind::Docs, Profile::Standard)
            .is_err()
    );
    assert!(
        authority
            .create_run("", RunKind::Docs, Profile::Standard)
            .is_err()
    );

    let outside = dir.path().join("outside");
    std::fs::create_dir_all(outside.join(".goodtime")).unwrap();
    std::os::unix::fs::symlink(&outside, dir.path().join("runs/escape")).unwrap();
    assert!(authority.open_run("escape").is_err());
    assert!(
        authority
            .list_runs()
            .unwrap()
            .iter()
            .all(|run| run.slug != "escape")
    );
    assert_eq!(run.slug, "alpha");
}
