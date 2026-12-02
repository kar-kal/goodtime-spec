use ed25519_dalek::SigningKey;
use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};
use gts_kernel::App;
use gts_model::{
    ActorIdentity, ActorRole, DeliveryDefinition, EventBody, EvidenceSubjectKind, Profile, RunKind,
    Verdict,
};
use pkcs8::LineEnding;
use std::fs;
use std::path::Path;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn write_keypair(dir: &Path, name: &str, byte: u8) -> (std::path::PathBuf, std::path::PathBuf) {
    let signing = SigningKey::from_bytes(&[byte; 32]);
    let priv_path = dir.join(format!("{name}.pkcs8.pem"));
    let pub_path = dir.join(format!("{name}.spki.pem"));
    fs::write(
        &priv_path,
        signing.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes(),
    )
    .unwrap();
    fs::write(
        &pub_path,
        signing
            .verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap(),
    )
    .unwrap();
    (priv_path, pub_path)
}

fn setup_delivered_docs_run(root: &Path) -> App {
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");
    app.init("upstream docs", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Upstream guide SHALL exist", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Format?", "Markdown")
        .unwrap();
    app.add_scenario(
        &meta,
        "FR-001",
        "guide written",
        "reviewed",
        "deliverable passes",
    )
    .unwrap();
    app.add_node(
        &meta,
        "Write upstream guide",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    app.start(&object, "N-001").unwrap();
    fs::write(root.join("GUIDE.md"), "# Upstream Guide\n").unwrap();
    app.produce(&object, "N-001").unwrap();
    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(root.join("reviews/N-001.md"), "PASS\n").unwrap();
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    app.semantic_exempt(&review, vec!["FR-001".into()], "docs-only", "docs-owner")
        .unwrap();
    app.set_delivery(
        &meta,
        DeliveryDefinition {
            final_artifacts: vec!["GUIDE.md".into()],
            global_acceptance: vec!["guide delivered".into()],
            non_goals: vec![],
            constraints: vec![],
            reversibility: vec![],
        },
    )
    .unwrap();
    app.deliver(&operator).unwrap();
    app
}

fn setup_downstream_run(root: &Path) -> App {
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    app.init("downstream integration", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Downstream SHALL consume upstream bundle", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Input?", "Signed bundle")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "bundle verified", "attached", "attested")
        .unwrap();
    app.add_node(
        &meta,
        "Integrate upstream bundle",
        vec!["FR-001".into()],
        Some("OUT.md".into()),
        vec![],
    )
    .unwrap();
    app.start(&object, "N-001").unwrap();
    fs::write(root.join("OUT.md"), "# Integrated\n").unwrap();
    app.produce(&object, "N-001").unwrap();
    app
}

#[test]
fn valid_signed_delivered_bundle_attests_and_records_exact_digests() {
    let upstream_dir = tempfile::tempdir().unwrap();
    let downstream_dir = tempfile::tempdir().unwrap();
    let keys_dir = tempfile::tempdir().unwrap();
    let (priv_key, pub_key) = write_keypair(keys_dir.path(), "upstream", 7);

    let upstream = setup_delivered_docs_run(upstream_dir.path());
    let archive_path = upstream_dir.path().join("dist/upstream.tar.gz");
    upstream.export_bundle_compressed(&archive_path).unwrap();
    let sig = upstream.sign_bundle(&archive_path, &priv_key).unwrap();

    let downstream = setup_downstream_run(downstream_dir.path());
    let review = actor(ActorRole::Review, "review-1");
    let report = downstream
        .federate_bundle(&review, "N-001", &archive_path, &pub_key)
        .unwrap();

    assert_eq!(report.node, "N-001");
    assert_eq!(report.round, 1);
    assert_eq!(report.subject_kind, EvidenceSubjectKind::FederatedBundle);
    assert_eq!(report.manifest_sha256, sig.manifest_sha256);
    assert_eq!(report.public_key_sha256, sig.public_key_sha256);

    let snap = downstream.snapshot().unwrap();
    let attested = snap
        .events
        .events
        .iter()
        .find_map(|event| match &event.body {
            EventBody::FederatedAttested {
                node,
                round,
                subject_kind,
                subject_run_id,
                bundle_sha256,
                manifest_sha256,
                merkle_root,
                public_key_sha256,
                tree_sha256,
            } => Some((
                node.clone(),
                *round,
                *subject_kind,
                subject_run_id.clone(),
                bundle_sha256.clone(),
                manifest_sha256.clone(),
                merkle_root.clone(),
                public_key_sha256.clone(),
                tree_sha256.clone(),
            )),
            _ => None,
        })
        .expect("FederatedAttested event recorded");

    assert_eq!(attested.0, "N-001");
    assert_eq!(attested.1, 1);
    assert_eq!(attested.2, EvidenceSubjectKind::FederatedBundle);
    assert_eq!(attested.3, report.subject_run_id);
    assert_eq!(attested.4, report.bundle_sha256);
    assert_eq!(attested.5, sig.manifest_sha256);
    assert_eq!(attested.6, report.merkle_root);
    assert_eq!(attested.7, sig.public_key_sha256);
    assert_eq!(attested.8, report.tree_sha256);
}

