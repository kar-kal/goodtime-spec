use gts_kernel::App;
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn strict_app(root: &std::path::Path) -> (App, ActorIdentity, ActorIdentity) {
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "worker-1");
    app.init("leased work", RunKind::Docs, Profile::Strict)
        .unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "What?", "A guide")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "nothing", "delivered", "guide exists")
        .unwrap();
    app.add_node(
        &meta,
        "Write guide",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    fs::write(root.join("GUIDE.md"), "# Guide\n").unwrap();
    (app, meta, object)
}

fn lease_for(
    app: &App,
    meta: &ActorIdentity,
    node: &str,
    session: &str,
    worker_public_key: String,
) -> gts_kernel::WorkLease {
    app.issue_work_lease(
        meta,
        gts_kernel::WorkLeaseRequest {
            node: node.into(),
            worker: "worker@example".into(),
            worker_session: session.into(),
            worker_public_key,
            actions: vec!["start".into(), "produce".into()],
            ttl_seconds: 3600,
        },
    )
    .unwrap()
}

fn proof(lease: &gts_kernel::WorkLease, private: &str) -> gts_kernel::WorkLeaseUse {
    let signing = gts_identity::signing_key_from_pem(private).unwrap();
    gts_identity::sign_work_lease_use(&signing, lease, &gts_model::now()).unwrap()
}

#[test]
fn signed_work_lease_allows_strict_start_and_produce() {
    let dir = tempfile::tempdir().unwrap();
    let (app, meta, object) = strict_app(dir.path());
    let worker = gts_identity::generate_keys().unwrap();
    let lease = lease_for(
        &app,
        &meta,
        "N-001",
        &object.session,
        worker.public_pem.clone(),
    );
    let proof = proof(&lease, &worker.private_pem);
    let event = app
        .start_with_lease(
            &object,
            "N-001",
            gts_kernel::WorkLeaseExecution {
                lease: lease.clone(),
                proof,
            },
        )
        .unwrap();
    match &event.body {
        gts_model::EventBody::Started {
            lease: Some(execution),
            tree_sha256: Some(tree),
            ..
        } => {
            assert_eq!(execution.lease.claim.lease_id, lease.claim.lease_id);
            assert_eq!(tree, &lease.claim.tree_sha256);
        }
        other => panic!("unexpected start event: {other:?}"),
    }
    app.produce(&object, "N-001").unwrap();
    assert_eq!(
        app.snapshot().unwrap().events.events.last().unwrap().body,
        gts_model::EventBody::Produced {
            node: "N-001".into(),
            round: 1
        }
    );
}

#[test]
fn strict_start_and_produce_require_a_work_lease() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _meta, object) = strict_app(dir.path());
    let error = app.start(&object, "N-001").unwrap_err();
    assert!(
        error
            .to_string()
            .contains("strict start requires a signed work lease"),
        "unexpected error: {error}"
    );
}

#[test]
fn work_lease_rejects_a_stale_tree_and_wrong_session() {
    let dir = tempfile::tempdir().unwrap();
    let (app, meta, object) = strict_app(dir.path());
    let worker = gts_identity::generate_keys().unwrap();
    let lease = lease_for(
        &app,
        &meta,
        "N-001",
        &object.session,
        worker.public_pem.clone(),
    );
    let proof = proof(&lease, &worker.private_pem);

    let other = actor(ActorRole::Object, "worker-2");
    let error = app
        .start_with_lease(
            &other,
            "N-001",
            gts_kernel::WorkLeaseExecution {
                lease: lease.clone(),
                proof: proof.clone(),
            },
        )
        .unwrap_err();
    assert!(error.to_string().contains("does not match"), "{error}");

    fs::write(dir.path().join("GUIDE.md"), "# Changed\n").unwrap();
    let error = app
        .start_with_lease(
            &object,
            "N-001",
            gts_kernel::WorkLeaseExecution { lease, proof },
        )
        .unwrap_err();
    assert!(error.to_string().contains("current tree"), "{error}");
}

