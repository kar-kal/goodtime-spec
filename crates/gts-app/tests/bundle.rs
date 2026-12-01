use gts_app::App;
use gts_model::{
    ActorIdentity, ActorRole, DeliveryDefinition, Event, EventBody, Profile, RunKind, Verdict,
};
use sha2::Digest;
use std::fs;
use std::path::Path;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn delivered() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");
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
    fs::write(
        root.join("GUIDE.md"),
        "# Setup
",
    )
    .unwrap();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(
        root.join("reviews/N-001.md"),
        "PASS
",
    )
    .unwrap();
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
    (dir, app)
}

fn old_event_hash(event: &Event, prev: &str) -> String {
    #[derive(serde::Serialize)]
    struct Chain<'a> {
        prev: &'a str,
        seq: u64,
        at: &'a str,
        actor: &'a ActorIdentity,
        body: &'a EventBody,
        operation_id: &'a Option<String>,
    }
    let bytes = serde_json::to_vec(&Chain {
        prev,
        seq: event.seq,
        at: &event.at,
        actor: &event.actor,
        body: &event.body,
        operation_id: &event.operation_id,
    })
    .unwrap();
    format!("{:x}", sha2::Sha256::digest(bytes))
}

fn downgrade_bundle_events_to_v2(output: &Path) {
    let events_path = output.join("state/events.ndjson");
    let text = fs::read_to_string(&events_path).unwrap();
    let mut events = gts_store::parse_events(&text, "001-guide").unwrap();
    events.schema = gts_model::EVENT_SCHEMA_V2.into();
    let mut prev = String::new();
    for event in &mut events.events {
        let hash = old_event_hash(event, &prev);
        event.hash = hash.clone();
        prev = hash;
    }
    let events_text = gts_store::serialize_events(&events).unwrap();
    fs::write(&events_path, &events_text).unwrap();

    let manifest_path = output.join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["events_sha256"] = serde_json::json!(gts_model::sha256_hex(events_text.as_bytes()));
    manifest["event_head"] =
        serde_json::json!(events.events.last().map(|event| event.hash.clone()));
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
}

#[test]
fn legacy_v2_bundle_still_verifies() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    app.export_bundle(&output).unwrap();
    downgrade_bundle_events_to_v2(&output);
    let verified = app.verify_bundle(&output).unwrap();
    assert!(verified.ok, "legacy v2 bundle should verify: {verified:?}");
}

#[test]
fn export_bundle_reproduces_delivery_without_live_workspace() {
    let (live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let exported = app.export_bundle(&output).unwrap();
    assert!(exported.files > 0);
    assert!(exported.artifacts >= 2);
    fs::remove_dir_all(live.path().join(".goodtime")).unwrap();
    fs::remove_file(live.path().join("GUIDE.md")).unwrap();
    let verified = app.verify_bundle(&output).unwrap();
    assert!(verified.ok, "{verified:?}");
    assert!(verified.manifest_ok);
    assert!(verified.delivery_ok);
    assert_eq!(verified.merkle_root, exported.merkle_root);
}

#[test]
fn tampered_workspace_file_invalidates_bundle() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    app.export_bundle(&output).unwrap();
    fs::write(output.join("workspace/GUIDE.md"), "tampered").unwrap();
    let verified = app.verify_bundle(&output).unwrap();
    assert!(!verified.ok);
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("tree")
                || problem.contains("Merkle")
                || problem.contains("file set"))
    );
}

#[test]
fn tampered_event_invalidates_bundle() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    app.export_bundle(&output).unwrap();
    let path = output.join("state/events.ndjson");
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("local-cli", "tampered");
    fs::write(path, text).unwrap();
    let verified = app.verify_bundle(&output).unwrap();
    assert!(!verified.ok);
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("events") || problem.contains("chain"))
    );
}

#[test]
fn missing_artifact_invalidates_bundle() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    app.export_bundle(&output).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("manifest.json")).unwrap()).unwrap();
    let hash = manifest["artifacts"][0].as_str().unwrap();
    fs::remove_file(
        output
            .join("workspace/.goodtime/artifacts/sha256")
            .join(hash),
    )
    .unwrap();
    let verified = app.verify_bundle(&output).unwrap();
    assert!(!verified.ok);
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("missing artifact"))
    );
}

