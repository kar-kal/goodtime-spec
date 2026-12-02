use gts_artifact::{ArtifactError, ArtifactInventory, ArtifactStore};
use gts_kernel::{App, ArtifactPort, BundleTrust, LocalArtifacts};
use gts_model::{
    ActorIdentity, ActorRole, DeliveryDefinition, EventBody, Profile, RunGraph, RunKind, Verdict,
};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

trait RenewExt {
    fn cycle_renew(
        &self,
        actor: &ActorIdentity,
        name: &str,
        kind: RunKind,
        profile: Profile,
    ) -> Result<RunGraph, gts_kernel::AppError>;
}

impl RenewExt for App {
    fn cycle_renew(
        &self,
        actor: &ActorIdentity,
        name: &str,
        kind: RunKind,
        profile: Profile,
    ) -> Result<RunGraph, gts_kernel::AppError> {
        let challenge = self.cycle_renewal_challenge(actor, name, kind, profile)?;
        self.cycle_renew_with_capability(
            actor,
            &challenge.token,
            &challenge.details,
            name,
            kind,
            profile,
        )
    }
}

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn layout() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let external = dir.path().join("external");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&external).unwrap();
    (dir, root, external)
}

fn delivered(root: &Path, name: &str) -> App {
    delivered_with_content(root, name, "# Setup\n")
}

fn delivered_with_content(root: &Path, name: &str, content: &str) -> App {
    delivered_with_app(App::open(root), root, name, content)
}

fn delivered_with_app(app: App, root: &Path, name: &str, content: &str) -> App {
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");
    if !root.join(".goodtime/run.nexus").exists() {
        app.init(name, RunKind::Docs, Profile::Standard).unwrap();
    }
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
    fs::write(root.join("GUIDE.md"), content).unwrap();
    app.start(&object, "N-001").unwrap();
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
            global_acceptance: vec!["reviewed".into()],
            ..DeliveryDefinition::default()
        },
    )
    .unwrap();
    app.deliver(&operator).unwrap();
    app
}

fn write_keys(root: &Path) -> (PathBuf, PathBuf) {
    use ed25519_dalek::SigningKey;
    use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};
    use pkcs8::LineEnding;

    let signing = SigningKey::from_bytes(&[42; 32]);
    let private = signing.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public = signing
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let private_path = root.join("signing.pem");
    let public_path = root.join("verifying.pem");
    fs::write(&private_path, private.as_bytes()).unwrap();
    fs::write(&public_path, public.as_bytes()).unwrap();
    (private_path, public_path)
}

fn signed_bundle(app: &App, root: &Path, name: &str) -> BundleTrust {
    let keys = root.join(format!("{name}-keys"));
    fs::create_dir_all(&keys).unwrap();
    let (private, public) = write_keys(&keys);
    let bundle = root.join(format!("{name}-bundle"));
    app.export_bundle(&bundle).unwrap();
    app.sign_bundle(&bundle, &private).unwrap();
    BundleTrust {
        bundle,
        public_key: public,
    }
}

fn review_hash(app: &App) -> String {
    app.snapshot()
        .unwrap()
        .events
        .events
        .iter()
        .find_map(|event| match &event.body {
            EventBody::Review { report_sha256, .. } => Some(report_sha256.clone()),
            _ => None,
        })
        .unwrap()
}

struct RecordingArtifacts {
    inner: LocalArtifacts,
    deleted: Mutex<Vec<String>>,
}

impl RecordingArtifacts {
    fn new(root: &Path) -> Self {
        Self {
            inner: LocalArtifacts::new(root),
            deleted: Mutex::new(Vec::new()),
        }
    }
}

impl ArtifactPort for RecordingArtifacts {
    fn put_bytes(&self, bytes: &[u8]) -> Result<String, ArtifactError> {
        self.inner.put_bytes(bytes)
    }

    fn read(&self, hash: &str) -> Result<Vec<u8>, ArtifactError> {
        self.inner.read(hash)
    }

    fn inventory(&self) -> Result<ArtifactInventory, ArtifactError> {
        self.inner.inventory()
    }

    fn path(&self, hash: &str) -> PathBuf {
        self.inner.path(hash)
    }

    fn size(&self, hash: &str) -> Result<u64, ArtifactError> {
        self.inner.size(hash)
    }

    fn open(&self, hash: &str) -> Result<(Box<dyn Read + Send>, u64), ArtifactError> {
        self.inner.open(hash)
    }

    fn delete(&self, hash: &str) -> Result<(), ArtifactError> {
        self.deleted.lock().unwrap().push(hash.into());
        self.inner.delete(hash)
    }
}

