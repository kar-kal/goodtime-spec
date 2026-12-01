use gts_artifact::{ArtifactError, ArtifactInventory};
use gts_evidence::{CheckReport, CommandOutput, EvidenceError, TreeSnapshot};
use gts_kernel::{
    App, ArtifactPort, BundleDestinationPort, Clock, EvidencePort, NewTest, StorePort, TestRunner,
    TreePort, WorkspacePort,
};
use gts_model::{
    ActorIdentity, ActorRole, EventLog, EvidenceScope, ObservationData, Profile, RunGraph, RunKind,
    RunnerKind,
};
use gts_store::{ArtifactGcReceipt, ArtifactGcRequest, Snapshot, StoreError};
use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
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
            worker_receipt: None,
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
            output_sha256: None,
            worker_receipt: None,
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

#[derive(Default)]
struct MemoryStore {
    snapshot: Mutex<Option<Snapshot>>,
}

impl StorePort for MemoryStore {
    fn load(&self) -> Result<Snapshot, StoreError> {
        self.snapshot
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| StoreError::NotFound(PathBuf::from("memory")))
    }

    fn init(&self, graph: &RunGraph) -> Result<(), StoreError> {
        *self.snapshot.lock().unwrap() = Some(Snapshot {
            graph: graph.clone(),
            events: EventLog::empty(&graph.run.id),
        });
        Ok(())
    }

    fn commit_expected(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
    ) -> Result<(), StoreError> {
        let mut snapshot = self.snapshot.lock().unwrap();
        let current = snapshot
            .as_ref()
            .ok_or_else(|| StoreError::NotFound(PathBuf::from("memory")))?;
        if current.fingerprint()? != expected {
            return Err(StoreError::Conflict);
        }
        *snapshot = Some(Snapshot {
            graph: graph.clone(),
            events: events.clone(),
        });
        Ok(())
    }

    fn commit_expected_checked(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
        check: gts_kernel::CheckFn<'_>,
    ) -> Result<(), gts_kernel::AppError> {
        check()?;
        self.commit_expected(graph, events, expected)?;
        Ok(())
    }

    fn commit_artifact_gc(
        &self,
        _request: ArtifactGcRequest<'_>,
        _referenced: Box<dyn FnOnce(&Path, &EventLog) -> Result<BTreeSet<String>, String> + '_>,
    ) -> Result<ArtifactGcReceipt, StoreError> {
        Err(StoreError::Io("memory store has no artifacts".into()))
    }

    fn archive(&self, _run_id: &str, _run: &str, _events: &str) -> Result<PathBuf, StoreError> {
        Err(StoreError::Io("memory store cannot archive".into()))
    }

    fn read_run(&self) -> Result<String, StoreError> {
        let snapshot = self.load()?;
        gts_nexus::serialize(&snapshot.graph).map_err(StoreError::from)
    }

    fn read_events(&self) -> Result<String, StoreError> {
        let snapshot = self.load()?;
        gts_store::serialize_events(&snapshot.events)
    }
}

#[test]
fn store_port_runs_the_kernel_without_local_state() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(MemoryStore::default());
    let app = App::open(dir.path()).with_store(store.clone());
    code_fixture(&app);
    assert_eq!(app.snapshot().unwrap().graph.requirements[0].id, "FR-001");
    assert_eq!(
        store.load().unwrap().events.events.len(),
        app.snapshot().unwrap().events.events.len()
    );
    assert!(
        !dir.path().join(".goodtime").exists(),
        "memory store must not create local state"
    );
}

struct FixedTree;

impl TreePort for FixedTree {
    fn capture(&self, _root: &Path, _scope: &EvidenceScope) -> Result<TreeSnapshot, EvidenceError> {
        Ok(TreeSnapshot {
            tree_sha256: "b".repeat(64),
            files: Default::default(),
            commit: None,
        })
    }
}

struct FixedWorkspace {
    content: Vec<u8>,
    reads: Mutex<Vec<String>>,
}

impl Default for FixedWorkspace {
    fn default() -> Self {
        Self {
            content: b"PASS\n".to_vec(),
            reads: Mutex::new(Vec::new()),
        }
    }
}

impl FixedWorkspace {
    fn new(content: &[u8]) -> Self {
        Self {
            content: content.to_vec(),
            reads: Mutex::new(Vec::new()),
        }
    }
}

