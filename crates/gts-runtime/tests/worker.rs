use gts_kernel::TestRunner;
use gts_model::{Profile, Run, RunGraph, RunKind, RunnerKind, TestDecl};
use gts_runtime::worker::RemoteTestRunner;
#[cfg(unix)]
use gts_runtime::worker::{ControlAuthority, ControlUpdate};

fn shell_path(path: &std::path::Path) -> String {
    #[cfg(windows)]
    {
        path.to_string_lossy().replace('\\', "/")
    }
    #[cfg(not(windows))]
    {
        path.to_string_lossy().into_owned()
    }
}

fn append_command(path: &std::path::Path, text: &str) -> Vec<String> {
    vec![
        "sh".into(),
        "-c".into(),
        format!("printf {text} >> \"$1\"; printf ok"),
        "sh".into(),
        shell_path(path),
    ]
}

fn delayed_worker() -> Vec<String> {
    vec![
        env!("CARGO_BIN_EXE_gts-worker").into(),
        "--start-delay-ms".into(),
        "600".into(),
    ]
}

fn noop_command() -> Vec<String> {
    #[cfg(windows)]
    {
        vec!["cmd".into(), "/c".into(), "exit".into(), "0".into()]
    }
    #[cfg(not(windows))]
    {
        vec!["true".into()]
    }
}

fn graph() -> RunGraph {
    let mut graph = RunGraph::new(Run {
        id: "001-worker".into(),
        name: "worker".into(),
        kind: RunKind::Code,
        profile: Profile::Standard,
        workspace: ".".into(),
        created: gts_model::now(),
    });
    graph.tests.push(TestDecl {
        id: "TEST-001".into(),
        text: "remote observation".into(),
        node: None,
        verifies: Vec::new(),
        scenarios: Vec::new(),
        runner: RunnerKind::Custom,
        file: None,
        selector: None,
        external: false,
        custom_argv: vec!["sh".into(), "-c".into(), "printf worker-ok".into()],
        timeout_secs: 5,
    });
    graph
}

#[test]
fn remote_worker_returns_a_typed_observation() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RemoteTestRunner::new(vec![env!("CARGO_BIN_EXE_gts-worker").into()]);
    let observation = runner.run_test(dir.path(), &graph(), "TEST-001").unwrap();
    assert_eq!(observation.test, "TEST-001");
    assert_eq!(observation.exit_code, 0);
    assert_eq!(observation.argv, ["sh", "-c", "printf worker-ok"]);
    assert_eq!(
        observation.output_sha256,
        gts_model::sha256_hex(b"worker-ok")
    );
}

#[test]
fn remote_worker_errors_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RemoteTestRunner::new(vec![env!("CARGO_BIN_EXE_gts-worker").into()]);
    let error = runner
        .run_test(dir.path(), &graph(), "TEST-999")
        .unwrap_err();
    assert!(error.to_string().contains("unknown test"), "{error}");
}

#[test]
fn remote_worker_returns_command_output_and_hash() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RemoteTestRunner::new(vec![env!("CARGO_BIN_EXE_gts-worker").into()]);
    let output = runner
        .run_command(
            &["sh".into(), "-c".into(), "printf command-ok".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(output.exit_code, 0);
    assert_eq!(output.stdout, b"command-ok");
    assert_eq!(
        output.combined_sha256(),
        gts_model::sha256_hex(b"command-ok")
    );
}

#[test]
fn remote_worker_command_errors_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RemoteTestRunner::new(vec![env!("CARGO_BIN_EXE_gts-worker").into()]);
    let error = runner
        .run_command(
            &["definitely-not-a-command".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(error.to_string().contains("runner"), "{error}");
}

#[test]
fn remote_worker_handles_multiple_requests_on_one_connection() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RemoteTestRunner::new(vec![env!("CARGO_BIN_EXE_gts-worker").into()]);
    for (index, expected) in [
        ("first", b"first".as_slice()),
        ("second", b"second".as_slice()),
    ] {
        let output = runner
            .run_command(
                &["sh".into(), "-c".into(), format!("printf {index}")],
                dir.path(),
                std::time::Duration::from_secs(5),
            )
            .unwrap();
        assert_eq!(output.stdout, expected);
    }
}

#[test]
fn remote_worker_transport_timeout_fails_closed() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RemoteTestRunner::new(vec!["sh".into(), "-c".into(), "exec sleep 5".into()])
        .with_timeout(std::time::Duration::from_millis(100));
    let error = runner
        .run_command(
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(1),
        )
        .unwrap_err();
    assert!(error.to_string().contains("timed out"), "{error}");
}