#[test]
fn retention_gc_physically_deletes_through_the_artifact_port() {
    let (_dir, root, external) = layout();
    let artifacts = Arc::new(RecordingArtifacts::new(&root));
    let app = delivered_with_app(
        App::open(&root).with_artifacts(artifacts.clone()),
        &root,
        "first",
        "# Setup\n",
    );
    let trust = signed_bundle(&app, &external, "first");
    app.cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    app.cycle_renew(
        &actor(ActorRole::Operator, "operator-1"),
        "second",
        RunKind::Docs,
        Profile::Standard,
    )
    .unwrap();
    let report = app
        .artifact_gc_apply(&actor(ActorRole::Operator, "operator-1"), &[trust], "gc")
        .unwrap();
    let deleted = artifacts.deleted.lock().unwrap();
    for hash in &report.pruned {
        assert!(deleted.contains(hash), "missing delete for {hash}");
    }
}

#[test]
fn retention_dry_run_and_apply_are_exact_and_idempotent() {
    let (_dir, root, external) = layout();
    let app = delivered(&root, "first");
    let store = ArtifactStore::new(&root);
    let archived_hash = review_hash(&app);
    let trust = signed_bundle(&app, &external, "first");
    app.cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    app.cycle_renew(
        &actor(ActorRole::Operator, "operator-1"),
        "second",
        RunKind::Docs,
        Profile::Standard,
    )
    .unwrap();
    let orphan = store.put_bytes(b"unreferenced orphan").unwrap();

    let plan = app
        .artifact_retention_plan(std::slice::from_ref(&trust))
        .unwrap();
    assert!(plan.candidates.contains(&archived_hash));
    assert!(plan.candidates.contains(&orphan));
    assert!(store.path(&archived_hash).exists());
    assert!(store.path(&orphan).exists());

    let error = app
        .artifact_gc_apply(
            &actor(ActorRole::Object, "object-1"),
            std::slice::from_ref(&trust),
            "gc",
        )
        .unwrap_err();
    assert!(error.to_string().contains("denied") || error.to_string().contains("cannot"));
    assert!(store.path(&orphan).exists());

    app.set_operation_id(Some("retention-apply-1".into()));
    let operator = actor(ActorRole::Operator, "operator-1");
    let report = app
        .artifact_gc_apply(&operator, std::slice::from_ref(&trust), "gc")
        .unwrap();
    assert!(report.pruned.contains(&archived_hash));
    assert!(report.pruned.contains(&orphan));
    assert!(!store.path(&archived_hash).exists());
    assert!(!store.path(&orphan).exists());
    assert!(report.trash_path.is_some());
    let replay = app.artifact_gc_apply(&operator, &[trust], "gc").unwrap();
    assert_eq!(replay, report);
    let pruned = app
        .snapshot()
        .unwrap()
        .events
        .events
        .iter()
        .filter(|event| matches!(event.body, EventBody::ArtifactsPruned { .. }))
        .count();
    assert_eq!(pruned, 1);
}

#[test]
fn retention_requires_a_verified_signed_bundle_for_archived_evidence() {
    let (_dir, root, external) = layout();
    let app = delivered(&root, "first");
    let archived_hash = review_hash(&app);
    let bundle = external.join("unsigned-bundle");
    app.export_bundle(&bundle).unwrap();
    let keys = external.join("keys");
    fs::create_dir_all(&keys).unwrap();
    let (_, public) = write_keys(&keys);
    app.cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    app.cycle_renew(
        &actor(ActorRole::Operator, "operator-1"),
        "second",
        RunKind::Docs,
        Profile::Standard,
    )
    .unwrap();

    let error = app
        .artifact_retention_plan(&[BundleTrust {
            bundle,
            public_key: public,
        }])
        .unwrap_err();
    assert!(error.to_string().contains("bundle") || error.to_string().contains("signature"));
    assert!(ArtifactStore::new(&root).path(&archived_hash).exists());
}

#[test]
fn retention_preserves_current_and_shared_archive_references() {
    let (_dir, root, external) = layout();
    let first = delivered(&root, "first");
    let shared = review_hash(&first);
    let trust = signed_bundle(&first, &external, "first");
    first
        .cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    first
        .cycle_renew(
            &actor(ActorRole::Operator, "operator-1"),
            "second",
            RunKind::Docs,
            Profile::Standard,
        )
        .unwrap();
    let second = delivered(&root, "second");
    assert_eq!(review_hash(&second), shared);
    second
        .cycle_close(
            &actor(ActorRole::Operator, "operator-1"),
            "second delivered",
        )
        .unwrap();
    second
        .cycle_renew(
            &actor(ActorRole::Operator, "operator-1"),
            "third",
            RunKind::Docs,
            Profile::Standard,
        )
        .unwrap();

    let plan = second.artifact_retention_plan(&[trust]).unwrap();
    assert!(!plan.candidates.contains(&shared));
    assert!(plan.retained_archived.contains(&shared));
}

