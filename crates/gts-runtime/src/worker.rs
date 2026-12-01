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
    #[serde(flatten)]
    pub request: WorkerRequestKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkerRequestKind {
    Test {
        run_id: String,
        graph: Box<RunGraph>,
        test_id: String,
        workspace: String,
    },
    Command {
        argv: Vec<String>,
        workspace: String,
        timeout_secs: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerCommandOutput {
    pub exit_code: i32,
    pub output_hex: String,
    pub output_truncated: bool,
    pub output_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerResponse {
    pub protocol: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observation: Option<ObservationData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<WorkerCommandOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl WorkerResponse {
    pub fn test(observation: ObservationData) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            ok: true,
            observation: Some(observation),
            command: None,
            error: None,
        }
    }

    pub fn command(command: WorkerCommandOutput) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            ok: true,
            observation: None,
            command: Some(command),
            error: None,
        }
    }

    pub fn failure(error: impl Into<String>) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            ok: false,
            observation: None,
            command: None,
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

    fn call(&self, request: WorkerRequest) -> Result<WorkerResponse, EvidenceError> {
        let Some(program) = self.command.first() else {
            return Err(EvidenceError::Runner("empty worker command".into()));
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
        Ok(response)
    }
}

impl TestRunner for RemoteTestRunner {
    fn run_test(
        &self,
        root: &Path,
        graph: &RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError> {
        let response = self.call(WorkerRequest {
            protocol: WORKER_PROTOCOL.into(),
            request: WorkerRequestKind::Test {
                run_id: graph.run.id.clone(),
                graph: Box::new(graph.clone()),
                test_id: test_id.into(),
                workspace: root.display().to_string(),
            },
        })?;
        response
            .observation
            .ok_or_else(|| EvidenceError::Runner("worker returned no observation".into()))
    }

    fn run_command(
        &self,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        let response = self.call(WorkerRequest {
            protocol: WORKER_PROTOCOL.into(),
            request: WorkerRequestKind::Command {
                argv: argv.to_vec(),
                workspace: root.display().to_string(),
                timeout_secs: timeout.as_secs(),
            },
        })?;
        let command = response
            .command
            .ok_or_else(|| EvidenceError::Runner("worker returned no command output".into()))?;
        let output = hex_decode(&command.output_hex)?;
        if gts_model::sha256_hex(&output) != command.output_sha256 {
            return Err(EvidenceError::Runner(
                "worker command output hash mismatch".into(),
            ));
        }
        Ok(CommandOutput {
            exit_code: command.exit_code,
            stdout: output,
            stderr: Vec::new(),
            output_truncated: command.output_truncated,
            output_sha256: Some(command.output_sha256),
        })
    }
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

pub fn hex_decode(text: &str) -> Result<Vec<u8>, EvidenceError> {
    if text.len() % 2 != 0 {
        return Err(EvidenceError::Runner("invalid worker hex output".into()));
    }
    let mut output = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().chunks_exact(2) {
        let high = hex_nibble(pair[0])?;
        let low = hex_nibble(pair[1])?;
        output.push((high << 4) | low);
    }
    Ok(output)
}

fn hex_nibble(byte: u8) -> Result<u8, EvidenceError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(EvidenceError::Runner("invalid worker hex output".into())),
    }
}
