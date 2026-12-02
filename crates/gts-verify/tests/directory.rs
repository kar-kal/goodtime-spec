use gts_kernel::App;
use gts_model::{ActorIdentity, ActorRole, DeliveryDefinition, Profile, RunKind, Verdict};
use std::fs;
use std::process::Command;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn delivered(root: &std::path::Path) -> App {
    delivered_with(root, false, false)
}

fn delivered_with(root: &std::path::Path, signed_review: bool, leased: bool) -> App {
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");
    app.init("guide", RunKind::Docs, Profile::Standard).unwrap();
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
    if leased {
        let worker = gts_identity::generate_keys().unwrap();
        let lease = app
            .issue_work_lease(
                &meta,
                gts_kernel::WorkLeaseRequest {
                    node: "N-001".into(),
                    worker: "worker@example".into(),
                    worker_session: object.session.clone(),
                    worker_public_key: worker.public_pem,
                    actions: vec!["start".into(), "produce".into()],
                    ttl_seconds: 3600,
                },
            )
            .unwrap();
        let signing = gts_identity::signing_key_from_pem(&worker.private_pem).unwrap();
        let proof = gts_identity::sign_work_lease_use(&signing, &lease, &gts_model::now()).unwrap();
        app.start_with_lease(
            &object,
            "N-001",
            gts_kernel::WorkLeaseExecution { lease, proof },
        )
        .unwrap();
    } else {
        app.start(&object, "N-001").unwrap();
    }
    app.produce(&object, "N-001").unwrap();
    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(root.join("reviews/N-001.md"), "PASS\n").unwrap();
    if signed_review {
        let report_bytes = fs::read(root.join("reviews/N-001.md")).unwrap();
        let snapshot = app.snapshot().unwrap();
        let workflow = gts_workflow::project(&snapshot.graph, &snapshot.events).unwrap();
        let keys = gts_identity::generate_keys().unwrap();
        let signing = gts_identity::signing_key_from_pem(&keys.private_pem).unwrap();
        let claim = gts_identity::ReviewClaim {
            principal: "reviewer@example".into(),
            node: "N-001".into(),
            round: workflow.rounds["N-001"],
            verdict: "pass".into(),
            report_sha256: gts_model::sha256_hex(&report_bytes),
            tree_sha256: app.check().unwrap().tree_sha256,
            issued_at: "2026-12-01T00:00:00Z".into(),
        };
        let attestation = gts_identity::sign_review(&signing, claim).unwrap();
        app.review_with_attestation(
            &review,
            None,
            "N-001",
            Verdict::Pass,
            "reviews/N-001.md",
            &attestation,
        )
        .unwrap();
    } else {
        app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
            .unwrap();
    }
    app.semantic_exempt(&review, vec!["FR-001".into()], "docs-only", "docs-owner")
        .unwrap();
    app.set_delivery(
        &meta,
        DeliveryDefinition {
            final_artifacts: vec!["GUIDE.md".into()],
            global_acceptance: vec!["reviewed".into()],
            ..DeliveryDefinition::default()
        },
    )
    .unwrap();
    app.deliver(&operator).unwrap();
    app
}

#[test]
fn directory_bundle_verifies_without_runtime_state() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = delivered(root);
    let output = dir.path().join("proof");
    app.export_bundle(&output).unwrap();

    fs::remove_dir_all(root.join(".goodtime")).unwrap();
    fs::remove_file(root.join("GUIDE.md")).unwrap();
    fs::remove_dir_all(root.join("reviews")).unwrap();

    let report = gts_verify::Verifier::new(root)
        .verify(&output, None)
        .unwrap();
    assert!(report.ok, "{report:?}");
    assert!(report.manifest_ok);
    assert!(report.delivery_ok);
}

#[test]
fn bundle_inside_a_git_repo_verifies_with_the_non_git_walk() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let status = Command::new("git").arg("init").arg(root).status().unwrap();
    assert!(status.success());
    let app = delivered(root);
    let output = root.join("dist/proof");
    app.export_bundle(&output).unwrap();

    let report = gts_verify::Verifier::new(root)
        .verify(&output, None)
        .unwrap();
    assert!(report.ok, "{report:?}");
}

#[test]
fn compressed_bundle_verifies_via_standalone_extraction() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = delivered(root);
    let output = root.join("proof.tar.gz");
    app.export_bundle_compressed(&output).unwrap();
    let report = gts_verify::Verifier::new(root)
        .verify(&output, None)
        .unwrap();
    assert!(report.ok, "{report:?}");
}

