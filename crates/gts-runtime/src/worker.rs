//! Remote test-runner protocol and pooled persistent workers.

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use gts_evidence::{CommandOutput, EvidenceError};
use gts_identity::{
    IdentityError, WorkerGrant, WorkerReceipt, public_key_pem, verify_worker_grant,
    verify_worker_receipt, verifying_key_from_pem,
};
use gts_kernel::TestRunner;
use gts_model::{ObservationData, RunGraph};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const WORKER_PROTOCOL: &str = "goodtime-spec.worker/v1";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);
const DEFAULT_POOL_SIZE: usize = 4;
const DEFAULT_MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

pub type WorkerGrantSource = Arc<dyn Fn() -> Result<Vec<WorkerGrant>, String> + Send + Sync>;

enum WorkspaceMode {
    Local,
    Remote(String),
}

#[derive(Debug, Clone)]
pub struct ControlUpdate {
    pub version: u64,
    pub grants: Vec<WorkerGrant>,
    pub ack: Sender<ControlAck>,
    pub disconnect: bool,
    pub reconnect: bool,
}

#[derive(Debug, Clone)]
pub struct ControlAck {
    pub version: u64,
    pub ok: bool,
    pub error: Option<String>,
}

pub struct ControlAuthority {
    updates: Sender<ControlUpdate>,
    acks: Receiver<ControlAck>,
    ack_sender: Sender<ControlAck>,
    next_version: u64,
}

impl ControlAuthority {
    pub fn pair() -> (Self, Receiver<ControlUpdate>) {
        let (updates, receiver) = mpsc::channel();
        let (ack_sender, acks) = mpsc::channel();
        (
            Self {
                updates,
                acks,
                ack_sender,
                next_version: 0,
            },
            receiver,
        )
    }

    pub fn push(&mut self, grants: Vec<WorkerGrant>) -> Result<u64, String> {
        let version = self.next_version + 1;
        self.updates
            .send(ControlUpdate {
                version,
                grants,
                ack: self.ack_sender.clone(),
                disconnect: false,
                reconnect: false,
            })
            .map_err(|_| "control channel is disconnected".to_string())?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.acks.recv_timeout(remaining) {
                Ok(ack) if ack.version == version && ack.ok => {
                    self.next_version = version;
                    return Ok(version);
                }
                Ok(ack) if ack.version == version => {
                    return Err(format!(
                        "control update {version} was not acknowledged: {}",
                        ack.error.as_deref().unwrap_or("unknown error")
                    ));
                }
                Ok(_) => continue,
                Err(error) => return Err(format!("control update {version} failed: {error}")),
            }
        }
    }

    pub fn disconnect(self) {
        drop(self.updates);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerRequest {
    pub protocol: String,
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authority_public_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(flatten)]
    pub request: WorkerRequestKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceFile {
    pub path: String,
    pub content_hex: String,
}

impl WorkspaceFile {
    pub fn new(path: impl Into<String>, bytes: &[u8]) -> Self {
        Self {
            path: path.into(),
            content_hex: hex_encode(bytes),
        }
    }

    pub fn bytes(&self) -> Result<Vec<u8>, EvidenceError> {
        hex_decode(&self.content_hex)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkspaceLocation {
    Local { path: String },
    Remote { handle: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkerRequestKind {
    Test {
        run_id: String,
        graph: Box<RunGraph>,
        test_id: String,
        workspace: WorkspaceLocation,
    },
    Command {
        run_id: Option<String>,
        node: Option<String>,
        argv: Vec<String>,
        workspace: WorkspaceLocation,
        timeout_secs: u64,
    },
    Upload {
        handle: String,
        files: Vec<WorkspaceFile>,
    },
    Download {
        handle: String,
        paths: Vec<String>,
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
    pub worker_public_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observation: Option<ObservationData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<WorkerCommandOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<WorkerReceipt>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<WorkspaceFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl WorkerResponse {
    pub fn test(id: u64, observation: ObservationData) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            id,
            ok: true,
            worker_public_key: None,
            signature: None,
            observation: Some(observation),
            command: None,
            receipt: None,
            files: Vec::new(),
            error: None,
        }
    }

    pub fn command(id: u64, command: WorkerCommandOutput) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            id,
            ok: true,
            worker_public_key: None,
            signature: None,
            observation: None,
            command: Some(command),
            receipt: None,
            files: Vec::new(),
            error: None,
        }
    }

    pub fn files(files: Vec<WorkspaceFile>) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            id: 0,
            ok: true,
            worker_public_key: None,
            signature: None,
            observation: None,
            command: None,
            receipt: None,
            files,
            error: None,
        }
    }

    pub fn empty() -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            id: 0,
            ok: true,
            worker_public_key: None,
            signature: None,
            observation: None,
            command: None,
            receipt: None,
            files: Vec::new(),
            error: None,
        }
    }

    pub fn failure(id: u64, error: impl Into<String>) -> Self {
        Self {
            protocol: WORKER_PROTOCOL.into(),
            id,
            ok: false,
            worker_public_key: None,
            signature: None,
            observation: None,
            command: None,
            receipt: None,
            files: Vec::new(),
            error: Some(error.into()),
        }
    }
}

