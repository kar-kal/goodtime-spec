use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn binary() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_gts"))
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

fn ok(root: &Path, args: &[&str]) -> Output {
    let output = run(root, args);
    assert!(
        output.status.success(),
        "{args:?}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

#[test]
fn cli_issues_a_lease_and_starts_strict_work_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    let credentials = dir.path().join("credentials");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&credentials).unwrap();
    ok(
        &root,
        &[
            "init",
            "--name",
            "leased",
            "--kind",
            "docs",
            "--profile",
            "strict",
        ],
    );
    ok(
        &root,
        &[
            "req",
            "add",
            "--text",
            "The guide SHALL exist",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    ok(
        &root,
        &[
            "req",
            "clarify",
            "FR-001",
            "--question",
            "What?",
            "--answer",
            "A guide",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    ok(
        &root,
        &[
            "scenario",
            "add",
            "--requirement",
            "FR-001",
            "--given",
            "nothing",
            "--when",
            "delivered",
            "--then",
            "guide exists",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    ok(
        &root,
        &[
            "node",
            "add",
            "--text",
            "Write guide",
            "--implements",
            "FR-001",
            "--artifact",
            "GUIDE.md",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    fs::write(root.join("GUIDE.md"), "# Guide\n").unwrap();

    let worker = gts_identity::generate_keys().unwrap();
    let worker_key = credentials.join("worker.spki.pem");
    fs::write(&worker_key, &worker.public_pem).unwrap();
    let lease_path = credentials.join("lease.json");
    ok(
        &root,
        &[
            "lease",
            "issue",
            "--node",
            "N-001",
            "--worker",
            "worker@example",
            "--worker-session",
            "worker-1",
            "--worker-key",
            worker_key.to_str().unwrap(),
            "--out",
            lease_path.to_str().unwrap(),
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );

    let lease: gts_kernel::WorkLease =
        serde_json::from_slice(&fs::read(&lease_path).unwrap()).unwrap();
    assert_eq!(lease.claim.node, "N-001");
    assert_eq!(lease.claim.worker_session, "worker-1");
    let signing = gts_identity::signing_key_from_pem(&worker.private_pem).unwrap();
    let proof = gts_identity::sign_work_lease_use(&signing, &lease, &gts_model::now()).unwrap();
    let proof_path = credentials.join("lease-use.json");
    fs::write(&proof_path, serde_json::to_vec_pretty(&proof).unwrap()).unwrap();

    let start = ok(
        &root,
        &[
            "start",
            "N-001",
            "--lease",
            lease_path.to_str().unwrap(),
            "--lease-use",
            proof_path.to_str().unwrap(),
            "--json",
            "--actor",
            "object",
            "--actor-session",
            "worker-1",
        ],
    );
    let event: serde_json::Value = serde_json::from_slice(&start.stdout).unwrap();
    assert_eq!(
        event["body"]["lease"]["lease"]["claim"]["lease_id"],
        lease.claim.lease_id
    );
    assert_eq!(event["body"]["tree_sha256"], lease.claim.tree_sha256);

    ok(
        &root,
        &[
            "lease",
            "rotate",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    ok(
        &root,
        &[
            "lease",
            "revoke",
            "--lease",
            lease_path.to_str().unwrap(),
            "--reason",
            "operator withdrew authorization",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    let blocked = run(
        &root,
        &[
            "produce",
            "N-001",
            "--actor",
            "object",
            "--actor-session",
            "worker-1",
        ],
    );
    assert_eq!(blocked.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("revoked"));

    let missing = run(
        &root,
        &[
            "start",
            "N-001",
            "--actor",
            "object",
            "--actor-session",
            "worker-1",
        ],
    );
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&missing.stderr)
            .contains("strict start requires a signed work lease")
    );
}
