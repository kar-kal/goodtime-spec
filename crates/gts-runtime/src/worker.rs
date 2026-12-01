//! Remote test-runner protocol and worker client.

use gts_evidence::{CommandOutput, EvidenceError};
use gts_kernel::TestRunner;
use gts_model::{ObservationData, RunGraph};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

pub const WORKER_PROTOCOL: &str = "goodtime-spec.worker/v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerRequest {
    pub protocol: String,
    pub run_id: String,
    pub graph: RunGraph,
    pub test_id: String,
    pub workspace: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerResponse {
    pub protocol: String,
    pub ok: bool,
    pub observation: Option<ObservationData>,
    pub error: Option<String>,
}

impl WorkerResponse {
    pub fn success(observation: ObservationData) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            ok: true,
            observation: Some(observation),
            error: None,
        }
    }

    pub fn failure(error: impl Into<String>) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            ok: false,
            observation: None,
            error: Some(error.into()),
        }
    }
}

pub struct RemoteTestRunner {
    command: Vec<String>,
}

impl RemoteTestRunner {
    pub fn new(command: Vec<String>) -> Self {
        Self { command }
    }
}

impl TestRunner for RemoteTestRunner {
    fn run_test(
        &self,
        root: &Path,
        graph: &RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError> {
        let Some(program) = self.command.first() else {
            return Err(EvidenceError::Runner("empty worker command".into()));
        };
        let request = WorkerRequest {
            protocol: WORKER_PROTOCOL.into(),
            run_id: graph.run.id.clone(),
            graph: graph.clone(),
            test_id: test_id.into(),
            workspace: root.display().to_string(),
        };
        let payload = serde_json::to_vec(&request)
            .map_err(|error| EvidenceError::Runner(format!("worker request: {error}")))?;
        let mut child = Command::new(program)
            .args(&self.command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| EvidenceError::Runner(format!("worker spawn: {error}")))?;
        {
            let mut stdin = child
                .stdin
                .take()
                .ok_or_else(|| EvidenceError::Runner("worker stdin unavailable".into()))?;
            stdin
                .write_all(&payload)
                .and_then(|()| stdin.write_all(b"\n"))
                .map_err(|error| EvidenceError::Runner(format!("worker request write: {error}")))?;
        }
        let output = child
            .wait_with_output()
            .map_err(|error| EvidenceError::Runner(format!("worker wait: {error}")))?;
        if !output.status.success() {
            return Err(EvidenceError::Runner(format!(
                "worker exited {}: {}",
                output.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        let response: WorkerResponse = serde_json::from_slice(&output.stdout)
            .map_err(|error| EvidenceError::Runner(format!("worker response: {error}")))?;
        if response.protocol != WORKER_PROTOCOL {
            return Err(EvidenceError::Runner(format!(
                "unsupported worker protocol: {}",
                response.protocol
            )));
        }
        if !response.ok {
            return Err(EvidenceError::Runner(
                response
                    .error
                    .unwrap_or_else(|| "worker reported failure".into()),
            ));
        }
        response
            .observation
            .ok_or_else(|| EvidenceError::Runner("worker returned no observation".into()))
    }

    fn run_command(
        &self,
        _argv: &[String],
        _root: &Path,
        _timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        Err(EvidenceError::Runner(
            "remote worker command execution is not implemented".into(),
        ))
    }
}
