#![cfg(unix)]

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn gts() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gts"))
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

#[cfg(unix)]
#[test]
fn authority_commands_create_and_list_isolated_runs() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("unused-run");
    let authority_root = dir.path().join("authority");
    let authority = authority_root.to_str().unwrap();

    let tenant_a = run(
        &root,
        &[
            "--json",
            "authority",
            "create",
            "--authority-root",
            authority,
            "--name",
            "Tenant A",
            "--kind",
            "docs",
        ],
    );
    assert_eq!(tenant_a["slug"], "tenant-a");
    let tenant_b = run(
        &root,
        &[
            "--json",
            "authority",
            "create",
            "--authority-root",
            authority,
            "--name",
            "Tenant B",
            "--kind",
            "docs",
        ],
    );
    assert_eq!(tenant_b["slug"], "tenant-b");

    let runs = run(
        &root,
        &["--json", "authority", "list", "--authority-root", authority],
    );
    let runs = runs.as_array().unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0]["slug"], "tenant-a");
    assert_eq!(runs[1]["slug"], "tenant-b");
    assert!(authority_root.join("authority.pk8.pem").is_file());
    assert!(authority_root.join("authority.spki.pem").is_file());
    let mode = std::fs::metadata(authority_root.join("authority.pk8.pem"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    assert!(
        authority_root
            .join("runs/tenant-a/.goodtime/run.nexus")
            .is_file()
    );
    assert!(
        authority_root
            .join("runs/tenant-b/.goodtime/run.nexus")
            .is_file()
    );

    let duplicate = Command::new(gts())
        .arg("--root")
        .arg(&root)
        .args([
            "authority",
            "create",
            "--authority-root",
            authority,
            "--name",
            "Tenant A",
        ])
        .output()
        .unwrap();
    assert_eq!(duplicate.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&duplicate.stderr).contains("cannot be created"),
        "{}",
        String::from_utf8_lossy(&duplicate.stderr)
    );
}