impl WorkspacePort for FixedWorkspace {
    fn read(&self, _root: &Path, relative: &str) -> Result<Vec<u8>, gts_kernel::AppError> {
        self.reads.lock().unwrap().push(relative.into());
        Ok(self.content.clone())
    }

    fn exists(&self, _root: &Path, _relative: &str) -> bool {
        false
    }

    fn is_file(&self, _root: &Path, _relative: &str) -> bool {
        false
    }

    fn open(
        &self,
        _root: &Path,
        _relative: &str,
    ) -> Result<(Box<dyn std::io::Read + Send>, u64), gts_kernel::AppError> {
        let size = self.content.len() as u64;
        Ok((Box::new(Cursor::new(self.content.clone())), size))
    }
}

#[derive(Default)]
struct FixedArtifacts {
    stored: Mutex<Vec<(String, Vec<u8>)>>,
}

impl ArtifactPort for FixedArtifacts {
    fn put_bytes(&self, bytes: &[u8]) -> Result<String, ArtifactError> {
        let hash = gts_model::sha256_hex(bytes);
        self.stored
            .lock()
            .unwrap()
            .push((hash.clone(), bytes.to_vec()));
        Ok(hash)
    }

    fn read(&self, hash: &str) -> Result<Vec<u8>, ArtifactError> {
        self.stored
            .lock()
            .unwrap()
            .iter()
            .find(|(stored, _)| stored == hash)
            .map(|(_, bytes)| bytes.clone())
            .ok_or_else(|| ArtifactError::Io(format!("missing artifact {hash}")))
    }

    fn inventory(&self) -> Result<ArtifactInventory, ArtifactError> {
        Ok(ArtifactInventory::default())
    }

    fn path(&self, hash: &str) -> PathBuf {
        PathBuf::from(format!("memory/artifacts/{hash}"))
    }

    fn size(&self, hash: &str) -> Result<u64, ArtifactError> {
        self.read(hash).map(|bytes| bytes.len() as u64)
    }

    fn open(&self, hash: &str) -> Result<(Box<dyn std::io::Read + Send>, u64), ArtifactError> {
        let bytes = self.read(hash)?;
        let size = bytes.len() as u64;
        Ok((Box::new(Cursor::new(bytes)), size))
    }
}

#[test]
fn tree_and_artifact_ports_drive_review_hashing() {
    let dir = tempfile::tempdir().unwrap();
    let artifacts = Arc::new(FixedArtifacts::default());
    let workspace = Arc::new(FixedWorkspace::default());
    let app = App::open(dir.path())
        .with_tree(Arc::new(FixedTree))
        .with_artifacts(artifacts.clone())
        .with_workspace(workspace.clone());
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    app.init("ports", RunKind::Docs, Profile::Standard).unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();
    app.add_node(
        &meta,
        "Write guide",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    std::fs::write(dir.path().join("GUIDE.md"), "# Guide\n").unwrap();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    let event = app
        .review(
            &review,
            "N-001",
            gts_model::Verdict::Pass,
            "reviews/N-001.md",
        )
        .unwrap();
    let gts_model::EventBody::Review {
        report_sha256,
        tree_sha256,
        ..
    } = event.body
    else {
        panic!("expected review event");
    };
    assert_eq!(report_sha256, gts_model::sha256_hex(b"PASS\n"));
    assert_eq!(tree_sha256, "b".repeat(64));
    assert_eq!(artifacts.stored.lock().unwrap()[0].1, b"PASS\n");
    assert_eq!(
        workspace.reads.lock().unwrap().as_slice(),
        ["reviews/N-001.md"]
    );
}

#[test]
fn bundle_export_reads_workspace_and_artifacts_through_ports() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("proof");
    let artifacts = Arc::new(FixedArtifacts::default());
    let workspace = Arc::new(FixedWorkspace::new(b"# Guide\n"));
    let workspace_root = dir.path().join("workspace");
    std::fs::create_dir_all(&workspace_root).unwrap();
    std::fs::write(workspace_root.join("GUIDE.md"), "# Guide\n").unwrap();
    let app = App::open(&workspace_root)
        .with_store(Arc::new(MemoryStore::default()))
        .with_artifacts(artifacts.clone())
        .with_workspace(workspace.clone());
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    app.init("ports", RunKind::Docs, Profile::Standard).unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();
    app.add_node(
        &meta,
        "Write guide",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    app.review(
        &review,
        "N-001",
        gts_model::Verdict::Pass,
        "reviews/N-001.md",
    )
    .unwrap();
    app.export_bundle(&output).unwrap();
    let report = gts_verify::Verifier::new(&workspace_root)
        .verify(&output, None)
        .unwrap();
    assert!(report.manifest_ok, "{report:?}");
    assert!(!report.delivery_ok);
    assert!(!artifacts.stored.lock().unwrap().is_empty());
}

#[derive(Default)]
struct FakeEvidence {
    assessments: AtomicUsize,
    exclusions: AtomicUsize,
}

impl EvidencePort for FakeEvidence {
    fn assess(
        &self,
        _graph: &RunGraph,
        _events: &EventLog,
        _root: &Path,
        tree: TreeSnapshot,
    ) -> Result<CheckReport, EvidenceError> {
        self.assessments.fetch_add(1, Ordering::SeqCst);
        Ok(CheckReport {
            projection_version: gts_model::PROJECTION_VERSION.into(),
            ok: true,
            run_status: "active".into(),
            tree_sha256: tree.tree_sha256,
            nodes: Default::default(),
            tests: Vec::new(),
            semantics: Vec::new(),
            failures: Vec::new(),
            warnings: Vec::new(),
        })
    }

    fn read_artifact(
        &self,
        _root: &Path,
        _relative: &str,
        _expected: &str,
    ) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }

    fn file_hash(&self, _root: &Path, _file: &str) -> Result<String, EvidenceError> {
        Ok("c".repeat(64))
    }

    fn evidence_excluded(
        &self,
        _relative: &str,
        _scope: &EvidenceScope,
    ) -> Result<bool, EvidenceError> {
        self.exclusions.fetch_add(1, Ordering::SeqCst);
        Ok(false)
    }
}

