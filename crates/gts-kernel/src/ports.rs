//! Kernel I/O ports: clock and test execution.

use gts_evidence::{CommandOutput, EvidenceError};
use gts_model::ObservationData;
use gts_model::RunGraph;
use std::path::Path;
use std::time::Duration;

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
