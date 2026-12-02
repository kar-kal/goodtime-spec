//! Application policy: every mutation crosses one validated transaction boundary.

mod bundle;
mod declarations;
mod diagnostics;
pub use bundle::archive_binding_from_texts;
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

impl App {
    pub fn open(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let artifacts = Arc::new(LocalArtifacts::new(&root));
        Self {
            store: Arc::new(FileStore::new(&root)),
            root,
            capabilities: Arc::new(CapabilityRegistry::default()),
            operation_id: Mutex::new(None),
            clock: Arc::new(SystemClock),
            test_runner: Arc::new(LocalTestRunner),
            tree: Arc::new(LocalTree),
            artifacts,
            evidence: Arc::new(LocalEvidence),
            workspace: Arc::new(LocalWorkspace),
            bundle_destination: Arc::new(LocalBundleDestination),
            authority_private_path: None,
            authority_public_path: None,
        }
    }

    pub fn with_authority_paths(
        mut self,
        private: impl Into<PathBuf>,
        public: impl Into<PathBuf>,
    ) -> Self {
        self.authority_private_path = Some(private.into());
        self.authority_public_path = Some(public.into());
        self
    }

    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    pub fn with_test_runner(mut self, test_runner: Arc<dyn TestRunner>) -> Self {
        self.test_runner = test_runner;
        self
    }

    pub fn with_store(mut self, store: Arc<dyn StorePort>) -> Self {
        self.store = store;
        self
    }

    pub fn with_tree(mut self, tree: Arc<dyn TreePort>) -> Self {
        self.tree = tree;
        self
    }

    pub fn with_artifacts(mut self, artifacts: Arc<dyn ArtifactPort>) -> Self {
        self.artifacts = artifacts;
        self
    }

    pub fn with_evidence(mut self, evidence: Arc<dyn EvidencePort>) -> Self {
        self.evidence = evidence;
        self
    }

    pub fn with_workspace(mut self, workspace: Arc<dyn WorkspacePort>) -> Self {
        self.workspace = workspace;
        self
    }

    pub fn with_bundle_destination(
        mut self,
        bundle_destination: Arc<dyn BundleDestinationPort>,
    ) -> Self {
        self.bundle_destination = bundle_destination;
        self
    }

    pub fn open_with_durable_grants(root: impl Into<PathBuf>) -> Result<Self, AppError> {
        let root = root.into();
        let registry =
            CapabilityRegistry::open(root.join(gts_store::STATE_DIR).join("grants.json"))?;
        let artifacts = Arc::new(LocalArtifacts::new(&root));
        Ok(Self {
            store: Arc::new(FileStore::new(&root)),
            root,
            capabilities: Arc::new(registry),
            operation_id: Mutex::new(None),
            clock: Arc::new(SystemClock),
            test_runner: Arc::new(LocalTestRunner),
            tree: Arc::new(LocalTree),
            artifacts,
            evidence: Arc::new(LocalEvidence),
            workspace: Arc::new(LocalWorkspace),
            bundle_destination: Arc::new(LocalBundleDestination),
            authority_private_path: None,
            authority_public_path: None,
        })
    }

    pub fn init(
        &self,
        name: &str,
        kind: RunKind,
        profile: gts_model::Profile,
    ) -> Result<RunGraph, AppError> {
        if name.trim().is_empty() {
            return Err(reject("run name must not be empty"));
        }
        let slug = slug(name);
        let graph = RunGraph::new(Run {
            id: format!("001-{slug}"),
            name: name.into(),
            kind,
            profile,
            workspace: ".".into(),
            created: self.clock.now(),
        });
        self.store.init(&graph)?;
        Ok(graph)
    }

    pub fn snapshot(&self) -> Result<Snapshot, AppError> {
        Ok(self.store.load()?)
    }

