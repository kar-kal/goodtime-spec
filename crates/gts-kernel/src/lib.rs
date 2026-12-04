//! Application policy: every mutation crosses one validated transaction boundary.

mod bundle;
mod bundle_support;
mod declarations;
mod diagnostics;
pub use bundle_support::archive_binding_from_texts;
pub use diagnostics::{
    AuditEventEntry, AuditReport, ProofEffectEntry, ProofExemptionEntry, ProofNodeEntry,
    ProofReport, ProofRequirementEntry,
};
pub use gts_identity::{
    Checkpoint, CheckpointClaim, ReviewAttestation, WorkLease, WorkLeaseExecution, WorkLeaseUse,
    WorkerGrant,
};
pub use gts_verify::BundleVerification;
pub use lease::{WorkLeaseRequest, WorkerGrantRequest};
pub use ports::{
    ArtifactPort, BundleDestinationPort, CheckFn, Clock, EvidencePort, FileStore, LocalArtifacts,
    LocalBundleDestination, LocalEvidence, LocalTestRunner, LocalTree, LocalWorkspace, ReferenceFn,
    RunnerHealthReport, StorePort, SystemClock, TestRunner, TreePort, WorkspacePort,
};
mod effect;
mod evidence;
mod lease;
mod lifecycle;
mod ports;
mod workflow;
mod worktree;