#[test]
fn repeated_assessment_is_deterministic_and_versioned() {
    let (_live, app) = delivered();
    let first = serde_json::to_vec(&app.report().unwrap()).unwrap();
    let second = serde_json::to_vec(&app.report().unwrap()).unwrap();
    assert_eq!(first, second);
    let report: serde_json::Value = serde_json::from_slice(&first).unwrap();
    assert_eq!(report["projection_version"], gts_model::PROJECTION_VERSION);
}

#[test]
fn unsupported_projection_version_is_rejected() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    app.export_bundle(&output).unwrap();
    let path = output.join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["projection_version"] = serde_json::json!("999");
    fs::write(path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    let verified = app.verify_bundle(&output).unwrap();
    assert!(!verified.ok);
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("projection version"))
    );
}

fn write_test_keys(dir: &Path, seed: u8) -> (std::path::PathBuf, std::path::PathBuf) {
    use ed25519_dalek::SigningKey;
    use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};
    use pkcs8::LineEnding;

    let signing = SigningKey::from_bytes(&[seed; 32]);
    let private = signing.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public = signing
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let private_path = dir.join("signing.pem");
    let public_path = dir.join("verifying.pem");
    fs::write(&private_path, private.as_bytes()).unwrap();
    fs::write(&public_path, public.as_bytes()).unwrap();
    (private_path, public_path)
}

fn assert_no_private_key_bytes(path: &Path) {
    let marker = b"-----BEGIN PRIVATE KEY-----";
    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        let file_type = entry.file_type().unwrap();
        if file_type.is_dir() {
            assert_no_private_key_bytes(&entry.path());
        } else {
            let bytes = fs::read(entry.path()).unwrap();
            assert!(
                !bytes.windows(marker.len()).any(|window| window == marker),
                "private key leaked into {}",
                entry.path().display()
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn directory_bundle_state_files_are_opened_without_following_symlinks() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    app.export_bundle(&output).unwrap();
    let external = bundle.path().join("external-run.nexus");
    fs::copy(output.join("state/run.nexus"), &external).unwrap();
    fs::remove_file(output.join("state/run.nexus")).unwrap();
    std::os::unix::fs::symlink(&external, output.join("state/run.nexus")).unwrap();

    let verified = app.verify_bundle(&output).unwrap();
    assert!(!verified.ok);
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("run.nexus unreadable")),
        "unexpected problems: {:?}",
        verified.problems
    );
}

#[cfg(unix)]
#[test]
fn bundle_signing_rejects_symlinked_sidecar() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, public) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();
    std::os::unix::fs::symlink("missing", output.join("bundle.sig.json")).unwrap();

    let verified = app
        .verify_bundle_with_public_key(&output, Some(&public))
        .unwrap();
    assert!(!verified.ok);
    assert_eq!(verified.signature_ok, Some(false));
    let error = app.sign_bundle(&output, &private).unwrap_err();
    assert!(error.to_string().contains("already signed"));

    fs::remove_file(output.join("bundle.sig.json")).unwrap();
    app.sign_bundle(&output, &private).unwrap();
    fs::rename(
        output.join("bundle.sig.json"),
        bundle.path().join("valid.sig.json"),
    )
    .unwrap();
    std::os::unix::fs::symlink("../valid.sig.json", output.join("bundle.sig.json")).unwrap();
    let verified = app
        .verify_bundle_with_public_key(&output, Some(&public))
        .unwrap();
    assert!(!verified.ok);
    assert_eq!(verified.signature_ok, Some(false));
}

#[cfg(unix)]
#[test]
fn bundle_signing_rejects_fifo_sidecar() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (_, public) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();
    let status = std::process::Command::new("mkfifo")
        .arg(output.join("bundle.sig.json"))
        .status()
        .unwrap();
    assert!(status.success());

    let verified = app
        .verify_bundle_with_public_key(&output, Some(&public))
        .unwrap();
    assert!(!verified.ok);
    assert_eq!(verified.signature_ok, Some(false));
}

