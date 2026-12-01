#![cfg(unix)]

use gts_kernel::{App, NewTest, PolicyKey};
use gts_model::{ActorIdentity, ActorRole, EventBody, Profile, RunKind, RunnerKind};
use gts_runtime::worker::{RemoteTestRunner, WorkspaceFile};
use std::path::Path;
use std::sync::Arc;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[cfg(unix)]
fn signed_worker(
    dir: &Path,
    authority_public: &str,
    worker_private: &str,
    workspace_root: &Path,
) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let authority_path = dir.join("authority.spki.pem");
    let worker_path = dir.join("worker.pk8.pem");
    std::fs::write(&authority_path, authority_public).unwrap();
    std::fs::write(&worker_path, worker_private).unwrap();
    let script = dir.join("signed-worker.sh");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nGTS_WORKER_AUTHORITY_KEY=\"$(cat '{}')\" GTS_WORKER_PRIVATE_KEY=\"$(cat '{}')\" exec '{}' --workspace-root '{}'\n",
            authority_path.display(),
            worker_path.display(),
            env!("CARGO_BIN_EXE_gts-worker"),
            workspace_root.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[cfg(unix)]
#[test]
fn kernel_test_and_effect_execute_on_a_remote_workspace_and_verify() {
    let local = tempfile::tempdir().unwrap();
    let remote = tempfile::tempdir().unwrap();
    let keys = tempfile::tempdir().unwrap();
    let worker = gts_identity::generate_keys().unwrap();

    let app = App::open(local.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let reviewer = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");
    app.init("remote kernel", RunKind::Code, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Remote work SHALL be verifiable", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Where?", "On the remote worker")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "prepared", "approved", "executed")
        .unwrap();
    app.add_node(
        &meta,
        "Remote effect",
        vec!["FR-001".into()],
        Some("applied.txt".into()),
        vec![],
    )
    .unwrap();
    app.add_gate(&meta, "N-001", "approval", "Approve the remote effect")
        .unwrap();
    app.set_policy(&meta, PolicyKey::AllowCustomRunner, true)
        .unwrap();
    app.add_test(
        &meta,
        NewTest {
            text: "remote test reads the uploaded workspace".into(),
            node: Some("N-001".into()),
            verifies: vec!["FR-001".into()],
            scenarios: vec![],
            runner: RunnerKind::Custom,
            file: Some("tests/remote.sh".into()),
            selector: None,
            external: false,
            custom_argv: vec!["sh".into(), "-c".into(), "sh tests/remote.sh".into()],
            timeout_secs: 5,
        },
    )
    .unwrap();
    app.approve(&operator, "G-001", "operator-1").unwrap();
    let (grant, _) = app
        .enroll_worker(
            &meta,
            gts_kernel::WorkerGrantRequest {
                principal: "worker@example".into(),
                worker_public_key: worker.public_pem.clone(),
                actions: vec!["test".into(), "command".into()],
                run_id: None,
                node: None,
                ttl_seconds: 3600,
            },
        )
        .unwrap();
    let grant_id = grant.claim.grant_id.clone();
    let authority_public =
        std::fs::read_to_string(local.path().join(".goodtime/authority.spki.pem")).unwrap();
    let authority_private =
        std::fs::read_to_string(local.path().join(".goodtime/authority.pk8.pem")).unwrap();
    let script = signed_worker(
        keys.path(),
        &authority_public,
        &worker.private_pem,
        remote.path(),
    );

    let runner = Arc::new(
        RemoteTestRunner::new(vec![script.display().to_string()])
            .with_remote_workspace("ws-1")
            .with_authority_key_pem(&authority_private)
            .unwrap()
            .with_worker_key_pem(&worker.public_pem)
            .unwrap()
            .with_worker_grant(grant)
            .unwrap(),
    );
    runner
        .upload_workspace(vec![
            WorkspaceFile::new("input.txt", b"remote-input"),
            WorkspaceFile::new(
                "tests/remote.sh",
                b"#!/bin/sh\ntest -f input.txt && printf remote-ok\n",
            ),
        ])
        .unwrap();
    let app = app.with_test_runner(runner.clone());

    let (_, observation) = app.observe(&reviewer, "TEST-001").unwrap();
    assert_eq!(observation.exit_code, 0);
    assert_eq!(
        observation.output_sha256,
        gts_model::sha256_hex(b"remote-ok")
    );
    let test_receipt = observation.worker_receipt.as_ref().expect("test receipt");
    assert_eq!(test_receipt.claim.action, "test");
    assert_eq!(
        test_receipt.claim.grant_id.as_deref(),
        Some(grant_id.as_str())
    );

    let plan = app
        .prepare_effect(
            &object,
            "N-001",
            vec![
                "sh".into(),
                "-c".into(),
                "cat input.txt > applied.txt".into(),
            ],
            "rm -f applied.txt",
            600,
        )
        .unwrap();
    let report = app
        .execute_effect(&operator, &plan.id, &plan.effect_sha256, "G-001")
        .unwrap();
    assert_eq!(report.exit_code, 0);
    assert_eq!(
        std::fs::read_to_string(remote.path().join("ws-1").join("applied.txt")).unwrap(),
        "remote-input"
    );

    let effect_receipt = app
        .snapshot()
        .unwrap()
        .events
        .events
        .iter()
        .find_map(|event| match &event.body {
            EventBody::EffectExecuted {
                worker_receipt: Some(receipt),
                ..
            } => Some(receipt.clone()),
            _ => None,
        })
        .expect("effect receipt");
    assert_eq!(effect_receipt.claim.action, "command");
    assert_eq!(effect_receipt.claim.node.as_deref(), Some("N-001"));
    assert_eq!(
        effect_receipt.claim.grant_id.as_deref(),
        Some(grant_id.as_str())
    );

    for path in ["input.txt", "tests/remote.sh", "applied.txt"] {
        let file = runner
            .download_workspace(vec![path.into()])
            .unwrap()
            .pop()
            .unwrap();
        let target = local.path().join(&file.path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(target, file.bytes().unwrap()).unwrap();
    }

    let output = local.path().join("proof");
    app.export_bundle(&output).unwrap();
    let verification = gts_verify::Verifier::new(local.path())
        .verify(&output, None)
        .unwrap();
    assert!(verification.manifest_ok, "{verification:?}");
    assert!(verification.problems.is_empty(), "{verification:?}");
}
