//! Application policy: every mutation crosses one validated transaction boundary.

mod bundle_archive;

use gts_artifact::ArtifactStore;
use gts_capability::{
    Action, CapabilityError, CapabilityKind, CapabilityRegistry, CapabilityRequest,
    CapabilityReservation, authorize,
};
use gts_evidence::{
    CheckReport, RuleVerdict, argv_for, assess, capture_tree_scoped, file_hash,
    read_evidence_artifact, run_command, run_test,
};
use gts_model::{
    ActorIdentity, DeliveryDefinition, Event, EventBody, EventLog, EvidenceScope, EvidenceStrength,
    ExecutionPolicy, Gate, ModelError, Node, ObservationData, Requirement, Run, RunGraph, RunKind,
    RunnerKind, Scenario, SemanticDisposition, SemanticKind, SemanticRun, SessionOutcome, TestDecl,
    Verdict, now,
};
use gts_store::{Snapshot, Store, StoreError};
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
    Migration(#[from] gts_migration::MigrationError),
    #[error("{0}")]
    Nexus(#[from] gts_nexus::NexusError),
    #[error("{0}")]
    Artifact(#[from] gts_artifact::ArtifactError),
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

#[derive(Debug, Clone, Serialize)]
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
pub struct BundleVerification {
    /// Total gate: manifest/signature integrity and delivery assessment must pass.
    pub ok: bool,
    /// Manifest, signature policy, workspace, event, and artifact checks passed.
    pub manifest_ok: bool,
    /// The offline workflow/assurance replay passed; independent of origin.
    pub delivery_ok: bool,
    /// `None` for unsigned/no-key verification, `Some(false)` for a failed or
    /// missing signature requirement, and `Some(true)` for a valid signature.
    pub signature_ok: Option<bool>,
    /// Run identity read from the verified manifest, when available.
    pub run_id: Option<String>,
    pub graph_sha256: Option<String>,
    pub events_sha256: Option<String>,
    pub artifacts: Vec<String>,
    pub merkle_root: String,
    pub event_head: Option<String>,
    pub problems: Vec<String>,
    pub assessment: CheckReport,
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
pub struct MigrationReport {
    pub changed: bool,
    pub dry_run: bool,
    pub backup: Option<String>,
    pub labels: Vec<String>,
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
    pub store: Store,
    capabilities: Arc<CapabilityRegistry>,
    operation_id: Mutex<Option<String>>,
}

impl App {
    pub fn open(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            store: Store::new(&root),
            root,
            capabilities: Arc::new(CapabilityRegistry::default()),
            operation_id: Mutex::new(None),
        }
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
            created: now(),
        });
        self.store.init(&graph)?;
        Ok(graph)
    }

    pub fn cycle_renewal_challenge(
        &self,
        actor: &ActorIdentity,
        name: &str,
        kind: RunKind,
        profile: gts_model::Profile,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::RenewCycle)?;
        let (snapshot, graph, archive_binding, tree) =
            self.prepare_cycle_renewal(name, kind, profile)?;
        let request = Self::cycle_renewal_request(&snapshot, &graph, &archive_binding, &tree);
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details: Self::cycle_renewal_details(&snapshot, &graph, &archive_binding, &tree),
            tree_sha256: tree,
        })
    }

    pub fn cycle_renew_with_capability(
        &self,
        actor: &ActorIdentity,
        token: &str,
        details: &str,
        name: &str,
        kind: RunKind,
        profile: gts_model::Profile,
    ) -> Result<RunGraph, AppError> {
        authorize(actor, Action::RenewCycle)?;
        let (snapshot, graph, archive_binding, tree) =
            self.prepare_cycle_renewal(name, kind, profile)?;
        let expected_details =
            Self::cycle_renewal_details(&snapshot, &graph, &archive_binding, &tree);
        if details != expected_details {
            return Err(reject("cycle renewal details do not match the closed run"));
        }
        let archive = snapshot
            .events
            .events
            .last()
            .and_then(|event| match &event.body {
                EventBody::CycleClosed { archive, .. } => Some(archive.as_str()),
                _ => None,
            })
            .ok_or_else(|| reject("closed run has no cycle-close archive"))?;
        let reservation = self.reserve_capability(
            actor,
            Some(token),
            CapabilityKind::CycleRenewal,
            None,
            None,
            Some(&tree),
            Some(&graph.run.id),
            "cycle-renew",
            &Self::cycle_renewal_scope(&snapshot, &graph, &archive_binding),
        )?;
        let events = EventLog::empty(&graph.run.id);
        self.store
            .commit_expected_checked(&graph, &events, &snapshot.fingerprint()?, || {
                let current = self.verify_cycle_archive(&snapshot, archive)?;
                if current != archive_binding {
                    return Err(reject("cycle archive changed during renewal"));
                }
                Ok(())
            })?;
        reservation.commit();
        Ok(graph)
    }

    fn prepare_cycle_renewal(
        &self,
        name: &str,
        kind: RunKind,
        profile: gts_model::Profile,
    ) -> Result<(Snapshot, RunGraph, CycleArchiveBinding, String), AppError> {
        if name.trim().is_empty() {
            return Err(reject("run name must not be empty"));
        }
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status != RunStatus::Closed {
            return Err(reject("run is not closed"));
        }
        let Some(EventBody::CycleClosed {
            run_id, archive, ..
        }) = snapshot.events.events.last().map(|event| &event.body)
        else {
            return Err(reject("closed run has no terminal cycle-close event"));
        };
        if run_id != &snapshot.graph.run.id {
            return Err(reject("terminal cycle-close run id does not match"));
        }
        let archive_binding = self.verify_cycle_archive(&snapshot, archive)?;
        let cycle = snapshot
            .graph
            .run
            .id
            .split_once('-')
            .and_then(|(cycle, _)| cycle.parse::<u32>().ok())
            .ok_or_else(|| reject("closed run id has no numeric cycle"))?;
        let next = cycle
            .checked_add(1)
            .filter(|value| *value <= 999)
            .ok_or_else(|| reject("run cycle space is exhausted"))?;
        let graph = RunGraph::new(Run {
            id: format!("{next:03}-{}", slug(name)),
            name: name.into(),
            kind,
            profile,
            workspace: ".".into(),
            created: now(),
        });
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        Ok((snapshot, graph, archive_binding, tree.tree_sha256))
    }

    fn cycle_renewal_request(
        snapshot: &Snapshot,
        graph: &RunGraph,
        archive: &CycleArchiveBinding,
        tree: &str,
    ) -> CapabilityRequest {
        CapabilityRequest {
            kind: CapabilityKind::CycleRenewal,
            run: snapshot.graph.run.id.clone(),
            node: None,
            round: None,
            tree_sha256: Some(tree.to_string()),
            subject: Some(graph.run.id.clone()),
            operation: "cycle-renew".into(),
            scope: Self::cycle_renewal_scope(snapshot, graph, archive),
        }
    }

    fn cycle_renewal_scope(
        snapshot: &Snapshot,
        graph: &RunGraph,
        archive: &CycleArchiveBinding,
    ) -> String {
        format!(
            "{}->{}:name={}:kind={:?}:profile={:?}:archive={}:{}",
            snapshot.graph.run.id,
            graph.run.id,
            graph.run.name,
            graph.run.kind,
            graph.run.profile,
            archive.run_sha256,
            archive.events_sha256
        )
    }

    fn cycle_renewal_details(
        snapshot: &Snapshot,
        graph: &RunGraph,
        archive: &CycleArchiveBinding,
        tree: &str,
    ) -> String {
        format!(
            "cycle-renew:{}:tree:{}",
            Self::cycle_renewal_scope(snapshot, graph, archive),
            tree
        )
    }

    fn verify_cycle_archive(
        &self,
        snapshot: &Snapshot,
        archive: &str,
    ) -> Result<CycleArchiveBinding, AppError> {
        let state_root = self.root.join(".goodtime");
        let archive_root_path = state_root.join("archive");
        for directory in [&state_root, &archive_root_path] {
            let metadata = std::fs::symlink_metadata(directory)
                .map_err(|error| AppError::Io(format!("cycle archive root: {error}")))?;
            if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
                return Err(reject("cycle archive root must be a non-symlink directory"));
            }
        }
        let archive_root = archive_root_path
            .canonicalize()
            .map_err(|error| AppError::Io(format!("cycle archive root: {error}")))?;
        let candidate = Path::new(archive);
        let path = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            let rooted = self.root.join(candidate);
            if rooted.exists() {
                rooted
            } else {
                candidate.to_path_buf()
            }
        };
        let path = path
            .canonicalize()
            .map_err(|error| AppError::Io(format!("cycle archive: {error}")))?;
        if !path.starts_with(archive_root) {
            return Err(reject("cycle archive is outside .goodtime/archive"));
        }
        let run_bytes = self.read_cycle_archive_file(&path.join("run.nexus"))?;
        let event_bytes = self.read_cycle_archive_file(&path.join("events.ndjson"))?;
        let run_text = std::str::from_utf8(&run_bytes)
            .map_err(|error| AppError::Io(format!("cycle archive run utf8: {error}")))?;
        let event_text = std::str::from_utf8(&event_bytes)
            .map_err(|error| AppError::Io(format!("cycle archive events utf8: {error}")))?;
        let graph = gts_nexus::parse(run_text)?;
        let events = gts_store::parse_events(event_text, &snapshot.graph.run.id)?;
        events.validate(&snapshot.graph.run.id)?;
        if graph != snapshot.graph {
            return Err(reject(
                "cycle archive declaration does not match the closed run",
            ));
        }
        if snapshot.events.events.len() != events.events.len() + 1
            || snapshot.events.events[..events.events.len()] != events.events
        {
            return Err(reject(
                "cycle archive events do not match the closed run prefix",
            ));
        }
        Ok(CycleArchiveBinding {
            run_sha256: gts_model::sha256_hex(&run_bytes),
            events_sha256: gts_model::sha256_hex(&event_bytes),
        })
    }

    fn read_cycle_archive_file(&self, path: &Path) -> Result<Vec<u8>, AppError> {
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|error| AppError::Io(format!("cycle archive file: {error}")))?;
        if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
            return Err(reject("cycle archive files must be regular files"));
        }
        #[cfg(unix)]
        let mut file = {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(path)
                .map_err(|error| AppError::Io(format!("cycle archive file: {error}")))?
        };
        #[cfg(not(unix))]
        let mut file = std::fs::File::open(path)
            .map_err(|error| AppError::Io(format!("cycle archive file: {error}")))?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut bytes)
            .map_err(|error| AppError::Io(format!("cycle archive file: {error}")))?;
        Ok(bytes)
    }

    pub fn migrate(&self, dry_run: bool, backup: bool) -> Result<MigrationReport, AppError> {
        self.store.recover_journal()?;
        let plan = gts_migration::plan(&self.root)?;
        if !plan.changed {
            return Ok(MigrationReport {
                changed: false,
                dry_run,
                backup: None,
                labels: vec!["schema current".into()],
            });
        }
        if dry_run {
            return Ok(MigrationReport {
                changed: true,
                dry_run: true,
                backup: None,
                labels: plan.labels,
            });
        }
        let backup_path = if backup {
            Some(self.store.backup(
                &plan.graph.run.id,
                &plan.original_run,
                &plan.original_events,
            )?)
        } else {
            None
        };
        self.store.commit_migration(
            &plan.graph,
            &plan.events,
            &plan.original_run,
            &plan.original_events,
            &plan.migrated_run,
            &plan.migrated_events,
        )?;
        Ok(MigrationReport {
            changed: true,
            dry_run: false,
            backup: backup_path.map(|path| path.display().to_string()),
            labels: plan.labels,
        })
    }

    pub fn export_bundle(&self, output: &Path) -> Result<BundleExportReport, AppError> {
        let dest = if output.is_absolute() {
            output.to_path_buf()
        } else {
            self.root.join(output)
        };
        if dest.exists() {
            let empty = dest
                .read_dir()
                .map_err(|error| AppError::Io(error.to_string()))?
                .next()
                .is_none();
            if !empty {
                return Err(reject(format!(
                    "bundle destination is not empty: {}",
                    dest.display()
                )));
            }
        }
        std::fs::create_dir_all(&dest).map_err(|error| AppError::Io(error.to_string()))?;
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let (run_path, events_path, _) = self.store.paths();
        let run_text =
            std::fs::read_to_string(&run_path).map_err(|error| AppError::Io(error.to_string()))?;
        let events_text = std::fs::read_to_string(&events_path)
            .map_err(|error| AppError::Io(error.to_string()))?;
        let (entries, manifest) = self.bundle_entries(&snapshot, &tree, &run_text, &events_text)?;
        for entry in &entries {
            let target = safe_join(&dest, &entry.path)?;
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|error| AppError::Io(error.to_string()))?;
            }
            match &entry.source {
                bundle_archive::BundleEntrySource::Bytes(bytes) => {
                    std::fs::write(target, bytes)
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                }
                bundle_archive::BundleEntrySource::File(source) => {
                    let mut source = open_regular_file_nofollow(source)
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                    let mut target = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(target)
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                    std::io::copy(&mut source, &mut target)
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                    target
                        .sync_all()
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                }
                bundle_archive::BundleEntrySource::VerifiedFile(source, expected) => {
                    bundle_archive::copy_verified_file(source, expected, &target)
                        .map_err(|error| AppError::Io(format!("{}: {error}", entry.path)))?;
                }
            }
        }
        Ok(BundleExportReport {
            path: dest.display().to_string(),
            files: manifest.files.len(),
            artifacts: manifest.artifacts.len(),
            merkle_root: manifest.merkle_root,
            compressed: false,
            archive_bytes: None,
        })
    }

    pub fn export_bundle_compressed(&self, output: &Path) -> Result<BundleExportReport, AppError> {
        let dest = if output.is_absolute() {
            output.to_path_buf()
        } else {
            self.root.join(output)
        };
        if std::fs::symlink_metadata(&dest).is_ok() {
            return Err(reject(format!(
                "bundle destination already exists: {}",
                dest.display()
            )));
        }
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let (run_path, events_path, _) = self.store.paths();
        let run_text =
            std::fs::read_to_string(&run_path).map_err(|error| AppError::Io(error.to_string()))?;
        let events_text = std::fs::read_to_string(&events_path)
            .map_err(|error| AppError::Io(error.to_string()))?;
        let (entries, manifest) = self.bundle_entries(&snapshot, &tree, &run_text, &events_text)?;
        let archive_bytes =
            bundle_archive::write_archive(&dest, &entries, false).map_err(AppError::Io)?;
        Ok(BundleExportReport {
            path: dest.display().to_string(),
            files: manifest.files.len(),
            artifacts: manifest.artifacts.len(),
            merkle_root: manifest.merkle_root,
            compressed: true,
            archive_bytes: Some(archive_bytes),
        })
    }

    fn bundle_entries(
        &self,
        snapshot: &Snapshot,
        tree: &gts_evidence::TreeSnapshot,
        run_text: &str,
        events_text: &str,
    ) -> Result<(Vec<bundle_archive::BundleEntry>, gts_proof::BundleManifest), AppError> {
        let mut entries = vec![
            bundle_archive::BundleEntry {
                path: "state/run.nexus".into(),
                source: bundle_archive::BundleEntrySource::Bytes(run_text.as_bytes().to_vec()),
            },
            bundle_archive::BundleEntry {
                path: "state/events.ndjson".into(),
                source: bundle_archive::BundleEntrySource::Bytes(events_text.as_bytes().to_vec()),
            },
        ];
        for rel in tree.files.keys() {
            entries.push(bundle_archive::BundleEntry {
                path: format!("workspace/{rel}"),
                source: bundle_archive::BundleEntrySource::File(self.root.join(rel)),
            });
        }
        let store = ArtifactStore::new(&self.root);
        let hashes = event_artifact_hashes(&snapshot.events);
        for hash in &hashes {
            entries.push(bundle_archive::BundleEntry {
                path: format!("artifacts/sha256/{hash}"),
                source: bundle_archive::BundleEntrySource::VerifiedFile(
                    store.path(hash),
                    hash.clone(),
                ),
            });
            entries.push(bundle_archive::BundleEntry {
                path: format!("workspace/.goodtime/artifacts/sha256/{hash}"),
                source: bundle_archive::BundleEntrySource::VerifiedFile(
                    store.path(hash),
                    hash.clone(),
                ),
            });
        }
        for (rel, hash) in event_report_paths(&snapshot.events) {
            entries.push(bundle_archive::BundleEntry {
                path: format!("workspace/{rel}"),
                source: bundle_archive::BundleEntrySource::VerifiedFile(store.path(&hash), hash),
            });
        }
        for artifact in &snapshot.graph.delivery.final_artifacts {
            let source = self.root.join(artifact);
            if source.is_file() && !tree.files.contains_key(artifact) {
                entries.push(bundle_archive::BundleEntry {
                    path: format!("workspace/{artifact}"),
                    source: bundle_archive::BundleEntrySource::File(source),
                });
            }
        }
        let mut unique = BTreeMap::new();
        for entry in entries {
            unique.insert(entry.path.clone(), entry);
        }
        let mut entries: Vec<_> = unique.into_values().collect();
        entries.sort_by(|left, right| left.path.cmp(&right.path));
        let manifest = gts_proof::BundleManifest::new(
            &snapshot.graph.run.id,
            run_text,
            events_text,
            &snapshot.events,
            &tree.tree_sha256,
            tree.files.clone(),
            hashes.into_iter().collect(),
        );
        entries.push(bundle_archive::BundleEntry {
            path: "manifest.json".into(),
            source: bundle_archive::BundleEntrySource::Bytes(serde_json::to_vec_pretty(&manifest)?),
        });
        Ok((entries, manifest))
    }

    pub fn sign_file(
        &self,
        file: &Path,
        signing_key: &Path,
        signature: Option<&Path>,
    ) -> Result<FileSignatureReport, AppError> {
        let file = if file.is_absolute() {
            file.to_path_buf()
        } else {
            self.root.join(file)
        };
        let signing_key = if signing_key.is_absolute() {
            signing_key.to_path_buf()
        } else {
            self.root.join(signing_key)
        };
        let signature_path = signature.map_or_else(
            || PathBuf::from(format!("{}.sig.json", file.display())),
            |path| {
                if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    self.root.join(path)
                }
            },
        );
        if bundle_signature_present(&signature_path) {
            return Err(reject("signature output already exists"));
        }
        let bytes = read_regular_file_nofollow(&file, MAX_BUNDLE_MANIFEST_BYTES)
            .map_err(|error| AppError::Io(format!("file: {error}")))?;
        let key_text = read_secret_text_nofollow(&signing_key, MAX_PEM_KEY_BYTES)
            .map_err(|error| AppError::Io(format!("signing key: {error}")))?;
        let key = gts_proof::signing_key_from_pem(&key_text).map_err(reject)?;
        let signature = gts_proof::FileSignature::sign(&key, &bytes);
        let signature_bytes = serde_json::to_vec_pretty(&signature)?;
        let parent = signature_path
            .parent()
            .ok_or_else(|| reject("signature path has no parent"))?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)
            .map_err(|error| AppError::Io(format!("signature tempfile: {error}")))?;
        std::io::Write::write_all(&mut temp, &signature_bytes)
            .map_err(|error| AppError::Io(format!("signature write: {error}")))?;
        temp.as_file()
            .sync_all()
            .map_err(|error| AppError::Io(format!("signature sync: {error}")))?;
        match temp.persist_noclobber(&signature_path) {
            Ok(_) => {}
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(reject("signature output already exists"));
            }
            Err(error) => {
                return Err(AppError::Io(format!("signature persist: {}", error.error)));
            }
        }
        Ok(FileSignatureReport {
            path: signature_path.display().to_string(),
            algorithm: signature.algorithm,
            file_sha256: signature.file_sha256,
            public_key_sha256: signature.public_key_sha256,
        })
    }

    pub fn verify_file(
        &self,
        file: &Path,
        public_key: &Path,
        signature: Option<&Path>,
    ) -> Result<FileVerification, AppError> {
        let file = if file.is_absolute() {
            file.to_path_buf()
        } else {
            self.root.join(file)
        };
        let public_key = if public_key.is_absolute() {
            public_key.to_path_buf()
        } else {
            self.root.join(public_key)
        };
        let signature_path = signature.map_or_else(
            || PathBuf::from(format!("{}.sig.json", file.display())),
            |path| {
                if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    self.root.join(path)
                }
            },
        );
        let mut problems = Vec::new();
        let bytes = match read_regular_file_nofollow(&file, MAX_BUNDLE_MANIFEST_BYTES) {
            Ok(bytes) => bytes,
            Err(error) => {
                problems.push(format!("file: {error}"));
                Vec::new()
            }
        };
        let key_bytes = match read_regular_file_nofollow(&public_key, MAX_PEM_KEY_BYTES) {
            Ok(bytes) => bytes,
            Err(error) => {
                problems.push(format!("public key: {error}"));
                Vec::new()
            }
        };
        let signature_bytes =
            match read_regular_file_nofollow(&signature_path, MAX_BUNDLE_SIGNATURE_BYTES) {
                Ok(bytes) => bytes,
                Err(error) => {
                    problems.push(format!("signature: {error}"));
                    Vec::new()
                }
            };
        if problems.is_empty() {
            let result: Result<(), String> = (|| {
                let key_text =
                    std::str::from_utf8(&key_bytes).map_err(|error| error.to_string())?;
                let key = gts_proof::verifying_key_from_pem(key_text)?;
                let signature: gts_proof::FileSignature = serde_json::from_slice(&signature_bytes)
                    .map_err(|error| format!("signature: {error}"))?;
                signature.verify_strict(&key, &bytes)
            })();
            if let Err(error) = result {
                problems.push(error);
            }
        }
        Ok(FileVerification {
            ok: problems.is_empty(),
            file_sha256: gts_proof::sha256_bytes(&bytes),
            problems,
        })
    }

    pub fn sign_bundle(
        &self,
        bundle: &Path,
        signing_key: &Path,
    ) -> Result<BundleSignatureReport, AppError> {
        let bundle = if bundle.is_absolute() {
            bundle.to_path_buf()
        } else {
            self.root.join(bundle)
        };
        let signing_key = if signing_key.is_absolute() {
            signing_key.to_path_buf()
        } else {
            self.root.join(signing_key)
        };
        if bundle.is_file() {
            let temp = tempfile::tempdir()
                .map_err(|error| AppError::Io(format!("bundle extraction: {error}")))?;
            bundle_archive::extract_archive(&bundle, temp.path()).map_err(AppError::Io)?;
            let mut report = self.sign_bundle(temp.path(), &signing_key)?;
            let entries =
                bundle_archive::entries_from_directory(temp.path()).map_err(AppError::Io)?;
            bundle_archive::write_archive(&bundle, &entries, true).map_err(AppError::Io)?;
            report.path = bundle.display().to_string();
            return Ok(report);
        }
        let signature_path = bundle.join(gts_proof::BUNDLE_SIGNATURE_FILE);
        if bundle_signature_present(&signature_path) {
            return Err(reject("bundle already signed"));
        }
        if key_inside_bundle(&bundle, &signing_key) {
            return Err(reject("signing key must be outside the bundle"));
        }
        let manifest_bytes =
            read_regular_file_nofollow(&bundle.join("manifest.json"), MAX_BUNDLE_MANIFEST_BYTES)
                .map_err(|error| AppError::Io(format!("manifest: {error}")))?;
        let verified = self.verify_bundle_internal(&bundle, None, Ok(manifest_bytes.clone()))?;
        if !verified.ok {
            let mut details = verified.problems.clone();
            details.extend(
                verified
                    .assessment
                    .failures
                    .iter()
                    .map(|failure| format!("{}: {}", failure.rule, failure.detail)),
            );
            if details.is_empty() {
                details.push("delivery assessment failed".into());
            }
            return Err(reject(format!(
                "cannot sign invalid bundle: {}",
                details.join("; ")
            )));
        }
        let manifest: gts_proof::BundleManifest =
            serde_json::from_slice(&manifest_bytes).map_err(AppError::Json)?;
        let key_text = read_secret_text_nofollow(&signing_key, MAX_PEM_KEY_BYTES)
            .map_err(|error| AppError::Io(format!("signing key: {error}")))?;
        if key_inside_bundle(&bundle, &signing_key) {
            return Err(reject("signing key must be outside the bundle"));
        }
        let key = gts_proof::signing_key_from_pem(&key_text).map_err(reject)?;
        let signature = gts_proof::BundleSignature::sign(&key, &manifest);
        let signature_bytes = serde_json::to_vec_pretty(&signature)?;
        let mut temp = tempfile::NamedTempFile::new_in(&bundle)
            .map_err(|error| AppError::Io(format!("signature tempfile: {error}")))?;
        std::io::Write::write_all(&mut temp, &signature_bytes)
            .map_err(|error| AppError::Io(format!("signature write: {error}")))?;
        temp.as_file()
            .sync_all()
            .map_err(|error| AppError::Io(format!("signature sync: {error}")))?;
        match temp.persist_noclobber(&signature_path) {
            Ok(_) => {}
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(reject("bundle already signed"));
            }
            Err(error) => {
                return Err(AppError::Io(format!("signature persist: {}", error.error)));
            }
        }
        Ok(BundleSignatureReport {
            path: signature_path.display().to_string(),
            algorithm: signature.algorithm,
            manifest_sha256: signature.manifest_sha256,
            public_key_sha256: signature.public_key_sha256,
        })
    }

    pub fn verify_bundle(&self, bundle: &Path) -> Result<BundleVerification, AppError> {
        self.verify_bundle_with_public_key(bundle, None)
    }

    pub fn verify_bundle_with_public_key(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
    ) -> Result<BundleVerification, AppError> {
        let bundle_path = if bundle.is_absolute() {
            bundle.to_path_buf()
        } else {
            self.root.join(bundle)
        };
        if bundle_path.is_file() {
            let temp = tempfile::tempdir()
                .map_err(|error| AppError::Io(format!("bundle extraction: {error}")))?;
            bundle_archive::extract_archive(&bundle_path, temp.path()).map_err(AppError::Io)?;
            let manifest_bytes = read_regular_file_nofollow(
                &temp.path().join("manifest.json"),
                MAX_BUNDLE_MANIFEST_BYTES,
            )
            .map_err(|error| format!("manifest: {error}"));
            return self.verify_bundle_internal(temp.path(), public_key, manifest_bytes);
        }
        let manifest_bytes = read_regular_file_nofollow(
            &bundle_path.join("manifest.json"),
            MAX_BUNDLE_MANIFEST_BYTES,
        )
        .map_err(|error| format!("manifest: {error}"));
        self.verify_bundle_internal(bundle, public_key, manifest_bytes)
    }

    fn verify_bundle_internal(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
        manifest_bytes: Result<Vec<u8>, String>,
    ) -> Result<BundleVerification, AppError> {
        let bundle = if bundle.is_absolute() {
            bundle.to_path_buf()
        } else {
            self.root.join(bundle)
        };
        let public_key = public_key.map(|path| {
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                self.root.join(path)
            }
        });
        let signature_path = bundle.join(gts_proof::BUNDLE_SIGNATURE_FILE);
        let signature_present = bundle_signature_present(&signature_path);
        let mut signature_ok = if signature_present || public_key.is_some() {
            Some(false)
        } else {
            None
        };
        let mut problems = Vec::new();
        let manifest: gts_proof::BundleManifest = match manifest_bytes
            .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()))
        {
            Ok(manifest) => manifest,
            Err(error) => {
                let assessment = failed_assessment(error.clone());
                return Ok(BundleVerification {
                    ok: false,
                    manifest_ok: false,
                    delivery_ok: false,
                    signature_ok,
                    run_id: None,
                    graph_sha256: None,
                    events_sha256: None,
                    artifacts: Vec::new(),
                    merkle_root: String::new(),
                    event_head: None,
                    problems: vec![error],
                    assessment,
                });
            }
        };
        if manifest.schema != gts_proof::SNAPSHOT_SCHEMA {
            problems.push("unsupported snapshot schema".into());
        }
        if manifest.projection_version != gts_proof::PROJECTION_VERSION {
            problems.push("unsupported projection version".into());
        }
        if signature_present {
            if let Some(public_key) = public_key.as_deref() {
                let result: Result<(), String> = (|| {
                    if key_inside_bundle(&bundle, public_key) {
                        return Err("public key must be outside the bundle".into());
                    }
                    let key_bytes = read_regular_file_nofollow(public_key, MAX_PEM_KEY_BYTES)
                        .map_err(|error| format!("public key: {error}"))?;
                    let key_text = std::str::from_utf8(&key_bytes)
                        .map_err(|error| format!("public key: {error}"))?;
                    let key = gts_proof::verifying_key_from_pem(key_text)?;
                    let signature_bytes =
                        read_regular_file_nofollow(&signature_path, MAX_BUNDLE_SIGNATURE_BYTES)
                            .map_err(|error| format!("signature sidecar: {error}"))?;
                    let signature: gts_proof::BundleSignature =
                        serde_json::from_slice(&signature_bytes)
                            .map_err(|error| format!("signature sidecar: {error}"))?;
                    signature.verify_strict(&key, &manifest)
                })();
                match result {
                    Ok(()) => signature_ok = Some(true),
                    Err(error) => {
                        signature_ok = Some(false);
                        problems.push(format!("bundle signature invalid: {error}"));
                    }
                }
            } else {
                problems.push("bundle signature present but no trusted public key supplied".into());
            }
        } else if public_key.is_some() {
            problems.push("bundle is unsigned but a trusted public key was supplied".into());
        }
        let run_text = match std::fs::read_to_string(bundle.join("state/run.nexus")) {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("run.nexus unreadable: {error}"));
                String::new()
            }
        };
        let events_text = match std::fs::read_to_string(bundle.join("state/events.ndjson")) {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("events.ndjson unreadable: {error}"));
                String::new()
            }
        };
        if gts_proof::sha256_text(&run_text) != manifest.graph_sha256 {
            problems.push("run.nexus hash mismatch".into());
        }
        if gts_proof::sha256_text(&events_text) != manifest.events_sha256 {
            problems.push("events.ndjson hash mismatch".into());
        }
        let graph = match gts_nexus::parse(&run_text) {
            Ok(graph) => graph,
            Err(error) => {
                problems.push(format!("invalid run graph: {error}"));
                return Ok(BundleVerification {
                    ok: false,
                    manifest_ok: false,
                    delivery_ok: false,
                    signature_ok,
                    run_id: Some(manifest.run_id.clone()),
                    graph_sha256: Some(manifest.graph_sha256.clone()),
                    events_sha256: Some(manifest.events_sha256.clone()),
                    artifacts: manifest.artifacts.clone(),
                    merkle_root: manifest.merkle_root,
                    event_head: manifest.event_head,
                    problems,
                    assessment: failed_assessment("invalid run graph".into()),
                });
            }
        };
        if manifest.run_id != graph.run.id {
            problems.push("manifest run id does not match run graph".into());
        }
        let events = match gts_store::parse_events(&events_text, &graph.run.id) {
            Ok(events) => events,
            Err(error) => {
                problems.push(format!("invalid event log: {error}"));
                return Ok(BundleVerification {
                    ok: false,
                    manifest_ok: false,
                    delivery_ok: false,
                    signature_ok,
                    run_id: Some(manifest.run_id.clone()),
                    graph_sha256: Some(manifest.graph_sha256.clone()),
                    events_sha256: Some(manifest.events_sha256.clone()),
                    artifacts: manifest.artifacts.clone(),
                    merkle_root: manifest.merkle_root,
                    event_head: manifest.event_head,
                    problems,
                    assessment: failed_assessment("invalid event log".into()),
                });
            }
        };
        if let Err(error) = events.validate(&graph.run.id) {
            problems.push(format!("event chain invalid: {error}"));
        }
        if gts_proof::event_head(&events) != manifest.event_head {
            problems.push("event head mismatch".into());
        }
        let workspace = bundle.join("workspace");
        let tree = match capture_tree_scoped(&workspace, &graph.scope) {
            Ok(tree) => tree,
            Err(error) => {
                problems.push(format!("tree reconstruction failed: {error}"));
                return Ok(BundleVerification {
                    ok: false,
                    manifest_ok: false,
                    delivery_ok: false,
                    signature_ok,
                    run_id: Some(manifest.run_id.clone()),
                    graph_sha256: Some(manifest.graph_sha256.clone()),
                    events_sha256: Some(manifest.events_sha256.clone()),
                    artifacts: manifest.artifacts.clone(),
                    merkle_root: manifest.merkle_root,
                    event_head: manifest.event_head,
                    problems,
                    assessment: failed_assessment("tree reconstruction failed".into()),
                });
            }
        };
        if tree.files != manifest.files {
            problems.push("workspace file set mismatch".into());
        }
        if tree.tree_sha256 != manifest.tree_sha256 {
            problems.push("tree digest mismatch".into());
        }
        if gts_proof::merkle_root(&tree.files) != manifest.merkle_root {
            problems.push("Merkle root mismatch".into());
        }
        let artifact_store = ArtifactStore::new(&workspace);
        for hash in &manifest.artifacts {
            match artifact_store.get(hash) {
                Ok(Some(_)) => {}
                Ok(None) => problems.push(format!("missing artifact {hash}")),
                Err(error) => problems.push(format!("corrupt artifact {hash}: {error}")),
            }
        }
        let manifest_ok = problems.is_empty();
        let assessment = if manifest_ok {
            assess(&graph, &events, &workspace)?
        } else {
            failed_assessment("bundle manifest or artifact verification failed".into())
        };
        let delivery_ok = manifest_ok && assessment.ok;
        Ok(BundleVerification {
            ok: delivery_ok,
            manifest_ok,
            delivery_ok: assessment.ok,
            signature_ok,
            run_id: Some(manifest.run_id.clone()),
            graph_sha256: Some(manifest.graph_sha256.clone()),
            events_sha256: Some(manifest.events_sha256.clone()),
            artifacts: manifest.artifacts.clone(),
            merkle_root: manifest.merkle_root,
            event_head: manifest.event_head,
            problems,
            assessment,
        })
    }

    pub fn artifact_retention_plan(
        &self,
        bundles: &[BundleTrust],
    ) -> Result<ArtifactRetentionPlan, AppError> {
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let archives = archive_bindings(&self.root)?;
        let references = references_from_archives(&snapshot.events, &archives);
        let current_run = snapshot.graph.run.id.clone();
        let mut eligible_runs = BTreeSet::new();
        let mut eligible_bindings = BTreeMap::new();
        for trust in bundles {
            let verified =
                self.verify_bundle_with_public_key(&trust.bundle, Some(&trust.public_key))?;
            if !verified.ok {
                return Err(reject(format!(
                    "bundle verification failed: {}",
                    verified.problems.join("; ")
                )));
            }
            let run_id = verified
                .run_id
                .ok_or_else(|| reject("bundle manifest has no run id"))?;
            if run_id == current_run {
                return Err(reject(format!("bundle run {run_id} is not archived")));
            }
            let matching: Vec<_> = archives
                .iter()
                .filter(|binding| binding.run_id == run_id)
                .collect();
            if matching.is_empty() {
                return Err(reject(format!("bundle run {run_id} is not archived")));
            }
            let bundle_artifacts: BTreeSet<_> = verified.artifacts.iter().cloned().collect();
            for binding in matching {
                if verified.graph_sha256.as_deref() != Some(binding.run_sha256.as_str())
                    || verified.events_sha256.as_deref() != Some(binding.events_sha256.as_str())
                {
                    return Err(reject(format!(
                        "bundle does not match archived state for {run_id}"
                    )));
                }
                if !binding
                    .artifacts
                    .iter()
                    .all(|hash| bundle_artifacts.contains(hash))
                {
                    return Err(reject(format!(
                        "bundle does not cover archived artifacts for {run_id}"
                    )));
                }
                eligible_bindings.insert(run_id.clone(), binding.clone());
            }
            eligible_runs.insert(run_id);
        }

        let inventory = ArtifactStore::new(&self.root).inventory()?;
        let mut all_references = BTreeSet::new();
        for hashes in references.values() {
            all_references.extend(hashes.iter().cloned());
        }
        let mut candidates: BTreeSet<String> = inventory
            .hashes
            .iter()
            .filter(|hash| !all_references.contains(*hash))
            .cloned()
            .collect();
        for (run, hashes) in &references {
            if run == &current_run {
                continue;
            }
            for hash in hashes {
                if !inventory.hashes.contains(hash) {
                    continue;
                }
                let all_referencing_runs_eligible = references
                    .iter()
                    .filter(|(_, run_hashes)| run_hashes.contains(hash))
                    .all(|(referencing_run, _)| eligible_runs.contains(referencing_run));
                if all_referencing_runs_eligible {
                    candidates.insert(hash.clone());
                }
            }
        }
        let retained_current = references
            .get(&current_run)
            .into_iter()
            .flatten()
            .filter(|hash| inventory.hashes.contains(*hash))
            .cloned()
            .collect();
        let retained_archived = references
            .iter()
            .filter(|(run, _)| *run != &current_run)
            .flat_map(|(_, hashes)| hashes.iter())
            .filter(|hash| inventory.hashes.contains(*hash) && !candidates.contains(*hash))
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let store = ArtifactStore::new(&self.root);
        let candidate_bytes = candidates
            .iter()
            .map(|hash| {
                std::fs::metadata(store.path(hash))
                    .map(|metadata| metadata.len())
                    .map_err(|error| AppError::Io(format!("{hash}: {error}")))
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .sum();
        Ok(ArtifactRetentionPlan {
            tree_sha256: tree.tree_sha256,
            eligible_runs: eligible_runs.into_iter().collect(),
            archive_bindings: eligible_bindings.into_values().collect(),
            candidates: candidates.into_iter().collect(),
            retained_current,
            retained_archived,
            invalid_entries: inventory.invalid_entries,
            candidate_bytes,
        })
    }

    pub fn artifact_gc_challenge(
        &self,
        actor: &ActorIdentity,
        bundles: &[BundleTrust],
        reason: &str,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::PruneArtifacts)?;
        if reason.trim().is_empty() {
            return Err(reject("artifact GC requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let plan = self.artifact_retention_plan(bundles)?;
        let details = artifact_gc_details(&snapshot, &plan, reason);
        let request = CapabilityRequest {
            kind: CapabilityKind::ArtifactPrune,
            run: snapshot.graph.run.id.clone(),
            node: None,
            round: None,
            tree_sha256: Some(plan.tree_sha256.clone()),
            subject: Some(snapshot.graph.run.id.clone()),
            operation: "artifact-gc".into(),
            scope: details.clone(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details,
            tree_sha256: plan.tree_sha256,
        })
    }

    pub fn artifact_gc_apply(
        &self,
        actor: &ActorIdentity,
        bundles: &[BundleTrust],
        reason: &str,
    ) -> Result<ArtifactGcReport, AppError> {
        let challenge = self.artifact_gc_challenge(actor, bundles, reason)?;
        self.artifact_gc_apply_with_capability(
            actor,
            &challenge.token,
            &challenge.details,
            bundles,
            reason,
        )
    }

    pub fn artifact_gc_apply_with_capability(
        &self,
        actor: &ActorIdentity,
        token: &str,
        details: &str,
        bundles: &[BundleTrust],
        reason: &str,
    ) -> Result<ArtifactGcReport, AppError> {
        authorize(actor, Action::PruneArtifacts)?;
        if reason.trim().is_empty() {
            return Err(reject("artifact GC requires a reason"));
        }
        let snapshot = self.snapshot()?;
        if let Some(operation_id) = self.current_operation_id() {
            if let Some(event) = snapshot
                .events
                .events
                .iter()
                .find(|event| event.operation_id.as_deref() == Some(operation_id.as_str()))
            {
                return artifact_gc_replay_report(event, actor, reason);
            }
        }
        let plan = self.artifact_retention_plan(bundles)?;
        let expected = artifact_gc_details(&snapshot, &plan, reason);
        if details != expected {
            return Err(reject("artifact GC details do not match the current plan"));
        }
        let candidates: BTreeSet<String> = plan.candidates.iter().cloned().collect();
        let reservation = self.reserve_capability(
            actor,
            Some(token),
            CapabilityKind::ArtifactPrune,
            None,
            None,
            Some(&plan.tree_sha256),
            Some(&snapshot.graph.run.id),
            "artifact-gc",
            &expected,
        )?;
        let expected_state = snapshot.fingerprint()?;
        let receipt = self.store.commit_artifact_gc(
            gts_store::ArtifactGcRequest {
                graph: &snapshot.graph,
                expected: &expected_state,
                actor,
                operation_id: self.current_operation_id(),
                reason,
                candidates: &candidates,
            },
            |root, current| {
                let archives = archive_bindings(root).map_err(|error| error.to_string())?;
                for expected in &plan.archive_bindings {
                    let matching: Vec<_> = archives
                        .iter()
                        .filter(|binding| binding.run_id == expected.run_id)
                        .collect();
                    if matching.is_empty()
                        || matching.iter().any(|binding| {
                            binding.run_sha256 != expected.run_sha256
                                || binding.events_sha256 != expected.events_sha256
                                || binding.artifacts != expected.artifacts
                        })
                    {
                        return Err(format!("archive binding changed for {}", expected.run_id));
                    }
                }
                let references = references_from_archives(current, &archives);
                Ok(references
                    .into_iter()
                    .filter(|(run, _)| !plan.eligible_runs.contains(run))
                    .flat_map(|(_, hashes)| hashes)
                    .collect())
            },
        )?;
        reservation.commit();
        let event = receipt.event;
        let pruned = match &event.body {
            EventBody::ArtifactsPruned { hashes, .. } => hashes.clone(),
            _ => Vec::new(),
        };
        let trash_path = match &event.body {
            EventBody::ArtifactsPruned { trash_path, .. } => trash_path.clone(),
            _ => None,
        };
        Ok(ArtifactGcReport {
            pruned,
            reason: reason.into(),
            event_seq: event.seq,
            trash_path,
            cleanup_warning: receipt.cleanup_warning,
        })
    }

    pub fn snapshot(&self) -> Result<Snapshot, AppError> {
        Ok(self.store.load()?)
    }

    pub fn status(&self) -> Result<serde_json::Value, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let report = assess(&snapshot.graph, &snapshot.events, &self.root)?;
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

    pub fn update_scope(
        &self,
        actor: &ActorIdentity,
        include: Option<Vec<String>>,
        exclude: Option<Vec<String>>,
        reinclude: Option<Vec<String>>,
    ) -> Result<EvidenceScope, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            if let Some(include) = include {
                graph.scope.include = include;
            }
            if let Some(exclude) = exclude {
                graph.scope.exclude = exclude;
            }
            if let Some(reinclude) = reinclude {
                graph.scope.reinclude = reinclude;
            }
            Ok(graph.scope.clone())
        })
    }

    pub fn set_policy(
        &self,
        actor: &ActorIdentity,
        key: PolicyKey,
        value: bool,
    ) -> Result<ExecutionPolicy, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            match key {
                PolicyKey::AllowCustomRunner => graph.policy.allow_custom_runner = value,
                PolicyKey::AllowExternalTests => graph.policy.allow_external_tests = value,
                PolicyKey::RequireTestFile => graph.policy.require_test_file = value,
            }
            Ok(graph.policy.clone())
        })
    }

    pub fn add_requirement(
        &self,
        actor: &ActorIdentity,
        text: &str,
        priority: &str,
    ) -> Result<Requirement, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, |graph| {
            let id = gts_model::next_numeric_id(
                "FR-",
                graph.requirements.iter().map(|item| item.id.clone()),
            )?;
            let requirement = Requirement {
                id,
                text: text.into(),
                priority: priority.into(),
                clarified: false,
                scenarios: Vec::new(),
            };
            graph.requirements.push(requirement.clone());
            Ok(requirement)
        })
    }

    pub fn clarify_requirement(
        &self,
        actor: &ActorIdentity,
        id: &str,
        question: &str,
        answer: &str,
    ) -> Result<(), AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            let requirement = graph
                .requirement_mut(id)
                .ok_or_else(|| reject(format!("unknown requirement {id}")))?;
            if question.trim().is_empty() || answer.trim().is_empty() {
                return Err(reject("question and answer must not be empty"));
            }
            requirement.clarified = true;
            Ok(())
        })
    }

    pub fn add_scenario(
        &self,
        actor: &ActorIdentity,
        requirement: &str,
        given: &str,
        when: &str,
        then: &str,
    ) -> Result<Scenario, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            let target = graph
                .requirement_mut(requirement)
                .ok_or_else(|| reject(format!("unknown requirement {requirement}")))?;
            let id = gts_model::next_scenario_id(requirement, &target.scenarios)?;
            let scenario = Scenario {
                id,
                requirement: requirement.into(),
                given: given.into(),
                when: when.into(),
                then: then.into(),
            };
            target.scenarios.push(scenario.clone());
            Ok(scenario)
        })
    }

    pub fn add_node(
        &self,
        actor: &ActorIdentity,
        text: &str,
        implements: Vec<String>,
        artifact: Option<String>,
        depends_on: Vec<String>,
    ) -> Result<Node, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            let id =
                gts_model::next_numeric_id("N-", graph.nodes.iter().map(|item| item.id.clone()))?;
            let node = Node {
                id,
                text: text.into(),
                implements,
                artifact,
                depends_on,
                owner: gts_model::ActorRole::Object,
            };
            graph.nodes.push(node.clone());
            Ok(node)
        })
    }

    pub fn add_test(&self, actor: &ActorIdentity, new: NewTest) -> Result<TestDecl, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            let id = gts_model::next_numeric_id(
                "TEST-",
                graph.tests.iter().map(|item| item.id.clone()),
            )?;
            let test = TestDecl {
                id,
                text: new.text,
                node: new.node,
                verifies: new.verifies,
                scenarios: new.scenarios,
                runner: new.runner,
                file: new.file,
                selector: new.selector,
                external: new.external,
                custom_argv: new.custom_argv,
                timeout_secs: new.timeout_secs,
            };
            graph.tests.push(test.clone());
            Ok(test)
        })
    }

    pub fn add_gate(
        &self,
        actor: &ActorIdentity,
        node: &str,
        operation: &str,
        scope: &str,
    ) -> Result<Gate, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            let id =
                gts_model::next_numeric_id("G-", graph.gates.iter().map(|item| item.id.clone()))?;
            let gate = Gate {
                id,
                node: node.into(),
                operation: operation.into(),
                scope: scope.into(),
            };
            graph.gates.push(gate.clone());
            Ok(gate)
        })
    }

    pub fn set_delivery(
        &self,
        actor: &ActorIdentity,
        delivery: DeliveryDefinition,
    ) -> Result<(), AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            graph.delivery = delivery;
            Ok(())
        })
    }

    pub fn start(&self, actor: &ActorIdentity, node: &str) -> Result<Event, AppError> {
        authorize(actor, Action::StartWork)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if let Some(id) = self.current_operation_id() {
            if let Some(event) = snapshot.events.events.iter().find(|event| {
                event.operation_id.as_deref() == Some(&id)
                    && event.actor == *actor
                    && matches!(&event.body, EventBody::Started { node: started, .. } if started == node)
            }) {
                return Ok(event.clone());
            }
        }
        let declaration = snapshot
            .graph
            .node(node)
            .ok_or_else(|| reject(format!("unknown node {node}")))?;
        if declaration.owner != actor.role {
            return Err(reject(format!(
                "{node} is owned by {:?}",
                declaration.owner
            )));
        }
        if snapshot.graph.run.kind == RunKind::Code {
            for test in snapshot
                .graph
                .tests
                .iter()
                .filter(|test| test.node.as_deref() == Some(node))
            {
                ensure_red(&snapshot, test, &self.root)?;
            }
        }
        let round = workflow.rounds.get(node).copied().unwrap_or(0) + 1;
        let mut bodies = vec![EventBody::Started {
            node: node.into(),
            round,
        }];
        match workflow.sessions.get(&actor.session) {
            Some(state)
                if state.status == gts_workflow::SessionStatus::Active
                    && state.node == node
                    && state.round == round => {}
            Some(state) if state.parent == "local-cli" => bodies.insert(
                0,
                EventBody::SessionStarted {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    parent: "local-cli".into(),
                },
            ),
            Some(_) => {
                return Err(reject(format!(
                    "actor session {} is not actively bound to {node} round {round}",
                    actor.session
                )));
            }
            None => bodies.insert(
                0,
                EventBody::SessionStarted {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    parent: "local-cli".into(),
                },
            ),
        }
        let mut added = self.append_many(actor, bodies, false)?;
        Ok(added.pop().expect("start event"))
    }

    pub fn produce(&self, actor: &ActorIdentity, node: &str) -> Result<Event, AppError> {
        authorize(actor, Action::ProduceWork)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if let Some(id) = self.current_operation_id() {
            if let Some(event) = snapshot.events.events.iter().find(|event| {
                event.operation_id.as_deref() == Some(&id)
                    && event.actor == *actor
                    && matches!(&event.body, EventBody::Produced { node: produced, .. } if produced == node)
            }) {
                return Ok(event.clone());
            }
        }
        let round = workflow.rounds.get(node).copied().unwrap_or(0);
        let mut added = self.append_many(
            actor,
            vec![
                EventBody::SessionFinished {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    outcome: SessionOutcome::Completed,
                    reason: String::new(),
                },
                EventBody::Produced {
                    node: node.into(),
                    round,
                },
            ],
            false,
        )?;
        Ok(added.remove(1))
    }

    pub fn review(
        &self,
        actor: &ActorIdentity,
        node: &str,
        verdict: Verdict,
        report: &str,
    ) -> Result<Event, AppError> {
        self.review_with_capability(actor, None, node, verdict, report)
    }

    pub fn review_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        node: &str,
        verdict: Verdict,
        report: &str,
    ) -> Result<Event, AppError> {
        self.review_inner(actor, token, node, verdict, report, None)
    }

    pub fn review_attested(
        &self,
        actor: &ActorIdentity,
        node: &str,
        verdict: Verdict,
        report: &str,
        expected_report_sha256: &str,
    ) -> Result<Event, AppError> {
        self.review_inner(
            actor,
            None,
            node,
            verdict,
            report,
            Some(expected_report_sha256),
        )
    }

    fn review_inner(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        node: &str,
        verdict: Verdict,
        report: &str,
        expected_report_sha256: Option<&str>,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Review)?;
        let snapshot = self.snapshot()?;
        if let Some(id) = self.current_operation_id() {
            if let Some(event) = snapshot.events.events.iter().find(|event| {
                event.operation_id.as_deref() == Some(&id)
                    && event.actor == *actor
                    && matches!(&event.body, EventBody::Review {
                        node: reviewed,
                        verdict: seen_verdict,
                        report: seen_report,
                        report_sha256,
                        ..
                    } if reviewed == node
                        && *seen_verdict == verdict
                        && seen_report == report
                        && expected_report_sha256.is_none_or(|expected| expected == report_sha256))
            }) {
                return Ok(event.clone());
            }
        }
        if !gts_evidence::evidence_excluded(report, &snapshot.graph.scope)? {
            return Err(reject(
                "review report must be outside the evidence scope (for example reviews/N-001.md)",
            ));
        }
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let round = workflow.rounds.get(node).copied().unwrap_or(0);
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let (report_hash, _report_bytes) = read_report_hash(&self.root, report)?;
        if expected_report_sha256.is_some_and(|expected| expected != report_hash) {
            return Err(reject("review report hash does not match attestation"));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Review,
            Some(node),
            Some(round),
            Some(&tree.tree_sha256),
            Some(report),
            "review",
            node,
        )?;
        let mut bodies = Vec::new();
        if let Some(state) = workflow.sessions.get(&actor.session) {
            if state.parent != "local-cli" {
                if state.status != gts_workflow::SessionStatus::Active
                    || state.node != node
                    || state.round != round
                {
                    return Err(reject(format!(
                        "review session {} is not actively bound to {node} round {round}",
                        actor.session
                    )));
                }
                bodies.push(EventBody::SessionFinished {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    outcome: SessionOutcome::Completed,
                    reason: String::new(),
                });
            }
        }
        bodies.push(EventBody::Review {
            node: node.into(),
            round,
            verdict,
            report: report.into(),
            report_sha256: report_hash,
            tree_sha256: tree.tree_sha256,
        });
        let mut added = self.append_many(actor, bodies, true)?;
        reservation.commit();
        Ok(added.pop().expect("review event"))
    }

    pub fn block(
        &self,
        actor: &ActorIdentity,
        node: &str,
        reason: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.append(
            actor,
            EventBody::Blocked {
                node: node.into(),
                reason: reason.into(),
            },
            false,
        )
    }

    pub fn retry(&self, actor: &ActorIdentity, node: &str) -> Result<Event, AppError> {
        authorize(actor, Action::StartWork)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if let Some(id) = self.current_operation_id() {
            if let Some(event) = snapshot.events.events.iter().find(|event| {
                event.operation_id.as_deref() == Some(&id)
                    && event.actor == *actor
                    && matches!(&event.body, EventBody::Retried { node: retried, .. } if retried == node)
            }) {
                return Ok(event.clone());
            }
        }
        let round = workflow.rounds.get(node).copied().unwrap_or(0) + 1;
        let mut bodies = vec![EventBody::Retried {
            node: node.into(),
            round,
        }];
        match workflow.sessions.get(&actor.session) {
            Some(state)
                if state.status == gts_workflow::SessionStatus::Active
                    && state.node == node
                    && state.round == round => {}
            Some(state) if state.parent == "local-cli" => bodies.insert(
                0,
                EventBody::SessionStarted {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    parent: "local-cli".into(),
                },
            ),
            Some(_) => {
                return Err(reject(format!(
                    "actor session {} is not actively bound to {node} round {round}",
                    actor.session
                )));
            }
            None => bodies.insert(
                0,
                EventBody::SessionStarted {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    parent: "local-cli".into(),
                },
            ),
        }
        let mut added = self.append_many(actor, bodies, false)?;
        Ok(added.pop().expect("retry event"))
    }

    pub fn spawn_session(
        &self,
        actor: &ActorIdentity,
        node: &str,
        session: &str,
        parent: &str,
    ) -> Result<Event, AppError> {
        self.spawn_session_for_role(actor, gts_model::ActorRole::Object, node, session, parent)
    }

    pub fn spawn_session_for_role(
        &self,
        actor: &ActorIdentity,
        role: gts_model::ActorRole,
        node: &str,
        session: &str,
        parent: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if let Some(id) = self.current_operation_id() {
            if let Some(event) = snapshot.events.events.iter().find(|event| {
                event.operation_id.as_deref() == Some(&id)
                    && event.actor == *actor
                    && matches!(&event.body, EventBody::SessionStarted {
                        session: started,
                        node: started_node,
                        parent: started_parent,
                        ..
                    } if started == session && started_node == node && started_parent == parent)
            }) {
                return Ok(event.clone());
            }
        }
        let declaration = snapshot
            .graph
            .node(node)
            .ok_or_else(|| reject(format!("unknown node {node}")))?;
        if session.trim().is_empty() || parent.trim().is_empty() || session == parent {
            return Err(reject("session and parent must be non-empty and distinct"));
        }
        if parent != actor.session {
            return Err(reject("parent session must match the spawning actor"));
        }
        let current_round = workflow.rounds.get(node).copied().unwrap_or(0);
        let status = workflow
            .statuses
            .get(node)
            .copied()
            .ok_or_else(|| reject(format!("unknown node {node}")))?;
        let round = match role {
            gts_model::ActorRole::Object => {
                if declaration.owner != role {
                    return Err(reject(format!("{node} is not owned by object actors")));
                }
                if !matches!(
                    status,
                    gts_workflow::NodeStatus::Todo
                        | gts_workflow::NodeStatus::Unmet
                        | gts_workflow::NodeStatus::Reviewing
                ) {
                    return Err(reject(format!(
                        "{node} cannot spawn an object session from {status:?}"
                    )));
                }
                if workflow.sessions.values().any(|state| {
                    state.status == gts_workflow::SessionStatus::Active && state.node == node
                }) {
                    return Err(reject(format!("{node} already has an active session")));
                }
                current_round + 1
            }
            gts_model::ActorRole::Review => {
                if status != gts_workflow::NodeStatus::Reviewing || current_round == 0 {
                    return Err(reject(format!("{node} is not ready for review")));
                }
                current_round
            }
            _ => return Err(reject("child session role must be object or review")),
        };
        self.append(
            actor,
            EventBody::SessionStarted {
                session: session.into(),
                node: node.into(),
                round,
                parent: parent.into(),
            },
            false,
        )
    }

    pub fn session_wait(&self, session: &str) -> Result<gts_workflow::SessionState, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        workflow
            .sessions
            .get(session)
            .cloned()
            .ok_or_else(|| reject(format!("unknown session {session}")))
    }

    pub fn cancel_session(
        &self,
        actor: &ActorIdentity,
        session: &str,
        reason: &str,
    ) -> Result<Event, AppError> {
        self.finish_session(actor, session, SessionOutcome::Cancelled, reason)
    }

    pub fn timeout_session(
        &self,
        actor: &ActorIdentity,
        session: &str,
        reason: &str,
    ) -> Result<Event, AppError> {
        self.finish_session(actor, session, SessionOutcome::TimedOut, reason)
    }

    fn finish_session(
        &self,
        actor: &ActorIdentity,
        session: &str,
        outcome: SessionOutcome,
        reason: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let state = workflow
            .sessions
            .get(session)
            .ok_or_else(|| reject(format!("unknown session {session}")))?;
        if state.status != gts_workflow::SessionStatus::Active {
            return Err(reject("session is not active"));
        }
        if state.parent != "local-cli" && state.parent != actor.session {
            return Err(reject(
                "only the parent session can finish this child session",
            ));
        }
        let node = state.node.clone();
        let round = state.round;
        let mut added = self.append_many(
            actor,
            vec![
                EventBody::SessionFinished {
                    session: session.into(),
                    node: node.clone(),
                    round,
                    outcome,
                    reason: reason.into(),
                },
                EventBody::Blocked {
                    node,
                    reason: reason.into(),
                },
            ],
            false,
        )?;
        Ok(added.remove(1))
    }

    pub fn observe(
        &self,
        actor: &ActorIdentity,
        test: &str,
    ) -> Result<(Event, ObservationData), AppError> {
        self.observe_with_capability(actor, None, test)
    }

    pub fn observe_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        test: &str,
    ) -> Result<(Event, ObservationData), AppError> {
        authorize(actor, Action::Observe)?;
        let snapshot = self.snapshot()?;
        let data = run_test(&self.root, &snapshot.graph, test)?;
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Observe,
            None,
            None,
            Some(&data.tree_sha256),
            Some(test),
            "observe",
            test,
        )?;
        let event = self.append(actor, EventBody::Observation(data.clone()), true)?;
        reservation.commit();
        Ok((event, data))
    }

    pub fn red(
        &self,
        actor: &ActorIdentity,
        test: &str,
    ) -> Result<(Event, ObservationData), AppError> {
        self.red_with_capability(actor, None, test)
    }

    pub fn red_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        test: &str,
    ) -> Result<(Event, ObservationData), AppError> {
        authorize(actor, Action::Observe)?;
        let snapshot = self.snapshot()?;
        let data = run_test(&self.root, &snapshot.graph, test)?;
        if data.exit_code == 0 {
            return Err(reject(format!(
                "{test} is green; red evidence requires a failing run"
            )));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Observe,
            None,
            None,
            Some(&data.tree_sha256),
            Some(test),
            "red",
            test,
        )?;
        let event = self.append(actor, EventBody::RedObservation(data.clone()), true)?;
        reservation.commit();
        Ok((event, data))
    }

    pub fn semantic_record(&self, actor: &ActorIdentity, report: &str) -> Result<Event, AppError> {
        self.semantic_record_with_capability(actor, None, report)
    }

    pub fn semantic_record_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        report: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Semantic)?;
        let snapshot = self.snapshot()?;
        if snapshot.graph.run.kind != RunKind::Code {
            return Err(reject("semantic record requires a code run"));
        }
        if !gts_evidence::evidence_excluded(report, &snapshot.graph.scope)? {
            return Err(reject(
                "semantic report must be outside the evidence scope (for example dist/mutation.json)",
            ));
        }
        let bytes = read_inside(&self.root, report)?;
        let parsed: SemanticReport = serde_json::from_slice(&bytes)
            .map_err(|error| reject(format!("invalid semantic report: {error}")))?;
        validate_semantic_report(&snapshot.graph, &parsed, &self.root)?;
        ArtifactStore::new(&self.root).put_bytes(&bytes)?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let provider = next_provider(&snapshot.events, "SEM-")?;
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Semantic,
            None,
            None,
            Some(&tree.tree_sha256),
            Some(report),
            "semantic record",
            report,
        )?;
        let event = self.append(
            actor,
            EventBody::Semantic {
                provider,
                kind: SemanticKind::Mutation,
                frs: parsed.frs,
                tree_sha256: tree.tree_sha256,
                report_sha256: gts_model::sha256_hex(&bytes),
                report: report.into(),
                strength: EvidenceStrength::Attested,
                run: None,
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn semantic_run(
        &self,
        actor: &ActorIdentity,
        argv: Vec<String>,
        report: &str,
        timeout: Duration,
    ) -> Result<Event, AppError> {
        self.semantic_run_with_capability(actor, None, argv, report, timeout)
    }

    pub fn semantic_run_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        argv: Vec<String>,
        report: &str,
        timeout: Duration,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Semantic)?;
        if argv.is_empty() || argv.iter().any(|part| part.is_empty()) {
            return Err(reject("semantic gate argv must be non-empty strings"));
        }
        if timeout.is_zero() {
            return Err(reject("semantic gate timeout must be positive"));
        }
        let before = self.snapshot()?;
        if before.graph.run.kind != RunKind::Code {
            return Err(reject("semantic run requires a code run"));
        }
        if !gts_evidence::evidence_excluded(report, &before.graph.scope)? {
            return Err(reject(
                "semantic report must be outside the evidence scope (for example dist/mutation.json)",
            ));
        }
        if self.root.join(report).exists() {
            return Err(reject(format!(
                "report already exists: {report}; the gate must produce it"
            )));
        }
        let before_tree = capture_tree_scoped(&self.root, &before.graph.scope)?;
        let output = match run_command(&argv, &self.root, timeout) {
            Ok(output) => output,
            Err(gts_evidence::EvidenceError::TimedOut) => {
                return Err(reject("semantic gate timed out; nothing recorded"));
            }
            Err(error) => return Err(error.into()),
        };
        let after_tree = capture_tree_scoped(&self.root, &before.graph.scope)?;
        if after_tree.tree_sha256 != before_tree.tree_sha256 {
            return Err(reject(
                "semantic gate changed project files; nothing recorded",
            ));
        }
        let after = self.snapshot()?;
        if after.graph != before.graph {
            return Err(reject(
                "run declarations changed during semantic gate; nothing recorded",
            ));
        }
        if output.exit_code != 0 {
            return Err(reject(format!(
                "semantic gate exited {}; nothing recorded",
                output.exit_code
            )));
        }
        let bytes = read_inside(&self.root, report)?;
        let parsed: SemanticReport = serde_json::from_slice(&bytes)
            .map_err(|error| reject(format!("invalid semantic report: {error}")))?;
        validate_semantic_report(&after.graph, &parsed, &self.root)?;
        ArtifactStore::new(&self.root).put_bytes(&bytes)?;
        let provider = next_provider(&after.events, "SEM-")?;
        let mut combined = Vec::new();
        combined.extend_from_slice(&output.stdout);
        combined.extend_from_slice(&output.stderr);
        ArtifactStore::new(&self.root).put_bytes(&combined)?;
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Semantic,
            None,
            None,
            Some(&before_tree.tree_sha256),
            Some(report),
            "semantic run",
            report,
        )?;
        let event = self.append(
            actor,
            EventBody::Semantic {
                provider,
                kind: SemanticKind::Mutation,
                frs: parsed.frs,
                tree_sha256: before_tree.tree_sha256,
                report_sha256: gts_model::sha256_hex(&bytes),
                report: report.into(),
                strength: EvidenceStrength::Observed,
                run: Some(SemanticRun {
                    argv,
                    exit_code: output.exit_code,
                    output_sha256: gts_model::sha256_hex(&combined),
                    output_truncated: output.output_truncated,
                    at: now(),
                }),
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn semantic_review(
        &self,
        actor: &ActorIdentity,
        provider: &str,
        mutant: &str,
        disposition: SemanticDisposition,
        reason: &str,
        reviewed_by: &str,
    ) -> Result<Event, AppError> {
        self.semantic_review_with_capability(
            actor,
            None,
            provider,
            mutant,
            disposition,
            reason,
            reviewed_by,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn semantic_review_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        provider: &str,
        mutant: &str,
        disposition: SemanticDisposition,
        reason: &str,
        reviewed_by: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::SemanticReview)?;
        if reason.trim().is_empty() || reviewed_by.trim().is_empty() {
            return Err(reject("semantic review needs a reason and reviewer"));
        }
        if actor.session != reviewed_by {
            return Err(reject("reviewed-by must match the actor session"));
        }
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let event = snapshot.events.events.iter().rev().find(|event| {
            matches!(&event.body, EventBody::Semantic { provider: id, .. } if id == provider)
        }).ok_or_else(|| reject(format!("unknown semantic provider {provider}")))?;
        let EventBody::Semantic {
            kind,
            tree_sha256,
            report_sha256,
            report,
            ..
        } = &event.body
        else {
            return Err(reject("provider is not semantic evidence"));
        };
        if *kind != SemanticKind::Mutation {
            return Err(reject("only mutation evidence can have survivor reviews"));
        }
        if *tree_sha256 != tree.tree_sha256 {
            return Err(reject(
                "semantic measurement is stale; record a new measurement first",
            ));
        }
        let bytes = read_inside(&self.root, report)?;
        if gts_model::sha256_hex(&bytes) != *report_sha256 {
            return Err(reject("semantic report hash drifted"));
        }
        let parsed: SemanticReport = serde_json::from_slice(&bytes)
            .map_err(|error| reject(format!("invalid semantic report: {error}")))?;
        validate_semantic_report(&snapshot.graph, &parsed, &self.root)?;
        let target = parsed
            .mutants
            .iter()
            .find(|item| item.mutant == mutant)
            .ok_or_else(|| reject(format!("unknown mutant {mutant} in {provider}")))?;
        match target.status.as_str() {
            "survived" => {}
            "killed" => {
                return Err(reject(format!(
                    "{mutant} was killed; no disposition is needed"
                )));
            }
            "no_tests" | "other" => {
                return Err(reject(format!("{mutant} cannot be reviewed away")));
            }
            _ => return Err(reject("mutant status is invalid")),
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::SemanticReview,
            None,
            None,
            Some(&tree.tree_sha256),
            Some(provider),
            "semantic review",
            mutant,
        )?;
        let event = self.append(
            actor,
            EventBody::SemanticReviewed {
                provider: provider.into(),
                mutant: mutant.into(),
                tree_sha256: tree.tree_sha256,
                disposition,
                reason: reason.into(),
                reviewed_by: reviewed_by.into(),
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn semantic_exempt(
        &self,
        actor: &ActorIdentity,
        frs: Vec<String>,
        reason: &str,
        owner: &str,
    ) -> Result<Event, AppError> {
        self.semantic_exempt_with_capability(actor, None, frs, reason, owner)
    }

    pub fn semantic_exempt_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        frs: Vec<String>,
        reason: &str,
        owner: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Semantic)?;
        let snapshot = self.snapshot()?;
        if snapshot.graph.run.kind != RunKind::Docs {
            return Err(reject("semantic exempt requires a docs run"));
        }
        if reason.trim().is_empty() || owner.trim().is_empty() || frs.is_empty() {
            return Err(reject("exemption needs requirements, reason, and owner"));
        }
        for fr in &frs {
            if snapshot.graph.requirement(fr).is_none() {
                return Err(reject(format!("unknown requirement {fr}")));
            }
        }
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let provider = next_provider(&snapshot.events, "SEM-")?;
        let report = serde_json::json!({ "frs": frs, "reason": reason, "owner": owner });
        let report_bytes = serde_json::to_vec(&report)?;
        ArtifactStore::new(&self.root).put_bytes(&report_bytes)?;
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Semantic,
            None,
            None,
            Some(&tree.tree_sha256),
            Some(&provider),
            "semantic exempt",
            &provider,
        )?;
        let event = self.append(
            actor,
            EventBody::Semantic {
                provider,
                kind: SemanticKind::Exemption,
                frs: report["frs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|item| item.as_str().unwrap().to_string())
                    .collect(),
                tree_sha256: tree.tree_sha256,
                report_sha256: gts_model::sha256_hex(&report_bytes),
                report: String::new(),
                strength: EvidenceStrength::Attested,
                run: None,
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn escalate(
        &self,
        actor: &ActorIdentity,
        node: &str,
        reason: &str,
        impact: &str,
        options: Vec<String>,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Escalate)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if snapshot.graph.node(node).is_none() {
            return Err(reject(format!("unknown node {node}")));
        }
        if reason.trim().is_empty() || impact.trim().is_empty() || options.is_empty() {
            return Err(reject("escalation needs reason, impact, and options"));
        }
        let id = next_lifecycle_id(
            &snapshot.events,
            "ESC-",
            |body| matches!(body, EventBody::Escalated { id, .. } if id.starts_with("ESC-")),
        )?;
        self.append(
            actor,
            EventBody::Escalated {
                id,
                node: node.into(),
                reason: reason.into(),
                impact: impact.into(),
                options,
            },
            false,
        )
    }

    pub fn escalation_challenge(
        &self,
        actor: &ActorIdentity,
        escalation: &str,
        decision: &str,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::ResolveEscalation)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let state = workflow
            .escalations
            .get(escalation)
            .ok_or_else(|| reject(format!("unknown escalation {escalation}")))?;
        if state.status != "pending" || decision.trim().is_empty() {
            return Err(reject("escalation is not pending or decision is empty"));
        }
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let request = CapabilityRequest {
            kind: CapabilityKind::Escalation,
            run: snapshot.graph.run.id.clone(),
            node: Some(state.node.clone()),
            round: None,
            tree_sha256: Some(tree.tree_sha256.clone()),
            subject: Some(escalation.into()),
            operation: "resolve-escalation".into(),
            scope: decision.into(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details: format!(
                "escalation:{escalation}:{decision}:tree:{}",
                tree.tree_sha256
            ),
            tree_sha256: tree.tree_sha256,
        })
    }

    pub fn resolve_escalation(
        &self,
        actor: &ActorIdentity,
        escalation: &str,
        decision: &str,
    ) -> Result<Event, AppError> {
        self.resolve_escalation_with_capability(actor, None, "", escalation, decision)
    }

    pub fn resolve_escalation_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        details: &str,
        escalation: &str,
        decision: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::ResolveEscalation)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let state = workflow
            .escalations
            .get(escalation)
            .ok_or_else(|| reject(format!("unknown escalation {escalation}")))?;
        if state.status != "pending" || decision.trim().is_empty() {
            return Err(reject("escalation is not pending or decision is empty"));
        }
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let expected = format!(
            "escalation:{escalation}:{decision}:tree:{}",
            tree.tree_sha256
        );
        if token.is_some() && details != expected {
            return Err(reject(
                "escalation details do not match the current decision and tree",
            ));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Escalation,
            Some(&state.node),
            None,
            Some(&tree.tree_sha256),
            Some(escalation),
            "resolve-escalation",
            decision,
        )?;
        let event = self.append(
            actor,
            EventBody::EscalationResolved {
                id: escalation.into(),
                node: state.node.clone(),
                decision: decision.into(),
                approved_by: actor.session.clone(),
            },
            false,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn plan_revision_challenge(
        &self,
        actor: &ActorIdentity,
        reason: &str,
        summary: &str,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::RevisePlan)?;
        if reason.trim().is_empty() || summary.trim().is_empty() {
            return Err(reject("plan revision needs reason and summary"));
        }
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let request = CapabilityRequest {
            kind: CapabilityKind::PlanRevision,
            run: snapshot.graph.run.id.clone(),
            node: None,
            round: None,
            tree_sha256: Some(tree.tree_sha256.clone()),
            subject: Some("plan".into()),
            operation: "revise-plan".into(),
            scope: summary.into(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details: format!("plan-revision:{reason}:{summary}:tree:{}", tree.tree_sha256),
            tree_sha256: tree.tree_sha256,
        })
    }

    pub fn revise_plan(
        &self,
        actor: &ActorIdentity,
        reason: &str,
        summary: &str,
    ) -> Result<Event, AppError> {
        self.revise_plan_with_capability(actor, None, "", reason, summary)
    }

    pub fn revise_plan_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        details: &str,
        reason: &str,
        summary: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::RevisePlan)?;
        if reason.trim().is_empty() || summary.trim().is_empty() {
            return Err(reject("plan revision needs reason and summary"));
        }
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let expected = format!("plan-revision:{reason}:{summary}:tree:{}", tree.tree_sha256);
        if token.is_some() && details != expected {
            return Err(reject(
                "plan revision details do not match the current tree",
            ));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::PlanRevision,
            None,
            None,
            Some(&tree.tree_sha256),
            Some("plan"),
            "revise-plan",
            summary,
        )?;
        let id = next_lifecycle_id(
            &snapshot.events,
            "PLAN-",
            |body| matches!(body, EventBody::PlanRevised { id, .. } if id.starts_with("PLAN-")),
        )?;
        let event = self.append(
            actor,
            EventBody::PlanRevised {
                id,
                reason: reason.into(),
                summary: summary.into(),
            },
            false,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn cycle_close_challenge(
        &self,
        actor: &ActorIdentity,
        reason: &str,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::CloseCycle)?;
        if reason.trim().is_empty() {
            return Err(reject("cycle close requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let request = CapabilityRequest {
            kind: CapabilityKind::CycleClose,
            run: snapshot.graph.run.id.clone(),
            node: None,
            round: None,
            tree_sha256: Some(tree.tree_sha256.clone()),
            subject: Some(snapshot.graph.run.id.clone()),
            operation: "cycle-close".into(),
            scope: reason.into(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details: format!(
                "cycle-close:{}:{reason}:tree:{}",
                snapshot.graph.run.id, tree.tree_sha256
            ),
            tree_sha256: tree.tree_sha256,
        })
    }

    pub fn cycle_close(&self, actor: &ActorIdentity, reason: &str) -> Result<Event, AppError> {
        self.cycle_close_with_capability(actor, None, "", reason)
    }

    pub fn cycle_close_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        details: &str,
        reason: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::CloseCycle)?;
        if reason.trim().is_empty() {
            return Err(reject("cycle close requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status == RunStatus::Closed {
            return Err(reject("run is already closed"));
        }
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let expected = format!(
            "cycle-close:{}:{reason}:tree:{}",
            snapshot.graph.run.id, tree.tree_sha256
        );
        if token.is_some() && details != expected {
            return Err(reject("cycle close details do not match the current tree"));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::CycleClose,
            None,
            None,
            Some(&tree.tree_sha256),
            Some(&snapshot.graph.run.id),
            "cycle-close",
            reason,
        )?;
        let run_text = gts_nexus::serialize(&snapshot.graph)?;
        let events_text = gts_store::serialize_events(&snapshot.events)?;
        let archive = self
            .store
            .archive(&snapshot.graph.run.id, &run_text, &events_text)?;
        let event = self.commit_cycle_close(&snapshot, actor, reason, &archive)?;
        reservation.commit();
        Ok(event)
    }

    fn commit_cycle_close(
        &self,
        snapshot: &Snapshot,
        actor: &ActorIdentity,
        reason: &str,
        archive: &Path,
    ) -> Result<Event, AppError> {
        let mut events = snapshot.events.clone();
        let event = events.append_with_operation(
            actor.clone(),
            EventBody::CycleClosed {
                run_id: snapshot.graph.run.id.clone(),
                reason: reason.into(),
                archive: archive.display().to_string(),
            },
            self.current_operation_id(),
        )?;
        if let Err(error) =
            self.store
                .commit_expected(&snapshot.graph, &events, &snapshot.fingerprint()?)
        {
            if matches!(error, StoreError::Conflict) {
                let _ = std::fs::remove_dir_all(archive);
            }
            return Err(error.into());
        }
        Ok(event)
    }

    pub fn approval_challenge(
        &self,
        actor: &ActorIdentity,
        gate: &str,
    ) -> Result<ApprovalChallenge, AppError> {
        authorize(actor, Action::Approve)?;
        let snapshot = self.snapshot()?;
        let declaration = snapshot
            .graph
            .gates
            .iter()
            .find(|item| item.id == gate)
            .ok_or_else(|| reject(format!("unknown gate {gate}")))?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let request = CapabilityRequest {
            kind: CapabilityKind::Approval,
            run: snapshot.graph.run.id.clone(),
            node: Some(declaration.node.clone()),
            round: None,
            tree_sha256: Some(tree.tree_sha256.clone()),
            subject: Some(gate.into()),
            operation: declaration.operation.clone(),
            scope: declaration.scope.clone(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(ApprovalChallenge {
            token,
            details: format!(
                "gate:{gate}:{}:{}:tree:{}",
                declaration.operation, declaration.scope, tree.tree_sha256
            ),
            tree_sha256: tree.tree_sha256,
        })
    }

    pub fn approve(
        &self,
        actor: &ActorIdentity,
        gate: &str,
        approved_by: &str,
    ) -> Result<Event, AppError> {
        self.approve_with_capability(actor, None, "", gate, approved_by)
    }

    pub fn approve_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        details: &str,
        gate: &str,
        approved_by: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Approve)?;
        if actor.session != approved_by {
            return Err(reject("approved-by must match the actor session"));
        }
        let snapshot = self.snapshot()?;
        let declaration = snapshot
            .graph
            .gates
            .iter()
            .find(|item| item.id == gate)
            .ok_or_else(|| reject(format!("unknown gate {gate}")))?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let expected = format!(
            "gate:{gate}:{}:{}:tree:{}",
            declaration.operation, declaration.scope, tree.tree_sha256
        );
        if token.is_some() && details != expected {
            return Err(reject(
                "approval details do not match the current gate and tree",
            ));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Approval,
            Some(&declaration.node),
            None,
            Some(&tree.tree_sha256),
            Some(gate),
            &declaration.operation,
            &declaration.scope,
        )?;
        let event = self.append(
            actor,
            EventBody::Approved {
                gate: gate.into(),
                approved_by: approved_by.into(),
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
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

    fn assessment(&self) -> Result<(Snapshot, CheckReport), AppError> {
        let snapshot = self.snapshot()?;
        let report = assess(&snapshot.graph, &snapshot.events, &self.root)?;
        Ok((snapshot, report))
    }

    pub fn check(&self) -> Result<CheckReport, AppError> {
        Ok(self.assessment()?.1)
    }

    pub fn report(&self) -> Result<CheckReport, AppError> {
        self.check()
    }

    pub fn next(&self) -> Result<NextReport, AppError> {
        let (snapshot, report) = self.assessment()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status == RunStatus::Closed {
            return Ok(NextReport {
                run_status: RunStatus::Closed,
                delivery_ok: false,
                actions: vec![NextAction {
                    command: "none: run is closed".into(),
                    reason: "cycle is closed".into(),
                }],
            });
        }
        let mut actions = Vec::new();
        let mut seen = BTreeSet::new();
        let actor = "--actor meta --actor-session meta-1";

        for requirement in &snapshot.graph.requirements {
            if !requirement.clarified {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts req clarify {} --question ... --answer ... {actor}",
                        requirement.id
                    ),
                    format!("{} is not clarified", requirement.id),
                );
            }
            if requirement.scenarios.is_empty() {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts scenario add --requirement {} --given ... --when ... --then ... {actor}",
                        requirement.id
                    ),
                    format!("{} has no scenarios", requirement.id),
                );
            }
            if !snapshot
                .graph
                .nodes
                .iter()
                .any(|node| node.implements.contains(&requirement.id))
            {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts node add --text ... --implements {} {actor}",
                        requirement.id
                    ),
                    format!("{} has no implementing node", requirement.id),
                );
            }
            for scenario in &requirement.scenarios {
                if snapshot.graph.run.kind == RunKind::Code
                    && !snapshot
                        .graph
                        .tests
                        .iter()
                        .any(|test| test.scenarios.contains(&scenario.id))
                {
                    push_action(
                        &mut actions,
                        &mut seen,
                        format!("gts test add --text ... --scenario {} {actor}", scenario.id),
                        format!("{} has no covering test", scenario.id),
                    );
                }
            }
        }

        for test in &report.tests {
            match test.state {
                gts_evidence::TestState::Current => {}
                gts_evidence::TestState::Stale | gts_evidence::TestState::Failing => {
                    push_action(
                        &mut actions,
                        &mut seen,
                        format!(
                            "gts observe {} --actor review --actor-session review-1",
                            test.test
                        ),
                        format!("{} is {:?}", test.test, test.state),
                    );
                }
                gts_evidence::TestState::Untested => {
                    if test.red_current {
                        push_action(
                            &mut actions,
                            &mut seen,
                            format!(
                                "gts observe {} --actor review --actor-session review-1",
                                test.test
                            ),
                            format!("{} has no green observation", test.test),
                        );
                    } else {
                        push_action(
                            &mut actions,
                            &mut seen,
                            format!(
                                "gts red {} --actor review --actor-session review-1",
                                test.test
                            ),
                            format!("{} needs red evidence", test.test),
                        );
                    }
                }
            }
        }

        for (id, state) in &workflow.escalations {
            if state.status == "pending" {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts escalation challenge {id} --decision ... --actor operator --actor-session operator-1"
                    ),
                    format!("{id} is pending"),
                );
            }
        }
        if report
            .failures
            .iter()
            .any(|item| item.detail.contains("plan revision"))
        {
            push_action(
                &mut actions,
                &mut seen,
                "gts plan revise --reason ... --summary ... --actor meta --actor-session meta-1"
                    .into(),
                "resolved escalation requires a plan revision",
            );
        }

        for node in &snapshot.graph.nodes {
            match workflow.status(&node.id) {
                Some(gts_workflow::NodeStatus::Todo) => push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts start {} --actor object --actor-session object-1",
                        node.id
                    ),
                    format!("{} is todo", node.id),
                ),
                Some(gts_workflow::NodeStatus::Producing) => push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts produce {} --actor object --actor-session object-1",
                        node.id
                    ),
                    format!("{} needs production", node.id),
                ),
                Some(gts_workflow::NodeStatus::Reviewing) => push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts review {} --verdict pass --report reviews/{}.md --actor review --actor-session review-1",
                        node.id, node.id
                    ),
                    format!("{} needs review", node.id),
                ),
                Some(gts_workflow::NodeStatus::Blocked | gts_workflow::NodeStatus::Unmet) => {
                    push_action(
                        &mut actions,
                        &mut seen,
                        format!(
                            "gts retry {} --actor object --actor-session object-1",
                            node.id
                        ),
                        format!("{} is blocked or unmet", node.id),
                    )
                }
                Some(gts_workflow::NodeStatus::Passed) => {
                    let review_failure = report
                        .failures
                        .iter()
                        .any(|item| item.rule == "R8" && item.detail.starts_with(&node.id));
                    if review_failure {
                        push_action(
                            &mut actions,
                            &mut seen,
                            format!(
                                "gts review {} --verdict pass --report reviews/{}.md --actor review --actor-session review-1",
                                node.id, node.id
                            ),
                            format!("{} has no passing review", node.id),
                        );
                    }
                }
                None => {}
            }
        }

        for semantic in &report.semantics {
            if semantic.current {
                continue;
            }
            if semantic.unresolved > 0 {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts semantic review {} --mutant ... --as equivalent --reason ... --reviewed-by review-1 --actor review --actor-session review-1",
                        semantic.provider
                    ),
                    format!("{} has unresolved semantic findings", semantic.provider),
                );
            } else if snapshot.graph.run.kind == RunKind::Code {
                push_action(
                    &mut actions,
                    &mut seen,
                    "gts semantic run --argv ... --report dist/mutation.json --actor review --actor-session review-1".into(),
                    format!("{} is not current", semantic.provider),
                );
            }
        }
        for requirement in &snapshot.graph.requirements {
            let covered = report
                .semantics
                .iter()
                .any(|semantic| semantic.current && semantic.frs.contains(&requirement.id));
            if !covered {
                let command = match snapshot.graph.run.kind {
                    RunKind::Code => "gts semantic run --argv ... --report dist/mutation.json --actor review --actor-session review-1".to_string(),
                    RunKind::Docs => format!("gts semantic exempt --frs {} --reason ... --owner ... --actor review --actor-session review-1", requirement.id),
                };
                push_action(
                    &mut actions,
                    &mut seen,
                    command,
                    format!("{} has no current semantic evidence", requirement.id),
                );
            }
        }

        let approved: BTreeSet<_> = snapshot
            .events
            .events
            .iter()
            .filter_map(|event| match &event.body {
                EventBody::Approved { gate, .. } => Some(gate.as_str()),
                _ => None,
            })
            .collect();
        for gate in &snapshot.graph.gates {
            if !approved.contains(gate.id.as_str()) {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts approve {} --approved-by operator-1 --actor operator --actor-session operator-1",
                        gate.id
                    ),
                    format!("{} is not approved", gate.id),
                );
            }
        }
        for artifact in &snapshot.graph.delivery.final_artifacts {
            if !self.root.join(artifact).exists() {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!("create {artifact}"),
                    "final artifact is missing",
                );
            }
        }

        if actions.is_empty() && report.ok {
            let command = match workflow.run_status {
                RunStatus::Delivered => "none: delivery is current".into(),
                RunStatus::Active | RunStatus::Reopened => {
                    "gts deliver --actor operator --actor-session operator-1".into()
                }
                RunStatus::Closed => "none: run is closed".into(),
            };
            push_action(&mut actions, &mut seen, command, "all gates are green");
        }
        if actions.is_empty() {
            push_action(
                &mut actions,
                &mut seen,
                "gts check".into(),
                "inspect remaining gate failures",
            );
        }
        Ok(NextReport {
            run_status: workflow.run_status,
            delivery_ok: report.ok,
            actions,
        })
    }

    pub fn doctor(&self) -> Result<DoctorReport, AppError> {
        let mut problems = Vec::new();
        let mut warnings = Vec::new();
        let snapshot = match self.snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => {
                problems.push(error.to_string());
                return Ok(DoctorReport {
                    ok: false,
                    problems,
                    warnings,
                    info: serde_json::json!({}),
                });
            }
        };
        let report = match assess(&snapshot.graph, &snapshot.events, &self.root) {
            Ok(report) => report,
            Err(error) => {
                problems.push(error.to_string());
                return Ok(DoctorReport {
                    ok: false,
                    problems,
                    warnings,
                    info: serde_json::json!({}),
                });
            }
        };
        if !report.ok {
            warnings.push(format!(
                "{} gate failure(s); run gts check",
                report.failures.len()
            ));
        }
        let mut reviews = BTreeMap::new();
        let mut semantics = BTreeMap::new();
        for event in &snapshot.events.events {
            match &event.body {
                EventBody::Review {
                    node,
                    report,
                    report_sha256,
                    ..
                } => {
                    reviews.insert(node.clone(), (report, report_sha256));
                }
                EventBody::Semantic {
                    provider,
                    kind: SemanticKind::Mutation,
                    report,
                    report_sha256,
                    ..
                } => {
                    semantics.insert(provider.clone(), (report, report_sha256));
                }
                _ => {}
            }
        }
        for (node, (report, hash)) in reviews {
            if let Err(error) = read_evidence_artifact(&self.root, report, hash) {
                problems.push(format!(
                    "{node}: review artifact unreadable or corrupt: {error}"
                ));
            }
        }
        for (provider, (report, hash)) in semantics {
            if let Err(error) = read_evidence_artifact(&self.root, report, hash) {
                problems.push(format!(
                    "{provider}: semantic artifact unreadable or corrupt: {error}"
                ));
            }
        }
        for artifact in &snapshot.graph.delivery.final_artifacts {
            if !self.root.join(artifact).exists() {
                warnings.push(format!("final artifact missing: {artifact}"));
            }
        }
        Ok(DoctorReport {
            ok: problems.is_empty(),
            problems,
            warnings,
            info: serde_json::json!({
                "run": snapshot.graph.run.id,
                "events": snapshot.events.events.len(),
                "tree_sha256": report.tree_sha256,
                "policy": snapshot.graph.policy,
                "scope": snapshot.graph.scope,
            }),
        })
    }

    pub fn deliver(&self, actor: &ActorIdentity) -> Result<Event, AppError> {
        self.deliver_with_capability(actor, None)
    }

    pub fn deliver_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Deliver)?;
        let report = self.check()?;
        if !report.ok {
            return Err(reject(format!(
                "delivery blocked by {} failing rule(s)",
                report.failures.len()
            )));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Delivery,
            None,
            None,
            Some(&report.tree_sha256),
            None,
            "deliver",
            &report.tree_sha256,
        )?;
        let event = self.append(actor, EventBody::Delivered, false)?;
        reservation.commit();
        Ok(event)
    }

    pub fn reopen(&self, actor: &ActorIdentity, reason: &str) -> Result<Event, AppError> {
        self.reopen_with_capability(actor, None, reason)
    }

    pub fn reopen_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        reason: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Reopen)?;
        if reason.trim().is_empty() {
            return Err(reject("reopen requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status != RunStatus::Delivered {
            return Err(reject("only a delivered run can be reopened"));
        }
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Reopen,
            None,
            None,
            Some(&tree.tree_sha256),
            None,
            "reopen",
            reason,
        )?;
        let event = self.append(
            actor,
            EventBody::Reopened {
                reason: reason.into(),
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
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
        self.store
            .commit_expected(&snapshot.graph, &events, &expected)?;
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

fn ensure_red(snapshot: &Snapshot, test: &TestDecl, root: &Path) -> Result<(), AppError> {
    let argv = argv_for(test)?;
    let current_file = test
        .file
        .as_ref()
        .map(|file| file_hash(root, file))
        .transpose()?;
    let red = snapshot
        .events
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.body {
            EventBody::RedObservation(data) if data.test == test.id => Some(data),
            _ => None,
        });
    match red {
        Some(data)
            if data.exit_code != 0 && data.argv == argv && data.file_sha256 == current_file =>
        {
            Ok(())
        }
        Some(_) => Err(reject(format!(
            "{} red evidence no longer matches its verifier or file",
            test.id
        ))),
        None => Err(reject(format!("{} has no red evidence", test.id))),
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
    std::fs::read(canonical).map_err(|error| AppError::Io(error.to_string()))
}

fn read_report_hash(root: &Path, relative: &str) -> Result<(String, Vec<u8>), AppError> {
    let bytes = read_inside(root, relative)?;
    let hash = ArtifactStore::new(root).put_bytes(&bytes)?;
    Ok((hash, bytes))
}

fn next_provider(events: &EventLog, prefix: &str) -> Result<String, AppError> {
    let existing = events.events.iter().filter_map(|event| match &event.body {
        EventBody::Semantic { provider, .. } => Some(provider.clone()),
        _ => None,
    });
    Ok(gts_model::next_numeric_id(prefix, existing)?)
}

fn slug(name: &str) -> String {
    let words: Vec<String> = name
        .split(|ch: char| !ch.is_alphanumeric())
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

fn artifact_gc_replay_report(
    event: &Event,
    actor: &ActorIdentity,
    reason: &str,
) -> Result<ArtifactGcReport, AppError> {
    let EventBody::ArtifactsPruned {
        hashes,
        reason: recorded,
        trash_path,
    } = &event.body
    else {
        return Err(reject("artifact GC operation payload mismatch"));
    };
    if &event.actor != actor || recorded != reason {
        return Err(reject("artifact GC operation payload mismatch"));
    }
    let cleanup_warning = trash_path
        .as_ref()
        .filter(|path| Path::new(path).exists())
        .map(|path| format!("trash retained: {path}"));
    Ok(ArtifactGcReport {
        pruned: hashes.clone(),
        reason: recorded.clone(),
        event_seq: event.seq,
        trash_path: trash_path.clone(),
        cleanup_warning,
    })
}

fn artifact_gc_details(snapshot: &Snapshot, plan: &ArtifactRetentionPlan, reason: &str) -> String {
    let candidates = serde_json::to_vec(&plan.candidates)
        .map(|bytes| gts_model::sha256_hex(&bytes))
        .unwrap_or_default();
    let bindings = serde_json::to_vec(&plan.archive_bindings)
        .map(|bytes| gts_model::sha256_hex(&bytes))
        .unwrap_or_default();
    format!(
        "artifact-gc:{}:{reason}:tree:{}:candidates:{candidates}:archives:{bindings}",
        snapshot.graph.run.id, plan.tree_sha256
    )
}

fn references_from_archives(
    current: &EventLog,
    archives: &[ArchiveBinding],
) -> BTreeMap<String, BTreeSet<String>> {
    let mut references = BTreeMap::new();
    references.insert(current.run_id.clone(), event_artifact_hashes(current));
    for binding in archives {
        references
            .entry(binding.run_id.clone())
            .or_default()
            .extend(binding.artifacts.iter().cloned());
    }
    references
}

fn archive_bindings(root: &Path) -> Result<Vec<ArchiveBinding>, AppError> {
    let state = ensure_plain_directory_chain(root, &[".goodtime"])?;
    let archive_root = state.join("archive");
    let metadata = match std::fs::symlink_metadata(&archive_root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(AppError::Io(format!("archive root: {error}"))),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(reject("archive root is not a plain directory"));
    }
    let mut bindings = Vec::new();
    for entry in std::fs::read_dir(&archive_root)
        .map_err(|error| AppError::Io(format!("archive root: {error}")))?
    {
        let entry = entry.map_err(|error| AppError::Io(format!("archive entry: {error}")))?;
        let metadata = std::fs::symlink_metadata(entry.path())
            .map_err(|error| AppError::Io(format!("archive metadata: {error}")))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(reject("archive root contains a non-directory entry"));
        }
        let run_bytes =
            read_regular_file_nofollow(&entry.path().join("run.nexus"), MAX_BUNDLE_MANIFEST_BYTES)
                .map_err(|error| AppError::Io(format!("archived run.nexus: {error}")))?;
        let event_bytes = read_regular_file_nofollow(
            &entry.path().join("events.ndjson"),
            MAX_BUNDLE_MANIFEST_BYTES,
        )
        .map_err(|error| AppError::Io(format!("archived events.ndjson: {error}")))?;
        let run_text = std::str::from_utf8(&run_bytes)
            .map_err(|error| AppError::Io(format!("archived run.nexus: {error}")))?;
        let events_text = std::str::from_utf8(&event_bytes)
            .map_err(|error| AppError::Io(format!("archived events.ndjson: {error}")))?;
        let graph = gts_nexus::parse(run_text)?;
        let events = gts_store::parse_events(events_text, &graph.run.id)?;
        events.validate(&graph.run.id)?;
        if project(&graph, &events)?.run_status != RunStatus::Delivered {
            return Err(reject(format!(
                "archive {} is not a complete delivered snapshot",
                graph.run.id
            )));
        }
        bindings.push(ArchiveBinding {
            run_id: graph.run.id.clone(),
            run_sha256: gts_proof::sha256_bytes(&run_bytes),
            events_sha256: gts_proof::sha256_bytes(&event_bytes),
            artifacts: event_artifact_hashes(&events).into_iter().collect(),
        });
    }
    bindings.sort_by(|left, right| {
        left.run_id
            .cmp(&right.run_id)
            .then_with(|| left.run_sha256.cmp(&right.run_sha256))
            .then_with(|| left.events_sha256.cmp(&right.events_sha256))
    });
    Ok(bindings)
}

fn ensure_plain_directory_chain(root: &Path, components: &[&str]) -> Result<PathBuf, AppError> {
    let mut current = root.to_path_buf();
    for component in components {
        current.push(component);
        let metadata = std::fs::symlink_metadata(&current)
            .map_err(|error| AppError::Io(format!("{}: {error}", current.display())))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(reject(format!(
                "{} is not a plain directory",
                current.display()
            )));
        }
    }
    Ok(current)
}

fn event_artifact_hashes(events: &EventLog) -> BTreeSet<String> {
    let mut hashes = BTreeSet::new();
    for event in &events.events {
        match &event.body {
            EventBody::Review { report_sha256, .. } => {
                hashes.insert(report_sha256.clone());
            }
            EventBody::Semantic {
                report_sha256, run, ..
            } => {
                hashes.insert(report_sha256.clone());
                if let Some(run) = run {
                    hashes.insert(run.output_sha256.clone());
                }
            }
            _ => {}
        }
    }
    hashes
}

fn event_report_paths(events: &EventLog) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for event in &events.events {
        match &event.body {
            EventBody::Review {
                report,
                report_sha256,
                ..
            } => {
                out.push((report.clone(), report_sha256.clone()));
            }
            EventBody::Semantic {
                kind: SemanticKind::Mutation,
                report,
                report_sha256,
                ..
            } => {
                out.push((report.clone(), report_sha256.clone()));
            }
            _ => {}
        }
    }
    out
}

const MAX_BUNDLE_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
const MAX_BUNDLE_SIGNATURE_BYTES: u64 = 64 * 1024;
const MAX_PEM_KEY_BYTES: u64 = 1024 * 1024;

fn read_regular_file_nofollow(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let file = open_regular_file_nofollow(path)?;
    if file.metadata().map_err(|error| error.to_string())?.len() > max_bytes {
        return Err("file exceeds size limit".into());
    }
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > max_bytes {
        return Err("file exceeds size limit".into());
    }
    Ok(bytes)
}

fn read_secret_text_nofollow(path: &Path, max_bytes: u64) -> Result<Zeroizing<String>, String> {
    let bytes = Zeroizing::new(read_regular_file_nofollow(path, max_bytes)?);
    let text = std::str::from_utf8(&bytes)
        .map_err(|error| format!("invalid UTF-8: {error}"))?
        .to_string();
    Ok(Zeroizing::new(text))
}

pub(crate) fn open_regular_file_nofollow(path: &Path) -> Result<std::fs::File, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(not(any(unix, windows)))]
    {
        let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("path is not a regular file".into());
        }
    }
    let file = options.open(path).map_err(|error| error.to_string())?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("path is not a regular file".into());
    }
    Ok(file)
}