#[test]
fn evidence_port_controls_assessment_and_artifact_checks() {
    let dir = tempfile::tempdir().unwrap();
    let evidence = Arc::new(FakeEvidence::default());
    let app = App::open(dir.path())
        .with_tree(Arc::new(FixedTree))
        .with_evidence(evidence.clone());
    let meta = actor(ActorRole::Meta, "meta-1");
    app.init("ports", RunKind::Docs, Profile::Standard).unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();
    let report = app.check().unwrap();
    assert!(report.ok);
    assert_eq!(report.tree_sha256, "b".repeat(64));
    assert_eq!(evidence.assessments.load(Ordering::SeqCst), 1);
    assert_eq!(
        evidence.file_hash(dir.path(), "GUIDE.md").unwrap(),
        "c".repeat(64)
    );
    assert!(
        !evidence
            .evidence_excluded("reviews/N-001.md", &EvidenceScope::default())
            .unwrap()
    );
}

#[derive(Default)]
struct RecordingDestination {
    directories: Mutex<Vec<String>>,
    archives: Mutex<Vec<String>>,
}

impl BundleDestinationPort for RecordingDestination {
    fn write_directory(
        &self,
        dest: &Path,
        entries: &[gts_verify::archive::BundleEntry],
    ) -> Result<(), gts_kernel::AppError> {
        self.directories
            .lock()
            .unwrap()
            .push(format!("{}:{}", dest.display(), entries.len()));
        Ok(())
    }

    fn write_archive(
        &self,
        dest: &Path,
        entries: &[gts_verify::archive::BundleEntry],
    ) -> Result<u64, gts_kernel::AppError> {
        self.archives
            .lock()
            .unwrap()
            .push(format!("{}:{}", dest.display(), entries.len()));
        Ok(123)
    }
}

#[test]
fn bundle_destination_port_controls_directory_and_archive_output() {
    let dir = tempfile::tempdir().unwrap();
    let destination = Arc::new(RecordingDestination::default());
    let app = App::open(dir.path()).with_bundle_destination(destination.clone());
    app.init("ports", RunKind::Docs, Profile::Standard).unwrap();
    let directory = dir.path().join("proof");
    let report = app.export_bundle(&directory).unwrap();
    assert_eq!(report.files, 0);
    assert_eq!(destination.directories.lock().unwrap().len(), 1);
    assert!(destination.archives.lock().unwrap().is_empty());

    let archive = dir.path().join("proof.tar.gz");
    let report = app.export_bundle_compressed(&archive).unwrap();
    assert_eq!(report.archive_bytes, Some(123));
    assert_eq!(destination.archives.lock().unwrap().len(), 1);
}
