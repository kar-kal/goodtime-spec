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

#[test]
fn lease_issue_use_and_verify_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let issuer_private = dir.path().join("issuer.pk8.pem");
    let issuer_public = dir.path().join("issuer.spki.pem");
    let worker_private = dir.path().join("worker.pk8.pem");
    let worker_public = dir.path().join("worker.spki.pem");
    for (private, public) in [
        (&issuer_private, &issuer_public),
        (&worker_private, &worker_public),
    ] {
        assert!(
            tool()
                .args(["keygen", "--private"])
                .arg(private)
                .args(["--public"])
                .arg(public)
                .status()
                .unwrap()
                .success()
        );
    }
    let worker_key = fs::read_to_string(&worker_public).unwrap();
    let claim = dir.path().join("lease-claim.json");
    fs::write(
        &claim,
        serde_json::to_vec_pretty(&serde_json::json!({
            "lease_id": "lease-1",
            "run_id": "001-demo",
            "node": "N-001",
            "round": 1,
            "tree_sha256": "1".repeat(64),
            "worker": "worker@example",
            "worker_session": "worker-1",
            "role": "object",
            "worker_public_key": worker_key,
            "actions": ["start", "produce"],
            "issued_at": "2026-12-01T00:00:00Z",
            "expires_at": "2026-12-02T00:00:00Z",
            "issuer": "authority@example"
        }))
        .unwrap(),
    )
    .unwrap();
    let lease = dir.path().join("lease.json");
    assert!(
        tool()
            .args(["sign-lease", "--key"])
            .arg(&issuer_private)
            .args(["--claim"])
            .arg(&claim)
            .args(["--out"])
            .arg(&lease)
            .status()
            .unwrap()
            .success()
    );
    let proof = dir.path().join("lease-use.json");
    assert!(
        tool()
            .args(["use-lease", "--key"])
            .arg(&worker_private)
            .args(["--lease"])
            .arg(&lease)
            .args(["--used-at", "2026-12-01T12:00:00Z", "--out"])
            .arg(&proof)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        tool()
            .args(["verify-lease"])
            .arg(&lease)
            .arg("--json")
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        tool()
            .args(["verify-lease-use"])
            .arg(&lease)
            .arg(&proof)
            .output()
            .unwrap()
            .status
            .success()
    );
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&proof).unwrap()).unwrap();
    value["tree_sha256"] = serde_json::json!("2".repeat(64));
    let tampered = dir.path().join("lease-use-tampered.json");
    fs::write(&tampered, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let rejected = tool()
        .args(["verify-lease-use"])
        .arg(&lease)
        .arg(&tampered)
        .output()
        .unwrap();
    assert_eq!(rejected.status.code(), Some(1));
}
