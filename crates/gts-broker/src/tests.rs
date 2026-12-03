use super::*;
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn setup() -> (tempfile::TempDir, Broker) {
    setup_profile(Profile::Standard)
}

fn setup_profile(profile: Profile) -> (tempfile::TempDir, Broker) {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    app.init("demo", RunKind::Docs, profile).unwrap();
    let meta = actor(ActorRole::Meta, "meta-1");
    app.add_requirement(&meta, "The docs SHALL exist", "P1")
        .unwrap();
    app.add_node(
        &meta,
        "Write docs",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    fs::write(dir.path().join("GUIDE.md"), "# Guide\n").unwrap();
    (dir, Broker::new(app))
}

fn request(id: u64, method: &str, params: Value) -> Request {
    Request {
        jsonrpc: "2.0".into(),
        id,
        method: method.into(),
        params,
    }
}

fn init(broker: &mut Broker, caps: &[&str]) -> Response {
    broker.handle(request(
        1,
        "initialize",
        json!({"protocol": PROTOCOL_VERSION, "capabilities": caps}),
    ))
}

#[test]
fn session_lifecycle_requires_negotiated_capability() {
    let (_dir, mut broker) = setup();
    assert!(init(&mut broker, &[]).error.is_none());
    let response = broker.handle(request(
        2,
        "spawn",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "session":"worker-1","node":"N-001","parent":"meta-1"
        }),
    ));
    assert_eq!(response.error.unwrap().code, -32003);
    broker.handle(request(
        3,
        "initialize",
        json!({"protocol": PROTOCOL_VERSION, "capabilities": [CAP_HOST_SESSIONS]}),
    ));
    let spawned = broker.handle(request(
        4,
        "spawn",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "session":"worker-1","node":"N-001","parent":"meta-1"
        }),
    ));
    assert!(spawned.error.is_none(), "{spawned:?}");
    assert_eq!(spawned.result.unwrap()["status"], "active");
}

#[test]
fn wrong_actor_and_operation_replay_are_enforced() {
    let (_dir, mut broker) = setup();
    init(&mut broker, &[CAP_HOST_SESSIONS]);
    let wrong = broker.handle(request(
        2,
        "spawn",
        json!({
            "actor": {"role":"object","session":"object-1"},
            "session":"worker-1","node":"N-001","parent":"meta-1","operation_id":"op-1"
        }),
    ));
    assert!(wrong.error.is_some());
    let params = json!({
        "actor": {"role":"meta","session":"meta-1"},
        "session":"worker-1","node":"N-001","parent":"meta-1","operation_id":"op-1"
    });
    let first = broker.handle(request(3, "spawn", params.clone()));
    let second = broker.handle(request(4, "spawn", params));
    assert_eq!(first.result, second.result);
    assert_eq!(second.id, 4);
}

#[test]
fn app_commands_delegate_policy_and_enforce_actor() {
    let (_dir, mut broker) = setup();
    broker.handle(request(
        1,
        "initialize",
        json!({"protocol": PROTOCOL_VERSION, "capabilities": [CAP_APP_COMMANDS]}),
    ));
    let invoked = broker.handle(request(
        2,
        "app.invoke",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "command": "requirement.add",
            "args": {"text":"System SHALL second", "priority":"P2"},
            "operation_id": "req-2"
        }),
    ));
    assert_eq!(invoked.result.unwrap()["id"], "FR-002");
    let wrong = broker.handle(request(
        3,
        "app.invoke",
        json!({
            "actor": {"role":"object","session":"object-1"},
            "command": "requirement.add",
            "args": {"text":"System SHALL forbidden"}
        }),
    ));
    assert!(wrong.error.is_some());
    let bounded = broker.handle(request(
        4,
        "app.invoke",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "command": "test.add",
            "args": {
                "text":"bounded test",
                "verifies":["FR-001"],
                "runner":"unittest",
                "file":"tests/test_demo.py",
                "timeout_secs":17
            }
        }),
    ));
    assert_eq!(bounded.result.unwrap()["timeout_secs"], 17);
}