#[derive(Serialize)]
struct SignedWorkerRequest<'a> {
    protocol: &'a str,
    id: u64,
    auth: &'a Option<String>,
    grant_id: &'a Option<String>,
    request: &'a WorkerRequestKind,
}

#[derive(Serialize)]
struct SignedWorkerResponse<'a> {
    protocol: &'a str,
    id: u64,
    ok: bool,
    observation: &'a Option<ObservationData>,
    command: &'a Option<WorkerCommandOutput>,
    receipt: &'a Option<WorkerReceipt>,
    files: &'a [WorkspaceFile],
    error: &'a Option<String>,
}

pub fn request_payload(request: &WorkerRequest) -> Result<Vec<u8>, IdentityError> {
    serde_json::to_vec(&SignedWorkerRequest {
        protocol: &request.protocol,
        id: request.id,
        auth: &request.auth,
        grant_id: &request.grant_id,
        request: &request.request,
    })
    .map_err(|error| IdentityError::Encoding(error.to_string()))
}

pub fn response_payload(response: &WorkerResponse) -> Result<Vec<u8>, IdentityError> {
    serde_json::to_vec(&SignedWorkerResponse {
        protocol: &response.protocol,
        id: response.id,
        ok: response.ok,
        observation: &response.observation,
        command: &response.command,
        receipt: &response.receipt,
        files: &response.files,
        error: &response.error,
    })
    .map_err(|error| IdentityError::Encoding(error.to_string()))
}

struct WorkerConnection {
    child: Arc<Mutex<Option<Child>>>,
    stdin: ChildStdin,
    responses: Receiver<Result<WorkerResponse, String>>,
    reader: Option<JoinHandle<()>>,
}

impl WorkerConnection {
    fn spawn(
        command: &[String],
        max_response_bytes: usize,
        auth_token: Option<&str>,
    ) -> Result<Self, EvidenceError> {
        let Some(program) = command.first() else {
            return Err(EvidenceError::Runner("empty worker command".into()));
        };
        let mut process = Command::new(program);
        process
            .args(&command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            process.process_group(0);
        }
        if let Some(token) = auth_token {
            process.env("GTS_WORKER_TOKEN", token);
        }
        let mut child = process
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
        let child = Arc::new(Mutex::new(Some(child)));
        let (sender, responses) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_bounded_line(&mut reader, max_response_bytes) {
                    Ok(None) => break,
                    Ok(Some(line)) => {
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

    fn child_handle(&self) -> Arc<Mutex<Option<Child>>> {
        self.child.clone()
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

fn terminate_worker(child: &mut Child) {
    #[cfg(unix)]
    {
        let pid = child.id() as i32;
        // The worker is its own process-group leader; take descendants with it.
        if unsafe { libc::kill(-pid, libc::SIGKILL) } != 0 {
            let _ = child.kill();
        }
    }
    #[cfg(not(unix))]
    {
        let _ = child.kill();
    }
    let _ = child.wait();
}

impl Drop for WorkerConnection {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                terminate_worker(&mut child);
            }
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

fn read_bounded_line(reader: &mut impl BufRead, max: usize) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            return String::from_utf8(bytes)
                .map(Some)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error));
        }
        if let Some(newline) = available.iter().position(|byte| *byte == b'\n') {
            bytes.extend_from_slice(&available[..=newline]);
            reader.consume(newline + 1);
            if bytes.len() > max {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("worker response exceeds {max} bytes"),
                ));
            }
            return String::from_utf8(bytes)
                .map(Some)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error));
        }
        let consumed = available.len();
        bytes.extend_from_slice(available);
        reader.consume(consumed);
        if bytes.len() > max {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("worker response exceeds {max} bytes"),
            ));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolHealth {
    pub active: usize,
    pub idle: usize,
    pub queued: usize,
    pub max: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunnerHealth {
    pub pool: PoolHealth,
    pub active_requests: usize,
    pub queued_requests: usize,
    pub control_required: bool,
    pub control_connected: bool,
    pub control_version: u64,
}

struct PoolState {
    idle: Vec<WorkerConnection>,
    active: usize,
    queued: usize,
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
                queued: 0,
                max: max.max(1),
            }),
            ready: Condvar::new(),
        }
    }

    fn acquire<'a>(
        &'a self,
        command: &[String],
        max_response_bytes: usize,
        auth_token: Option<&str>,
    ) -> Result<WorkerLease<'a>, EvidenceError> {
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
                return match WorkerConnection::spawn(command, max_response_bytes, auth_token) {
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
            state.queued += 1;
            state = self
                .ready
                .wait(state)
                .map_err(|_| EvidenceError::Runner("worker pool is poisoned".into()))?;
            state.queued = state.queued.saturating_sub(1);
        }
    }

    fn health(&self) -> PoolHealth {
        self.state
            .lock()
            .map(|state| PoolHealth {
                active: state.active,
                idle: state.idle.len(),
                queued: state.queued,
                max: state.max,
            })
            .unwrap_or(PoolHealth {
                active: 0,
                idle: 0,
                queued: 0,
                max: 0,
            })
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

struct ActiveRequest {
    child: Arc<Mutex<Option<Child>>>,
    action: String,
    run_id: Option<String>,
    node: Option<String>,
}

struct RequestRegistration<'a> {
    runner: &'a RemoteTestRunner,
    id: u64,
}

