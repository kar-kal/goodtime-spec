use super::*;

fn claim() -> ReviewClaim {
    ReviewClaim {
        principal: "reviewer@example".into(),
        node: "N-001".into(),
        round: 1,
        verdict: "pass".into(),
        report_sha256: "0".repeat(64),
        tree_sha256: "1".repeat(64),
        issued_at: "2026-12-01T00:00:00Z".into(),
    }
}

#[test]
fn signed_review_verifies_and_tampering_fails() {
    let keys = generate_keys().unwrap();
    let signing = signing_key_from_pem(&keys.private_pem).unwrap();
    let attestation = sign_review(&signing, claim()).unwrap();
    verify_review(&attestation).unwrap();

    let mut tampered = attestation.clone();
    tampered.claim.tree_sha256 = "2".repeat(64);
    assert!(verify_review(&tampered).is_err());

    let mut bad_signature = attestation.clone();
    bad_signature.signature = "00".repeat(64);
    assert!(verify_review(&bad_signature).is_err());
}

fn work_lease_claim(worker_public_key: String) -> WorkLeaseClaim {
    WorkLeaseClaim {
        lease_id: "lease-1".into(),
        run_id: "001-demo".into(),
        node: "N-001".into(),
        round: 1,
        tree_sha256: "1".repeat(64),
        worker: "worker@example".into(),
        worker_session: "worker-1".into(),
        role: "object".into(),
        worker_public_key,
        actions: vec!["start".into(), "produce".into()],
        issued_at: "2026-12-01T00:00:00Z".into(),
        expires_at: "2026-12-02T00:00:00Z".into(),
        issuer: "authority@example".into(),
    }
}

#[test]
fn work_lease_binds_issuer_worker_and_tree() {
    let issuer = generate_keys().unwrap();
    let worker = generate_keys().unwrap();
    let issuer_key = signing_key_from_pem(&issuer.private_pem).unwrap();
    let worker_key = signing_key_from_pem(&worker.private_pem).unwrap();
    let lease = sign_work_lease(&issuer_key, work_lease_claim(worker.public_pem.clone())).unwrap();
    verify_work_lease(&lease).unwrap();
    lease
        .claim
        .assert_binding("001-demo", "N-001", 1, "worker-1", "object", "start")
        .unwrap();
    lease.claim.assert_tree(&"1".repeat(64)).unwrap();
    lease
        .claim
        .assert_active_at("2026-12-01T12:00:00Z")
        .unwrap();

    let proof = sign_work_lease_use(&worker_key, &lease, "2026-12-01T12:00:00Z").unwrap();
    verify_work_lease_use(&lease, &proof).unwrap();

    let mut tampered = lease.clone();
    tampered.claim.tree_sha256 = "2".repeat(64);
    assert!(verify_work_lease(&tampered).is_err());

    let mut tampered_proof = proof.clone();
    tampered_proof.tree_sha256 = "2".repeat(64);
    assert!(verify_work_lease_use(&lease, &tampered_proof).is_err());

    let error = sign_work_lease_use(&issuer_key, &lease, "2026-12-01T12:00:00Z").unwrap_err();
    assert!(error.to_string().contains("worker key"));
}

#[test]
fn work_lease_use_rejects_expired_or_mismatched_leases() {
    let issuer = generate_keys().unwrap();
    let worker = generate_keys().unwrap();
    let issuer_key = signing_key_from_pem(&issuer.private_pem).unwrap();
    let worker_key = signing_key_from_pem(&worker.private_pem).unwrap();
    let lease = sign_work_lease(&issuer_key, work_lease_claim(worker.public_pem)).unwrap();
    assert!(sign_work_lease_use(&worker_key, &lease, "2026-12-03T00:00:00Z").is_err());
    let proof = sign_work_lease_use(&worker_key, &lease, "2026-12-01T12:00:00Z").unwrap();
    let error = lease
        .claim
        .assert_binding("001-demo", "N-001", 1, "worker-2", "object", "start")
        .unwrap_err();
    assert!(error.to_string().contains("does not match"));
    assert!(
        lease
            .claim
            .assert_binding("001-demo", "N-001", 1, "worker-1", "object", "produce")
            .is_ok()
    );
    assert!(verify_work_lease_use(&lease, &proof).is_ok());
}

#[test]
fn authority_rotation_chains_previous_and_next_keys() {
    let previous = generate_keys().unwrap();
    let next = generate_keys().unwrap();
    let previous_key = signing_key_from_pem(&previous.private_pem).unwrap();
    let rotation = sign_authority_rotation(
        &previous_key,
        "001-demo",
        &next.public_pem,
        "2026-12-01T00:00:00Z",
    )
    .unwrap();
    verify_authority_rotation(&rotation).unwrap();

    let mut tampered = rotation.clone();
    tampered.next_public_key = generate_keys().unwrap().public_pem;
    assert!(verify_authority_rotation(&tampered).is_err());
    assert!(
        sign_authority_rotation(
            &previous_key,
            "001-demo",
            &previous.public_pem,
            "2026-12-01T00:00:00Z",
        )
        .is_err()
    );
    assert!(verify_authority_rotation(&rotation).is_ok());
}

