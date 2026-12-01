use gts_kernel::App;
use gts_model::{ActorIdentity, ActorRole, EventBody, Profile, RunKind};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[test]
fn approved_gate_cannot_execute_an_effect_for_another_node() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let operator = actor(ActorRole::Operator, "operator-1");

    app.init("cross-node op", RunKind::Operation, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Effects SHALL be gate-bound", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Which gate?", "The node's own gate")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "prepared", "approved", "executed")
        .unwrap();
    app.add_node(&meta, "First node", vec!["FR-001".into()], None, vec![])
        .unwrap();
    app.add_node(&meta, "Second node", vec!["FR-001".into()], None, vec![])
        .unwrap();
    app.add_gate(&meta, "N-001", "approval", "Approve only the first node")
        .unwrap();
    app.approve(&operator, "G-001", "operator-1").unwrap();

    let plan = app
        .prepare_effect(
            &object,
            "N-002",
            vec!["sh".into(), "-c".into(), "true".into()],
            "noop",
            600,
        )
        .unwrap();
    let error = app
        .execute_effect(&operator, &plan.id, &plan.effect_sha256, "G-001")
        .unwrap_err();
    assert!(
        error.to_string().contains("node"),
        "unexpected error: {error}"
    );
    assert!(
        !app.snapshot()
            .unwrap()
            .events
            .events
            .iter()
            .any(|event| matches!(event.body, EventBody::EffectExecuted { .. }))
    );
}

#[test]
fn effect_execution_is_bounded_by_its_declared_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let operator = actor(ActorRole::Operator, "operator-1");

    app.init("bounded op", RunKind::Operation, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Effects SHALL be bounded", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "How long?", "One second")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "prepared", "approved", "bounded")
        .unwrap();
    app.add_node(&meta, "Run", vec!["FR-001".into()], None, vec![])
        .unwrap();
    app.add_gate(&meta, "N-001", "approval", "Approve bounded effect")
        .unwrap();
    app.approve(&operator, "G-001", "operator-1").unwrap();
    let plan = app
        .prepare_effect(
            &object,
            "N-001",
            vec!["sh".into(), "-c".into(), "sleep 5".into()],
            "noop",
            1,
        )
        .unwrap();
    let error = app
        .execute_effect(&operator, &plan.id, &plan.effect_sha256, "G-001")
        .unwrap_err();
    assert!(
        error.to_string().contains("timed out"),
        "unexpected error: {error}"
    );
    assert!(
        !app.snapshot()
            .unwrap()
            .events
            .events
            .iter()
            .any(|event| matches!(event.body, EventBody::EffectExecuted { .. }))
    );
}

#[test]
fn effect_proxy_binds_digest_gate_role_and_single_use_execution() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let operator = actor(ActorRole::Operator, "operator-1");

    app.init("proxy op", RunKind::Operation, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Side effect SHALL be proxy-gated", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Action?", "Create marker file")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "prepared", "approved", "executed once")
        .unwrap();
    app.add_node(
        &meta,
        "Run gated effect",
        vec!["FR-001".into()],
        Some("applied.txt".into()),
        vec![],
    )
    .unwrap();
    app.add_gate(&meta, "N-001", "approval", "Approve proxy effect")
        .unwrap();

    // Object prepares the effect plan.
    let plan = app
        .prepare_effect(
            &object,
            "N-001",
            vec![
                "sh".into(),
                "-c".into(),
                "printf 'applied' > applied.txt".into(),
            ],
            "rm -f applied.txt",
            600,
        )
        .unwrap();
    assert_eq!(plan.id, "EFF-001");
    assert!(!dir.path().join("applied.txt").exists());

    // Object cannot execute the prepared effect.
    let denied = app
        .execute_effect(&object, &plan.id, &plan.effect_sha256, "G-001")
        .unwrap_err();
    assert!(denied.to_string().contains("cannot executeeffect"));
    assert!(!dir.path().join("applied.txt").exists());

    // Unapproved gate fails closed.
    assert!(
        app.execute_effect(&operator, &plan.id, &plan.effect_sha256, "G-001")
            .is_err()
    );
    assert!(!dir.path().join("applied.txt").exists());

    // Approve gate, then test digest mismatch fails closed.
    app.approve(&operator, "G-001", "operator-1").unwrap();
    assert!(
        app.execute_effect(&operator, &plan.id, "0000bad", "G-001")
            .is_err()
    );
    assert!(!dir.path().join("applied.txt").exists());

    // Exact digest + approved gate executes once and records receipt.
    let exec = app
        .execute_effect(&operator, &plan.id, &plan.effect_sha256, "G-001")
        .unwrap();
    assert_eq!(exec.exit_code, 0);
    assert_eq!(
        fs::read_to_string(dir.path().join("applied.txt")).unwrap(),
        "applied"
    );

    // Replay of the same effect_id fails closed (single-use).
    assert!(
        app.execute_effect(&operator, &plan.id, &plan.effect_sha256, "G-001")
            .is_err()
    );

    let snap = app.snapshot().unwrap();
    assert!(snap.events.events.iter().any(|event| matches!(
        &event.body,
        EventBody::EffectExecuted {
            id,
            effect_sha256,
            gate,
            exit_code: 0,
            ..
        } if id == "EFF-001" && effect_sha256 == &plan.effect_sha256 && gate == "G-001"
    )));
}