    pub fn status(&self) -> Result<serde_json::Value, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let report = self
            .evidence
            .assess(&snapshot.graph, &snapshot.events, &self.root, tree)?;
        let semantic: Vec<_> = snapshot
            .events
            .events
            .iter()
            .filter_map(|event| match &event.body {
                EventBody::Semantic {
                    provider,
                    kind,
                    strength,
                    tree_sha256,
                    run,
                    ..
                } => Some(serde_json::json!({
                    "provider": provider,
                    "kind": kind,
                    "strength": strength,
                    "observed": run.is_some(),
                    "tree_sha256": tree_sha256,
                })),
                _ => None,
            })
            .collect();
        Ok(serde_json::json!({
            "run": snapshot.graph.run.id,
            "kind": snapshot.graph.run.kind,
            "profile": snapshot.graph.run.profile,
            "policy": snapshot.graph.policy,
            "scope": snapshot.graph.scope,
            "run_status": workflow.run_status,
            "nodes": workflow.statuses,
            "rounds": workflow.rounds,
            "sessions": workflow.sessions,
            "escalations": workflow.escalations,
            "semantic": semantic,
            "delivery_ok": report.ok,
            "tree_sha256": report.tree_sha256,
            "failures": report.failures,
        }))
    }

    pub fn set_operation_id(&self, operation_id: Option<String>) {
        *self.operation_id.lock().expect("operation id poisoned") = operation_id;
    }

    fn current_operation_id(&self) -> Option<String> {
        self.operation_id
            .lock()
            .expect("operation id poisoned")
            .clone()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn issue_capability(
        &self,
        actor: &ActorIdentity,
        kind: CapabilityKind,
        node: Option<&str>,
        round: Option<u32>,
        tree: Option<&str>,
        subject: Option<&str>,
        operation: &str,
        scope: &str,
    ) -> Result<String, AppError> {
        let snapshot = self.snapshot()?;
        Ok(self.capabilities.issue(
            actor.clone(),
            CapabilityRequest {
                kind,
                run: snapshot.graph.run.id.clone(),
                node: node.map(str::to_string),
                round,
                tree_sha256: tree.map(str::to_string),
                subject: subject.map(str::to_string),
                operation: operation.into(),
                scope: scope.into(),
            },
        )?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn issue_capability_with_ttl(
        &self,
        actor: &ActorIdentity,
        kind: CapabilityKind,
        node: Option<&str>,
        round: Option<u32>,
        tree: Option<&str>,
        subject: Option<&str>,
        operation: &str,
        scope: &str,
        ttl_secs: u64,
    ) -> Result<(String, u64), AppError> {
        let snapshot = self.snapshot()?;
        Ok(self.capabilities.issue_with_ttl(
            actor.clone(),
            CapabilityRequest {
                kind,
                run: snapshot.graph.run.id.clone(),
                node: node.map(str::to_string),
                round,
                tree_sha256: tree.map(str::to_string),
                subject: subject.map(str::to_string),
                operation: operation.into(),
                scope: scope.into(),
            },
            ttl_secs,
        )?)
    }

    pub fn revoke_capability(&self, token: &str) -> Result<(), AppError> {
        Ok(self.capabilities.revoke(token)?)
    }

    #[allow(clippy::too_many_arguments)]
    fn reserve_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        kind: CapabilityKind,
        node: Option<&str>,
        round: Option<u32>,
        tree: Option<&str>,
        subject: Option<&str>,
        operation: &str,
        scope: &str,
    ) -> Result<CapabilityReservation, AppError> {
        let snapshot = self.snapshot()?;
        self.capabilities
            .reserve(
                token,
                actor,
                CapabilityRequest {
                    kind,
                    run: snapshot.graph.run.id.clone(),
                    node: node.map(str::to_string),
                    round,
                    tree_sha256: tree.map(str::to_string),
                    subject: subject.map(str::to_string),
                    operation: operation.into(),
                    scope: scope.into(),
                },
            )
            .map_err(AppError::Capability)
    }

    fn mutate_graph<T>(
        &self,
        actor: &ActorIdentity,
        mutation: impl FnOnce(&mut RunGraph) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if let Some(id) = self.current_operation_id() {
            if snapshot
                .events
                .events
                .iter()
                .any(|event| event.operation_id.as_deref() == Some(&id))
            {
                return Err(reject(format!("operation id {id} was already applied")));
            }
        }
        let expected = snapshot.fingerprint()?;
        let mut graph = snapshot.graph.clone();
        let result = mutation(&mut graph)?;
        graph.validate()?;
        let mut events = snapshot.events.clone();
        events.append_with_operation(
            actor.clone(),
            EventBody::DeclarationMutated {
                summary: "run declaration changed".into(),
            },
            self.current_operation_id(),
        )?;
        project(&graph, &events)?;
        self.store.commit_expected(&graph, &events, &expected)?;
        Ok(result)
    }

    fn append(
        &self,
        actor: &ActorIdentity,
        body: EventBody,
        allow_delivered: bool,
    ) -> Result<Event, AppError> {
        Ok(self
            .append_many(actor, vec![body], allow_delivered)?
            .remove(0))
    }

    fn append_many(
        &self,
        actor: &ActorIdentity,
        bodies: Vec<EventBody>,
        allow_delivered: bool,
    ) -> Result<Vec<Event>, AppError> {
        self.append_many_with_tree(actor, bodies, allow_delivered, None)
    }

    fn append_many_with_tree(
        &self,
        actor: &ActorIdentity,
        bodies: Vec<EventBody>,
        allow_delivered: bool,
        expected_tree: Option<&str>,
    ) -> Result<Vec<Event>, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status == RunStatus::Closed {
            return Err(reject("run is closed"));
        }
        if !allow_delivered && workflow.run_status == RunStatus::Delivered {
            return Err(reject(
                "run is delivered; reopen before changing workflow claims",
            ));
        }
        let operation_id = self.current_operation_id();
        if let Some(id) = &operation_id {
            let existing: Vec<Event> = snapshot
                .events
                .events
                .iter()
                .filter(|event| event.operation_id.as_ref() == Some(id))
                .cloned()
                .collect();
            if !existing.is_empty() {
                if existing.len() == bodies.len()
                    && existing
                        .iter()
                        .zip(&bodies)
                        .all(|(event, body)| event.actor == *actor && event.body == *body)
                {
                    return Ok(existing);
                }
                return Err(reject(format!(
                    "operation id {id} was already used for a different mutation"
                )));
            }
        }
        let expected = snapshot.fingerprint()?;
        let mut events = snapshot.events.clone();
        let mut added = Vec::new();
        for body in bodies {
            added.push(events.append_with_operation(actor.clone(), body, operation_id.clone())?);
        }
        project(&snapshot.graph, &events)?;
        if let Some(expected_tree) = expected_tree {
            self.store.commit_expected_checked(
                &snapshot.graph,
                &events,
                &expected,
                Box::new(|| -> Result<(), AppError> {
                    let current = self.tree.capture(&self.root, &snapshot.graph.scope)?;
                    if current.tree_sha256 != expected_tree {
                        return Err(reject("workspace changed during operation; retry"));
                    }
                    Ok(())
                }),
            )?;
        } else {
            self.store
                .commit_expected(&snapshot.graph, &events, &expected)?;
        }
        Ok(added)
    }
}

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
mod tests {
    use super::*;
    use crate::bundle::artifact_gc_replay_report;
    use gts_model::{ActorRole, Profile};