#[test]
fn external_role_binding_and_evidence_capability_fail_closed() {
    let (_dir, mut broker) = setup();
    init(
        &mut broker,
        &[CAP_HOST_SESSIONS, CAP_APP_COMMANDS, CAP_APP_EVIDENCE],
    );
    let spawned = broker.handle(request(
        2,
        "spawn",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "role":"object",
            "session":"worker-1","node":"N-001","parent":"meta-1"
        }),
    ));
    assert!(spawned.error.is_none(), "{spawned:?}");
    let wrong_node = broker.handle(request(
        3,
        "app.invoke",
        json!({
            "actor":{"role":"object","session":"worker-1"},
            "command":"start","args":{"node":"N-999"}
        }),
    ));
    assert!(wrong_node.error.is_some());
    let self_review = broker.handle(request(
        4,
        "app.invoke",
        json!({
            "actor":{"role":"review","session":"worker-1"},
            "command":"review","args":{"node":"N-001","report":"reviews/N-001.md"}
        }),
    ));
    assert!(self_review.error.is_some());

    broker.handle(request(
        5,
        "initialize",
        json!({"protocol":PROTOCOL_VERSION,"capabilities":[CAP_HOST_SESSIONS,CAP_APP_COMMANDS]}),
    ));
    let evidence = broker.handle(request(
        6,
        "app.invoke",
        json!({
            "actor":{"role":"meta","session":"meta-1"},
            "command":"observe","args":{"test":"TEST-001"}
        }),
    ));
    assert_eq!(evidence.error.unwrap().code, -32003);
}

#[test]
fn completed_external_sessions_cannot_mutate_but_operation_replay_survives() {
    let (dir, mut broker) = setup();
    init(
        &mut broker,
        &[CAP_HOST_SESSIONS, CAP_APP_COMMANDS, CAP_APP_EVIDENCE],
    );
    broker.handle(request(
        2,
        "spawn",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "role":"object",
            "session":"worker-1","node":"N-001","parent":"meta-1"
        }),
    ));
    broker.handle(request(
        3,
        "app.invoke",
        json!({
            "actor":{"role":"object","session":"worker-1"},
            "command":"start","args":{"node":"N-001"},"operation_id":"start-1"
        }),
    ));
    let produce = json!({
        "actor":{"role":"object","session":"worker-1"},
        "command":"produce","args":{"node":"N-001"},"operation_id":"produce-1"
    });
    let produced = broker.handle(request(4, "app.invoke", produce.clone()));
    assert!(produced.error.is_none(), "{produced:?}");
    let replay = broker.handle(request(5, "app.invoke", produce));
    assert_eq!(produced.result, replay.result);
    let post_object = broker.handle(request(
        6,
        "app.invoke",
        json!({
            "actor":{"role":"object","session":"worker-1"},
            "command":"status",
            "args":{},
            "operation_id":"post-object-1"
        }),
    ));
    assert!(post_object.error.is_some());

    fs::create_dir_all(dir.path().join("reviews")).unwrap();
    fs::write(
        dir.path().join("reviews/N-001.md"),
        "节点: N-001\n结论: PASS\n",
    )
    .unwrap();
    broker.handle(request(
        7,
        "spawn",
        json!({
            "actor":{"role":"meta","session":"meta-1"},
            "role":"review",
            "session":"review-1","node":"N-001","parent":"meta-1"
        }),
    ));
    let review = json!({
        "actor":{"role":"review","session":"review-1"},
        "command":"review",
        "args":{"node":"N-001","verdict":"pass","report":"reviews/N-001.md"},
        "operation_id":"review-1"
    });
    let reviewed = broker.handle(request(8, "app.invoke", review.clone()));
    assert!(reviewed.error.is_none(), "{reviewed:?}");
    let replay = broker.handle(request(9, "app.invoke", review));
    assert_eq!(reviewed.result, replay.result);
    let post_review = broker.handle(request(
        10,
        "app.invoke",
        json!({
            "actor":{"role":"review","session":"review-1"},
            "command":"semantic.exempt",
            "args":{"frs":["FR-001"],"reason":"forbidden","owner":"review-1"},
            "operation_id":"post-review-1"
        }),
    ));
    assert!(post_review.error.is_some());
}

#[test]
fn cycle_renew_requires_operator_or_meta_and_a_closed_run() {
    let (_dir, mut broker) = setup();
    init(&mut broker, &[CAP_APP_COMMANDS]);
    let active = broker.handle(request(
        2,
        "app.invoke",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "command":"cycle.renewal.challenge",
            "args":{"name":"next","kind":"docs","profile":"standard"}
        }),
    ));
    assert!(active.error.is_some());
    broker
        .app
        .cycle_close(&actor(ActorRole::Operator, "operator-1"), "complete")
        .unwrap();
    let wrong = broker.handle(request(
        3,
        "app.invoke",
        json!({
            "actor": {"role":"object","session":"object-1"},
            "command":"cycle.renewal.challenge",
            "args":{"name":"next","kind":"docs","profile":"standard"}
        }),
    ));
    assert!(wrong.error.is_some());
    let challenge = broker.handle(request(
        4,
        "app.invoke",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "command":"cycle.renewal.challenge",
            "args":{"name":"next","kind":"docs","profile":"standard"}
        }),
    ));
    assert!(challenge.error.is_none(), "{challenge:?}");
    let challenge = challenge.result.unwrap();
    let renewed = broker.handle(request(
        5,
        "app.invoke",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "command":"cycle.renew",
            "args":{
                "name":"next","kind":"docs","profile":"standard",
                "capability":challenge["token"],"details":challenge["details"]
            }
        }),
    ));
    assert_eq!(renewed.result.unwrap()["run"]["id"], "002-next");
}