#[test]
fn unsigned_wrong_key_tampered_and_undeliverable_bundles_fail_closed() {
    let upstream_dir = tempfile::tempdir().unwrap();
    let downstream_dir = tempfile::tempdir().unwrap();
    let keys_dir = tempfile::tempdir().unwrap();
    let (priv_key, pub_key) = write_keypair(keys_dir.path(), "upstream", 7);
    let (_, wrong_pub_key) = write_keypair(keys_dir.path(), "other", 9);

    let upstream = setup_delivered_docs_run(upstream_dir.path());
    let unsigned_dir = upstream_dir.path().join("dist/unsigned");
    upstream.export_bundle(&unsigned_dir).unwrap();

    let signed_dir = upstream_dir.path().join("dist/signed");
    upstream.export_bundle(&signed_dir).unwrap();
    upstream.sign_bundle(&signed_dir, &priv_key).unwrap();

    let downstream = setup_downstream_run(downstream_dir.path());
    let review = actor(ActorRole::Review, "review-1");
    let object = actor(ActorRole::Object, "object-1");
    let before_events = downstream.snapshot().unwrap().events.events.len();

    // Object role cannot attest federated bundles.
    let err = downstream
        .federate_bundle(&object, "N-001", &signed_dir, &pub_key)
        .unwrap_err();
    assert!(err.to_string().contains("cannot federate"));

    // Unsigned bundle fails closed.
    assert!(
        downstream
            .federate_bundle(&review, "N-001", &unsigned_dir, &pub_key)
            .is_err()
    );

    // Wrong public key fails closed.
    assert!(
        downstream
            .federate_bundle(&review, "N-001", &signed_dir, &wrong_pub_key)
            .is_err()
    );

    // Tampered bundle fails closed.
    let tampered_dir = upstream_dir.path().join("dist/tampered");
    upstream.export_bundle(&tampered_dir).unwrap();
    upstream.sign_bundle(&tampered_dir, &priv_key).unwrap();
    fs::write(tampered_dir.join("workspace/GUIDE.md"), "# Tampered\n").unwrap();
    assert!(
        downstream
            .federate_bundle(&review, "N-001", &tampered_dir, &pub_key)
            .is_err()
    );

    // Undelivered upstream bundle (even if externally signed with the right key, delivery_ok == false) fails closed.
    let undelivered_dir = tempfile::tempdir().unwrap();
    let undelivered = setup_downstream_run(undelivered_dir.path());
    let undelivered_bundle = undelivered_dir.path().join("dist/undelivered");
    undelivered.export_bundle(&undelivered_bundle).unwrap();
    let manifest_bytes = fs::read(undelivered_bundle.join("manifest.json")).unwrap();
    let manifest: gts_proof::BundleManifest = serde_json::from_slice(&manifest_bytes).unwrap();
    let signing_pem = fs::read_to_string(&priv_key).unwrap();
    let signing_key =
        <SigningKey as ed25519_dalek::pkcs8::DecodePrivateKey>::from_pkcs8_pem(&signing_pem)
            .unwrap();
    let forged_sig = gts_proof::BundleSignature::sign(&signing_key, &manifest);
    fs::write(
        undelivered_bundle.join(gts_proof::BUNDLE_SIGNATURE_FILE),
        serde_json::to_vec_pretty(&forged_sig).unwrap(),
    )
    .unwrap();
    assert!(
        downstream
            .federate_bundle(&review, "N-001", &undelivered_bundle, &pub_key)
            .is_err()
    );

    // None of the rejected attempts appended an event.
    assert_eq!(
        downstream.snapshot().unwrap().events.events.len(),
        before_events
    );
}
