//! Remote test-runner protocol and persistent worker client.

use gts_evidence::{CommandOutput, EvidenceError};
use gts_kernel::TestRunner;
use gts_model::{ObservationData, RunGraph};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::Duration;

pub const WORKER_PROTOCOL: &str = "goodtime-spec.worker/v1";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);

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

struct WorkerConnection {
    child: Child,
    stdin: ChildStdin,
    responses: Receiver<Result<WorkerResponse, String>>,
    reader: Option<JoinHandle<()>>,
}

impl WorkerConnection {
    fn spawn(command: &[String]) -> Result<Self, EvidenceError> {
        let Some(program) = command.first() else {
            return Err(EvidenceError::Runner("empty worker command".into()));
        };
        let mut child = Command::new(program)
            .args(&command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| EvidenceError::Runner(format!("worker spawn: {error}")))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| EvidenceError::Runner("worker stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| EvidenceError::Runner("worker stdout unavailable".into()))?;
        let (sender, responses) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) => {
                        let parsed = serde_json::from_str(&line)
                            .map_err(|error| format!("worker response: {error}"));
                        if sender.send(parsed).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = sender.send(Err(format!("worker read: {error}")));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            child,
            stdin,
            responses,
            reader: Some(reader),
        })
    }

    fn request(
        &mut self,
        request: &WorkerRequest,
        timeout: Duration,
    ) -> Result<WorkerResponse, EvidenceError> {
        let payload = serde_json::to_vec(request)
            .map_err(|error| EvidenceError::Runner(format!("worker request: {error}")))?;
        self.stdin
            .write_all(&payload)
            .and_then(|()| self.stdin.write_all(b"\n"))
            .and_then(|()| self.stdin.flush())
            .map_err(|error| EvidenceError::Runner(format!("worker request write: {error}")))?;
        match self.responses.recv_timeout(timeout) {
            Ok(Ok(response)) => Ok(response),
            Ok(Err(error)) => Err(EvidenceError::Runner(error)),
            Err(RecvTimeoutError::Timeout) => Err(EvidenceError::Runner(format!(
                "worker timed out after {timeout:?}"
            ))),
            Err(RecvTimeoutError::Disconnected) => {
                Err(EvidenceError::Runner("worker disconnected".into()))
            }
        }
    }
}

impl Drop for WorkerConnection {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

pub struct RemoteTestRunner {
    command: Vec<String>,
    timeout: Duration,
    connection: Mutex<Option<WorkerConnection>>,
}

impl RemoteTestRunner {
    pub fn new(command: Vec<String>) -> Self {
        Self {
            command,
            timeout: DEFAULT_TIMEOUT,
            connection: Mutex::new(None),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn call(&self, request: WorkerRequest) -> Result<WorkerResponse, EvidenceError> {
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| EvidenceError::Runner("worker connection is poisoned".into()))?;
        if connection.is_none() {
            *connection = Some(WorkerConnection::spawn(&self.command)?);
        }
        let result = connection
            .as_mut()
            .expect("worker connection")
            .request(&request, self.timeout);
        if result.is_err() {
            *connection = None;
        }
        result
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