impl Drop for RequestRegistration<'_> {
    fn drop(&mut self) {
        if let Ok(mut queued) = self.runner.queued.lock() {
            queued.remove(&self.id);
        }
        if let Ok(mut cancelled) = self.runner.cancelled.lock() {
            cancelled.remove(&self.id);
        }
    }
}

pub struct RemoteTestRunner {
    command: Vec<String>,
    timeout: Duration,
    max_response_bytes: usize,
    retries: usize,
    auth_token: Option<String>,
    authority_key: Option<SigningKey>,
    worker_keys: Vec<VerifyingKey>,
    worker_grants: Mutex<Vec<WorkerGrant>>,
    grant_source: Option<WorkerGrantSource>,
    workspace_mode: WorkspaceMode,
    control_required: AtomicBool,
    control_connected: AtomicBool,
    control_version: AtomicU64,
    trust_required: AtomicBool,
    pool: WorkerPool,
    next_id: AtomicU64,
    active: Mutex<HashMap<u64, ActiveRequest>>,
    queued: Mutex<std::collections::HashSet<u64>>,
    cancelled: Mutex<std::collections::HashSet<u64>>,
}

impl RemoteTestRunner {
    pub fn new(command: Vec<String>) -> Self {
        Self {
            command,
            timeout: DEFAULT_TIMEOUT,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            retries: 0,
            auth_token: None,
            authority_key: None,
            worker_keys: Vec::new(),
            worker_grants: Mutex::new(Vec::new()),
            grant_source: None,
            workspace_mode: WorkspaceMode::Local,
            control_required: AtomicBool::new(false),
            control_connected: AtomicBool::new(false),
            control_version: AtomicU64::new(0),
            trust_required: AtomicBool::new(false),
            pool: WorkerPool::new(DEFAULT_POOL_SIZE),
            next_id: AtomicU64::new(1),
            active: Mutex::new(HashMap::new()),
            queued: Mutex::new(std::collections::HashSet::new()),
            cancelled: Mutex::new(std::collections::HashSet::new()),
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

    pub fn with_max_response_bytes(mut self, max: usize) -> Self {
        self.max_response_bytes = max.max(1);
        self
    }

    pub fn with_retries(mut self, retries: usize) -> Self {
        self.retries = retries;
        self
    }

    pub fn with_auth_token(mut self, token: impl Into<String>) -> Self {
        self.auth_token = Some(token.into());
        self
    }

    pub fn with_authority_key(mut self, key: SigningKey) -> Self {
        self.authority_key = Some(key);
        self
    }

    pub fn with_authority_key_pem(mut self, pem: &str) -> Result<Self, IdentityError> {
        self.authority_key = Some(gts_identity::signing_key_from_pem(pem)?);
        Ok(self)
    }

    pub fn with_worker_key(mut self, key: VerifyingKey) -> Self {
        self.worker_keys.push(key);
        self.trust_required.store(true, Ordering::Relaxed);
        self
    }

    pub fn with_worker_key_pem(mut self, pem: &str) -> Result<Self, IdentityError> {
        self.worker_keys.push(verifying_key_from_pem(pem)?);
        self.trust_required.store(true, Ordering::Relaxed);
        Ok(self)
    }

    pub fn with_worker_grant(self, grant: WorkerGrant) -> Result<Self, IdentityError> {
        verify_worker_grant(&grant)?;
        grant.claim.assert_active_at(&gts_model::now())?;
        self.trust_required.store(true, Ordering::Relaxed);
        self.worker_grants
            .lock()
            .map_err(|_| IdentityError::Invalid("worker grants are poisoned".into()))?
            .push(grant);
        Ok(self)
    }

    pub fn apply_grants(&self, grants: Vec<WorkerGrant>) -> Result<usize, IdentityError> {
        self.trust_required.store(true, Ordering::Relaxed);
        for grant in &grants {
            verify_worker_grant(grant)?;
        }
        if let Some(authority) = &self.authority_key {
            let expected = public_key_pem(&authority.verifying_key())?;
            if let Some(grant) = grants
                .iter()
                .find(|grant| grant.issuer_public_key != expected)
            {
                return Err(IdentityError::Invalid(format!(
                    "worker grant {} was not issued by the configured authority",
                    grant.claim.grant_id
                )));
            }
        }
        {
            let mut current = self
                .worker_grants
                .lock()
                .map_err(|_| IdentityError::Invalid("worker grants are poisoned".into()))?;
            *current = grants.clone();
        }
        if !self.worker_keys.is_empty() {
            return Ok(0);
        }
        let mut active = self
            .active
            .lock()
            .map_err(|_| IdentityError::Invalid("worker activity is poisoned".into()))?;
        let cancel_ids = active
            .iter()
            .filter(|(_, request)| {
                !grants.iter().any(|grant| {
                    grant.claim.assert_active_at(&gts_model::now()).is_ok()
                        && grant.claim.assert_action(&request.action).is_ok()
                        && grant
                            .claim
                            .assert_scope(request.run_id.as_deref(), request.node.as_deref())
                            .is_ok()
                })
            })
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        let mut cancelled = 0;
        for id in cancel_ids {
            if let Some(request) = active.remove(&id) {
                if let Ok(mut guard) = request.child.lock() {
                    if let Some(mut child) = guard.take() {
                        let _ = child.kill();
                        cancelled += 1;
                    }
                }
            }
        }
        Ok(cancelled)
    }

    pub fn revoke_grant(&self, grant_id: &str) -> Result<usize, IdentityError> {
        let grants = self
            .worker_grants
            .lock()
            .map_err(|_| IdentityError::Invalid("worker grants are poisoned".into()))?
            .iter()
            .filter(|grant| grant.claim.grant_id != grant_id)
            .cloned()
            .collect();
        self.apply_grants(grants)
    }

    pub fn with_control_channel(self, updates: Receiver<ControlUpdate>) -> Arc<Self> {
        let runner = Arc::new(self);
        runner.control_required.store(true, Ordering::Relaxed);
        runner.control_connected.store(false, Ordering::Relaxed);
        let weak = Arc::downgrade(&runner);
        std::thread::spawn(move || {
            for update in updates {
                let Some(runner) = weak.upgrade() else {
                    break;
                };
                if update.disconnect {
                    runner.control_disconnect();
                    let _ = update.ack.send(ControlAck {
                        version: update.version,
                        ok: true,
                        error: None,
                    });
                    continue;
                }
                let current = runner.control_version.load(Ordering::Relaxed);
                if update.version < current || (update.version == current && !update.reconnect) {
                    let _ = update.ack.send(ControlAck {
                        version: update.version,
                        ok: false,
                        error: Some("control version is not newer than the applied version".into()),
                    });
                    continue;
                }
                let result = runner.apply_grants(update.grants);
                let ok = result.is_ok();
                let error = result.err().map(|error| error.to_string());
                if ok {
                    runner
                        .control_version
                        .store(update.version, Ordering::Relaxed);
                    runner.control_connected.store(true, Ordering::Relaxed);
                } else {
                    runner.control_disconnect();
                }
                let _ = update.ack.send(ControlAck {
                    version: update.version,
                    ok,
                    error,
                });
            }
            if let Some(runner) = weak.upgrade() {
                runner.control_disconnect();
            }
        });
        runner
    }

    pub fn control_connected(&self) -> bool {
        self.control_connected.load(Ordering::Relaxed)
    }

    pub fn control_version(&self) -> u64 {
        self.control_version.load(Ordering::Relaxed)
    }

    fn control_disconnect(&self) {
        self.control_connected.store(false, Ordering::Relaxed);
        let _ = self.cancel_active();
    }

    pub fn with_remote_workspace(mut self, handle: impl Into<String>) -> Self {
        self.workspace_mode = WorkspaceMode::Remote(handle.into());
        self
    }

    pub fn upload_workspace(&self, files: Vec<WorkspaceFile>) -> Result<(), EvidenceError> {
        let WorkspaceMode::Remote(handle) = &self.workspace_mode else {
            return Err(EvidenceError::Runner(
                "workspace upload requires remote workspace mode".into(),
            ));
        };
        let _response = self.call(
            self.allocate_request_id(),
            "command",
            None,
            None,
            WorkerRequestKind::Upload {
                handle: handle.clone(),
                files,
            },
        )?;
        Ok(())
    }

    pub fn download_workspace(
        &self,
        paths: Vec<String>,
    ) -> Result<Vec<WorkspaceFile>, EvidenceError> {
        let WorkspaceMode::Remote(handle) = &self.workspace_mode else {
            return Err(EvidenceError::Runner(
                "workspace download requires remote workspace mode".into(),
            ));
        };
        let response = self.call(
            self.allocate_request_id(),
            "command",
            None,
            None,
            WorkerRequestKind::Download {
                handle: handle.clone(),
                paths,
            },
        )?;
        Ok(response.files)
    }

    fn workspace_location(&self, root: &Path) -> WorkspaceLocation {
        match &self.workspace_mode {
            WorkspaceMode::Local => WorkspaceLocation::Local {
                path: root.display().to_string(),
            },
            WorkspaceMode::Remote(handle) => WorkspaceLocation::Remote {
                handle: handle.clone(),
            },
        }
    }

    pub fn with_grant_source(mut self, source: WorkerGrantSource) -> Self {
        self.grant_source = Some(source);
        self.trust_required.store(true, Ordering::Relaxed);
        self
    }

    pub fn pool_health(&self) -> PoolHealth {
        self.pool.health()
    }

    pub fn health(&self) -> RunnerHealth {
        RunnerHealth {
            pool: self.pool.health(),
            active_requests: self.active.lock().map(|active| active.len()).unwrap_or(0),
            queued_requests: self.queued.lock().map(|queued| queued.len()).unwrap_or(0),
            control_required: self.control_required.load(Ordering::Relaxed),
            control_connected: self.control_connected.load(Ordering::Relaxed),
            control_version: self.control_version.load(Ordering::Relaxed),
        }
    }

    pub fn allocate_request_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn cancel(&self, id: u64) -> bool {
        let request = self
            .active
            .lock()
            .ok()
            .and_then(|mut active| active.remove(&id));
        if let Some(request) = request {
            if let Ok(mut guard) = request.child.lock() {
                if let Some(mut child) = guard.take() {
                    terminate_worker(&mut child);
                    return true;
                }
            }
            return false;
        }
        let queued = self
            .queued
            .lock()
            .map(|mut queued| queued.remove(&id))
            .unwrap_or(false);
        if queued {
            if let Ok(mut cancelled) = self.cancelled.lock() {
                cancelled.insert(id);
            }
            return true;
        }
        false
    }

    pub fn cancel_active(&self) -> usize {
        let mut ids = self
            .active
            .lock()
            .map(|active| active.keys().copied().collect::<Vec<_>>())
            .unwrap_or_default();
        if let Ok(queued) = self.queued.lock() {
            ids.extend(queued.iter().copied());
        }
        ids.into_iter().filter(|id| self.cancel(*id)).count()
    }

    fn receipt(
        &self,
        response: &WorkerResponse,
        run_id: Option<&str>,
        node: Option<&str>,
        action: &str,
        output_sha256: &str,
        tree_sha256: Option<&str>,
    ) -> Result<Option<WorkerReceipt>, EvidenceError> {
        let Some(receipt) = &response.receipt else {
            if self.trust_required.load(Ordering::Relaxed) && run_id.is_some() {
                return Err(EvidenceError::Runner(
                    "worker response is missing a receipt".into(),
                ));
            }
            return Ok(None);
        };
        verify_worker_receipt(receipt).map_err(|error| EvidenceError::Runner(error.to_string()))?;
        receipt
            .claim
            .assert_binding(
                run_id.unwrap_or_default(),
                node,
                action,
                output_sha256,
                tree_sha256,
            )
            .map_err(|error| EvidenceError::Runner(error.to_string()))?;
        if response.worker_public_key.as_deref() != Some(&receipt.claim.worker_public_key) {
            return Err(EvidenceError::Runner(
                "worker receipt key does not match the response key".into(),
            ));
        }
        if let Some(grant_id) = &receipt.claim.grant_id {
            let grants = self.current_grants()?;
            let grant = grants
                .iter()
                .find(|grant| &grant.claim.grant_id == grant_id)
                .ok_or_else(|| {
                    EvidenceError::Runner(format!(
                        "worker receipt references an unknown grant: {grant_id}"
                    ))
                })?;
            grant
                .claim
                .assert_active_at(&gts_model::now())
                .map_err(|error| EvidenceError::Runner(error.to_string()))?;
            grant
                .claim
                .assert_action(action)
                .map_err(|error| EvidenceError::Runner(error.to_string()))?;
            grant
                .claim
                .assert_scope(run_id, node)
                .map_err(|error| EvidenceError::Runner(error.to_string()))?;
            if grant.claim.worker_public_key != receipt.claim.worker_public_key {
                return Err(EvidenceError::Runner(
                    "worker receipt grant does not match the worker key".into(),
                ));
            }
        }
        Ok(Some(receipt.clone()))
    }

    fn current_grants(&self) -> Result<Vec<WorkerGrant>, EvidenceError> {
        match &self.grant_source {
            Some(source) => source().map_err(EvidenceError::Runner),
            None => self
                .worker_grants
                .lock()
                .map(|grants| grants.clone())
                .map_err(|_| EvidenceError::Runner("worker grants are poisoned".into())),
        }
    }

    fn selected_grant(
        &self,
        grants: &[WorkerGrant],
        action: &str,
        run_id: Option<&str>,
        node: Option<&str>,
    ) -> Option<String> {
        let matching = grants
            .iter()
            .filter(|grant| {
                grant.claim.assert_active_at(&gts_model::now()).is_ok()
                    && grant.claim.assert_action(action).is_ok()
                    && grant.claim.assert_scope(run_id, node).is_ok()
            })
            .collect::<Vec<_>>();
        let keys = matching
            .iter()
            .map(|grant| grant.claim.worker_public_key.clone())
            .collect::<std::collections::BTreeSet<_>>();
        if keys.len() != 1 {
            return None;
        }
        let grant = matching.first()?;
        let static_key_matches = self.worker_keys.is_empty()
            || self.worker_keys.iter().any(|key| {
                public_key_pem(key).ok().as_deref() == Some(grant.claim.worker_public_key.as_str())
            });
        static_key_matches.then(|| grant.claim.grant_id.clone())
    }

    fn call(
        &self,
        id: u64,
        action: &str,
        run_id: Option<&str>,
        node: Option<&str>,
        request: WorkerRequestKind,
    ) -> Result<WorkerResponse, EvidenceError> {
        if self.control_required.load(Ordering::Relaxed)
            && !self.control_connected.load(Ordering::Relaxed)
        {
            return Err(EvidenceError::Runner(
                "worker control channel is disconnected".into(),
            ));
        }
        let grants = self.current_grants()?;
        for grant in &grants {
            verify_worker_grant(grant).map_err(|error| EvidenceError::Runner(error.to_string()))?;
        }
        let mut request = WorkerRequest {
            protocol: WORKER_PROTOCOL.into(),
            id,
            auth: self.auth_token.clone(),
            grant_id: self.selected_grant(&grants, action, run_id, node),
            authority_public_key: None,
            signature: None,
            request,
        };
        if let Some(key) = &self.authority_key {
            let payload = request_payload(&request)
                .map_err(|error| EvidenceError::Runner(error.to_string()))?;
            let signature = key.sign(&payload);
            request.authority_public_key = Some(
                public_key_pem(&key.verifying_key())
                    .map_err(|error| EvidenceError::Runner(error.to_string()))?,
            );
            request.signature = Some(hex_encode(&signature.to_bytes()));
        }
        let require_signature = self.trust_required.load(Ordering::Relaxed)
            || self.grant_source.is_some()
            || !self.worker_keys.is_empty()
            || !grants.is_empty();
        let timeout = match &request.request {
            WorkerRequestKind::Command { timeout_secs, .. } => Duration::from_secs(*timeout_secs),
            _ => self.timeout,
        };
        let mut attempt = 0;
        let _registration = RequestRegistration { runner: self, id };
        loop {
            if let Ok(mut queued) = self.queued.lock() {
                queued.insert(id);
            }
            let mut lease = self.pool.acquire(
                &self.command,
                self.max_response_bytes,
                self.auth_token.as_deref(),
            )?;
            let child = lease.connection().child_handle();
            if let Ok(mut active) = self.active.lock() {
                active.insert(
                    id,
                    ActiveRequest {
                        child,
                        action: action.into(),
                        run_id: run_id.map(str::to_string),
                        node: node.map(str::to_string),
                    },
                );
            }
            if let Ok(mut queued) = self.queued.lock() {
                queued.remove(&id);
            }
            let cancelled = self
                .cancelled
                .lock()
                .map(|mut cancelled| cancelled.remove(&id))
                .unwrap_or(false);
            if cancelled {
                if let Ok(mut active) = self.active.lock() {
                    active.remove(&id);
                }
                lease.discard();
                return Err(EvidenceError::Runner("worker request was cancelled".into()));
            }
            let transport = lease.connection().request(&request, timeout);
            if let Ok(mut active) = self.active.lock() {
                active.remove(&id);
            }
            let response = match transport {
                Ok(response) => response,
                Err(error) => {
                    lease.discard();
                    if attempt < self.retries {
                        attempt += 1;
                        continue;
                    }
                    return Err(error);
                }
            };
            let signature_ok = if !require_signature {
                Ok(())
            } else {
                verify_worker_response(&response, &self.worker_keys, &grants, action, run_id, node)
            };
            let validated = if let Err(error) = signature_ok {
                Err(EvidenceError::Runner(format!(
                    "worker response signature invalid: {error}"
                )))
            } else if response.protocol != WORKER_PROTOCOL {
                Err(EvidenceError::Runner(format!(
                    "unsupported worker protocol: {}",
                    response.protocol
                )))
            } else if response.id != id {
                Err(EvidenceError::Runner(format!(
                    "worker response id {} does not match request {id}",
                    response.id
                )))
            } else if !response.ok {
                Err(EvidenceError::Runner(
                    response
                        .error
                        .unwrap_or_else(|| "worker reported failure".into()),
                ))
            } else {
                Ok(response)
            };
            if validated.is_err() {
                lease.discard();
            }
            return validated;
        }
    }
}

impl RemoteTestRunner {
    pub fn run_test_with_id(
        &self,
        id: u64,
        root: &Path,
        graph: &RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError> {
        let node = graph.test(test_id).and_then(|test| test.node.as_deref());
        let response = self.call(
            id,
            "test",
            Some(&graph.run.id),
            node,
            WorkerRequestKind::Test {
                run_id: graph.run.id.clone(),
                graph: Box::new(graph.clone()),
                test_id: test_id.into(),
                workspace: self.workspace_location(root),
            },
        )?;
        let mut observation = response
            .observation
            .clone()
            .ok_or_else(|| EvidenceError::Runner("worker returned no observation".into()))?;
        let receipt = self.receipt(
            &response,
            Some(&graph.run.id),
            node,
            "test",
            &observation.output_sha256,
            Some(&observation.tree_sha256),
        )?;
        observation.worker_receipt = receipt;
        Ok(observation)
    }

    pub fn run_command_with_id(
        &self,
        id: u64,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        let response = self.call(
            id,
            "command",
            None,
            None,
            WorkerRequestKind::Command {
                run_id: None,
                node: None,
                argv: argv.to_vec(),
                workspace: self.workspace_location(root),
                timeout_secs: timeout.as_secs(),
            },
        )?;
        let command = response
            .command
            .clone()
            .ok_or_else(|| EvidenceError::Runner("worker returned no command output".into()))?;
        let output = hex_decode(&command.output_hex)?;
        if gts_model::sha256_hex(&output) != command.output_sha256 {
            return Err(EvidenceError::Runner(
                "worker command output hash mismatch".into(),
            ));
        }
        let output_sha256 = command.output_sha256.clone();
        let receipt = self.receipt(&response, None, None, "command", &output_sha256, None)?;
        Ok(CommandOutput {
            exit_code: command.exit_code,
            stdout: output,
            stderr: Vec::new(),
            output_truncated: command.output_truncated,
            output_sha256: Some(output_sha256),
            worker_receipt: receipt,
        })
    }
}

impl TestRunner for RemoteTestRunner {
    fn health(&self) -> Option<gts_kernel::RunnerHealthReport> {
        let health = RemoteTestRunner::health(self);
        Some(gts_kernel::RunnerHealthReport {
            active_workers: health.pool.active,
            idle_workers: health.pool.idle,
            max_workers: health.pool.max,
            active_requests: health.active_requests,
            queued_requests: health.queued_requests,
            control_required: health.control_required,
            control_connected: health.control_connected,
            control_version: health.control_version,
        })
    }

    fn run_test(
        &self,
        root: &Path,
        graph: &RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError> {
        self.run_test_with_id(self.allocate_request_id(), root, graph, test_id)
    }

    fn run_command(
        &self,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        self.run_command_with_id(self.allocate_request_id(), argv, root, timeout)
    }

    fn run_command_scoped(
        &self,
        run_id: Option<&str>,
        node: Option<&str>,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        let id = self.allocate_request_id();
        let response = self.call(
            id,
            "command",
            run_id,
            node,
            WorkerRequestKind::Command {
                run_id: run_id.map(str::to_string),
                node: node.map(str::to_string),
                argv: argv.to_vec(),
                workspace: self.workspace_location(root),
                timeout_secs: timeout.as_secs(),
            },
        )?;
        let command = response
            .command
            .clone()
            .ok_or_else(|| EvidenceError::Runner("worker returned no command output".into()))?;
        let output = hex_decode(&command.output_hex)?;
        if gts_model::sha256_hex(&output) != command.output_sha256 {
            return Err(EvidenceError::Runner(
                "worker command output hash mismatch".into(),
            ));
        }
        let output_sha256 = command.output_sha256.clone();
        let receipt = self.receipt(&response, run_id, node, "command", &output_sha256, None)?;
        Ok(CommandOutput {
            exit_code: command.exit_code,
            stdout: output,
            stderr: Vec::new(),
            output_truncated: command.output_truncated,
            output_sha256: Some(output_sha256),
            worker_receipt: receipt,
        })
    }
}
fn verify_worker_response(
    response: &WorkerResponse,
    allowed: &[VerifyingKey],
    grants: &[WorkerGrant],
    action: &str,
    run_id: Option<&str>,
    node: Option<&str>,
) -> Result<(), IdentityError> {
    let public_key = response
        .worker_public_key
        .as_deref()
        .ok_or_else(|| IdentityError::Invalid("worker response is unsigned".into()))?;
    let signature = response
        .signature
        .as_deref()
        .ok_or_else(|| IdentityError::Invalid("worker response is unsigned".into()))?;
    let key = verifying_key_from_pem(public_key)?;
    let grant_allows = grants.iter().any(|grant| {
        verifying_key_from_pem(&grant.claim.worker_public_key)
            .map(|grant_key| grant_key == key)
            .unwrap_or(false)
            && grant.claim.assert_active_at(&gts_model::now()).is_ok()
            && grant.claim.assert_action(action).is_ok()
            && grant.claim.assert_scope(run_id, node).is_ok()
    });
    if !allowed.contains(&key) && !grant_allows {
        return Err(IdentityError::Invalid(format!(
            "worker response key is not authorized for {action}"
        )));
    }
    let payload = response_payload(response)?;
    let bytes = hex_decode(signature).map_err(|error| IdentityError::Invalid(error.to_string()))?;
    let array: [u8; 64] = bytes
        .as_slice()
        .try_into()
        .map_err(|_| IdentityError::Invalid("worker signature length".into()))?;
    key.verify_strict(&payload, &ed25519_dalek::Signature::from_bytes(&array))
        .map_err(|error| IdentityError::Crypto(format!("worker signature invalid: {error}")))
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