    #[test]
    fn bundle_verification_binds_supplied_manifest_snapshot() {
        use ed25519_dalek::SigningKey;
        use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};
        use pkcs8::LineEnding;

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("work");
        let keys = temp.path().join("keys");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&keys).unwrap();
        let app = App::open(&root);
        let meta = ActorIdentity {
            role: ActorRole::Meta,
            session: "meta-1".into(),
        };
        let object = ActorIdentity {
            role: ActorRole::Object,
            session: "object-1".into(),
        };
        let review = ActorIdentity {
            role: ActorRole::Review,
            session: "review-1".into(),
        };
        let operator = ActorIdentity {
            role: ActorRole::Operator,
            session: "operator-1".into(),
        };
        app.init("guide", RunKind::Docs, Profile::Standard).unwrap();
        app.add_requirement(&meta, "The guide SHALL explain setup", "P1")
            .unwrap();
        app.clarify_requirement(&meta, "FR-001", "Which setup?", "Local")
            .unwrap();
        app.add_scenario(&meta, "FR-001", "new user", "reads guide", "starts locally")
            .unwrap();
        app.add_node(
            &meta,
            "Write guide",
            vec!["FR-001".into()],
            Some("GUIDE.md".into()),
            vec![],
        )
        .unwrap();
        std::fs::write(root.join("GUIDE.md"), "# Setup\n").unwrap();
        app.start(&object, "N-001").unwrap();
        app.produce(&object, "N-001").unwrap();
        std::fs::create_dir_all(root.join("reviews")).unwrap();
        std::fs::write(root.join("reviews/N-001.md"), "PASS\n").unwrap();
        app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
            .unwrap();
        app.semantic_exempt(&review, vec!["FR-001".into()], "docs-only", "docs-owner")
            .unwrap();
        app.set_delivery(
            &meta,
            DeliveryDefinition {
                final_artifacts: vec!["GUIDE.md".into()],
                global_acceptance: vec!["reviewed".into()],
                ..DeliveryDefinition::default()
            },
        )
        .unwrap();
        app.deliver(&operator).unwrap();

        let signing = SigningKey::from_bytes(&[42; 32]);
        let private = signing.to_pkcs8_pem(LineEnding::LF).unwrap();
        let public = signing
            .verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap();
        let private_path = keys.join("signing.pem");
        let public_path = keys.join("verifying.pem");
        std::fs::write(&private_path, private.as_bytes()).unwrap();
        std::fs::write(&public_path, public.as_bytes()).unwrap();
        let output = root.join("proof");
        app.export_bundle(&output).unwrap();
        app.sign_bundle(&output, &private_path).unwrap();

        let manifest_path = output.join("manifest.json");
        let snapshot = std::fs::read(&manifest_path).unwrap();
        let mut changed: serde_json::Value = serde_json::from_slice(&snapshot).unwrap();
        changed["run_id"] = serde_json::json!("changed-after-snapshot");
        std::fs::write(&manifest_path, serde_json::to_vec_pretty(&changed).unwrap()).unwrap();

        let bound = gts_verify::Verifier::new(&app.root)
            .verify_with_manifest(&output, Some(&public_path), &snapshot)
            .unwrap();
        assert!(bound.ok, "{bound:?}");
        assert_eq!(bound.signature_ok, Some(true));
        let current = app
            .verify_bundle_with_public_key(&output, Some(&public_path))
            .unwrap();
        assert!(!current.ok);
        assert_eq!(current.signature_ok, Some(false));
    }

    #[test]
    fn oversized_workspace_evidence_reads_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let file = std::fs::File::create(dir.path().join("report.json")).unwrap();
        file.set_len(MAX_EVIDENCE_READ_BYTES + 1).unwrap();
        let error = read_inside(dir.path(), "report.json").unwrap_err();
        assert!(error.to_string().contains("exceeds"), "{error}");
    }

    #[test]
    fn unicode_run_names_fall_back_to_an_ascii_slug() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path());
        let graph = app.init("中文运行", RunKind::Docs, Profile::Light).unwrap();
        assert_eq!(graph.run.id, "001-run");
    }

    #[test]
    fn artifact_gc_replay_preserves_trash_warning() {
        let dir = tempfile::tempdir().unwrap();
        let trash = dir.path().join("gc-retained");
        std::fs::create_dir(&trash).unwrap();
        let actor = ActorIdentity {
            role: ActorRole::Operator,
            session: "operator-1".into(),
        };
        let mut events = EventLog::empty("001-test");
        let event = events
            .append_with_operation(
                actor.clone(),
                EventBody::ArtifactsPruned {
                    hashes: vec!["a".repeat(64)],
                    reason: "gc".into(),
                    trash_path: Some(trash.display().to_string()),
                },
                Some("gc-1".into()),
            )
            .unwrap();
        let report = artifact_gc_replay_report(&event, &actor, "gc").unwrap();
        assert_eq!(report.trash_path, Some(trash.display().to_string()));
        assert_eq!(
            report.cleanup_warning,
            Some(format!("trash retained: {}", trash.display()))
        );
    }

    #[test]
    fn cycle_close_conflict_does_not_create_a_stale_closed_run() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path());
        let meta = ActorIdentity {
            role: ActorRole::Meta,
            session: "meta-1".into(),
        };
        let operator = ActorIdentity {
            role: ActorRole::Operator,
            session: "operator-1".into(),
        };
        app.init("demo", RunKind::Docs, Profile::Standard).unwrap();
        let snapshot = app.snapshot().unwrap();
        let run_text = gts_nexus::serialize(&snapshot.graph).unwrap();
        let events_text = gts_store::serialize_events(&snapshot.events).unwrap();
        let archive = app
            .store
            .archive(&snapshot.graph.run.id, &run_text, &events_text)
            .unwrap();
        app.add_requirement(&meta, "A concurrent requirement", "P1")
            .unwrap();
        let error = app
            .commit_cycle_close(&snapshot, &operator, "complete", &archive)
            .unwrap_err();
        assert!(matches!(error, AppError::Conflict));
        assert!(!archive.exists());
        assert_eq!(app.status().unwrap()["run_status"], "active");
    }

    #[cfg(unix)]
    #[test]
    fn trash_cleanup_does_not_follow_symlinked_gc_entries() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("ws");
        let external = dir.path().join("external");
        std::fs::create_dir_all(root.join(".goodtime/artifacts")).unwrap();
        std::fs::create_dir_all(&external).unwrap();
        std::fs::write(external.join("keep.txt"), "keep").unwrap();
        std::os::unix::fs::symlink(&external, root.join(".goodtime/artifacts/gc-evil")).unwrap();
        let app = App::open(&root);
        app.init("trash", RunKind::Docs, Profile::Light).unwrap();
        let operator = ActorIdentity {
            role: ActorRole::Operator,
            session: "operator-1".into(),
        };
        let report = app.cleanup_artifact_trash(&operator).unwrap();
        assert!(report.removed.is_empty());
        assert!(external.join("keep.txt").is_file());
    }

    #[test]
    fn policy_audit_reinclude_warning_trash_cleanup_and_key_revocation() {
        use ed25519_dalek::SigningKey;
        use ed25519_dalek::pkcs8::spki::der::pem::LineEnding;
        use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey};

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("ws");
        let keys = dir.path().join("keys");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&keys).unwrap();
        let app = App::open(&root);
        let meta = ActorIdentity {
            role: ActorRole::Meta,
            session: "meta-1".into(),
        };
        let operator = ActorIdentity {
            role: ActorRole::Operator,
            session: "operator-1".into(),
        };
        app.init("audit", RunKind::Docs, Profile::Light).unwrap();

        // 1. PolicyChanged event is recorded on change.
        app.set_policy(&meta, PolicyKey::AllowExternalTests, true)
            .unwrap();
        let snap = app.snapshot().unwrap();
        assert!(snap.events.events.iter().any(|e| matches!(
            &e.body,
            EventBody::PolicyChanged {
                key,
                old_value: false,
                new_value: true,
            } if key == "allow_external_tests"
        )));

        // 2. Broad reinclude and crash-left trash surface in doctor, and trash cleans up.
        app.update_scope(&meta, None, None, Some(vec!["**/*".into()]))
            .unwrap();
        let trash_dir = root.join(".goodtime/artifacts/gc-leftover");
        std::fs::create_dir_all(&trash_dir).unwrap();
        let doc = app.doctor().unwrap();
        assert!(
            doc.warnings
                .iter()
                .any(|w| w.contains("broad reinclude pattern `**/*`"))
        );
        assert!(
            doc.warnings
                .iter()
                .any(|w| w.contains("crash-left artifact trash"))
        );
        let cleaned = app.cleanup_artifact_trash(&operator).unwrap();
        assert_eq!(cleaned.removed, vec![".goodtime/artifacts/gc-leftover"]);
        assert!(!trash_dir.exists());

        // 3. Revoked public key is rejected on file signature verification.
        let signing = SigningKey::from_bytes(&[7; 32]);
        let private_path = keys.join("signing.pem");
        let public_path = keys.join("verifying.pem");
        std::fs::write(
            &private_path,
            signing.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes(),
        )
        .unwrap();
        std::fs::write(
            &public_path,
            signing
                .verifying_key()
                .to_public_key_pem(LineEnding::LF)
                .unwrap()
                .as_bytes(),
        )
        .unwrap();
        let artifact = root.join("artifact.txt");
        std::fs::write(&artifact, "hello").unwrap();
        app.sign_file(&artifact, &private_path, None).unwrap();
        let ok = app.verify_file(&artifact, &public_path, None).unwrap();
        assert!(ok.ok);

        app.revoke_public_key(&operator, &public_path).unwrap();
        let revoked = app.verify_file(&artifact, &public_path, None).unwrap();
        assert!(!revoked.ok);
        assert!(
            revoked
                .problems
                .iter()
                .any(|p| p.contains("public key is revoked"))
        );
    }
}
