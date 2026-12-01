use gts_kernel::{App, NewTest, PolicyKey};
use gts_model::{ActorIdentity, ActorRole, EventBody, Profile, RunKind, RunnerKind};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn setup() -> (tempfile::TempDir, App, ActorIdentity) {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("tests")).unwrap();
    fs::write(
        dir.path().join("tests/custom.py"),
        "# custom runner
",
    )
    .unwrap();
    let app = App::open(dir.path());
    app.init("demo", RunKind::Code, Profile::Standard).unwrap();
    let meta = actor(ActorRole::Meta, "meta-1");
    app.add_requirement(&meta, "System SHALL work", "P1")
        .unwrap();
    (dir, app, meta)
}

fn test(runner: RunnerKind, file: Option<&str>, external: bool, argv: Vec<String>) -> NewTest {
    NewTest {
        text: "test".into(),
        node: None,
        verifies: vec!["FR-001".into()],
        scenarios: vec![],
        runner,
        file: file.map(str::to_string),
        selector: None,
        external,
        custom_argv: argv,
        timeout_secs: gts_model::DEFAULT_TEST_TIMEOUT_SECS,
    }
}

#[test]
fn custom_and_external_are_denied_by_default() {
    let (_dir, app, meta) = setup();
    let custom = app
        .add_test(
            &meta,
            test(
                RunnerKind::Custom,
                Some("tests/custom.py"),
                false,
                vec!["python3".into(), "tests/custom.py".into()],
            ),
        )
        .unwrap_err();
    assert!(custom.to_string().contains("custom runner is not allowed"));
    let external = app
        .add_test(&meta, test(RunnerKind::Unittest, None, true, vec![]))
        .unwrap_err();
    assert!(
        external
            .to_string()
            .contains("external test is not allowed")
    );
    assert!(app.snapshot().unwrap().graph.tests.is_empty());
}

#[test]
fn meta_can_enable_custom_runner_and_status_exposes_policy() {
    let (_dir, app, meta) = setup();
    let policy = app
        .set_policy(&meta, PolicyKey::AllowCustomRunner, true)
        .unwrap();
    assert!(policy.allow_custom_runner);
    app.add_test(
        &meta,
        test(
            RunnerKind::Custom,
            Some("tests/custom.py"),
            false,
            vec!["python3".into(), "tests/custom.py".into()],
        ),
    )
    .unwrap();
    let status = app.status().unwrap();
    assert_eq!(status["policy"]["allow_custom_runner"], true);
    assert_eq!(status["policy"]["allow_external_tests"], false);
    assert_eq!(status["policy"]["require_test_file"], true);
}

#[test]
fn policy_change_and_its_audit_fact_commit_together() {
    let (_dir, app, meta) = setup();
    let before = app.snapshot().unwrap().events.events.len();
    app.set_operation_id(Some("policy-1".into()));
    app.set_policy(&meta, PolicyKey::AllowCustomRunner, true)
        .unwrap();
    let snapshot = app.snapshot().unwrap();
    let policy_changes = snapshot
        .events
        .events
        .iter()
        .filter(|event| matches!(event.body, EventBody::PolicyChanged { .. }))
        .count();
    assert_eq!(policy_changes, 1);
    assert_eq!(snapshot.events.events.len(), before + 2);
    assert_eq!(
        snapshot
            .events
            .events
            .iter()
            .filter(|event| event.operation_id.as_deref() == Some("policy-1"))
            .count(),
        2
    );
    assert!(snapshot.graph.policy.allow_custom_runner);
}

#[test]
fn object_and_review_cannot_change_policy() {
    let (_dir, app, _meta) = setup();
    for role in [ActorRole::Object, ActorRole::Review] {
        let error = app
            .set_policy(&actor(role, "actor-1"), PolicyKey::AllowCustomRunner, true)
            .unwrap_err();
        assert!(error.to_string().contains("cannot"));
    }
}

#[test]
fn disabling_permission_with_existing_binding_is_atomic() {
    let (_dir, app, meta) = setup();
    app.set_policy(&meta, PolicyKey::AllowCustomRunner, true)
        .unwrap();
    app.add_test(
        &meta,
        test(
            RunnerKind::Custom,
            Some("tests/custom.py"),
            false,
            vec!["python3".into(), "tests/custom.py".into()],
        ),
    )
    .unwrap();
    let before = app.snapshot().unwrap();
    let error = app
        .set_policy(&meta, PolicyKey::AllowCustomRunner, false)
        .unwrap_err();
    assert!(error.to_string().contains("custom runner is not allowed"));
    let after = app.snapshot().unwrap();
    assert_eq!(after.graph, before.graph);
    assert_eq!(after.events, before.events);
}

#[test]
fn require_test_file_can_be_disabled_explicitly() {
    let (_dir, app, meta) = setup();
    app.set_policy(&meta, PolicyKey::RequireTestFile, false)
        .unwrap();
    app.add_test(&meta, test(RunnerKind::Unittest, None, false, vec![]))
        .unwrap();
    assert!(app.snapshot().unwrap().graph.tests[0].file.is_none());
}

#[test]
fn external_tests_require_explicit_opt_in() {
    let (_dir, app, meta) = setup();
    app.set_policy(&meta, PolicyKey::AllowExternalTests, true)
        .unwrap();
    app.add_test(&meta, test(RunnerKind::Unittest, None, true, vec![]))
        .unwrap();
    assert!(app.snapshot().unwrap().graph.tests[0].external);
}
