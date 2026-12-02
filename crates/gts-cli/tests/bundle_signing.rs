use gts_kernel::App;
use gts_model::{ActorIdentity, ActorRole, DeliveryDefinition, Profile, RunKind, Verdict};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn gts() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gts"))
}

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn run(root: &Path, args: &[&str]) -> Value {
    let output = Command::new(gts())
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn run_failure(root: &Path, args: &[&str]) -> Value {
    let output = Command::new(gts())
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    serde_json::from_slice(&output.stdout).unwrap()
}

fn delivered(root: &Path) {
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
    fs::write(root.join("GUIDE.md"), "# Setup\n").unwrap();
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
}

fn write_keys(root: &Path) {
    use ed25519_dalek::SigningKey;
    use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};
    use pkcs8::LineEnding;

    let signing = SigningKey::from_bytes(&[42; 32]);
    let private = signing.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public = signing
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    fs::write(root.join("signing.pem"), private.as_bytes()).unwrap();
    fs::write(root.join("verifying.pem"), public.as_bytes()).unwrap();
}

#[test]
fn cli_compressed_bundle_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let keys = tempfile::tempdir().unwrap();
    delivered(dir.path());
    write_keys(keys.path());
    let private = keys.path().join("signing.pem");
    let public = keys.path().join("verifying.pem");
    let exported = run(
        dir.path(),
        &["export", "--output", "proof.tar.gz", "--compress"],
    );
    assert_eq!(exported["compressed"], true);
    assert!(dir.path().join("proof.tar.gz").is_file());
    run(
        dir.path(),
        &[
            "sign-bundle",
            "proof.tar.gz",
            "--signing-key",
            private.to_str().unwrap(),
        ],
    );
    let verified = run(
        dir.path(),
        &[
            "verify-bundle",
            "proof.tar.gz",
            "--public-key",
            public.to_str().unwrap(),
        ],
    );
    assert_eq!(verified["ok"], true);
    assert_eq!(verified["signature_ok"], true);
}

#[test]
fn cli_signs_and_verifies_bundle_with_external_key() {
    let dir = tempfile::tempdir().unwrap();
    let keys = tempfile::tempdir().unwrap();
    delivered(dir.path());
    write_keys(keys.path());
    run(dir.path(), &["export", "--output", "proof"]);
    let private = keys.path().join("signing.pem");
    let public = keys.path().join("verifying.pem");
    assert!(private.is_file(), "{}", private.display());
    assert!(public.is_file(), "{}", public.display());
    let signed = run(
        dir.path(),
        &[
            "sign-bundle",
            "proof",
            "--signing-key",
            private.to_str().unwrap(),
        ],
    );
    assert_eq!(signed["algorithm"], "ed25519");
    assert!(dir.path().join("proof/bundle.sig.json").is_file());

    let verified = run(
        dir.path(),
        &[
            "verify-bundle",
            "proof",
            "--public-key",
            public.to_str().unwrap(),
        ],
    );
    assert_eq!(verified["ok"], true);
    assert_eq!(verified["signature_ok"], true);

    let missing = run_failure(dir.path(), &["verify-bundle", "proof"]);
    assert_eq!(missing["ok"], false);
    assert_eq!(missing["signature_ok"], false);
}