use gts_capability::{
    Action, CapabilityError, CapabilityKind, CapabilityRegistry, CapabilityRequest,
    CapabilityReservation, authorize,
};
use gts_evidence::{CheckReport, argv_for};
use gts_model::{
    ActorIdentity, DeliveryDefinition, Event, EventBody, EventLog, EvidenceScope, EvidenceStrength,
    EvidenceSubjectKind, ExecutionPolicy, Gate, ModelError, Node, ObservationData, Requirement,
    Run, RunGraph, RunKind, RunnerKind, Scenario, SemanticDisposition, SemanticKind, SemanticRun,
    SessionOutcome, TestDecl, Verdict,
};
use gts_store::{Snapshot, StoreError};
use gts_workflow::{Projection, RunStatus, project};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Rejected(String),
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Model(#[from] ModelError),
    #[error("{0}")]
    Store(StoreError),
    #[error("{0}")]
    Evidence(#[from] gts_evidence::EvidenceError),
    #[error("{0}")]
    Workflow(#[from] gts_workflow::WorkflowError),
    #[error("{0}")]
    Capability(#[from] CapabilityError),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Nexus(#[from] gts_nexus::NexusError),
    #[error("{0}")]
    Artifact(#[from] gts_artifact::ArtifactError),
    #[error("{0}")]
    Verify(#[from] gts_verify::VerifyError),
    #[error("{0}")]
    Identity(#[from] gts_identity::IdentityError),
    #[error("workspace changed during operation; retry")]
    Conflict,
}

impl From<StoreError> for AppError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Conflict => AppError::Conflict,
            other => AppError::Store(other),
        }
    }
}

pub struct NewTest {
    pub text: String,
    pub node: Option<String>,
    pub verifies: Vec<String>,
    pub scenarios: Vec<String>,
    pub runner: RunnerKind,
    pub file: Option<String>,
    pub selector: Option<String>,
    pub external: bool,
    pub custom_argv: Vec<String>,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NextAction {
    pub command: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NextReport {
    pub run_status: RunStatus,
    pub delivery_ok: bool,
    pub actions: Vec<NextAction>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BundleExportReport {
    pub path: String,
    pub files: usize,
    pub artifacts: usize,
    pub merkle_root: String,
    pub compressed: bool,
    pub archive_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BundleSignatureReport {
    pub path: String,
    pub algorithm: String,
    pub manifest_sha256: String,
    pub public_key_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleTrust {
    pub bundle: PathBuf,
    pub public_key: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthorityRotationEntry {
    pub previous_public_key: String,
    pub next_public_key: String,
    pub rotated_at: String,
    pub seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustAnchorReport {
    pub current_public_key: Option<String>,
    pub rotations: Vec<AuthorityRotationEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerRegistryEntry {
    pub grant_id: String,
    pub principal: String,
    pub worker_public_key: String,
    pub actions: Vec<String>,
    pub run_id: Option<String>,
    pub node: Option<String>,
    pub issued_at: String,
    pub expires_at: String,
    pub status: String,
    pub enrolled_seq: u64,
    pub revoked_seq: Option<u64>,
    pub revoked_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerRegistryReport {
    pub run: String,
    pub authority: TrustAnchorReport,
    pub workers: Vec<WorkerRegistryEntry>,
    pub active_grants: Vec<WorkerGrant>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArchiveBinding {
    pub run_id: String,
    pub run_sha256: String,
    pub events_sha256: String,
    pub artifacts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArtifactRetentionPlan {
    pub tree_sha256: String,
    pub eligible_runs: Vec<String>,
    pub archive_bindings: Vec<ArchiveBinding>,
    pub candidates: Vec<String>,
    pub retained_current: Vec<String>,
    pub retained_archived: Vec<String>,
    pub invalid_entries: Vec<String>,
    pub candidate_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArtifactGcReport {
    pub pruned: Vec<String>,
    pub reason: String,
    pub event_seq: u64,
    pub trash_path: Option<String>,
    pub cleanup_warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileSignatureReport {
    pub path: String,
    pub algorithm: String,
    pub file_sha256: String,
    pub public_key_sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileVerification {
    pub ok: bool,
    pub file_sha256: String,
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FederatedBundleReport {
    pub node: String,
    pub round: u32,
    pub subject_kind: EvidenceSubjectKind,
    pub subject_run_id: String,
    pub bundle_sha256: String,
    pub manifest_sha256: String,
    pub merkle_root: String,
    pub public_key_sha256: String,
    pub tree_sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnapshotAttestationReport {
    pub node: String,
    pub round: u32,
    pub subject_kind: EvidenceSubjectKind,
    pub snapshot_path: String,
    pub snapshot_sha256: String,
    pub tree_sha256: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EffectPlanReport {
    pub id: String,
    pub node: String,
    pub command: Vec<String>,
    pub effect_sha256: String,
    pub rollback_hint: String,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct EffectExecutionReport {
    pub id: String,
    pub node: String,
    pub effect_sha256: String,
    pub gate: String,
    pub exit_code: i32,
    pub output_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeConflictStrategy {
    #[default]
    Manual,
    Ours,
    Theirs,
}

impl WorktreeConflictStrategy {
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "manual" => Ok(Self::Manual),
            "ours" => Ok(Self::Ours),
            "theirs" => Ok(Self::Theirs),
            other => Err(reject(format!(
                "unsupported worktree conflict strategy {other}; expected manual, ours, or theirs"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Ours => "ours",
            Self::Theirs => "theirs",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct WorktreeReport {
    pub node: String,
    pub session: String,
    pub path: String,
    pub branch: String,
    pub base_commit: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorktreeReconcileReport {
    pub node: String,
    pub session: String,
    pub path: String,
    pub merged_commit: String,
    pub tree_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_strategy: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conflicted_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorktreeSyncReport {
    pub node: String,
    pub session: String,
    pub path: String,
    pub branch: String,
    pub synced_commit: String,
    pub clean: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conflicted_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrashCleanupReport {
    pub removed: Vec<String>,
}

const MAX_EVIDENCE_READ_BYTES: u64 = 512 * 1024 * 1024;

pub(crate) fn broad_reinclude_warnings(patterns: &[String]) -> Vec<String> {
    let mut warnings = Vec::new();
    for pattern in patterns {
        let trimmed = pattern.trim();
        let is_broad = matches!(trimmed, "*" | "**" | "**/*" | "./*" | "./**")
            || (trimmed.starts_with("*.") && !trimmed.contains('/'));
        if is_broad {
            warnings.push(format!(
                "broad reinclude pattern `{trimmed}` may reintroduce noise and weaken freshness"
            ));
        }
    }
    warnings
}

pub(crate) fn list_artifact_trash(root: &Path) -> Vec<String> {
    let artifacts_dir = root.join(gts_store::STATE_DIR).join("artifacts");
    let Ok(entries) = std::fs::read_dir(&artifacts_dir) else {
        return Vec::new();
    };
    let mut trash = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with("gc-")
            && entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false)
        {
            trash.push(format!("{}/artifacts/{name_str}", gts_store::STATE_DIR));
        }
    }
    trash.sort();
    trash
}

#[derive(Debug, Clone, Serialize)]
pub struct LifecycleChallenge {
    pub token: String,
    pub details: String,
    pub tree_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CycleArchiveBinding {
    run_sha256: String,
    events_sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApprovalChallenge {
    pub token: String,
    pub details: String,
    pub tree_sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub ok: bool,
    pub problems: Vec<String>,
    pub warnings: Vec<String>,
    pub info: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyKey {
    AllowCustomRunner,
    AllowExternalTests,
    RequireTestFile,
}

pub struct App {
    pub root: PathBuf,
    pub store: Arc<dyn StorePort>,
    capabilities: Arc<CapabilityRegistry>,
    operation_id: Mutex<Option<String>>,
    clock: Arc<dyn Clock>,
    test_runner: Arc<dyn TestRunner>,
    tree: Arc<dyn TreePort>,
    artifacts: Arc<dyn ArtifactPort>,
    evidence: Arc<dyn EvidencePort>,
    workspace: Arc<dyn WorkspacePort>,
    bundle_destination: Arc<dyn BundleDestinationPort>,
    authority_private_path: Option<PathBuf>,
    authority_public_path: Option<PathBuf>,
}

mod app;

fn ensure_active(workflow: &Projection) -> Result<(), AppError> {
    match workflow.run_status {
        RunStatus::Delivered => Err(reject(
            "run is delivered; reopen before changing workflow claims",
        )),
        RunStatus::Closed => Err(reject("run is closed")),
        RunStatus::Active | RunStatus::Reopened => Ok(()),
    }
}

fn read_inside(root: &Path, relative: &str) -> Result<Vec<u8>, AppError> {
    let path = Path::new(relative);
    if path.is_absolute() {
        return Err(reject("path must be workspace-relative"));
    }
    let root = root
        .canonicalize()
        .map_err(|error| AppError::Io(error.to_string()))?;
    let canonical = root
        .join(path)
        .canonicalize()
        .map_err(|error| AppError::Io(error.to_string()))?;
    if !canonical.starts_with(&root) {
        return Err(reject("path escapes workspace"));
    }
    let metadata =
        std::fs::metadata(&canonical).map_err(|error| AppError::Io(error.to_string()))?;
    if metadata.len() > MAX_EVIDENCE_READ_BYTES {
        return Err(reject(format!(
            "evidence file exceeds the {MAX_EVIDENCE_READ_BYTES}-byte read limit"
        )));
    }
    std::fs::read(canonical).map_err(|error| AppError::Io(error.to_string()))
}

fn read_report_hash(
    root: &Path,
    relative: &str,
    artifacts: &dyn ArtifactPort,
    workspace: &dyn WorkspacePort,
) -> Result<(String, Vec<u8>), AppError> {
    let bytes = workspace.read(root, relative)?;
    let hash = artifacts.put_bytes(&bytes)?;
    Ok((hash, bytes))
}

fn slug(name: &str) -> String {
    let words: Vec<String> = name
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(4)
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        "run".into()
    } else {
        words.join("-")
    }
}

fn reject(message: impl Into<String>) -> AppError {
    AppError::Rejected(message.into())
}

#[derive(Debug, Deserialize)]
struct SemanticReport {
    frs: Vec<String>,
    mutants: Vec<Mutant>,
}

#[derive(Debug, Deserialize)]
struct Mutant {
    mutant: String,
    file: String,
    line: usize,
    status: String,
}

#[cfg(test)]
mod tests;
