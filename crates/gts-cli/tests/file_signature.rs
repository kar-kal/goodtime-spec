use ed25519_dalek::SigningKey;
use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};
use pkcs8::LineEnding;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

fn gts() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_gts"))
}

fn run(root: &Path, args: &[&str]) -> Value {
    let output = Command::new(gts())
        .arg("--root")
        .arg(root)
        .arg("--json")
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
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    serde_json::from_slice(&output.stdout).unwrap()
}

fn write_keys(root: &Path, seed: u8) {
    let signing = SigningKey::from_bytes(&[seed; 32]);
    fs::write(
        root.join("signing.pem"),
        signing.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes(),
    )
    .unwrap();
    fs::write(
        root.join("verifying.pem"),
        signing
            .verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap()
            .as_bytes(),
    )
    .unwrap();
}

#[test]
fn generic_file_signatures_bind_exact_bytes_and_key() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_keys(root, 42);
    fs::create_dir(root.join("wrong")).unwrap();
    write_keys(&root.join("wrong"), 43);
    fs::write(root.join("artifact.bin"), b"exact release bytes\n").unwrap();

    let signed = run(
        root,
        &["sign-file", "artifact.bin", "--signing-key", "signing.pem"],
    );
    assert_eq!(signed["algorithm"], "ed25519");
    assert!(root.join("artifact.bin.sig.json").is_file());

    let verified = run(
        root,
        &[
            "verify-file",
            "artifact.bin",
            "--public-key",
            "verifying.pem",
        ],
    );
    assert_eq!(verified["ok"], true);

    let wrong = run_failure(
        root,
        &[
            "verify-file",
            "artifact.bin",
            "--public-key",
            "wrong/verifying.pem",
        ],
    );
    assert_eq!(wrong["ok"], false);

    fs::write(root.join("artifact.bin"), b"tampered").unwrap();
    let tampered = run_failure(
        root,
        &[
            "verify-file",
            "artifact.bin",
            "--public-key",
            "verifying.pem",
        ],
    );
    assert_eq!(tampered["ok"], false);
}

#[test]
fn default_signature_names_are_collision_free() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_keys(root, 42);
    fs::write(root.join("artifact.bin"), b"binary").unwrap();
    fs::write(root.join("artifact.txt"), b"text").unwrap();

    run(
        root,
        &["sign-file", "artifact.bin", "--signing-key", "signing.pem"],
    );
    run(
        root,
        &["sign-file", "artifact.txt", "--signing-key", "signing.pem"],
    );
    assert!(root.join("artifact.bin.sig.json").is_file());
    assert!(root.join("artifact.txt.sig.json").is_file());
    for file in ["artifact.bin", "artifact.txt"] {
        let verified = run(
            root,
            &["verify-file", file, "--public-key", "verifying.pem"],
        );
        assert_eq!(verified["ok"], true);
    }
}

#[test]
fn file_signing_refuses_to_replace_an_existing_signature() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_keys(root, 42);
    fs::write(root.join("artifact.bin"), b"bytes").unwrap();
    run(
        root,
        &["sign-file", "artifact.bin", "--signing-key", "signing.pem"],
    );
    let output = Command::new(gts())
        .arg("--root")
        .arg(root)
        .arg("--json")
        .args(["sign-file", "artifact.bin", "--signing-key", "signing.pem"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("already exists"));
}
