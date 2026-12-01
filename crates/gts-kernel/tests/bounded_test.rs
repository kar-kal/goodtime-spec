#![cfg(unix)]

use gts_kernel::{App, NewTest, PolicyKey};
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind, RunnerKind};

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[cfg(unix)]
#[test]
fn timed_out_test_commits_no_observation_or_red_event() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    let meta = actor(ActorRole::Meta, "meta-1");
    let review = actor(ActorRole::Review, "review-1");
    app.init("bounded", RunKind::Code, Profile::Standard)
        .unwrap();
    app.set_policy(&meta, PolicyKey::AllowCustomRunner, true)
        .unwrap();
    app.set_policy(&meta, PolicyKey::RequireTestFile, false)
        .unwrap();
    app.add_requirement(&meta, "Tests SHALL be bounded", "P1")
        .unwrap();
    app.add_node(&meta, "Bound tests", vec!["FR-001".into()], None, vec![])
        .unwrap();
    app.add_test(
        &meta,
        NewTest {
            text: "hung test".into(),
            node: Some("N-001".into()),
            verifies: vec!["FR-001".into()],
            scenarios: vec![],
            runner: RunnerKind::Custom,
            file: None,
            selector: None,
            external: false,
            custom_argv: vec!["sh".into(), "-c".into(), "sleep 5 &".into()],
            timeout_secs: 1,
        },
    )
    .unwrap();
    let before = app.snapshot().unwrap().events.events.len();
    let observe = app.observe(&review, "TEST-001").unwrap_err();
    assert!(observe.to_string().contains("timed out"));
    assert_eq!(app.snapshot().unwrap().events.events.len(), before);
    let red = app.red(&review, "TEST-001").unwrap_err();
    assert!(red.to_string().contains("timed out"));
    assert_eq!(app.snapshot().unwrap().events.events.len(), before);

    app.add_test(
        &meta,
        NewTest {
            text: "large stdout".into(),
            node: Some("N-001".into()),
            verifies: vec!["FR-001".into()],
            scenarios: vec![],
            runner: RunnerKind::Custom,
            file: None,
            selector: None,
            external: false,
            custom_argv: vec![
                "python3".into(),
                "-c".into(),
                "import os; os.ftruncate(1, 16 * 1024**3)".into(),
            ],
            timeout_secs: 1,
        },
    )
    .unwrap();
    let before = app.snapshot().unwrap().events.events.len();
    let observe = app.observe(&review, "TEST-002").unwrap_err();
    assert!(observe.to_string().contains("output exceeded"));
    assert_eq!(app.snapshot().unwrap().events.events.len(), before);

    app.add_test(
        &meta,
        NewTest {
            text: "large stderr".into(),
            node: Some("N-001".into()),
            verifies: vec!["FR-001".into()],
            scenarios: vec![],
            runner: RunnerKind::Custom,
            file: None,
            selector: None,
            external: false,
            custom_argv: vec![
                "sh".into(),
                "-c".into(),
                "python3 -c 'import os; os.ftruncate(2, 16 * 1024**3)'; exit 1".into(),
            ],
            timeout_secs: 1,
        },
    )
    .unwrap();
    let before = app.snapshot().unwrap().events.events.len();
    let red = app.red(&review, "TEST-003").unwrap_err();
    assert!(red.to_string().contains("output exceeded"));
    assert_eq!(app.snapshot().unwrap().events.events.len(), before);
}