#[test]
fn protocol_mismatch_and_unknown_method_fail_closed() {
    let (_dir, mut broker) = setup();
    let mismatch = broker.handle(request(
        1,
        "initialize",
        json!({"protocol":"bad","capabilities":[]}),
    ));
    assert_eq!(mismatch.error.unwrap().code, -32001);
    broker.handle(request(
        2,
        "initialize",
        json!({"protocol": PROTOCOL_VERSION, "capabilities": []}),
    ));
    let unknown = broker.handle(request(3, "unknown", json!({})));
    assert_eq!(unknown.error.unwrap().code, -32601);
}

#[test]
fn worktree_spawn_fails_closed_without_negotiated_capability() {
    let (_dir, mut broker) = setup();
    init(&mut broker, &[CAP_HOST_SESSIONS]);
    let denied = broker.handle(request(
        2,
        "spawn",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "session": "object-1",
            "node": "N-001",
            "parent": "meta-1",
            "worktree": "/tmp/wt-n1"
        }),
    ));
    assert_eq!(denied.error.unwrap().code, -32003);
}

#[test]
fn broker_capability_issue_and_revoke_enforce_negotiation_and_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open_with_durable_grants(dir.path()).unwrap();
    let meta = actor(ActorRole::Meta, "meta-1");
    app.init("demo", RunKind::Docs, Profile::Standard).unwrap();
    app.add_requirement(&meta, "Guide SHALL exist", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Format?", "Markdown")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "written", "reviewed", "ok")
        .unwrap();
    app.add_node(&meta, "Write", vec!["FR-001".into()], None, vec![])
        .unwrap();

    let mut broker = Broker::new(app);
    init(&mut broker, &[CAP_HOST_SESSIONS]);
    let denied = broker.handle(request(
        2,
        "capability.issue",
        json!({
            "actor": {"role":"review","session":"review-1"},
            "kind": "review",
            "node": "N-001",
            "round": 1,
            "operation": "review",
            "scope": "node:N-001",
            "ttl_secs": 60
        }),
    ));
    assert_eq!(denied.error.unwrap().code, -32003);

    // Re-initialize with CAP_HOST_CAPABILITIES.
    let mut broker = Broker::new(App::open_with_durable_grants(dir.path()).unwrap());
    init(&mut broker, &[CAP_HOST_CAPABILITIES]);
    let issued = broker.handle(request(
        2,
        "capability.issue",
        json!({
            "actor": {"role":"review","session":"review-1"},
            "kind": "review",
            "node": "N-001",
            "round": 1,
            "operation": "review",
            "scope": "node:N-001",
            "ttl_secs": 60
        }),
    ));
    assert!(issued.error.is_none(), "{issued:?}");
    let token = issued.result.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();

    let revoked = broker.handle(request(3, "capability.revoke", json!({ "token": token })));
    assert!(revoked.error.is_none(), "{revoked:?}");
}

