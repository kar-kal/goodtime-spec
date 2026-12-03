use super::*;

pub type WorkerGrantSource = Arc<dyn Fn() -> Result<Vec<WorkerGrant>, String> + Send + Sync>;

pub(crate) enum WorkspaceMode {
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
    pub(crate) updates: Sender<ControlUpdate>,
    pub(crate) acks: Receiver<ControlAck>,
    pub(crate) ack_sender: Sender<ControlAck>,
    pub(crate) next_version: u64,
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
pub(crate) struct SignedWorkerRequest<'a> {
    pub(crate) protocol: &'a str,
    pub(crate) id: u64,
    pub(crate) auth: &'a Option<String>,
    pub(crate) grant_id: &'a Option<String>,
    pub(crate) request: &'a WorkerRequestKind,
}

#[derive(Serialize)]
pub(crate) struct SignedWorkerResponse<'a> {
    pub(crate) protocol: &'a str,
    pub(crate) id: u64,
    pub(crate) ok: bool,
    pub(crate) observation: &'a Option<ObservationData>,
    pub(crate) command: &'a Option<WorkerCommandOutput>,
    pub(crate) receipt: &'a Option<WorkerReceipt>,
    pub(crate) files: &'a [WorkspaceFile],
    pub(crate) error: &'a Option<String>,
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
