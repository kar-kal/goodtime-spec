use gts_app::App;
use gts_model::{ActorIdentity, ActorRole, EventBody, Profile, RunKind};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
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