#[test]
fn retention_accepts_signed_compressed_bundle() {
    let (_dir, root, external) = layout();
    let app = delivered(&root, "first");
    let hash = review_hash(&app);
    let keys = external.join("keys");
    fs::create_dir_all(&keys).unwrap();
    let (private, public) = write_keys(&keys);
    let bundle = external.join("proof.tar.gz");
    app.export_bundle_compressed(&bundle).unwrap();
    app.sign_bundle(&bundle, &private).unwrap();
    app.cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    app.cycle_renew(
        &actor(ActorRole::Operator, "operator-1"),
        "second",
        RunKind::Docs,
        Profile::Standard,
    )
    .unwrap();
    let plan = app
        .artifact_retention_plan(&[BundleTrust {
            bundle,
            public_key: public,
        }])
        .unwrap();
    assert!(plan.candidates.contains(&hash));
}

#[test]
fn retention_rejects_signed_bundle_for_same_run_with_different_archive_bytes() {
    let (_dir_a, root_a, external_a) = layout();
    let (_dir_b, root_b, external_b) = layout();
    let first = delivered_with_content(&root_a, "first", "# Workspace A\n");
    let other = delivered_with_content(&root_b, "first", "# Workspace B\n");
    let wrong_trust = signed_bundle(&other, &external_b, "other");
    first
        .cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    first
        .cycle_renew(
            &actor(ActorRole::Operator, "operator-1"),
            "second",
            RunKind::Docs,
            Profile::Standard,
        )
        .unwrap();

    let error = first
        .artifact_retention_plan(std::slice::from_ref(&wrong_trust))
        .unwrap_err();
    assert!(error.to_string().contains("does not match"));
    assert!(
        ArtifactStore::new(&root_a)
            .path(&review_hash(&other))
            .exists()
    );
    assert!(external_a.exists());
}