#[test]
fn remote_worker_pool_handles_parallel_calls() {
    use std::sync::{Arc, Barrier};
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(
        RemoteTestRunner::new(vec![env!("CARGO_BIN_EXE_gts-worker").into()]).with_pool_size(2),
    );
    let barrier = Arc::new(Barrier::new(2));
    let mut handles = Vec::new();
    for index in 0..2 {
        let runner = runner.clone();
        let barrier = barrier.clone();
        let root = dir.path().to_path_buf();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            runner
                .run_command(
                    &["sh".into(), "-c".into(), format!("printf pool-{index}")],
                    &root,
                    std::time::Duration::from_secs(15),
                )
                .unwrap()
        }));
    }
    let mut outputs = handles
        .into_iter()
        .map(|handle| handle.join().unwrap().stdout)
        .collect::<Vec<_>>();
    outputs.sort();
    assert_eq!(outputs, vec![b"pool-0".to_vec(), b"pool-1".to_vec()]);
}

#[test]
fn remote_worker_rejects_oversized_responses() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RemoteTestRunner::new(vec![
        "sh".into(),
        "-c".into(),
        "printf '%0200d' 0 | tr ' ' x; printf '\\n'".into(),
    ])
    .with_max_response_bytes(100);
    let error = runner
        .run_command(
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(error.to_string().contains("exceeds 100"), "{error}");
}

#[test]
fn remote_worker_cancel_active_stops_inflight_requests() {
    use std::sync::Arc;
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("started");
    let runner = Arc::new(RemoteTestRunner::new(vec![
        "sh".into(),
        "-c".into(),
        "touch \"$1\"; exec sleep 5".into(),
        "sh".into(),
        shell_path(&marker),
    ]));
    let worker = runner.clone();
    let root = dir.path().to_path_buf();
    let handle = std::thread::spawn(move || {
        worker.run_command(&["true".into()], &root, std::time::Duration::from_secs(5))
    });
    assert!(
        runner.wait_for_health(
            |health| health.active_requests == 1,
            std::time::Duration::from_secs(10)
        ),
        "worker did not start"
    );
    assert!(runner.cancel_active() >= 1);
    assert!(handle.join().unwrap().is_err());
}

#[test]
fn remote_worker_replays_a_request_id_without_reexecution() {
    let dir = tempfile::tempdir().unwrap();
    let count = dir.path().join("count");
    let runner = RemoteTestRunner::new(vec![env!("CARGO_BIN_EXE_gts-worker").into()]);
    let argv = append_command(&count, "x");
    let first = runner
        .run_command_with_id(42, &argv, dir.path(), std::time::Duration::from_secs(5))
        .unwrap();
    let second = runner
        .run_command_with_id(42, &argv, dir.path(), std::time::Duration::from_secs(5))
        .unwrap();
    assert_eq!(first.stdout, b"ok");
    assert_eq!(second.stdout, b"ok");
    assert_eq!(std::fs::read_to_string(count).unwrap(), "x");
}

#[test]
fn remote_worker_can_cancel_one_request() {
    use std::sync::Arc;
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("started");
    let runner = Arc::new(RemoteTestRunner::new(vec![
        "sh".into(),
        "-c".into(),
        "touch \"$1\"; exec sleep 5".into(),
        "sh".into(),
        shell_path(&marker),
    ]));
    let worker = runner.clone();
    let root = dir.path().to_path_buf();
    let handle = std::thread::spawn(move || {
        worker.run_command_with_id(
            77,
            &["true".into()],
            &root,
            std::time::Duration::from_secs(5),
        )
    });
    assert!(
        runner.wait_for_health(
            |health| health.active_requests == 1,
            std::time::Duration::from_secs(10)
        ),
        "worker did not start"
    );
    assert!(runner.cancel(77));
    assert!(!runner.cancel(77));
    assert!(handle.join().unwrap().is_err());
}

