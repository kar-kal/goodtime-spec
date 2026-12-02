use gts_kernel::TestRunner;
use gts_runtime::control_net::{ControlServer, NetworkControlClient};
use gts_runtime::worker::RemoteTestRunner;
use std::time::Duration;

fn grant() -> gts_identity::WorkerGrant {
    let authority = gts_identity::generate_keys().unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let key = gts_identity::signing_key_from_pem(&authority.private_pem).unwrap();
    gts_identity::sign_worker_grant(
        &key,
        gts_identity::WorkerGrantClaim {
            grant_id: "control-grant".into(),
            principal: "worker@example".into(),
            actions: vec!["command".into()],
            run_id: None,
            node: None,
            worker_public_key: worker.public_pem,
            issued_at: "2026-12-01T00:00:00Z".into(),
            expires_at: "2099-12-01T00:00:00Z".into(),
            issuer: "authority@example".into(),
        },
    )
    .unwrap()
}

fn wait_until(mut check: impl FnMut() -> bool, label: &str) {
    for _ in 0..300 {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {label}");
}

#[test]
fn network_control_pushes_versions_and_reconnects() {
    let server = ControlServer::bind("127.0.0.1:0", "secret").unwrap();
    let (runner, client) = NetworkControlClient::attach(
        RemoteTestRunner::new(vec!["true".into()]),
        server.addr(),
        "runner-1",
        "secret",
    )
    .unwrap();
    wait_until(|| runner.control_connected(), "initial connection");
    let grant = grant();
    assert_eq!(server.push(vec![grant.clone()]).unwrap(), 1);
    assert_eq!(runner.control_version(), 1);

    assert_eq!(server.disconnect_sessions(), 1);
    wait_until(|| !runner.control_connected(), "disconnect");
    let dir = tempfile::tempdir().unwrap();
    let error = runner
        .run_command(&["true".into()], dir.path(), Duration::from_secs(5))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("control channel is disconnected"),
        "{error}"
    );

    assert_eq!(server.push(Vec::new()).unwrap(), 2);
    wait_until(|| runner.control_connected(), "reconnect");
    wait_until(|| runner.control_version() == 2, "catch-up version");
    drop(client);
    drop(server);
}

#[test]
fn network_control_rejects_a_wrong_secret_and_fails_closed() {
    let server = ControlServer::bind("127.0.0.1:0", "right").unwrap();
    let (runner, client) = NetworkControlClient::attach(
        RemoteTestRunner::new(vec!["true".into()]),
        server.addr(),
        "runner-1",
        "wrong",
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(!runner.control_connected());
    let dir = tempfile::tempdir().unwrap();
    let error = runner
        .run_command(&["true".into()], dir.path(), Duration::from_secs(5))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("control channel is disconnected"),
        "{error}"
    );
    drop(client);
    drop(server);
}

#[test]
fn network_control_stop_fails_closed() {
    let server = ControlServer::bind("127.0.0.1:0", "secret").unwrap();
    let (runner, client) = NetworkControlClient::attach(
        RemoteTestRunner::new(vec!["true".into()]),
        server.addr(),
        "runner-1",
        "secret",
    )
    .unwrap();
    wait_until(|| runner.control_connected(), "initial connection");
    server.stop();
    wait_until(|| !runner.control_connected(), "server stop");
    let dir = tempfile::tempdir().unwrap();
    let error = runner
        .run_command(&["true".into()], dir.path(), Duration::from_secs(5))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("control channel is disconnected"),
        "{error}"
    );
    drop(client);
}
