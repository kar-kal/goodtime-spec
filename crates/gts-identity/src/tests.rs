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
fn debug_does_not_expose_private_key() {
    let keys = generate_keys().unwrap();
    let rendered = format!("{keys:?}");
    assert!(!rendered.contains("BEGIN PRIVATE KEY"));
}
