use gts_kernel::{App, WorkerGrantRequest};
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind};

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[test]
fn worker_registry_reports_trust_anchors_and_revocation() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let worker = gts_identity::generate_keys().unwrap();
    app.init("registry", RunKind::Docs, Profile::Standard)
        .unwrap();
    let (grant, _) = app
        .enroll_worker(
            &meta,
            WorkerGrantRequest {
                principal: "worker@example".into(),
                worker_public_key: worker.public_pem.clone(),
                actions: vec!["test".into(), "command".into()],
                run_id: None,
                node: None,
                ttl_seconds: 3600,
            },
        )
        .unwrap();

    let registry = app.worker_registry().unwrap();
    assert_eq!(registry.run, "001-registry");
    assert!(registry.authority.current_public_key.is_some());
    assert_eq!(registry.workers.len(), 1);
    assert_eq!(registry.workers[0].status, "active");
    assert_eq!(registry.workers[0].principal, "worker@example");
    assert_eq!(registry.active_grants.len(), 1);
    let before_rotation = registry.authority.current_public_key.clone();

    app.rotate_authority_key(&meta).unwrap();
    let registry = app.worker_registry().unwrap();
    assert_eq!(registry.authority.rotations.len(), 1);
    assert_ne!(registry.authority.current_public_key, before_rotation);
    assert_eq!(registry.workers[0].status, "active");
    assert_eq!(registry.active_grants.len(), 1);

    app.revoke_worker(&meta, &grant.claim.grant_id, "compromised")
        .unwrap();
    let registry = app.worker_registry().unwrap();
    assert_eq!(registry.workers[0].status, "revoked");
    assert_eq!(
        registry.workers[0].revoked_reason.as_deref(),
        Some("compromised")
    );
    assert!(registry.workers[0].revoked_seq.is_some());
    assert!(registry.active_grants.is_empty());
    assert!(app.worker_grants().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn doctor_warns_about_group_accessible_authority_key() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let worker = gts_identity::generate_keys().unwrap();
    app.init("key hygiene", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.enroll_worker(
        &meta,
        WorkerGrantRequest {
            principal: "worker@example".into(),
            worker_public_key: worker.public_pem.clone(),
            actions: vec!["command".into()],
            run_id: None,
            node: None,
            ttl_seconds: 3600,
        },
    )
    .unwrap();
    let path = app.authority_private_key_path();
    let report = app.doctor().unwrap();
    assert!(
        !report
            .warnings
            .iter()
            .any(|warning| warning.contains("group/world accessible"))
    );

    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let report = app.doctor().unwrap();
    assert!(
        report
            .warnings
            .iter()
            .any(|warning| warning.contains("group/world accessible"))
    );
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
}