#[test]
fn work_lease_rejects_a_foreign_authority_or_tampered_proof() {
    let dir = tempfile::tempdir().unwrap();
    let (app, meta, object) = strict_app(dir.path());
    let worker = gts_identity::generate_keys().unwrap();
    // Establish the local authority key before testing a foreign issuer.
    let _ = lease_for(
        &app,
        &meta,
        "N-001",
        &object.session,
        worker.public_pem.clone(),
    );
    let foreign = gts_identity::generate_keys().unwrap();
    let foreign_key = gts_identity::signing_key_from_pem(&foreign.private_pem).unwrap();
    let claim = gts_identity::WorkLeaseClaim {
        lease_id: "forged".into(),
        run_id: "001-leased-work".into(),
        node: "N-001".into(),
        round: 1,
        tree_sha256: app.check().unwrap().tree_sha256,
        worker: "worker@example".into(),
        worker_session: object.session.clone(),
        role: "object".into(),
        worker_public_key: worker.public_pem.clone(),
        actions: vec!["start".into(), "produce".into()],
        issued_at: "2026-12-01T00:00:00Z".into(),
        expires_at: "2099-12-01T00:00:00Z".into(),
        issuer: "forged".into(),
    };
    let forged = gts_identity::sign_work_lease(&foreign_key, claim).unwrap();
    let forged_proof = proof(&forged, &worker.private_pem);
    let error = app
        .start_with_lease(
            &object,
            "N-001",
            gts_kernel::WorkLeaseExecution {
                lease: forged,
                proof: forged_proof,
            },
        )
        .unwrap_err();
    assert!(error.to_string().contains("local authority"), "{error}");

    let lease = lease_for(&app, &meta, "N-001", &object.session, worker.public_pem);
    let mut proof = proof(&lease, &worker.private_pem);
    proof.signature = "00".repeat(64);
    let error = app
        .start_with_lease(
            &object,
            "N-001",
            gts_kernel::WorkLeaseExecution { lease, proof },
        )
        .unwrap_err();
    assert!(
        error.to_string().contains("signature"),
        "unexpected error: {error}"
    );
}

#[test]
fn work_lease_that_is_already_expired_cannot_start_work() {
    let dir = tempfile::tempdir().unwrap();
    let (app, meta, object) = strict_app(dir.path());
    let worker = gts_identity::generate_keys().unwrap();
    // Generate the local authority key first, then sign a deliberately stale lease with it.
    let _ = lease_for(
        &app,
        &meta,
        "N-001",
        &object.session,
        worker.public_pem.clone(),
    );
    let authority_path = dir.path().join(".goodtime/authority.pk8.pem");
    let authority = fs::read_to_string(authority_path).unwrap();
    let authority_key = gts_identity::signing_key_from_pem(&authority).unwrap();
    let claim = gts_identity::WorkLeaseClaim {
        lease_id: "expired".into(),
        run_id: "001-leased-work".into(),
        node: "N-001".into(),
        round: 1,
        tree_sha256: app.check().unwrap().tree_sha256,
        worker: "worker@example".into(),
        worker_session: object.session.clone(),
        role: "object".into(),
        worker_public_key: worker.public_pem.clone(),
        actions: vec!["start".into(), "produce".into()],
        issued_at: "2026-01-01T00:00:00Z".into(),
        expires_at: "2026-01-02T00:00:00Z".into(),
        issuer: "local-authority".into(),
    };
    let lease = gts_identity::sign_work_lease(&authority_key, claim).unwrap();
    let signing = gts_identity::signing_key_from_pem(&worker.private_pem).unwrap();
    let proof =
        gts_identity::sign_work_lease_use(&signing, &lease, "2026-01-01T12:00:00Z").unwrap();
    let error = app
        .start_with_lease(
            &object,
            "N-001",
            gts_kernel::WorkLeaseExecution { lease, proof },
        )
        .unwrap_err();
    assert!(error.to_string().contains("not active"), "{error}");
}

#[test]
fn revoked_work_leases_cannot_start_or_produce() {
    let dir = tempfile::tempdir().unwrap();
    let (app, meta, object) = strict_app(dir.path());
    let worker = gts_identity::generate_keys().unwrap();

    let unused = lease_for(
        &app,
        &meta,
        "N-001",
        &object.session,
        worker.public_pem.clone(),
    );
    app.revoke_work_lease(&meta, &unused, "withdraw authorization")
        .unwrap();
    let unused_proof = proof(&unused, &worker.private_pem);
    let error = app
        .start_with_lease(
            &object,
            "N-001",
            gts_kernel::WorkLeaseExecution {
                lease: unused.clone(),
                proof: unused_proof,
            },
        )
        .unwrap_err();
    assert!(error.to_string().contains("revoked"), "{error}");

    let active = lease_for(&app, &meta, "N-001", &object.session, worker.public_pem);
    let active_proof = proof(&active, &worker.private_pem);
    app.start_with_lease(
        &object,
        "N-001",
        gts_kernel::WorkLeaseExecution {
            lease: active.clone(),
            proof: active_proof,
        },
    )
    .unwrap();
    app.revoke_work_lease(&meta, &active, "stop the worker")
        .unwrap();
    let error = app.produce(&object, "N-001").unwrap_err();
    assert!(error.to_string().contains("revoked"), "{error}");
}