#[test]
fn tampered_workspace_fails() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = delivered(root);
    let output = dir.path().join("proof");
    app.export_bundle(&output).unwrap();
    fs::write(output.join("workspace/GUIDE.md"), "tampered").unwrap();

    let report = gts_verify::Verifier::new(root)
        .verify(&output, None)
        .unwrap();
    assert!(!report.ok);
    assert!(!report.manifest_ok);
}

#[test]
fn standalone_binary_verifies_and_reports_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = delivered(root);
    let output = dir.path().join("proof");
    app.export_bundle(&output).unwrap();

    let status = Command::new(env!("CARGO_BIN_EXE_gts-verify"))
        .arg(&output)
        .arg("--root")
        .arg(root)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(report["ok"], true);
}

#[test]
fn signed_review_attestation_survives_standalone_verification() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = delivered_with(root, true, false);
    let output = dir.path().join("proof");
    app.export_bundle(&output).unwrap();

    let report = gts_verify::Verifier::new(root)
        .verify(&output, None)
        .unwrap();
    assert!(report.ok, "{report:?}");
    assert!(report.delivery_ok);
}

#[test]
fn leased_start_survives_standalone_verification_with_a_pinned_authority() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = delivered_with(root, false, true);
    let output = dir.path().join("proof");
    app.export_bundle(&output).unwrap();
    let authority = root.join(".goodtime/authority.spki.pem");

    let report = gts_verify::Verifier::new(root)
        .verify_trusted(&output, None, &authority)
        .unwrap();
    assert!(report.ok, "{report:?}");
    assert!(report.delivery_ok);
    assert_eq!(report.authority_ok, Some(true));

    let other = gts_identity::generate_keys().unwrap();
    let wrong = dir.path().join("wrong-authority.pem");
    fs::write(&wrong, other.public_pem).unwrap();
    let rejected = gts_verify::Verifier::new(root)
        .verify_trusted(&output, None, &wrong)
        .unwrap();
    assert!(!rejected.ok);
    assert_eq!(rejected.authority_ok, Some(false));
    assert!(
        rejected
            .problems
            .iter()
            .any(|problem| problem.contains("issuer is not trusted"))
    );
}

#[test]
fn revocation_after_production_does_not_invalidate_the_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = delivered_with(root, false, true);
    let snapshot = app.snapshot().unwrap();
    let lease = snapshot
        .events
        .events
        .iter()
        .find_map(|event| match &event.body {
            gts_model::EventBody::Started {
                lease: Some(execution),
                ..
            } => Some(execution.lease.clone()),
            _ => None,
        })
        .expect("leased start");
    let meta = actor(ActorRole::Meta, "meta-1");
    let operator = actor(ActorRole::Operator, "operator-1");
    app.reopen(&operator, "post-production revocation").unwrap();
    app.revoke_work_lease(&meta, &lease, "lease no longer needed")
        .unwrap();
    app.deliver(&operator).unwrap();
    let output = dir.path().join("proof");
    app.export_bundle(&output).unwrap();
    let authority = root.join(".goodtime/authority.spki.pem");
    let report = gts_verify::Verifier::new(root)
        .verify_trusted(&output, None, &authority)
        .unwrap();
    assert!(report.ok, "{report:?}");
}

#[test]
fn authority_rotation_verifies_from_the_initial_trusted_key() {
    let dir = tempfile::tempdir().unwrap();
    let trust = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = delivered_with(root, false, true);
    let initial = root.join(".goodtime/authority.spki.pem");
    let initial_copy = trust.path().join("initial-authority.spki.pem");
    fs::copy(&initial, &initial_copy).unwrap();
    let meta = actor(ActorRole::Meta, "meta-1");
    let operator = actor(ActorRole::Operator, "operator-1");
    app.reopen(&operator, "rotate authority").unwrap();
    app.rotate_authority_key(&meta).unwrap();
    let report = app.check().unwrap();
    assert!(report.ok, "{:?}", report.failures);
    app.deliver(&operator).unwrap();
    let output = dir.path().join("proof");
    app.export_bundle(&output).unwrap();

    let report = gts_verify::Verifier::new(root)
        .verify_trusted(&output, None, &initial_copy)
        .unwrap();
    assert!(report.ok, "{report:?}");
    assert_eq!(report.authority_ok, Some(true));

    let rejected = gts_verify::Verifier::new(root)
        .verify_trusted(&output, None, &initial)
        .unwrap();
    assert!(!rejected.ok);
    assert_eq!(rejected.authority_ok, Some(false));
}
