use super::*;
use crate::bundle::artifact_gc_replay_report;
use gts_model::{ActorRole, Profile};

#[test]
fn bundle_verification_binds_supplied_manifest_snapshot() {
    use ed25519_dalek::SigningKey;
    use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};
    use pkcs8::LineEnding;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("work");
    let keys = temp.path().join("keys");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&keys).unwrap();
    let app = App::open(&root);
    let meta = ActorIdentity {
        role: ActorRole::Meta,
        session: "meta-1".into(),
    };
    let object = ActorIdentity {
        role: ActorRole::Object,
        session: "object-1".into(),
    };
    let review = ActorIdentity {
        role: ActorRole::Review,
        session: "review-1".into(),
    };
    let operator = ActorIdentity {
        role: ActorRole::Operator,
        session: "operator-1".into(),
    };
    app.init("guide", RunKind::Docs, Profile::Standard).unwrap();
    app.add_requirement(&meta, "The guide SHALL explain setup", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Which setup?", "Local")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "new user", "reads guide", "starts locally")
        .unwrap();
    app.add_node(
        &meta,
        "Write guide",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    std::fs::write(root.join("GUIDE.md"), "# Setup\n").unwrap();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    std::fs::create_dir_all(root.join("reviews")).unwrap();
    std::fs::write(root.join("reviews/N-001.md"), "PASS\n").unwrap();
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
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

    let signing = SigningKey::from_bytes(&[42; 32]);
    let private = signing.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public = signing
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let private_path = keys.join("signing.pem");
    let public_path = keys.join("verifying.pem");
    std::fs::write(&private_path, private.as_bytes()).unwrap();
    std::fs::write(&public_path, public.as_bytes()).unwrap();
    let output = root.join("proof");
    app.export_bundle(&output).unwrap();
    app.sign_bundle(&output, &private_path).unwrap();

    let manifest_path = output.join("manifest.json");
    let snapshot = std::fs::read(&manifest_path).unwrap();
    let mut changed: serde_json::Value = serde_json::from_slice(&snapshot).unwrap();
    changed["run_id"] = serde_json::json!("changed-after-snapshot");
    std::fs::write(&manifest_path, serde_json::to_vec_pretty(&changed).unwrap()).unwrap();

    let bound = gts_verify::Verifier::new(&app.root)
        .verify_with_manifest(&output, Some(&public_path), &snapshot)
        .unwrap();
    assert!(bound.ok, "{bound:?}");
    assert_eq!(bound.signature_ok, Some(true));
    let current = app
        .verify_bundle_with_public_key(&output, Some(&public_path))
        .unwrap();
    assert!(!current.ok);
    assert_eq!(current.signature_ok, Some(false));
}

#[test]
fn oversized_workspace_evidence_reads_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let file = std::fs::File::create(dir.path().join("report.json")).unwrap();
    file.set_len(MAX_EVIDENCE_READ_BYTES + 1).unwrap();
    let error = read_inside(dir.path(), "report.json").unwrap_err();
    assert!(error.to_string().contains("exceeds"), "{error}");
}

#[test]
fn unicode_run_names_fall_back_to_an_ascii_slug() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let graph = app.init("中文运行", RunKind::Docs, Profile::Light).unwrap();
    assert_eq!(graph.run.id, "001-run");
}

#[test]
fn artifact_gc_replay_preserves_trash_warning() {
    let dir = tempfile::tempdir().unwrap();
    let trash = dir.path().join("gc-retained");
    std::fs::create_dir(&trash).unwrap();
    let actor = ActorIdentity {
        role: ActorRole::Operator,
        session: "operator-1".into(),
    };
    let mut events = EventLog::empty("001-test");
    let event = events
        .append_with_operation(
            actor.clone(),
            EventBody::ArtifactsPruned {
                hashes: vec!["a".repeat(64)],
                reason: "gc".into(),
                trash_path: Some(trash.display().to_string()),
            },
            Some("gc-1".into()),
        )
        .unwrap();
    let report = artifact_gc_replay_report(&event, &actor, "gc").unwrap();
    assert_eq!(report.trash_path, Some(trash.display().to_string()));
    assert_eq!(
        report.cleanup_warning,
        Some(format!("trash retained: {}", trash.display()))
    );
}