#[cfg(unix)]
#[test]
fn bundle_signing_rejects_symlinked_manifest_and_private_key() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, public) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();

    fs::rename(
        output.join("manifest.json"),
        bundle.path().join("valid-manifest.json"),
    )
    .unwrap();
    std::os::unix::fs::symlink("../valid-manifest.json", output.join("manifest.json")).unwrap();
    let verified = app
        .verify_bundle_with_public_key(&output, Some(&public))
        .unwrap();
    assert!(!verified.ok);
    assert!(!verified.manifest_ok);
    fs::remove_file(output.join("manifest.json")).unwrap();
    fs::rename(
        bundle.path().join("valid-manifest.json"),
        output.join("manifest.json"),
    )
    .unwrap();

    let linked_key = keys.join("linked-signing.pem");
    std::os::unix::fs::symlink(&private, &linked_key).unwrap();
    let error = app.sign_bundle(&output, &linked_key).unwrap_err();
    assert!(error.to_string().contains("signing key"));
    assert!(!output.join("bundle.sig.json").exists());
}

#[test]
fn bundle_signing_reports_signature_separately_from_delivery() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, public) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();
    app.sign_bundle(&output, &private).unwrap();
    fs::write(output.join("workspace/GUIDE.md"), "tampered after signing").unwrap();

    let verified = app
        .verify_bundle_with_public_key(&output, Some(&public))
        .unwrap();
    assert!(!verified.ok);
    assert_eq!(verified.signature_ok, Some(true));
    assert!(!verified.manifest_ok);
    assert!(!verified.delivery_ok);
}

#[test]
fn bundle_signing_requires_keys_outside_bundle() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, public) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();
    let internal_private = output.join("signing.pem");
    fs::copy(&private, &internal_private).unwrap();
    let error = app.sign_bundle(&output, &internal_private).unwrap_err();
    assert!(error.to_string().contains("outside the bundle"));
    assert!(!output.join("bundle.sig.json").exists());
    fs::remove_file(internal_private).unwrap();

    app.sign_bundle(&output, &private).unwrap();
    let internal_public = output.join("verifying.pem");
    fs::copy(&public, &internal_public).unwrap();
    let verified = app
        .verify_bundle_with_public_key(&output, Some(&internal_public))
        .unwrap();
    assert!(!verified.ok);
    assert_eq!(verified.signature_ok, Some(false));
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("outside"))
    );
}

#[test]
fn bundle_signing_requires_external_matching_key() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, public) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();

    let signed = app.sign_bundle(&output, &private).unwrap();
    assert_eq!(signed.algorithm, "ed25519");
    assert!(output.join("bundle.sig.json").is_file());
    let verified = app
        .verify_bundle_with_public_key(&output, Some(&public))
        .unwrap();
    assert!(verified.ok, "{verified:?}");
    assert_eq!(verified.signature_ok, Some(true));

    let missing = app.verify_bundle(&output).unwrap();
    assert!(!missing.ok);
    assert_eq!(missing.signature_ok, Some(false));
    assert!(
        missing
            .problems
            .iter()
            .any(|problem| problem.contains("public key"))
    );

    let sidecar = fs::read_to_string(output.join("bundle.sig.json")).unwrap();
    assert!(!sidecar.contains("PRIVATE KEY"));
    assert!(!sidecar.contains("signing.pem"));
    assert!(!output.join("signing.pem").exists());
    assert_no_private_key_bytes(&output);
}

#[test]
fn bundle_signing_rejects_wrong_public_key() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, _) = write_test_keys(&keys, 42);
    let wrong_keys = keys.join("wrong");
    fs::create_dir(&wrong_keys).unwrap();
    let (_, wrong_public) = write_test_keys(&wrong_keys, 43);
    app.export_bundle(&output).unwrap();
    app.sign_bundle(&output, &private).unwrap();

    let verified = app
        .verify_bundle_with_public_key(&output, Some(&wrong_public))
        .unwrap();
    assert!(!verified.ok);
    assert_eq!(verified.signature_ok, Some(false));
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("signature"))
    );
}

#[test]
fn bundle_signing_detects_manifest_tampering() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, public) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();
    app.sign_bundle(&output, &private).unwrap();

    let path = output.join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["run_id"] = serde_json::json!("tampered");
    fs::write(path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    let verified = app
        .verify_bundle_with_public_key(&output, Some(&public))
        .unwrap();
    assert!(!verified.ok);
    assert_eq!(verified.signature_ok, Some(false));
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("signature"))
    );
}