fn bundle_signature_present(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

fn key_inside_bundle(bundle: &Path, key: &Path) -> bool {
    match (std::fs::canonicalize(bundle), std::fs::canonicalize(key)) {
        (Ok(bundle), Ok(key)) => key.starts_with(bundle),
        _ => false,
    }
}

fn safe_join(root: &Path, relative: &str) -> Result<PathBuf, AppError> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(reject(format!("unsafe bundle path: {relative}")));
    }
    Ok(root.join(path))
}

fn failed_assessment(message: String) -> CheckReport {
    CheckReport {
        projection_version: gts_model::PROJECTION_VERSION.into(),
        ok: false,
        run_status: "invalid".into(),
        tree_sha256: String::new(),
        nodes: BTreeMap::new(),
        tests: Vec::new(),
        semantics: Vec::new(),
        failures: vec![RuleVerdict {
            rule: "BUNDLE".into(),
            ok: false,
            detail: message,
        }],
        warnings: Vec::new(),
    }
}

fn next_lifecycle_id(
    events: &EventLog,
    prefix: &str,
    predicate: impl Fn(&EventBody) -> bool,
) -> Result<String, AppError> {
    let next = events
        .events
        .iter()
        .filter(|event| predicate(&event.body))
        .count() as u32
        + 1;
    if next > 999 {
        return Err(reject(format!("{prefix} id space exhausted")));
    }
    Ok(format!("{prefix}{next:03}"))
}