#[test]
fn retention_rejects_signed_bundle_missing_an_archived_artifact() {
    let (_dir, root, external) = layout();
    let app = delivered(&root, "first");
    let archived_hash = review_hash(&app);
    let keys = external.join("keys");
    fs::create_dir_all(&keys).unwrap();
    let (private, public) = write_keys(&keys);
    let bundle = external.join("bundle");
    app.export_bundle(&bundle).unwrap();
    app.sign_bundle(&bundle, &private).unwrap();
    fs::remove_file(bundle.join("bundle.sig.json")).unwrap();
    let manifest_path = bundle.join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["artifacts"] = serde_json::json!(
        manifest["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|hash| hash.as_str() != Some(&archived_hash))
            .cloned()
            .collect::<Vec<_>>()
    );
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    app.sign_bundle(&bundle, &private).unwrap();
    app.cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    app.cycle_renew(
        &actor(ActorRole::Operator, "operator-1"),
        "second",
        RunKind::Docs,
        Profile::Standard,
    )
    .unwrap();

    let error = app
        .artifact_retention_plan(&[BundleTrust {
            bundle,
            public_key: public,
        }])
        .unwrap_err();
    assert!(error.to_string().contains("does not cover"));
    assert!(ArtifactStore::new(&root).path(&archived_hash).exists());
}

#[test]
fn retention_accepts_valid_post_delivery_evidence_refresh() {
    let (_dir, root, external) = layout();
    let app = delivered(&root, "first");
    app.review(
        &actor(ActorRole::Review, "review-1"),
        "N-001",
        Verdict::Pass,
        "reviews/N-001.md",
    )
    .unwrap();
    let trust = signed_bundle(&app, &external, "first");
    app.cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    app.cycle_renew(
        &actor(ActorRole::Operator, "operator-1"),
        "second",
        RunKind::Docs,
        Profile::Standard,
    )
    .unwrap();

    let plan = app
        .artifact_retention_plan(std::slice::from_ref(&trust))
        .unwrap();
    assert!(plan.eligible_runs.contains(&"001-first".to_string()));
}

#[test]
fn retention_fails_closed_on_truncated_archive_events() {
    let (_dir, root, external) = layout();
    let app = delivered(&root, "first");
    let hash = review_hash(&app);
    let _trust = signed_bundle(&app, &external, "first");
    app.cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    app.cycle_renew(
        &actor(ActorRole::Operator, "operator-1"),
        "second",
        RunKind::Docs,
        Profile::Standard,
    )
    .unwrap();
    let archive = std::fs::read_dir(root.join(".goodtime/archive"))
        .unwrap()
        .filter_map(|entry| entry.ok())
        .find(|entry| entry.path().join("run.nexus").exists())
        .unwrap();
    let events_path = archive.path().join("events.ndjson");
    let text = fs::read_to_string(&events_path).unwrap();
    let header = text.lines().next().unwrap();
    fs::write(events_path, format!("{header}\n")).unwrap();

    let error = app.artifact_retention_plan(&[]).unwrap_err();
    assert!(error.to_string().contains("complete delivered"));
    assert!(ArtifactStore::new(&root).path(&hash).exists());
}

#[cfg(unix)]
#[test]
fn retention_rejects_symlinked_artifact_and_archive_parents() {
    let (_dir, root, external) = layout();
    let app = delivered(&root, "first");
    app.cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    app.cycle_renew(
        &actor(ActorRole::Operator, "operator-1"),
        "second",
        RunKind::Docs,
        Profile::Standard,
    )
    .unwrap();

    let artifacts = root.join(".goodtime/artifacts");
    let external_artifacts = external.join("artifacts");
    fs::rename(&artifacts, &external_artifacts).unwrap();
    std::os::unix::fs::symlink(&external_artifacts, &artifacts).unwrap();
    let error = app.artifact_retention_plan(&[]).unwrap_err();
    assert!(error.to_string().contains("plain directory"));
    assert!(external_artifacts.join("sha256").is_dir());
    fs::remove_file(&artifacts).unwrap();
    fs::rename(&external_artifacts, &artifacts).unwrap();

    let archive = root.join(".goodtime/archive");
    let external_archive = external.join("archive");
    fs::rename(&archive, &external_archive).unwrap();
    std::os::unix::fs::symlink(&external_archive, &archive).unwrap();
    let error = app.artifact_retention_plan(&[]).unwrap_err();
    assert!(error.to_string().contains("plain directory"));
    assert!(external_archive.is_dir());
}

#[test]
fn retention_rejects_operation_id_used_by_another_mutation() {
    let (_dir, root, external) = layout();
    let app = delivered(&root, "first");
    let trust = signed_bundle(&app, &external, "first");
    app.cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    app.cycle_renew(
        &actor(ActorRole::Operator, "operator-1"),
        "second",
        RunKind::Docs,
        Profile::Standard,
    )
    .unwrap();
    let orphan = ArtifactStore::new(&root)
        .put_bytes(b"operation id orphan")
        .unwrap();
    app.set_operation_id(Some("shared-operation".into()));
    app.add_requirement(
        &actor(ActorRole::Meta, "meta-1"),
        "A declaration that consumes the operation id",
        "P1",
    )
    .unwrap();
    let error = app
        .artifact_gc_apply(
            &actor(ActorRole::Operator, "operator-1"),
            std::slice::from_ref(&trust),
            "gc",
        )
        .unwrap_err();
    assert!(error.to_string().contains("payload mismatch"));
    assert!(ArtifactStore::new(&root).path(&orphan).exists());
}

#[cfg(unix)]
#[test]
fn retention_never_follows_or_deletes_symlinked_artifacts() {
    let (_dir, root, external) = layout();
    let app = delivered(&root, "first");
    let trust = signed_bundle(&app, &external, "first");
    app.cycle_close(&actor(ActorRole::Operator, "operator-1"), "first delivered")
        .unwrap();
    app.cycle_renew(
        &actor(ActorRole::Operator, "operator-1"),
        "second",
        RunKind::Docs,
        Profile::Standard,
    )
    .unwrap();
    let store = ArtifactStore::new(&root);
    let orphan = store.put_bytes(b"orphan").unwrap();
    let external_file = external.join("external-evidence");
    fs::write(&external_file, b"do not delete").unwrap();
    let linked = store.path("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    std::os::unix::fs::symlink(&external_file, &linked).unwrap();

    let plan = app
        .artifact_retention_plan(std::slice::from_ref(&trust))
        .unwrap();
    assert!(plan.candidates.contains(&orphan));
    assert!(
        !plan
            .candidates
            .contains(&linked.file_name().unwrap().to_string_lossy().to_string())
    );
    assert!(
        plan.invalid_entries
            .iter()
            .any(|entry| entry.ends_with("aaaaaaaa"))
    );
    app.artifact_gc_apply(&actor(ActorRole::Operator, "operator-1"), &[trust], "gc")
        .unwrap();
    assert!(!store.path(&orphan).exists());
    assert!(linked.exists());
    assert_eq!(fs::read(external_file).unwrap(), b"do not delete");
}