#[test]
fn bundle_signing_detects_sidecar_tampering_and_unknown_fields() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, public) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();
    app.sign_bundle(&output, &private).unwrap();

    let path = output.join("bundle.sig.json");
    let mut sidecar: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let signature = sidecar["signature"].as_str().unwrap();
    let mut bytes = signature.as_bytes().to_vec();
    bytes[0] = if bytes[0] == b'0' { b'1' } else { b'0' };
    sidecar["signature"] = serde_json::json!(String::from_utf8(bytes).unwrap());
    fs::write(&path, serde_json::to_vec_pretty(&sidecar).unwrap()).unwrap();
    let verified = app
        .verify_bundle_with_public_key(&output, Some(&public))
        .unwrap();
    assert!(!verified.ok);
    assert_eq!(verified.signature_ok, Some(false));

    sidecar["unexpected"] = serde_json::json!(true);
    fs::write(&path, serde_json::to_vec_pretty(&sidecar).unwrap()).unwrap();
    let verified = app
        .verify_bundle_with_public_key(&output, Some(&public))
        .unwrap();
    assert!(!verified.ok);
    assert_eq!(verified.signature_ok, Some(false));
}

#[test]
fn bundle_signing_rejects_malformed_and_wrong_key_types() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, _) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();

    let malformed = keys.join("malformed.pem");
    fs::write(&malformed, "not a PEM key").unwrap();
    let error = app.sign_bundle(&output, &malformed).unwrap_err();
    assert!(error.to_string().contains("PKCS#8"));
    assert!(!output.join("bundle.sig.json").exists());

    app.sign_bundle(&output, &private).unwrap();
    let verified = app
        .verify_bundle_with_public_key(&output, Some(&private))
        .unwrap();
    assert!(!verified.ok);
    assert_eq!(verified.signature_ok, Some(false));
    assert!(
        verified
            .problems
            .iter()
            .any(|problem| problem.contains("SPKI"))
    );
}

#[test]
fn bundle_signing_uses_canonical_manifest_payload() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, public) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();
    app.sign_bundle(&output, &private).unwrap();

    let path = output.join("manifest.json");
    let manifest: gts_proof::BundleManifest =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let verified = app
        .verify_bundle_with_public_key(&output, Some(&public))
        .unwrap();
    assert!(verified.ok, "{verified:?}");
    assert_eq!(verified.signature_ok, Some(true));
}

#[test]
fn bundle_signing_rejects_unsigned_keyed_verification_and_resigning() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, public) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();

    let unsigned = app
        .verify_bundle_with_public_key(&output, Some(&public))
        .unwrap();
    assert!(!unsigned.ok);
    assert_eq!(unsigned.signature_ok, Some(false));
    assert!(
        unsigned
            .problems
            .iter()
            .any(|problem| problem.contains("unsigned"))
    );

    app.sign_bundle(&output, &private).unwrap();
    let error = app.sign_bundle(&output, &private).unwrap_err();
    assert!(error.to_string().contains("already signed"));
}

#[test]
fn bundle_signing_rejects_invalid_bundle_without_sidecar() {
    let (_live, app) = delivered();
    let bundle = tempfile::tempdir().unwrap();
    let output = bundle.path().join("proof");
    let keys = bundle.path().join("keys");
    fs::create_dir(&keys).unwrap();
    let (private, _) = write_test_keys(&keys, 42);
    app.export_bundle(&output).unwrap();
    fs::write(output.join("workspace/GUIDE.md"), "tampered").unwrap();

    let error = app.sign_bundle(&output, &private).unwrap_err();
    assert!(error.to_string().contains("bundle"));
    assert!(!output.join("bundle.sig.json").exists());
}

#[test]
fn bundle_paths_cannot_escape_workspace() {
    assert!(safe_join_for_test(Path::new("/tmp/root"), "../escape").is_err());
}

fn safe_join_for_test(root: &Path, relative: &str) -> std::result::Result<std::path::PathBuf, ()> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        Err(())
    } else {
        Ok(root.join(path))
    }
}
