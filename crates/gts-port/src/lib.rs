//! Platform-neutral ports for host capabilities.

use gts_model::ActorIdentity;
use gts_workflow::SessionState;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum PortError {
    #[error("{0}")]
    Rejected(String),
    #[error("unsupported capability: {0}")]
    Unsupported(String),
    #[error("{0}")]
    Environment(String),
}

#[derive(Debug, Clone)]
pub struct SpawnRequest {
    pub actor: ActorIdentity,
    pub session: String,
    pub node: String,
    pub parent: String,
}

#[derive(Debug, Clone)]
pub struct SpawnResult {
    pub session: String,
    pub node: String,
    pub round: u32,
    pub status: String,
}

pub trait HostLifecycle {
    fn spawn(&mut self, request: SpawnRequest) -> Result<SpawnResult, PortError>;
    fn wait(&self, session: &str) -> Result<SessionState, PortError>;
    fn cancel(
        &mut self,
        actor: &ActorIdentity,
        session: &str,
        reason: &str,
    ) -> Result<(), PortError>;
    fn notify(&mut self, message: &str) -> Result<(), PortError>;
}

#[derive(Debug, Clone)]
pub struct ApprovalRequest {
    pub actor: ActorIdentity,
    pub subject: String,
    pub operation: String,
    pub scope: String,
    pub tree_sha256: String,
}

#[derive(Debug, Clone)]
pub struct ApprovalChallenge {
    pub token: String,
    pub details: String,
}

pub trait ApprovalProvider {
    fn challenge(&mut self, request: ApprovalRequest) -> Result<ApprovalChallenge, PortError>;
    fn verify(
        &mut self,
        actor: &ActorIdentity,
        token: &str,
        details: &str,
    ) -> Result<(), PortError>;
}

#[derive(Debug, Clone)]
pub struct EvidenceRequest {
    pub actor: ActorIdentity,
    pub command: Vec<String>,
    pub workspace: String,
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct EvidenceResult {
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub output_truncated: bool,
}

pub trait EvidenceRunner {
    fn execute(&mut self, request: EvidenceRequest) -> Result<EvidenceResult, PortError>;
}

pub trait ReportAttestation {
    fn attest(&mut self, actor: &ActorIdentity, report: &str) -> Result<String, PortError>;
    fn lock(&mut self, actor: &ActorIdentity, report: &str) -> Result<(), PortError>;
}

pub trait Clock {
    fn now(&self) -> String;
}

pub trait Notifier {
    fn notify(&mut self, message: &str) -> Result<(), PortError>;
}