#[test]
fn cycle_close_conflict_does_not_create_a_stale_closed_run() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = ActorIdentity {
        role: ActorRole::Meta,
        session: "meta-1".into(),
    };
    let operator = ActorIdentity {
        role: ActorRole::Operator,
        session: "operator-1".into(),
    };
    app.init("demo", RunKind::Docs, Profile::Standard).unwrap();
    let snapshot = app.snapshot().unwrap();
    let run_text = gts_nexus::serialize(&snapshot.graph).unwrap();
    let events_text = gts_store::serialize_events(&snapshot.events).unwrap();
    let archive = app
        .store
        .archive(&snapshot.graph.run.id, &run_text, &events_text)
        .unwrap();
    app.add_requirement(&meta, "A concurrent requirement", "P1")
        .unwrap();
    let error = app
        .commit_cycle_close(&snapshot, &operator, "complete", &archive)
        .unwrap_err();
    assert!(matches!(error, AppError::Conflict));
    assert!(!archive.exists());
    assert_eq!(app.status().unwrap()["run_status"], "active");
}

#[cfg(unix)]
#[test]
fn trash_cleanup_does_not_follow_symlinked_gc_entries() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    let external = dir.path().join("external");
    std::fs::create_dir_all(root.join(".goodtime/artifacts")).unwrap();
    std::fs::create_dir_all(&external).unwrap();
    std::fs::write(external.join("keep.txt"), "keep").unwrap();
    std::os::unix::fs::symlink(&external, root.join(".goodtime/artifacts/gc-evil")).unwrap();
    let app = App::open(&root);
    app.init("trash", RunKind::Docs, Profile::Light).unwrap();
    let operator = ActorIdentity {
        role: ActorRole::Operator,
        session: "operator-1".into(),
    };
    let report = app.cleanup_artifact_trash(&operator).unwrap();
    assert!(report.removed.is_empty());
    assert!(external.join("keep.txt").is_file());
}

#[test]
fn policy_audit_reinclude_warning_trash_cleanup_and_key_revocation() {
    use ed25519_dalek::SigningKey;
    use ed25519_dalek::pkcs8::spki::der::pem::LineEnding;
    use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    let keys = dir.path().join("keys");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&keys).unwrap();
    let app = App::open(&root);
    let meta = ActorIdentity {
        role: ActorRole::Meta,
        session: "meta-1".into(),
    };
    let operator = ActorIdentity {
        role: ActorRole::Operator,
        session: "operator-1".into(),
    };
    app.init("audit", RunKind::Docs, Profile::Light).unwrap();

    // 1. PolicyChanged event is recorded on change.
    app.set_policy(&meta, PolicyKey::AllowExternalTests, true)
        .unwrap();
    let snap = app.snapshot().unwrap();
    assert!(snap.events.events.iter().any(|e| matches!(
        &e.body,
        EventBody::PolicyChanged {
            key,
            old_value: false,
            new_value: true,
        } if key == "allow_external_tests"
    )));

    // 2. Broad reinclude and crash-left trash surface in doctor, and trash cleans up.
    app.update_scope(&meta, None, None, Some(vec!["**/*".into()]))
        .unwrap();
    let trash_dir = root.join(".goodtime/artifacts/gc-leftover");
    std::fs::create_dir_all(&trash_dir).unwrap();
    let doc = app.doctor().unwrap();
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.contains("broad reinclude pattern `**/*`"))
    );
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.contains("crash-left artifact trash"))
    );
    let cleaned = app.cleanup_artifact_trash(&operator).unwrap();
    assert_eq!(cleaned.removed, vec![".goodtime/artifacts/gc-leftover"]);
    assert!(!trash_dir.exists());

    // 3. Revoked public key is rejected on file signature verification.
    let signing = SigningKey::from_bytes(&[7; 32]);
    let private_path = keys.join("signing.pem");
    let public_path = keys.join("verifying.pem");
    std::fs::write(
        &private_path,
        signing.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes(),
    )
    .unwrap();
    std::fs::write(
        &public_path,
        signing
            .verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap()
            .as_bytes(),
    )
    .unwrap();
    let artifact = root.join("artifact.txt");
    std::fs::write(&artifact, "hello").unwrap();
    app.sign_file(&artifact, &private_path, None).unwrap();
    let ok = app.verify_file(&artifact, &public_path, None).unwrap();
    assert!(ok.ok);

    app.revoke_public_key(&operator, &public_path).unwrap();
    let revoked = app.verify_file(&artifact, &public_path, None).unwrap();
    assert!(!revoked.ok);
    assert!(
        revoked
            .problems
            .iter()
            .any(|p| p.contains("public key is revoked"))
    );
}