#[test]
fn only_the_authority_can_revoke_and_duplicate_reasons_are_stable() {
    let dir = tempfile::tempdir().unwrap();
    let (app, meta, object) = strict_app(dir.path());
    let worker = gts_identity::generate_keys().unwrap();
    let lease = lease_for(&app, &meta, "N-001", &object.session, worker.public_pem);
    let error = app
        .revoke_work_lease(&object, &lease, "not the operator")
        .unwrap_err();
    assert!(error.to_string().contains("revokelease"), "{error}");
    let first = app.revoke_work_lease(&meta, &lease, "reason").unwrap();
    let replay = app.revoke_work_lease(&meta, &lease, "reason").unwrap();
    assert_eq!(first, replay);
    let error = app
        .revoke_work_lease(&meta, &lease, "different reason")
        .unwrap_err();
    assert!(error.to_string().contains("different reason"), "{error}");
}

#[test]
fn authority_rotation_preserves_old_leases_and_rejects_reissue_after_rotation() {
    let dir = tempfile::tempdir().unwrap();
    let (app, meta, object) = strict_app(dir.path());
    let worker = gts_identity::generate_keys().unwrap();
    let old_lease = lease_for(
        &app,
        &meta,
        "N-001",
        &object.session,
        worker.public_pem.clone(),
    );
    let old_private = fs::read_to_string(dir.path().join(".goodtime/authority.pk8.pem")).unwrap();
    let old_public = fs::read_to_string(dir.path().join(".goodtime/authority.spki.pem")).unwrap();

    app.rotate_authority_key(&meta).unwrap();
    let new_public = fs::read_to_string(dir.path().join(".goodtime/authority.spki.pem")).unwrap();
    assert_ne!(old_public, new_public);

    let new_lease = lease_for(
        &app,
        &meta,
        "N-001",
        &object.session,
        worker.public_pem.clone(),
    );
    assert_eq!(new_lease.issuer_public_key, new_public);

    let old_proof = proof(&old_lease, &worker.private_pem);
    app.start_with_lease(
        &object,
        "N-001",
        gts_kernel::WorkLeaseExecution {
            lease: old_lease,
            proof: old_proof,
        },
    )
    .unwrap();
    app.produce(&object, "N-001").unwrap();

    let old_signing = gts_identity::signing_key_from_pem(&old_private).unwrap();
    let claim = gts_identity::WorkLeaseClaim {
        lease_id: "late-reissue".into(),
        run_id: "001-leased-work".into(),
        node: "N-001".into(),
        round: 2,
        tree_sha256: app.check().unwrap().tree_sha256,
        worker: "worker@example".into(),
        worker_session: object.session.clone(),
        role: "object".into(),
        worker_public_key: worker.public_pem.clone(),
        actions: vec!["start".into(), "produce".into()],
        issued_at: "2099-01-01T00:00:00Z".into(),
        expires_at: "2099-12-01T00:00:00Z".into(),
        issuer: "local-authority".into(),
    };
    let late = gts_identity::sign_work_lease(&old_signing, claim).unwrap();
    let signing = gts_identity::signing_key_from_pem(&worker.private_pem).unwrap();
    let late_proof =
        gts_identity::sign_work_lease_use(&signing, &late, "2099-01-02T00:00:00Z").unwrap();
    let error = app
        .start_with_lease(
            &object,
            "N-001",
            gts_kernel::WorkLeaseExecution {
                lease: late,
                proof: late_proof,
            },
        )
        .unwrap_err();
    assert!(
        error.to_string().contains("local authority"),
        "unexpected error: {error}"
    );

    let error = app.rotate_authority_key(&object).unwrap_err();
    assert!(error.to_string().contains("rotateauthoritykey"), "{error}");
}

#[test]
fn worker_grants_are_enrolled_and_revoked() {
    let dir = tempfile::tempdir().unwrap();
    let (app, meta, object) = strict_app(dir.path());
    let worker = gts_identity::generate_keys().unwrap();
    let (grant, _) = app
        .enroll_worker(
            &meta,
            gts_kernel::WorkerGrantRequest {
                principal: "worker@example".into(),
                worker_public_key: worker.public_pem.clone(),
                actions: vec!["test".into(), "command".into()],
                run_id: None,
                node: None,
                ttl_seconds: 3600,
            },
        )
        .unwrap();
    assert_eq!(app.worker_grants().unwrap().len(), 1);
    let error = app
        .enroll_worker(
            &object,
            gts_kernel::WorkerGrantRequest {
                principal: "other@example".into(),
                worker_public_key: worker.public_pem.clone(),
                actions: vec!["test".into()],
                run_id: None,
                node: None,
                ttl_seconds: 3600,
            },
        )
        .unwrap_err();
    assert!(error.to_string().contains("enrollworker"), "{error}");
    app.revoke_worker(&meta, &grant.claim.grant_id, "retired")
        .unwrap();
    assert!(app.worker_grants().unwrap().is_empty());
    let error = app
        .revoke_worker(&meta, &grant.claim.grant_id, "different")
        .unwrap_err();
    assert!(error.to_string().contains("different reason"), "{error}");
}
