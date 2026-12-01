use gts_evidence::{CommandOutput, EvidenceError};
use gts_kernel::{App, Clock, NewTest, TestRunner};
use gts_model::{ActorIdentity, ActorRole, ObservationData, Profile, RunKind, RunnerKind};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> String {
        "2026-12-01T00:00:00Z".into()
    }
}

struct FakeRunner {
    calls: Arc<AtomicUsize>,
}

impl TestRunner for FakeRunner {
    fn run_test(
        &self,
        _root: &Path,
        _graph: &gts_model::RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(ObservationData {
            test: test_id.into(),
            argv: vec!["fake-runner".into()],
            exit_code: 0,
            tree_sha256: "0".repeat(64),
            file_sha256: None,
            output_sha256: "1".repeat(64),
            commit: None,
            dirty: Default::default(),
            scenarios_sha256: None,
        })
    }

    fn run_command(
        &self,
        _argv: &[String],
        _root: &Path,
        _timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        Ok(CommandOutput {
            exit_code: 0,
            stdout: Vec::new(),
            stderr: Vec::new(),
            output_truncated: false,
        })
    }
}

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn code_fixture(app: &App) {
    let meta = actor(ActorRole::Meta, "meta-1");
    app.init("ports", RunKind::Code, Profile::Standard).unwrap();
    app.add_requirement(&meta, "The value SHALL be grouped", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "How?", "By key")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "values", "grouped", "keys match")
        .unwrap();
    app.add_node(
        &meta,
        "Implement grouping",
        vec!["FR-001".into()],
        Some("src/grouping.py".into()),
        vec![],
    )
    .unwrap();
    app.add_test(
        &meta,
        NewTest {
            text: "grouping unit test".into(),
            node: Some("N-001".into()),
            verifies: vec!["FR-001".into()],
            scenarios: vec!["FR-001-S01".into()],
            runner: RunnerKind::Unittest,
            file: Some("tests/test_grouping.py".into()),
            selector: None,
            external: false,
            custom_argv: vec![],
            timeout_secs: gts_model::DEFAULT_TEST_TIMEOUT_SECS,
        },
    )
    .unwrap();
}

#[test]
fn clock_port_controls_run_creation_and_lease_time() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path()).with_clock(Arc::new(FixedClock));
    code_fixture(&app);
    assert_eq!(
        app.snapshot().unwrap().graph.run.created,
        "2026-12-01T00:00:00Z"
    );
    let meta = actor(ActorRole::Meta, "meta-1");
    let worker = gts_identity::generate_keys().unwrap();
    let lease = app
        .issue_work_lease(
            &meta,
            gts_kernel::WorkLeaseRequest {
                node: "N-001".into(),
                worker: "worker@example".into(),
                worker_session: "worker-1".into(),
                worker_public_key: worker.public_pem,
                actions: vec!["start".into()],
                ttl_seconds: 60,
            },
        )
        .unwrap();
    assert_eq!(lease.claim.issued_at, "2026-12-01T00:00:00Z");
    assert_eq!(lease.claim.expires_at, "2026-12-01T00:01:00Z");
}

#[test]
fn test_runner_port_replaces_local_process_execution() {
    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let app = App::open(dir.path()).with_test_runner(Arc::new(FakeRunner {
        calls: calls.clone(),
    }));
    code_fixture(&app);
    let review = actor(ActorRole::Review, "review-1");
    let (event, data) = app.observe(&review, "TEST-001").unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(data.test, "TEST-001");
    assert_eq!(data.argv, vec!["fake-runner"]);
    assert!(matches!(
        event.body,
        gts_model::EventBody::Observation(ref observation) if observation.test == "TEST-001"
    ));
}
