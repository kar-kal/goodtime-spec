use std::fs;
use std::process::Command;

fn tool() -> Command {
    Command::new(env!("CARGO_BIN_EXE_gts-identity"))
}

#[test]
fn keygen_sign_and_verify_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let private = dir.path().join("reviewer.pk8.pem");
    let public = dir.path().join("reviewer.spki.pem");
    assert!(
        tool()
            .args(["keygen", "--private"])
            .arg(&private)
            .args(["--public"])
            .arg(&public)
            .status()
            .unwrap()
            .success()
    );
    assert!(private.is_file());
    assert!(public.is_file());

    let claim = dir.path().join("claim.json");
    fs::write(
        &claim,
        serde_json::to_vec_pretty(&serde_json::json!({
            "principal": "reviewer@example",
            "node": "N-001",
            "round": 1,
            "verdict": "pass",
            "report_sha256": "0".repeat(64),
            "tree_sha256": "1".repeat(64),
            "issued_at": "2026-12-01T00:00:00Z"
        }))
        .unwrap(),
    )
    .unwrap();
    let attestation = dir.path().join("review.json");
    assert!(
        tool()
            .args(["sign-review", "--key"])
            .arg(&private)
            .args(["--claim"])
            .arg(&claim)
            .args(["--out"])
            .arg(&attestation)
            .status()
            .unwrap()
            .success()
    );
    let verified = tool()
        .args(["verify-review"])
        .arg(&attestation)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        verified.status.success(),
        "{}",
        String::from_utf8_lossy(&verified.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&verified.stdout).unwrap();
    assert_eq!(parsed["principal"], "reviewer@example");

    let tampered = dir.path().join("tampered.json");
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(&attestation).unwrap()).unwrap();
    value["claim"]["tree_sha256"] = serde_json::json!("2".repeat(64));
    fs::write(&tampered, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let rejected = tool()
        .args(["verify-review"])
        .arg(&tampered)
        .output()
        .unwrap();
    assert_eq!(rejected.status.code(), Some(1));
}

#[test]
fn private_key_file_is_owner_only_on_unix() {
    if cfg!(unix) {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join("key.pem");
        let public = dir.path().join("key.spki.pem");
        assert!(
            tool()
                .args(["keygen", "--private"])
                .arg(&private)
                .args(["--public"])
                .arg(&public)
                .status()
                .unwrap()
                .success()
        );
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&private).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
