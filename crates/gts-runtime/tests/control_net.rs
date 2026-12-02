use gts_kernel::TestRunner;
use gts_runtime::control_net::{
    ControlServer, NetworkControlClient, TlsClientOptions, TlsServerOptions,
};
use gts_runtime::worker::RemoteTestRunner;
use rcgen::{
    BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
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

struct TestPki {
    ca: String,
    server_cert: String,
    server_key: String,
    client_cert: String,
    client_key: String,
}

fn test_pki() -> TestPki {
    let mut ca_params = CertificateParams::new(Vec::new()).unwrap();
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca_params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    let ca_key = KeyPair::generate().unwrap();
    let ca_cert = ca_params.self_signed(&ca_key).unwrap();
    let ca_issuer = Issuer::new(ca_params, ca_key);

    let mut server_params = CertificateParams::new(vec!["localhost".into()]).unwrap();
    server_params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let server_key = KeyPair::generate().unwrap();
    let server_cert = server_params.signed_by(&server_key, &ca_issuer).unwrap();

    let mut client_params = CertificateParams::new(Vec::new()).unwrap();
    client_params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
    let client_key = KeyPair::generate().unwrap();
    let client_cert = client_params.signed_by(&client_key, &ca_issuer).unwrap();

    TestPki {
        ca: ca_cert.pem(),
        server_cert: server_cert.pem(),
        server_key: server_key.serialize_pem(),
        client_cert: client_cert.pem(),
        client_key: client_key.serialize_pem(),
    }
}

#[test]
fn network_control_tls_pushes_versions_with_mutual_auth() {
    let pki = test_pki();
    let server = ControlServer::bind_tls(
        "127.0.0.1:0",
        "secret",
        TlsServerOptions {
            cert_pem: pki.server_cert.clone().into_bytes(),
            key_pem: pki.server_key.clone().into_bytes(),
            client_ca_pem: Some(pki.ca.clone().into_bytes()),
        },
    )
    .unwrap();
    let (runner, client) = NetworkControlClient::attach_tls(
        RemoteTestRunner::new(vec!["true".into()]),
        server.addr(),
        "runner-tls",
        "secret",
        TlsClientOptions {
            ca_pem: pki.ca.clone().into_bytes(),
            client_cert_pem: Some(pki.client_cert.clone().into_bytes()),
            client_key_pem: Some(pki.client_key.clone().into_bytes()),
            server_name: "localhost".into(),
        },
    )
    .unwrap();
    wait_until(|| runner.control_connected(), "tls connection");
    assert_eq!(server.push(vec![grant()]).unwrap(), 1);
    wait_until(|| runner.control_version() == 1, "tls version");
    drop(client);
    drop(server);
}

#[test]
fn network_control_tls_rejects_a_client_without_a_certificate() {
    let pki = test_pki();
    let server = ControlServer::bind_tls(
        "127.0.0.1:0",
        "secret",
        TlsServerOptions {
            cert_pem: pki.server_cert.clone().into_bytes(),
            key_pem: pki.server_key.clone().into_bytes(),
            client_ca_pem: Some(pki.ca.clone().into_bytes()),
        },
    )
    .unwrap();
    let (runner, client) = NetworkControlClient::attach_tls(
        RemoteTestRunner::new(vec!["true".into()]),
        server.addr(),
        "runner-no-cert",
        "secret",
        TlsClientOptions {
            ca_pem: pki.ca.clone().into_bytes(),
            client_cert_pem: None,
            client_key_pem: None,
            server_name: "localhost".into(),
        },
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(500));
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