#[test]
fn worker_grant_binds_principal_key_and_expiry() {
    let issuer = generate_keys().unwrap();
    let worker = generate_keys().unwrap();
    let issuer_key = signing_key_from_pem(&issuer.private_pem).unwrap();
    let claim = WorkerGrantClaim {
        grant_id: "grant-1".into(),
        principal: "worker@example".into(),
        actions: vec!["test".into(), "command".into()],
        run_id: None,
        node: None,
        worker_public_key: worker.public_pem.clone(),
        issued_at: "2026-12-01T00:00:00Z".into(),
        expires_at: "2026-12-02T00:00:00Z".into(),
        issuer: "authority@example".into(),
    };
    let grant = sign_worker_grant(&issuer_key, claim).unwrap();
    verify_worker_grant(&grant).unwrap();
    grant
        .claim
        .assert_active_at("2026-12-01T12:00:00Z")
        .unwrap();
    assert!(
        grant
            .claim
            .assert_active_at("2026-12-03T00:00:00Z")
            .is_err()
    );
    let mut tampered = grant.clone();
    tampered.claim.worker_public_key = generate_keys().unwrap().public_pem;
    assert!(verify_worker_grant(&tampered).is_err());
}

#[test]
fn worker_grant_issuer_must_be_trusted() {
    let issuer = generate_keys().unwrap();
    let worker = generate_keys().unwrap();
    let issuer_key = signing_key_from_pem(&issuer.private_pem).unwrap();
    let grant = sign_worker_grant(
        &issuer_key,
        WorkerGrantClaim {
            grant_id: "grant-trusted".into(),
            principal: "worker@example".into(),
            actions: vec!["command".into()],
            run_id: None,
            node: None,
            worker_public_key: worker.public_pem.clone(),
            issued_at: "2026-12-01T00:00:00Z".into(),
            expires_at: "2099-12-01T00:00:00Z".into(),
            issuer: "authority@example".into(),
        },
    )
    .unwrap();
    let trusted = verifying_key_from_pem(&issuer.public_pem).unwrap();
    verify_worker_grant_trusted(&grant, &[trusted]).unwrap();
    let foreign = verifying_key_from_pem(&generate_keys().unwrap().public_pem).unwrap();
    let error = verify_worker_grant_trusted(&grant, &[foreign]).unwrap_err();
    assert!(error.to_string().contains("not trusted"), "{error}");
}

#[test]
fn checkpoint_binds_authority_and_history() {
    let authority = generate_keys().unwrap();
    let key = signing_key_from_pem(&authority.private_pem).unwrap();
    let checkpoint = sign_checkpoint(
        &key,
        CheckpointClaim {
            run_id: "001-demo".into(),
            seq: 7,
            event_head: "a".repeat(64),
            tree_sha256: "b".repeat(64),
            merkle_root: "c".repeat(64),
            authority_public_key: authority.public_pem.clone(),
            issued_at: "2026-12-02T00:00:00Z".into(),
        },
    )
    .unwrap();
    verify_checkpoint(&checkpoint).unwrap();
    let mut tampered = checkpoint.clone();
    tampered.claim.event_head = "d".repeat(64);
    assert!(verify_checkpoint(&tampered).is_err());

    let witness = generate_keys().unwrap();
    let witness_key = signing_key_from_pem(&witness.private_pem).unwrap();
    let hash = checkpoint_sha256(&checkpoint).unwrap();
    let witness = sign_checkpoint_witness(
        &witness_key,
        CheckpointWitnessClaim {
            checkpoint_sha256: hash.clone(),
            principal: "witness-1".into(),
            witness_public_key: witness.public_pem.clone(),
            issued_at: "2026-12-02T00:00:00Z".into(),
        },
    )
    .unwrap();
    verify_checkpoint_witness(&witness).unwrap();
    let mut wrong = witness.clone();
    wrong.claim.checkpoint_sha256 = "e".repeat(64);
    assert!(verify_checkpoint_witness(&wrong).is_err());
}

#[test]
fn worker_receipt_binds_request_and_output() {
    let worker = generate_keys().unwrap();
    let worker_key = signing_key_from_pem(&worker.private_pem).unwrap();
    let claim = WorkerReceiptClaim {
        request_id: 7,
        run_id: "001-demo".into(),
        node: Some("N-001".into()),
        action: "test".into(),
        output_sha256: "1".repeat(64),
        tree_sha256: Some("2".repeat(64)),
        grant_id: Some("grant-1".into()),
        issued_at: "2026-12-02T00:00:00Z".into(),
        worker_public_key: worker.public_pem.clone(),
    };
    let receipt = sign_worker_receipt(&worker_key, claim).unwrap();
    verify_worker_receipt(&receipt).unwrap();
    receipt
        .claim
        .assert_binding(
            "001-demo",
            Some("N-001"),
            "test",
            &"1".repeat(64),
            Some(&"2".repeat(64)),
        )
        .unwrap();
    let mut tampered = receipt.clone();
    tampered.claim.output_sha256 = "3".repeat(64);
    assert!(verify_worker_receipt(&tampered).is_err());
}

#[test]
fn debug_does_not_expose_private_key() {
    let keys = generate_keys().unwrap();
    let rendered = format!("{keys:?}");
    assert!(!rendered.contains("BEGIN PRIVATE KEY"));
}
