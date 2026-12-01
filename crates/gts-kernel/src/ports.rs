//! Kernel I/O ports: clock and test execution.

use gts_evidence::{CommandOutput, EvidenceError};
use gts_model::{EventLog, ObservationData, RunGraph};
use gts_store::{ArtifactGcReceipt, ArtifactGcRequest, Snapshot, Store, StoreError};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub type CheckFn<'a> = Box<dyn FnOnce() -> Result<(), crate::AppError> + 'a>;
pub type ReferenceFn<'a> =
    Box<dyn FnOnce(&Path, &EventLog) -> Result<BTreeSet<String>, String> + 'a>;

pub trait StorePort: Send + Sync {
    fn load(&self) -> Result<Snapshot, StoreError>;

    fn init(&self, graph: &RunGraph) -> Result<(), StoreError>;

    fn commit_expected(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
    ) -> Result<(), StoreError>;

    fn commit_expected_checked(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
        check: CheckFn<'_>,
    ) -> Result<(), crate::AppError>;

    fn commit_artifact_gc(
        &self,
        request: ArtifactGcRequest<'_>,
        referenced: ReferenceFn<'_>,
    ) -> Result<ArtifactGcReceipt, StoreError>;

    fn archive(&self, run_id: &str, run: &str, events: &str) -> Result<PathBuf, StoreError>;

    fn paths(&self) -> (PathBuf, PathBuf, PathBuf);
}

pub struct FileStore {
    inner: Store,
}

impl FileStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            inner: Store::new(root),
        }
    }
}

impl StorePort for FileStore {
    fn load(&self) -> Result<Snapshot, StoreError> {
        self.inner.load()
    }

    fn init(&self, graph: &RunGraph) -> Result<(), StoreError> {
        self.inner.init(graph)
    }

    fn commit_expected(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
    ) -> Result<(), StoreError> {
        self.inner.commit_expected(graph, events, expected)
    }

    fn commit_expected_checked(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
        check: CheckFn<'_>,
    ) -> Result<(), crate::AppError> {
        self.inner
            .commit_expected_checked(graph, events, expected, check)
    }

    fn commit_artifact_gc(
        &self,
        request: ArtifactGcRequest<'_>,
        referenced: ReferenceFn<'_>,
    ) -> Result<ArtifactGcReceipt, StoreError> {
        self.inner.commit_artifact_gc(request, referenced)
    }

    fn archive(&self, run_id: &str, run: &str, events: &str) -> Result<PathBuf, StoreError> {
        self.inner.archive(run_id, run, events)
    }

    fn paths(&self) -> (PathBuf, PathBuf, PathBuf) {
        self.inner.paths()
    }
}

pub trait Clock: Send + Sync {
    fn now(&self) -> String;
}

#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> String {
        gts_model::now()
    }
}

pub trait TestRunner: Send + Sync {
    fn run_test(
        &self,
        root: &Path,
        graph: &RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError>;

    fn run_command(
        &self,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError>;
}

#[derive(Debug, Default)]
pub struct LocalTestRunner;

impl TestRunner for LocalTestRunner {
    fn run_test(
        &self,
        root: &Path,
        graph: &RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError> {
        gts_evidence::run_test(root, graph, test_id)
    }

    fn run_command(
        &self,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        gts_evidence::run_command(argv, root, timeout)
    }
}