fn push_action(
    actions: &mut Vec<NextAction>,
    seen: &mut BTreeSet<String>,
    command: String,
    reason: impl Into<String>,
) {
    if seen.insert(command.clone()) {
        actions.push(NextAction {
            command,
            reason: reason.into(),
        });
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

fn validate_semantic_report(
    graph: &RunGraph,
    report: &SemanticReport,
    root: &Path,
) -> Result<(), AppError> {
    if report.frs.is_empty() || report.mutants.is_empty() {
        return Err(reject("semantic report needs requirements and mutants"));
    }
    let known: BTreeSet<_> = graph
        .requirements
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    for fr in &report.frs {
        if !known.contains(fr.as_str()) {
            return Err(reject(format!("unknown requirement {fr}")));
        }
    }
    let mut mutant_ids = BTreeSet::new();
    for mutant in &report.mutants {
        if mutant.mutant.trim().is_empty() || !mutant_ids.insert(mutant.mutant.clone()) {
            return Err(reject("mutant ids must be non-empty and unique"));
        }
        if mutant.line == 0
            || !matches!(
                mutant.status.as_str(),
                "killed" | "survived" | "no_tests" | "other"
            )
        {
            return Err(reject("mutant line/status is invalid"));
        }
        let bytes = read_inside(root, &mutant.file)?;
        let lines = String::from_utf8_lossy(&bytes).lines().count();
        if mutant.line > lines {
            return Err(reject(format!(
                "{}:{} does not exist",
                mutant.file, mutant.line
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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

        let bound = app
            .verify_bundle_internal(&output, Some(&public_path), Ok(snapshot.clone()))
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
}