#[test]
fn remote_worker_rejects_id_reuse_with_a_different_payload() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RemoteTestRunner::new(vec![env!("CARGO_BIN_EXE_gts-worker").into()]);
    runner
        .run_command_with_id(
            43,
            &["sh".into(), "-c".into(), "printf first".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    let error = runner
        .run_command_with_id(
            43,
            &["sh".into(), "-c".into(), "printf second".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(error.to_string().contains("different payload"), "{error}");
}

#[test]
fn remote_worker_replays_from_a_durable_journal_after_restart() {
    let workspace = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let journal = state.path().join("journal");
    let count = workspace.path().join("count");
    let command = vec![
        env!("CARGO_BIN_EXE_gts-worker").into(),
        "--journal-dir".into(),
        journal.display().to_string(),
    ];
    let argv = append_command(&count, "x");
    let first = RemoteTestRunner::new(command.clone());
    first
        .run_command_with_id(
            99,
            &argv,
            workspace.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    drop(first);
    let second = RemoteTestRunner::new(command);
    let output = second
        .run_command_with_id(
            99,
            &argv,
            workspace.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(output.stdout, b"ok");
    assert_eq!(std::fs::read_to_string(count).unwrap(), "x");
}

#[cfg(unix)]
#[test]
fn remote_worker_retries_transport_failures_with_the_same_id() {
    use std::os::unix::fs::PermissionsExt;
    let workspace = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let marker = state.path().join("retried");
    let journal = state.path().join("journal");
    let count = workspace.path().join("count");
    let script = state.path().join("flaky-worker.sh");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nif [ ! -f '{}' ]; then touch '{}'; exit 1; fi\nexec '{}' --journal-dir '{}'\n",
            marker.display(),
            marker.display(),
            env!("CARGO_BIN_EXE_gts-worker"),
            journal.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let runner = RemoteTestRunner::new(vec![script.display().to_string()]).with_retries(1);
    let argv = append_command(&count, "x");
    let output = runner
        .run_command_with_id(
            100,
            &argv,
            workspace.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(output.stdout, b"ok");
    assert_eq!(std::fs::read_to_string(count).unwrap(), "x");
}

#[test]
fn journal_compaction_expires_old_ids_instead_of_reexecuting() {
    let workspace = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let journal = state.path().join("journal");
    let count = workspace.path().join("count");
    let command = vec![
        env!("CARGO_BIN_EXE_gts-worker").into(),
        "--journal-dir".into(),
        journal.display().to_string(),
        "--journal-max-entries".into(),
        "1".into(),
    ];
    let first = RemoteTestRunner::new(command.clone());
    first
        .run_command_with_id(
            1,
            &append_command(&count, "a"),
            workspace.path(),
            std::time::Duration::from_secs(15),
        )
        .unwrap();
    first
        .run_command_with_id(
            2,
            &append_command(&count, "b"),
            workspace.path(),
            std::time::Duration::from_secs(15),
        )
        .unwrap();
    drop(first);
    let second = RemoteTestRunner::new(command);
    let error = second
        .run_command_with_id(
            1,
            &append_command(&count, "a"),
            workspace.path(),
            std::time::Duration::from_secs(15),
        )
        .unwrap_err();
    assert!(error.to_string().contains("expired"), "{error}");
    assert_eq!(std::fs::read_to_string(count).unwrap(), "ab");
}

#[test]
fn remote_worker_accepts_a_matching_auth_token() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RemoteTestRunner::new(vec![env!("CARGO_BIN_EXE_gts-worker").into()])
        .with_auth_token("shared-secret");
    let output = runner
        .run_command(
            &["sh".into(), "-c".into(), "printf authorized".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(output.stdout, b"authorized");
}

#[cfg(unix)]
#[test]
fn remote_worker_rejects_missing_auth_token() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("secured-worker.sh");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nGTS_WORKER_TOKEN=shared-secret exec '{}'\n",
            env!("CARGO_BIN_EXE_gts-worker")
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let runner = RemoteTestRunner::new(vec![script.display().to_string()]);
    let error = runner
        .run_command(
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(error.to_string().contains("unauthorized"), "{error}");
}

#[test]
fn worker_token_is_not_inherited_by_command_children() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RemoteTestRunner::new(vec![env!("CARGO_BIN_EXE_gts-worker").into()])
        .with_auth_token("shared-secret");
    let output = runner
        .run_command(
            &[
                "sh".into(),
                "-c".into(),
                "if [ -n \"$GTS_WORKER_TOKEN\" ]; then exit 9; fi; printf clean".into(),
            ],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(output.exit_code, 0);
    assert_eq!(output.stdout, b"clean");
}

#[cfg(unix)]
fn signed_worker(
    dir: &std::path::Path,
    authority_public: &str,
    worker_private: &str,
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
            "#!/bin/sh\nGTS_WORKER_AUTHORITY_KEY=\"$(cat '{}')\" GTS_WORKER_PRIVATE_KEY=\"$(cat '{}')\" exec '{}'\n",
            authority_path.display(),
            worker_path.display(),
            env!("CARGO_BIN_EXE_gts-worker")
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[cfg(unix)]
#[test]
fn signed_worker_verifies_authority_and_response_keys() {
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_worker_key_pem(&worker.public_pem)
        .unwrap();
    let output = runner
        .run_command(
            &["sh".into(), "-c".into(), "printf signed".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(output.stdout, b"signed");
}

#[cfg(unix)]
#[test]
fn signed_worker_rejects_an_untrusted_authority() {
    let dir = tempfile::tempdir().unwrap();
    let trusted = gts_identity::generate_keys().unwrap();
    let untrusted = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &trusted.public_pem, &worker.private_pem);
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&untrusted.private_pem)
        .unwrap()
        .with_worker_key_pem(&worker.public_pem)
        .unwrap();
    let error = runner
        .run_command(
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(error.to_string().contains("unauthorized"), "{error}");
}

#[cfg(unix)]
#[test]
fn signed_worker_rejects_an_untrusted_response_key() {
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let other = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_worker_key_pem(&other.public_pem)
        .unwrap();
    let error = runner
        .run_command(
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(
        error.to_string().contains("signature invalid"),
        "unexpected error: {error}"
    );
}

#[cfg(unix)]
#[test]
fn signed_worker_accepts_an_enrolled_grant() {
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let authority_key = gts_identity::signing_key_from_pem(&authority.private_pem).unwrap();
    let grant = gts_identity::sign_worker_grant(
        &authority_key,
        gts_identity::WorkerGrantClaim {
            grant_id: "grant-runtime".into(),
            principal: "worker@example".into(),
            actions: vec!["test".into(), "command".into()],
            run_id: None,
            node: None,
            worker_public_key: worker.public_pem.clone(),
            issued_at: "2026-12-01T00:00:00Z".into(),
            expires_at: "2099-12-01T00:00:00Z".into(),
            issuer: "authority@example".into(),
        },
    )
    .unwrap();
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_worker_grant(grant)
        .unwrap();
    let output = runner
        .run_command(
            &["sh".into(), "-c".into(), "printf granted".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(output.stdout, b"granted");
}

#[cfg(unix)]
fn runtime_grant(
    authority: &gts_identity::KeyMaterial,
    worker: &gts_identity::KeyMaterial,
    actions: &[&str],
) -> gts_identity::WorkerGrant {
    let authority_key = gts_identity::signing_key_from_pem(&authority.private_pem).unwrap();
    gts_identity::sign_worker_grant(
        &authority_key,
        gts_identity::WorkerGrantClaim {
            grant_id: format!("grant-{}", actions.join("-")),
            principal: "worker@example".into(),
            actions: actions.iter().map(|action| (*action).to_string()).collect(),
            run_id: None,
            node: None,
            worker_public_key: worker.public_pem.clone(),
            issued_at: "2026-12-01T00:00:00Z".into(),
            expires_at: "2099-12-01T00:00:00Z".into(),
            issuer: "authority@example".into(),
        },
    )
    .unwrap()
}

#[cfg(unix)]
#[test]
fn signed_worker_rejects_an_action_outside_the_grant_scope() {
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let grant = runtime_grant(&authority, &worker, &["test"]);
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_worker_grant(grant)
        .unwrap();
    let error = runner
        .run_command(
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(error.to_string().contains("not authorized"), "{error}");
}

#[cfg(unix)]
#[test]
fn live_grant_revocation_blocks_later_requests() {
    use std::sync::{Arc, Mutex};
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let grants = Arc::new(Mutex::new(vec![runtime_grant(
        &authority,
        &worker,
        &["test", "command"],
    )]));
    let source = grants.clone();
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_grant_source(Arc::new(move || Ok(source.lock().unwrap().clone())));
    runner
        .run_command(
            &["sh".into(), "-c".into(), "printf live".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    grants.lock().unwrap().clear();
    let error = runner
        .run_command(
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(error.to_string().contains("not authorized"), "{error}");
}

#[cfg(unix)]
#[test]
fn worker_grant_enforces_run_and_node_scope() {
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let authority_key = gts_identity::signing_key_from_pem(&authority.private_pem).unwrap();
    let claim = |run_id: Option<&str>, node: Option<&str>, actions: &[&str]| {
        gts_identity::WorkerGrantClaim {
            grant_id: format!("grant-{run_id:?}-{node:?}"),
            principal: "worker@example".into(),
            actions: actions.iter().map(|action| (*action).to_string()).collect(),
            run_id: run_id.map(str::to_string),
            node: node.map(str::to_string),
            worker_public_key: worker.public_pem.clone(),
            issued_at: "2026-12-01T00:00:00Z".into(),
            expires_at: "2099-12-01T00:00:00Z".into(),
            issuer: "authority@example".into(),
        }
    };
    let run_grant =
        gts_identity::sign_worker_grant(&authority_key, claim(Some("001-worker"), None, &["test"]))
            .unwrap();
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_worker_grant(run_grant)
        .unwrap();
    let observation = runner.run_test(dir.path(), &graph(), "TEST-001").unwrap();
    let receipt = observation.worker_receipt.as_ref().expect("test receipt");
    assert_eq!(receipt.claim.action, "test");
    assert_eq!(receipt.claim.run_id, "001-worker");

    let node_grant =
        gts_identity::sign_worker_grant(&authority_key, claim(None, Some("N-001"), &["command"]))
            .unwrap();
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_worker_grant(node_grant)
        .unwrap();
    let output = runner
        .run_command_scoped(
            Some("001-worker"),
            Some("N-001"),
            &["sh".into(), "-c".into(), "printf scoped".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    let receipt = output.worker_receipt.as_ref().expect("command receipt");
    assert_eq!(receipt.claim.action, "command");
    assert_eq!(receipt.claim.node.as_deref(), Some("N-001"));
    assert_eq!(receipt.claim.output_sha256, output.combined_sha256());
    let error = runner
        .run_command_scoped(
            Some("001-worker"),
            Some("N-002"),
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(error.to_string().contains("not authorized"), "{error}");
}

#[cfg(unix)]
#[test]
fn push_grant_revocation_cancels_inflight_requests() {
    use std::sync::Arc;
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let grant = runtime_grant(&authority, &worker, &["command"]);
    let runner = Arc::new(
        RemoteTestRunner::new(vec![script.display().to_string()])
            .with_authority_key_pem(&authority.private_pem)
            .unwrap()
            .with_worker_grant(grant)
            .unwrap(),
    );
    let marker = dir.path().join("started");
    let worker_marker = marker.clone();
    let worker_runner = runner.clone();
    let root = dir.path().to_path_buf();
    let handle = std::thread::spawn(move || {
        worker_runner.run_command(
            &[
                "sh".into(),
                "-c".into(),
                format!("touch {}; sleep 1", worker_marker.display()),
            ],
            &root,
            std::time::Duration::from_secs(5),
        )
    });
    for _ in 0..100 {
        if marker.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(marker.exists(), "command did not start");
    assert!(runner.apply_grants(Vec::new()).unwrap() >= 1);
    assert!(handle.join().unwrap().is_err());
    let error = runner
        .run_command(
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(error.to_string().contains("not authorized"), "{error}");
}

#[test]
fn remote_workspace_upload_executes_and_downloads_artifacts() {
    let state = tempfile::tempdir().unwrap();
    let workspace_root = state.path().join("workspaces");
    let runner = RemoteTestRunner::new(vec![
        env!("CARGO_BIN_EXE_gts-worker").into(),
        "--workspace-root".into(),
        workspace_root.display().to_string(),
    ])
    .with_remote_workspace("ws-1");
    runner
        .upload_workspace(vec![gts_runtime::worker::WorkspaceFile::new(
            "input.txt",
            b"hello",
        )])
        .unwrap();
    let output = runner
        .run_command(
            &[
                "sh".into(),
                "-c".into(),
                "cat input.txt > output.txt; printf ok".into(),
            ],
            state.path(),
            std::time::Duration::from_secs(15),
        )
        .unwrap();
    assert_eq!(output.stdout, b"ok");
    let files = runner
        .download_workspace(vec!["output.txt".into()])
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].bytes().unwrap(), b"hello");
}

// Process-table changes have no portable notification. This helper is used only
// by the Unix descendant tests; Windows waits use WaitForSingleObject.
#[cfg(unix)]
fn wait_until(mut check: impl FnMut() -> bool, label: &str) {
    for _ in 0..1000 {
        if check() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("timed out waiting for {label}");
}

#[cfg(unix)]
#[test]
fn control_channel_pushes_signed_grants_and_receipts_bind_the_grant() {
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let grant = runtime_grant(&authority, &worker, &["test", "command"]);
    let (mut control, updates) = ControlAuthority::pair();
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_control_channel(updates);
    assert!(!runner.control_connected());
    assert_eq!(control.push(vec![grant]).unwrap(), 1);
    assert!(runner.control_connected());
    assert_eq!(runner.control_version(), 1);

    let output = runner
        .run_command_scoped(
            Some("001-worker"),
            None,
            &["sh".into(), "-c".into(), "printf controlled".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(output.stdout, b"controlled");
    let receipt = output.worker_receipt.expect("granted receipt");
    assert_eq!(
        receipt.claim.grant_id.as_deref(),
        Some("grant-test-command")
    );
}

#[cfg(unix)]
#[test]
fn control_channel_revocation_blocks_later_requests() {
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let grant = runtime_grant(&authority, &worker, &["command"]);
    let (mut control, updates) = ControlAuthority::pair();
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_control_channel(updates);
    assert_eq!(control.push(vec![grant]).unwrap(), 1);
    runner
        .run_command(
            &["sh".into(), "-c".into(), "printf before".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(control.push(Vec::new()).unwrap(), 2);
    let error = runner
        .run_command(
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(error.to_string().contains("not authorized"), "{error}");
}

#[cfg(unix)]
#[test]
fn control_channel_disconnect_fails_closed() {
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let grant = runtime_grant(&authority, &worker, &["command"]);
    let (mut control, updates) = ControlAuthority::pair();
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_control_channel(updates);
    assert_eq!(control.push(vec![grant]).unwrap(), 1);
    control.disconnect();
    assert!(
        runner.wait_for_health(
            |health| !health.control_connected,
            std::time::Duration::from_secs(10)
        ),
        "control disconnect"
    );
    let error = runner
        .run_command(
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("control channel is disconnected"),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn control_channel_rejects_a_tampered_grant() {
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let mut grant = runtime_grant(&authority, &worker, &["command"]);
    grant.claim.actions.push("test".into());
    let (mut control, updates) = ControlAuthority::pair();
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_control_channel(updates);
    let error = control.push(vec![grant]).unwrap_err();
    assert!(error.contains("signature"), "{error}");
    assert!(!runner.control_connected());
    let error = runner
        .run_command(
            &["true".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("control channel is disconnected"),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn control_channel_rejects_a_replayed_version() {
    let dir = tempfile::tempdir().unwrap();
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let script = signed_worker(dir.path(), &authority.public_pem, &worker.private_pem);
    let grant = runtime_grant(&authority, &worker, &["command"]);
    let (sender, updates) = std::sync::mpsc::channel();
    let runner = RemoteTestRunner::new(vec![script.display().to_string()])
        .with_authority_key_pem(&authority.private_pem)
        .unwrap()
        .with_control_channel(updates);
    let (ack, acks) = std::sync::mpsc::channel();
    sender
        .send(ControlUpdate {
            version: 2,
            grants: vec![grant],
            ack: ack.clone(),
            disconnect: false,
            reconnect: false,
        })
        .unwrap();
    assert!(
        acks.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .ok
    );
    sender
        .send(ControlUpdate {
            version: 2,
            grants: Vec::new(),
            ack,
            disconnect: false,
            reconnect: false,
        })
        .unwrap();
    let ack = acks
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    assert!(!ack.ok);
    assert!(ack.error.unwrap().contains("not newer"));
    assert!(runner.control_connected());
    assert_eq!(runner.control_version(), 2);
    runner
        .run_command(
            &["sh".into(), "-c".into(), "printf replay-safe".into()],
            dir.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
}

#[test]
fn pool_health_reports_active_idle_and_queued_work() {
    use std::sync::Arc;
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(RemoteTestRunner::new(delayed_worker()).with_pool_size(1));
    let initial = runner.health();
    assert_eq!(initial.pool.max, 1);
    assert_eq!(initial.pool.active, 0);
    assert_eq!(initial.pool.idle, 0);
    assert_eq!(initial.pool.queued, 0);

    let first = {
        let runner = runner.clone();
        let root = dir.path().to_path_buf();
        std::thread::spawn(move || {
            runner.run_command(&noop_command(), &root, std::time::Duration::from_secs(15))
        })
    };
    assert!(
        runner.wait_for_health(
            |health| health.pool.active == 1,
            std::time::Duration::from_secs(10)
        ),
        "first request active"
    );

    let second = {
        let runner = runner.clone();
        let root = dir.path().to_path_buf();
        std::thread::spawn(move || {
            runner.run_command(&noop_command(), &root, std::time::Duration::from_secs(15))
        })
    };
    assert!(
        runner.wait_for_health(
            |health| health.queued_requests == 1 && health.pool.queued == 1,
            std::time::Duration::from_secs(10)
        ),
        "second request queued"
    );
    let busy = runner.health();
    assert_eq!(busy.pool.active, 1);
    assert_eq!(busy.pool.queued, 1);
    assert_eq!(busy.pool.idle, 0);
    assert_eq!(busy.active_requests, 1);

    first.join().unwrap().unwrap();
    second.join().unwrap().unwrap();
    assert!(
        runner.wait_for_health(
            |health| health.pool.active == 0,
            std::time::Duration::from_secs(10)
        ),
        "pool idle"
    );
    let idle = runner.health();
    assert_eq!(idle.pool.active, 0);
    assert_eq!(idle.pool.idle, 1);
    assert_eq!(idle.pool.queued, 0);
    assert_eq!(idle.active_requests, 0);
    assert_eq!(idle.queued_requests, 0);
}

#[test]
fn queued_request_can_be_cancelled_before_it_starts() {
    use std::sync::Arc;
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(RemoteTestRunner::new(delayed_worker()).with_pool_size(1));
    let first = {
        let runner = runner.clone();
        let root = dir.path().to_path_buf();
        std::thread::spawn(move || {
            runner.run_command(&noop_command(), &root, std::time::Duration::from_secs(5))
        })
    };
    assert!(
        runner.wait_for_health(
            |health| health.pool.active == 1,
            std::time::Duration::from_secs(10)
        ),
        "first request active"
    );

    let second = {
        let runner = runner.clone();
        let root = dir.path().to_path_buf();
        std::thread::spawn(move || {
            runner.run_command_with_id(
                77,
                &noop_command(),
                &root,
                std::time::Duration::from_secs(5),
            )
        })
    };
    assert!(
        runner.wait_for_health(
            |health| health.queued_requests == 1 && health.pool.queued == 1,
            std::time::Duration::from_secs(10)
        ),
        "second request queued"
    );
    assert!(runner.cancel(77));
    assert!(!runner.cancel(77));
    let error = second.join().unwrap().unwrap_err();
    assert!(error.to_string().contains("cancelled"), "{error}");
    first.join().unwrap().unwrap();
}

#[cfg(unix)]
#[test]
fn cancel_kills_worker_descendants_in_the_process_group() {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("grandchild.pid");
    let script = dir.path().join("tree-worker.sh");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nsh -c 'echo $$ > \"{}\"; exec sleep 30' &\nwait\n",
            pid_file.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let runner = Arc::new(RemoteTestRunner::new(vec![script.display().to_string()]));
    let worker = runner.clone();
    let root = dir.path().to_path_buf();
    let handle = std::thread::spawn(move || {
        worker.run_command_with_id(
            9,
            &["true".into()],
            &root,
            std::time::Duration::from_secs(5),
        )
    });
    wait_until(|| pid_file.exists(), "grandchild pid file");
    let pid = loop {
        let text = std::fs::read_to_string(&pid_file).unwrap_or_default();
        if let Ok(pid) = text.trim().parse::<i32>() {
            break pid;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    assert!(process_exists(pid), "grandchild did not start");
    assert!(runner.cancel(9));
    wait_until(|| !process_exists(pid), "grandchild exit");
    assert!(handle.join().unwrap().is_err());
}

#[cfg(unix)]
fn process_exists(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}

#[cfg(unix)]
#[test]
fn journal_started_marker_survives_a_worker_crash_and_blocks_replay() {
    use std::os::unix::fs::PermissionsExt;
    let workspace = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let journal = state.path().join("journal");
    let count = workspace.path().join("count");
    let crash_script = state.path().join("crashing-worker.sh");
    std::fs::write(
        &crash_script,
        format!(
            "#!/bin/sh\nGTS_WORKER_TEST_CRASH_AFTER_START=1 exec '{}' --journal-dir '{}'\n",
            env!("CARGO_BIN_EXE_gts-worker"),
            journal.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&crash_script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let argv = append_command(&count, "x");
    let first = RemoteTestRunner::new(vec![crash_script.display().to_string()]);
    let error = first
        .run_command_with_id(
            99,
            &argv,
            workspace.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(error.to_string().contains("disconnected"), "{error}");
    assert!(journal.join("99.started").is_file());
    assert!(
        !count.exists(),
        "crashed worker must not execute the command"
    );

    let second = RemoteTestRunner::new(vec![
        env!("CARGO_BIN_EXE_gts-worker").into(),
        "--journal-dir".into(),
        journal.display().to_string(),
    ]);
    let error = second
        .run_command_with_id(
            99,
            &argv,
            workspace.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
    assert!(
        error.to_string().contains("started but no response"),
        "{error}"
    );
    assert!(!count.exists(), "replay must be refused");
}

#[test]
fn journal_compaction_removes_orphan_temp_files() {
    let workspace = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let journal = state.path().join("journal");
    std::fs::create_dir_all(&journal).unwrap();
    std::fs::write(journal.join(".99.123.4.tmp"), b"partial").unwrap();
    let runner = RemoteTestRunner::new(vec![
        env!("CARGO_BIN_EXE_gts-worker").into(),
        "--journal-dir".into(),
        journal.display().to_string(),
    ]);
    runner
        .run_command_with_id(
            1,
            &["sh".into(), "-c".into(), "printf clean".into()],
            workspace.path(),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    drop(runner);
    let temp_files = std::fs::read_dir(&journal)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert_eq!(temp_files, 0);
}

#[test]
fn journal_expired_markers_are_bounded() {
    let workspace = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let journal = state.path().join("journal");
    let runner = RemoteTestRunner::new(vec![
        env!("CARGO_BIN_EXE_gts-worker").into(),
        "--journal-dir".into(),
        journal.display().to_string(),
        "--journal-max-entries".into(),
        "1".into(),
        "--journal-max-expired".into(),
        "1".into(),
    ]);
    for id in 1..=3 {
        runner
            .run_command_with_id(
                id,
                &["sh".into(), "-c".into(), format!("printf {id}")],
                workspace.path(),
                std::time::Duration::from_secs(5),
            )
            .unwrap();
    }
    drop(runner);
    assert!(!journal.join("1.expired").exists());
    assert!(journal.join("2.expired").exists());
    assert!(journal.join("3.response.json").exists());
}

#[test]
fn journal_status_reports_durable_entries_and_limits() {
    let workspace = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let journal = state.path().join("journal");
    let runner = RemoteTestRunner::new(vec![
        env!("CARGO_BIN_EXE_gts-worker").into(),
        "--journal-dir".into(),
        journal.display().to_string(),
        "--journal-max-entries".into(),
        "1".into(),
        "--journal-max-expired".into(),
        "1".into(),
    ]);
    for id in 1..=2 {
        runner
            .run_command_with_id(
                id,
                &["sh".into(), "-c".into(), format!("printf {id}")],
                workspace.path(),
                std::time::Duration::from_secs(5),
            )
            .unwrap();
    }
    drop(runner);
    let status = gts_runtime::journal::status(
        &gts_runtime::journal::JournalConfig::new(journal).with_limits(1, 256 * 1024 * 1024, 1),
    )
    .unwrap();
    assert_eq!(status.responses, 1);
    assert_eq!(status.expired, 1);
    assert_eq!(status.started, 0);
    assert_eq!(status.temporary, 0);
    assert_eq!(status.newest_response_id, Some(2));
    assert_eq!(status.max_entries, 1);
}

#[cfg(unix)]
#[test]
fn journal_fsync_fault_matrix_never_replays_side_effects() {
    use std::os::unix::fs::PermissionsExt;
    let cases = [
        ("before-file-sync", false),
        ("after-file-sync", false),
        ("after-rename", true),
        ("after-dir-sync", true),
        ("before-started-remove", true),
        ("after-started-remove", true),
    ];
    for (point, cached) in cases {
        let workspace = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let journal = state.path().join("journal");
        let count = workspace.path().join("count");
        let script = state.path().join("fault-worker.sh");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nGTS_JOURNAL_FAULT_POINT={point} exec '{}' --journal-dir '{}'\n",
                env!("CARGO_BIN_EXE_gts-worker"),
                journal.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let argv = append_command(&count, "x");
        let first = RemoteTestRunner::new(vec![script.display().to_string()]);
        let error = first
            .run_command_with_id(
                9,
                &argv,
                workspace.path(),
                std::time::Duration::from_secs(5),
            )
            .unwrap_err();
        assert!(
            error.to_string().contains("disconnected"),
            "{point}: {error}"
        );
        assert_eq!(
            std::fs::read_to_string(&count).unwrap(),
            "x",
            "{point}: first execution"
        );
        drop(first);

        let second = RemoteTestRunner::new(vec![
            env!("CARGO_BIN_EXE_gts-worker").into(),
            "--journal-dir".into(),
            journal.display().to_string(),
        ]);
        let replay = second.run_command_with_id(
            9,
            &argv,
            workspace.path(),
            std::time::Duration::from_secs(5),
        );
        if cached {
            let output = replay.unwrap_or_else(|error| panic!("{point}: {error}"));
            assert_eq!(output.stdout, b"ok", "{point}: cached response");
        } else {
            let error = replay.unwrap_err();
            assert!(
                error.to_string().contains("started but no response"),
                "{point}: {error}"
            );
        }
        assert_eq!(
            std::fs::read_to_string(&count).unwrap(),
            "x",
            "{point}: replay executed twice"
        );
        drop(second);
        let temporary = std::fs::read_dir(&journal)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(temporary, 0, "{point}: temp debris");
    }
}

#[cfg(unix)]
#[test]
fn journal_io_faults_fail_closed_without_replaying_side_effects() {
    use std::os::unix::fs::PermissionsExt;
    for mode in ["disk-full", "fsync", "read-only"] {
        let workspace = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let journal = state.path().join("journal");
        let count = workspace.path().join("count");
        let script = state.path().join("io-fault-worker.sh");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nGTS_JOURNAL_IO_FAULT={mode} exec '{}' --journal-dir '{}'\n",
                env!("CARGO_BIN_EXE_gts-worker"),
                journal.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let argv = append_command(&count, "x");
        let first = RemoteTestRunner::new(vec![script.display().to_string()]);
        let error = first
            .run_command_with_id(
                11,
                &argv,
                workspace.path(),
                std::time::Duration::from_secs(5),
            )
            .unwrap_err();
        assert!(
            error.to_string().contains("disconnected"),
            "{mode}: {error}"
        );
        assert_eq!(std::fs::read_to_string(&count).unwrap(), "x", "{mode}");
        drop(first);

        let second = RemoteTestRunner::new(vec![
            env!("CARGO_BIN_EXE_gts-worker").into(),
            "--journal-dir".into(),
            journal.display().to_string(),
        ]);
        let replay = second.run_command_with_id(
            11,
            &argv,
            workspace.path(),
            std::time::Duration::from_secs(5),
        );
        let error = replay.unwrap_err();
        assert!(
            error.to_string().contains("started but no response"),
            "{mode}: {error}"
        );
        assert_eq!(std::fs::read_to_string(&count).unwrap(), "x", "{mode}");
        drop(second);
        let temporary = std::fs::read_dir(&journal)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(temporary, 0, "{mode}: temp debris");
    }
}
