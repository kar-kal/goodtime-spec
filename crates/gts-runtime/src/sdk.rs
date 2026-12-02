//! Typed SDK over the host JSON-RPC broker.

use gts_broker::Broker;
use gts_host_protocol::{
    MAX_FRAME_BYTES, PROTOCOL_VERSION, Request, Response, decode_frame, encode_request,
};
use gts_kernel::{App, WorkerGrantRequest};
use gts_model::{ActorIdentity, Event, Profile, RunGraph, RunKind};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};

#[derive(Debug, thiserror::Error)]
pub enum SdkError {
    #[error("transport: {0}")]
    Transport(String),
    #[error("rpc {code}: {message}")]
    Rpc { code: i32, message: String },
    #[error("decode: {0}")]
    Decode(String),
    #[error("response id mismatch: expected {expected}, got {actual}")]
    IdMismatch { expected: u64, actual: u64 },
}

pub trait Transport {
    fn request(&mut self, request: Request) -> Result<Response, SdkError>;
}

pub struct InProcessTransport {
    broker: Broker,
}

impl InProcessTransport {
    pub fn new(app: App) -> Self {
        Self {
            broker: Broker::new(app),
        }
    }
}

impl Transport for InProcessTransport {
    fn request(&mut self, request: Request) -> Result<Response, SdkError> {
        Ok(self.broker.handle(request))
    }
}

pub struct FrameTransport<R, W> {
    reader: R,
    writer: W,
}

impl<R, W> FrameTransport<R, W> {
    pub fn new(reader: R, writer: W) -> Self {
        Self { reader, writer }
    }
}

impl<R: BufRead, W: Write> Transport for FrameTransport<R, W> {
    fn request(&mut self, request: Request) -> Result<Response, SdkError> {
        let bytes =
            encode_request(&request).map_err(|error| SdkError::Transport(error.to_string()))?;
        self.writer
            .write_all(&bytes)
            .and_then(|()| self.writer.flush())
            .map_err(|error| SdkError::Transport(error.to_string()))?;
        let mut line = Vec::new();
        let read = self
            .reader
            .by_ref()
            .take((MAX_FRAME_BYTES + 1) as u64)
            .read_until(b'\n', &mut line)
            .map_err(|error| SdkError::Transport(error.to_string()))?;
        if read == 0 {
            return Err(SdkError::Transport("host closed the connection".into()));
        }
        if line.len() > MAX_FRAME_BYTES || !line.ends_with(b"\n") {
            return Err(SdkError::Transport("invalid host frame".into()));
        }
        let value = decode_frame(&line).map_err(|error| SdkError::Transport(error.to_string()))?;
        serde_json::from_value(value).map_err(|error| SdkError::Decode(error.to_string()))
    }
}

pub struct Client<T> {
    transport: T,
    actor: ActorIdentity,
    next_id: u64,
}

impl<T: Transport> Client<T> {
    pub fn new(transport: T, actor: ActorIdentity) -> Self {
        Self {
            transport,
            actor,
            next_id: 1,
        }
    }

    pub fn actor(&self) -> &ActorIdentity {
        &self.actor
    }

    pub fn initialize(&mut self, capabilities: &[&str]) -> Result<Value, SdkError> {
        self.send(
            "initialize",
            json!({
                "protocol": PROTOCOL_VERSION,
                "capabilities": capabilities,
            }),
        )
    }

    pub fn init(
        &mut self,
        name: &str,
        kind: RunKind,
        profile: Profile,
    ) -> Result<RunGraph, SdkError> {
        self.invoke(
            "init",
            json!({
                "name": name,
                "kind": kind,
                "profile": profile,
            }),
        )
    }

    pub fn worker_enroll(
        &mut self,
        request: WorkerGrantRequest,
    ) -> Result<gts_kernel::WorkerGrant, SdkError> {
        let result = self.invoke(
            "worker.enroll",
            serde_json::to_value(request).map_err(Self::encode)?,
        )?;
        Self::decode_field(&result, "grant")
    }

    pub fn worker_revoke(&mut self, grant_id: &str, reason: &str) -> Result<Event, SdkError> {
        self.invoke(
            "worker.revoke",
            json!({
                "grant_id": grant_id,
                "reason": reason,
            }),
        )
    }

    pub fn worker_registry(&mut self) -> Result<gts_kernel::WorkerRegistryReport, SdkError> {
        self.invoke("workers", Value::Null)
    }

    pub fn audit(&mut self) -> Result<gts_kernel::AuditReport, SdkError> {
        self.invoke("audit", Value::Null)
    }

    pub fn rotate_authority(&mut self) -> Result<Event, SdkError> {
        self.invoke("lease.rotate", json!({}))
    }

    pub fn invoke<V: DeserializeOwned>(
        &mut self,
        command: &str,
        args: Value,
    ) -> Result<V, SdkError> {
        let result = self.send(
            "app.invoke",
            json!({
                "actor": self.actor,
                "command": command,
                "args": args,
            }),
        )?;
        serde_json::from_value(result).map_err(|error| SdkError::Decode(error.to_string()))
    }

    fn send(&mut self, method: &str, params: Value) -> Result<Value, SdkError> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let request = Request {
            jsonrpc: "2.0".into(),
            id,
            method: method.into(),
            params,
        };
        let response = self.transport.request(request)?;
        if response.id != id {
            return Err(SdkError::IdMismatch {
                expected: id,
                actual: response.id,
            });
        }
        if let Some(error) = response.error {
            return Err(SdkError::Rpc {
                code: error.code,
                message: error.message,
            });
        }
        response
            .result
            .ok_or_else(|| SdkError::Decode("response has no result".into()))
    }

    fn decode_field<V: DeserializeOwned>(value: &Value, field: &str) -> Result<V, SdkError> {
        let field = value
            .get(field)
            .ok_or_else(|| SdkError::Decode(format!("missing field {field}")))?;
        serde_json::from_value(field.clone()).map_err(|error| SdkError::Decode(error.to_string()))
    }

    fn encode(error: serde_json::Error) -> SdkError {
        SdkError::Decode(error.to_string())
    }
}
