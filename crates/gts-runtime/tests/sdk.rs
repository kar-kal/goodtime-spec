use gts_broker::{CAP_APP_COMMANDS, CAP_HOST_WORKERS};
use gts_kernel::{App, WorkerGrantRequest};
use gts_model::{ActorIdentity, ActorRole, EventBody, Profile, RunKind};
#[cfg(unix)]
use gts_runtime::Runtime;
#[cfg(unix)]
use gts_runtime::sdk::FrameTransport;
use gts_runtime::sdk::{Client, InProcessTransport, SdkError};

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[test]
fn sdk_drives_worker_management_and_audit() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let mut client = Client::new(
        InProcessTransport::new(app),
        actor(ActorRole::Meta, "meta-1"),
    );
    client
        .initialize(&[CAP_APP_COMMANDS, CAP_HOST_WORKERS])
        .unwrap();
    let graph = client
        .init("sdk", RunKind::Docs, Profile::Standard)
        .unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let grant = client
        .worker_enroll(WorkerGrantRequest {
            principal: "worker@example".into(),
            worker_public_key: worker.public_pem.clone(),
            actions: vec!["command".into()],
            run_id: None,
            node: None,
            ttl_seconds: 3600,
        })
        .unwrap();
    assert_eq!(grant.claim.principal, "worker@example");
    assert_eq!(grant.claim.actions, vec!["command"]);

    let registry = client.worker_registry().unwrap();
    assert_eq!(registry.run, graph.run.id);
    assert_eq!(registry.workers.len(), 1);
    assert_eq!(registry.workers[0].status, "active");
    assert_eq!(registry.active_grants.len(), 1);

    let audit = client.audit().unwrap();
    assert_eq!(audit.run, graph.run.id);
    assert!(
        audit
            .events
            .iter()
            .any(|event| event.kind == "worker_enrolled")
    );
    assert!(audit.actors.contains_key("meta:meta-1"));

    let revoked = client
        .worker_revoke(&grant.claim.grant_id, "sdk revocation")
        .unwrap();
    assert!(matches!(revoked.body, EventBody::WorkerRevoked { .. }));
    let registry = client.worker_registry().unwrap();
    assert_eq!(registry.workers[0].status, "revoked");
    assert!(registry.active_grants.is_empty());

    let rotated = client.rotate_authority().unwrap();
    assert!(matches!(
        rotated.body,
        EventBody::AuthorityKeyRotated { .. }
    ));
}

#[test]
fn sdk_requires_the_worker_management_capability() {
    let dir = tempfile::tempdir().unwrap();
    let mut client = Client::new(
        InProcessTransport::new(App::open(dir.path())),
        actor(ActorRole::Meta, "meta-1"),
    );
    client.initialize(&[CAP_APP_COMMANDS]).unwrap();
    client
        .init("sdk", RunKind::Docs, Profile::Standard)
        .unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let error = client
        .worker_enroll(WorkerGrantRequest {
            principal: "worker@example".into(),
            worker_public_key: worker.public_pem,
            actions: vec!["command".into()],
            run_id: None,
            node: None,
            ttl_seconds: 3600,
        })
        .unwrap_err();
    assert!(
        matches!(&error, SdkError::Rpc { code: -32003, .. }),
        "{error}"
    );
    assert!(error.to_string().contains(CAP_HOST_WORKERS), "{error}");
}

#[cfg(unix)]
#[test]
fn sdk_speaks_the_host_protocol_over_a_socket() {
    use std::io::BufReader;
    use std::os::unix::net::UnixStream;
    let dir = tempfile::tempdir().unwrap();
    let (server, client) = UnixStream::pair().unwrap();
    let reader = BufReader::new(server.try_clone().unwrap());
    let root = dir.path().to_path_buf();
    let handle = std::thread::spawn(move || {
        Runtime::open(root)
            .unwrap()
            .serve_plugin_host(reader, server)
            .unwrap();
    });
    let transport = FrameTransport::new(BufReader::new(client.try_clone().unwrap()), client);
    let mut sdk = Client::new(transport, actor(ActorRole::Meta, "meta-1"));
    sdk.initialize(&[CAP_APP_COMMANDS, CAP_HOST_WORKERS])
        .unwrap();
    let graph = sdk
        .init("socket sdk", RunKind::Docs, Profile::Standard)
        .unwrap();
    let worker = gts_identity::generate_keys().unwrap();
    let grant = sdk
        .worker_enroll(WorkerGrantRequest {
            principal: "socket-worker@example".into(),
            worker_public_key: worker.public_pem,
            actions: vec!["command".into()],
            run_id: None,
            node: None,
            ttl_seconds: 3600,
        })
        .unwrap();
    assert_eq!(grant.claim.principal, "socket-worker@example");
    let registry = sdk.worker_registry().unwrap();
    assert_eq!(registry.run, graph.run.id);
    assert_eq!(registry.active_grants.len(), 1);
    drop(sdk);
    handle.join().unwrap();
}
