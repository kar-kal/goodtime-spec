use gts_kernel::{App, NewTest};
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind, RunnerKind};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn python_available() -> bool {
    std::process::Command::new("python3")
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[test]
fn only_meta_or_operator_can_change_scope_and_status_exposes_it() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    app.init("demo", RunKind::Code, Profile::Standard).unwrap();
    for role in [ActorRole::Object, ActorRole::Review] {
        assert!(
            app.update_scope(
                &actor(role, "actor-1"),
                Some(vec!["*.py".into()]),
                None,
                None,
            )
            .is_err()
        );
    }
    let scope = app
        .update_scope(
            &actor(ActorRole::Meta, "meta-1"),
            Some(vec!["*.py".into()]),
            Some(vec!["vendor/**".into()]),
            Some(vec!["dist/generated.py".into()]),
        )
        .unwrap();
    assert_eq!(scope.include, vec!["*.py"]);
    let status = app.status().unwrap();
    assert_eq!(status["scope"]["include"][0], "*.py");
    assert_eq!(status["scope"]["exclude"][0], "vendor/**");
    assert_eq!(status["scope"]["reinclude"][0], "dist/generated.py");
}

#[test]
fn scope_change_that_removes_a_file_stales_observations() {
    if !python_available() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    app.init("demo", RunKind::Code, Profile::Standard).unwrap();
    app.add_requirement(&meta, "System SHALL return one", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "What?", "One")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "input", "called", "one")
        .unwrap();
    app.add_node(
        &meta,
        "Implement value",
        vec!["FR-001".into()],
        Some("app.py".into()),
        vec![],
    )
    .unwrap();
    fs::create_dir_all(root.join("tests")).unwrap();
    fs::write(
        root.join("tests/test_value.py"),
        "import unittest\nfrom app import value\nclass T(unittest.TestCase):\n    def test_value(self):\n        self.assertEqual(value(), 1)\n",
    )
    .unwrap();
    fs::write(root.join("notes.txt"), "included by default").unwrap();
    app.add_test(
        &meta,
        NewTest {
            text: "value test".into(),
            node: Some("N-001".into()),
            verifies: vec!["FR-001".into()],
            scenarios: vec!["FR-001-S01".into()],
            runner: RunnerKind::Unittest,
            file: Some("tests/test_value.py".into()),
            selector: None,
            external: false,
            custom_argv: vec![],
            timeout_secs: gts_model::DEFAULT_TEST_TIMEOUT_SECS,
        },
    )
    .unwrap();
    app.red(&review, "TEST-001").unwrap();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    fs::write(root.join("app.py"), "def value():\n    return 1\n").unwrap();
    let (_, observation) = app.observe(&review, "TEST-001").unwrap();
    assert_eq!(observation.exit_code, 0);
    assert!(observation.dirty.contains_key("notes.txt"));

    app.update_scope(&meta, Some(vec!["*.py".into()]), Some(vec![]), Some(vec![]))
        .unwrap();
    let report = app.check().unwrap();
    assert!(
        report
            .failures
            .iter()
            .any(|item| item.rule == "R14" && item.detail.contains("stale"))
    );
}
