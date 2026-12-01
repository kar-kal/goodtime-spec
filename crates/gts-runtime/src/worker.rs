//! Remote test-runner protocol and pooled persistent workers.

use gts_evidence::{CommandOutput, EvidenceError};
use gts_kernel::TestRunner;
use gts_model::{ObservationData, RunGraph};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub const WORKER_PROTOCOL: &str = "goodtime-spec.worker/v1";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);
const DEFAULT_POOL_SIZE: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerRequest {
    pub protocol: String,
    pub id: u64,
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
    pub id: u64,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observation: Option<ObservationData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<WorkerCommandOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl WorkerResponse {
    pub fn test(id: u64, observation: ObservationData) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            id,
            ok: true,
            observation: Some(observation),
            command: None,
            error: None,
        }
    }

    pub fn command(id: u64, command: WorkerCommandOutput) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            id,
            ok: true,
            observation: None,
            command: Some(command),
            error: None,
        }
    }

    pub fn failure(id: u64, error: impl Into<String>) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            id,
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

struct PoolState {
    idle: Vec<WorkerConnection>,
    active: usize,
    max: usize,
}

struct WorkerPool {
    state: Mutex<PoolState>,
    ready: Condvar,
}

impl WorkerPool {
    fn new(max: usize) -> Self {
        Self {
            state: Mutex::new(PoolState {
                idle: Vec::new(),
                active: 0,
                max: max.max(1),
            }),
            ready: Condvar::new(),
        }
    }

    fn acquire<'a>(&'a self, command: &[String]) -> Result<WorkerLease<'a>, EvidenceError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| EvidenceError::Runner("worker pool is poisoned".into()))?;
        loop {
            if let Some(connection) = state.idle.pop() {
                state.active += 1;
                return Ok(WorkerLease {
                    pool: self,
                    connection: Some(connection),
                });
            }
            if state.active < state.max {
                state.active += 1;
                drop(state);
                return match WorkerConnection::spawn(command) {
                    Ok(connection) => Ok(WorkerLease {
                        pool: self,
                        connection: Some(connection),
                    }),
                    Err(error) => {
                        if let Ok(mut state) = self.state.lock() {
                            state.active -= 1;
                        }
                        self.ready.notify_one();
                        Err(error)
                    }
                };
            }
            state = self
                .ready
                .wait(state)
                .map_err(|_| EvidenceError::Runner("worker pool is poisoned".into()))?;
        }
    }

    fn release(&self, connection: Option<WorkerConnection>) {
        if let Ok(mut state) = self.state.lock() {
            state.active = state.active.saturating_sub(1);
            if let Some(connection) = connection {
                state.idle.push(connection);
            }
        }
        self.ready.notify_one();
    }
}

struct WorkerLease<'a> {
    pool: &'a WorkerPool,
    connection: Option<WorkerConnection>,
}

impl WorkerLease<'_> {
    fn connection(&mut self) -> &mut WorkerConnection {
        self.connection
            .as_mut()
            .expect("worker lease has a connection")
    }

    fn discard(&mut self) {
        self.connection = None;
    }
}

impl Drop for WorkerLease<'_> {
    fn drop(&mut self) {
        self.pool.release(self.connection.take());
    }
}

pub struct RemoteTestRunner {
    command: Vec<String>,
    timeout: Duration,
    pool: WorkerPool,
    next_id: AtomicU64,
}

impl RemoteTestRunner {
    pub fn new(command: Vec<String>) -> Self {
        Self {
            command,
            timeout: DEFAULT_TIMEOUT,
            pool: WorkerPool::new(DEFAULT_POOL_SIZE),
            next_id: AtomicU64::new(1),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_pool_size(mut self, size: usize) -> Self {
        self.pool = WorkerPool::new(size);
        self
    }

    fn call(&self, request: WorkerRequestKind) -> Result<WorkerResponse, EvidenceError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let request = WorkerRequest {
            protocol: WORKER_PROTOCOL.into(),
            id,
            request,
        };
        let mut lease = self.pool.acquire(&self.command)?;
        let result = lease
            .connection()
            .request(&request, self.timeout)
            .and_then(|response| {
                if response.protocol != WORKER_PROTOCOL {
                    return Err(EvidenceError::Runner(format!(
                        "unsupported worker protocol: {}",
                        response.protocol
                    )));
                }
                if response.id != id {
                    return Err(EvidenceError::Runner(format!(
                        "worker response id {} does not match request {id}",
                        response.id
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
            });
        if result.is_err() {
            lease.discard();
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
        let response = self.call(WorkerRequestKind::Test {
            run_id: graph.run.id.clone(),
            graph: Box::new(graph.clone()),
            test_id: test_id.into(),
            workspace: root.display().to_string(),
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
        let response = self.call(WorkerRequestKind::Command {
            argv: argv.to_vec(),
            workspace: root.display().to_string(),
            timeout_secs: timeout.as_secs(),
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