#[test]
fn sandbox_and_collector_delegation_fail_closed_and_routes_succeed() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let operator = actor(ActorRole::Operator, "operator-1");
    app.init("op", RunKind::Operation, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Op SHALL be gated", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "What?", "Marker")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "prepared", "approved", "executed")
        .unwrap();
    app.add_node(&meta, "Run op", vec!["FR-001".into()], None, vec![])
        .unwrap();
    app.add_gate(&meta, "N-001", "approval", "Approve op")
        .unwrap();
    app.approve(&operator, "G-001", "operator-1").unwrap();
    std::fs::write(dir.path().join("preflight.json"), r#"{"ok":true}"#).unwrap();

    let mut broker = Broker::new(app);
    init(&mut broker, &[CAP_APP_COMMANDS]);

    // Delegated collector fails closed without CAP_HOST_COLLECTOR.
    let denied_collect = broker.handle(request(
            2,
            "app.invoke",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "command": "snapshot",
                "args": {"node":"N-001","file":"preflight.json","summary":"preflight","collector_delegated":true}
            }),
        ));
    assert_eq!(denied_collect.error.unwrap().code, -32003);

    // Prepare effect works with CAP_APP_COMMANDS.
    let prep = broker.handle(request(
        3,
        "app.invoke",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "command": "effect.prepare",
            "args": {"node":"N-001","argv":["sh","-c","true"],"rollback":"noop"}
        }),
    ));
    assert!(prep.error.is_none(), "{prep:?}");
    let prep_res = prep.result.unwrap();
    let eff_id = prep_res["id"].as_str().unwrap().to_string();
    let digest = prep_res["effect_sha256"].as_str().unwrap().to_string();

    // Delegated sandbox fails closed without CAP_HOST_SANDBOX.
    let denied_sandbox = broker.handle(request(
        4,
        "app.invoke",
        json!({
            "actor": {"role":"operator","session":"operator-1"},
            "command": "effect.execute",
            "args": {"id": eff_id, "digest": digest, "gate":"G-001", "sandbox_delegated":true}
        }),
    ));
    assert_eq!(denied_sandbox.error.unwrap().code, -32003);

    // With CAP_HOST_SANDBOX + CAP_HOST_COLLECTOR negotiated, both succeed.
    let mut broker = Broker::new(App::open(dir.path()));
    init(
        &mut broker,
        &[CAP_APP_COMMANDS, CAP_HOST_SANDBOX, CAP_HOST_COLLECTOR],
    );
    let snap = broker.handle(request(
            2,
            "app.invoke",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "command": "snapshot",
                "args": {"node":"N-001","file":"preflight.json","summary":"preflight","collector_delegated":true}
            }),
        ));
    assert!(snap.error.is_none(), "{snap:?}");
    let exec = broker.handle(request(
        3,
        "app.invoke",
        json!({
            "actor": {"role":"operator","session":"operator-1"},
            "command": "effect.execute",
            "args": {"id": eff_id, "digest": digest, "gate":"G-001", "sandbox_delegated":true}
        }),
    ));
    assert!(exec.error.is_none(), "{exec:?}");
    let proof = broker.handle(request(
        4,
        "app.invoke",
        json!({
            "actor": {"role":"meta","session":"meta-1"},
            "command": "report.proof",
            "args": {}
        }),
    ));
    assert!(proof.error.is_none(), "{proof:?}");
    assert_eq!(proof.result.unwrap()["effects"][0]["id"], "EFF-001");
}

#[test]
fn strict_broker_start_requires_a_signed_work_lease() {
    let (_dir, mut broker) = setup_profile(Profile::Strict);
    init(&mut broker, &[CAP_HOST_SESSIONS, CAP_APP_COMMANDS]);
    let worker = gts_identity::generate_keys().unwrap();
    let issued = broker.handle(request(
        2,
        "app.invoke",
        json!({
            "actor": {"role": "meta", "session": "meta-1"},
            "command": "lease.issue",
            "args": {
                "node": "N-001",
                "worker": "worker@example",
                "worker_session": "worker-1",
                "worker_key": worker.public_pem,
                "actions": ["start", "produce"],
                "ttl_seconds": 3600
            }
        }),
    ));
    assert!(issued.error.is_none(), "{issued:?}");
    let lease: gts_kernel::WorkLease = serde_json::from_value(issued.result.unwrap()).unwrap();

    let spawned = broker.handle(request(
        3,
        "spawn",
        json!({
            "actor": {"role": "meta", "session": "meta-1"},
            "role": "object",
            "session": "worker-1",
            "node": "N-001",
            "parent": "meta-1"
        }),
    ));
    assert!(spawned.error.is_none(), "{spawned:?}");

    let unsigned = broker.handle(request(
        4,
        "app.invoke",
        json!({
            "actor": {"role": "object", "session": "worker-1"},
            "command": "start",
            "args": {"node": "N-001"}
        }),
    ));
    assert!(
        unsigned
            .error
            .unwrap()
            .message
            .contains("strict start requires a signed work lease")
    );

    let signing = gts_identity::signing_key_from_pem(&worker.private_pem).unwrap();
    let proof = gts_identity::sign_work_lease_use(&signing, &lease, &gts_model::now()).unwrap();
    let started = broker.handle(request(
        5,
        "app.invoke",
        json!({
            "actor": {"role": "object", "session": "worker-1"},
            "command": "start",
            "args": {
                "node": "N-001",
                "lease": lease,
                "lease_use": proof
            }
        }),
    ));
    assert!(started.error.is_none(), "{started:?}");
    let produced = broker.handle(request(
        6,
        "app.invoke",
        json!({
            "actor": {"role": "object", "session": "worker-1"},
            "command": "produce",
            "args": {"node": "N-001"}
        }),
    ));
    assert!(produced.error.is_none(), "{produced:?}");

    let rotated = broker.handle(request(
        7,
        "app.invoke",
        json!({
            "actor": {"role": "meta", "session": "meta-1"},
            "command": "lease.rotate",
            "args": {}
        }),
    ));
    assert!(rotated.error.is_none(), "{rotated:?}");

    let revoked = broker.handle(request(
        8,
        "app.invoke",
        json!({
            "actor": {"role": "meta", "session": "meta-1"},
            "command": "lease.revoke",
            "args": {"lease": lease, "reason": "work complete"}
        }),
    ));
    assert!(revoked.error.is_none(), "{revoked:?}");
}
