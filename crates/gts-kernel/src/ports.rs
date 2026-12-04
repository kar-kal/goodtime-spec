//! Kernel I/O ports: clock and test execution.

use gts_artifact::{ArtifactError, ArtifactInventory, ArtifactStore};
use gts_evidence::{CheckReport, CommandOutput, EvidenceError, TreeSnapshot};
use gts_model::{EventLog, EvidenceScope, ObservationData, RunGraph};
use gts_store::{ArtifactGcReceipt, ArtifactGcRequest, Snapshot, Store, StoreError};
use gts_verify::archive::{self as bundle_archive, BundleEntry, BundleEntrySource};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub type CheckFn<'a> = Box<dyn FnOnce() -> Result<(), crate::AppError> + 'a>;
pub type ReferenceFn<'a> =
    Box<dyn FnOnce(&[crate::ArchiveBinding], &EventLog) -> Result<BTreeSet<String>, String> + 'a>;

pub trait StorePort: Send + Sync {
    fn load(&self) -> Result<Snapshot, StoreError>;

    fn init(&self, graph: &RunGraph) -> Result<(), StoreError>;

    fn commit_expected(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
    ) -> Result<(), StoreError>;

    fn commit_expected_checked(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
        check: CheckFn<'_>,
    ) -> Result<(), crate::AppError>;

    fn commit_artifact_gc(
        &self,
        request: ArtifactGcRequest<'_>,
        referenced: ReferenceFn<'_>,
    ) -> Result<ArtifactGcReceipt, StoreError>;

    fn archive(&self, run_id: &str, run: &str, events: &str) -> Result<PathBuf, StoreError>;

    fn archive_bindings(&self) -> Result<Vec<crate::ArchiveBinding>, StoreError>;

    fn read_run(&self) -> Result<String, StoreError>;

    fn read_events(&self) -> Result<String, StoreError>;
}

pub struct FileStore {
    root: PathBuf,
    inner: Store,
}

impl FileStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            inner: Store::new(&root),
            root,
        }
    }
}

impl StorePort for FileStore {
    fn load(&self) -> Result<Snapshot, StoreError> {
        self.inner.load()
    }

    fn init(&self, graph: &RunGraph) -> Result<(), StoreError> {
        self.inner.init(graph)
    }

    fn commit_expected(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
    ) -> Result<(), StoreError> {
        self.inner.commit_expected(graph, events, expected)
    }

    fn commit_expected_checked(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
        check: CheckFn<'_>,
    ) -> Result<(), crate::AppError> {
        self.inner
            .commit_expected_checked(graph, events, expected, check)
    }

    fn commit_artifact_gc(
        &self,
        request: ArtifactGcRequest<'_>,
        referenced: ReferenceFn<'_>,
    ) -> Result<ArtifactGcReceipt, StoreError> {
        self.inner.commit_artifact_gc(
            request,
            Box::new(move |root: &Path, events: &EventLog| {
                let archives = crate::bundle_support::archive_bindings(root)
                    .map_err(|error| error.to_string())?;
                referenced(&archives, events)
            }),
        )
    }

    fn archive(&self, run_id: &str, run: &str, events: &str) -> Result<PathBuf, StoreError> {
        self.inner.archive(run_id, run, events)
    }

    fn archive_bindings(&self) -> Result<Vec<crate::ArchiveBinding>, StoreError> {
        crate::bundle_support::archive_bindings(&self.root)
            .map_err(|error| StoreError::Io(error.to_string()))
    }

    fn read_run(&self) -> Result<String, StoreError> {
        let (run, _, _) = self.inner.paths();
        std::fs::read_to_string(run).map_err(|error| StoreError::Io(error.to_string()))
    }

    fn read_events(&self) -> Result<String, StoreError> {
        let (_, events, _) = self.inner.paths();
        std::fs::read_to_string(events).map_err(|error| StoreError::Io(error.to_string()))
    }
}

pub trait TreePort: Send + Sync {
    fn capture(&self, root: &Path, scope: &EvidenceScope) -> Result<TreeSnapshot, EvidenceError>;
}

pub struct LocalTree;

impl TreePort for LocalTree {
    fn capture(&self, root: &Path, scope: &EvidenceScope) -> Result<TreeSnapshot, EvidenceError> {
        gts_evidence::capture_tree_scoped(root, scope)
    }
}

pub trait ArtifactPort: Send + Sync {
    fn put_bytes(&self, bytes: &[u8]) -> Result<String, ArtifactError>;

    fn read(&self, hash: &str) -> Result<Vec<u8>, ArtifactError>;

    fn inventory(&self) -> Result<ArtifactInventory, ArtifactError>;

    fn path(&self, hash: &str) -> PathBuf;

    fn size(&self, hash: &str) -> Result<u64, ArtifactError>;

    fn open(&self, hash: &str) -> Result<(Box<dyn Read + Send>, u64), ArtifactError>;

    /// Physically remove an artifact. Implementations that cannot delete
    /// remote bytes may keep the default unsupported error.
    fn delete(&self, hash: &str) -> Result<(), ArtifactError> {
        Err(ArtifactError::Io(format!(
            "artifact deletion is not supported: {hash}"
        )))
    }
}

pub struct LocalArtifacts {
    store: ArtifactStore,
}

impl LocalArtifacts {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            store: ArtifactStore::new(root),
        }
    }
}

impl ArtifactPort for LocalArtifacts {
    fn put_bytes(&self, bytes: &[u8]) -> Result<String, ArtifactError> {
        self.store.put_bytes(bytes)
    }

    fn read(&self, hash: &str) -> Result<Vec<u8>, ArtifactError> {
        self.store
            .get(hash)?
            .ok_or_else(|| ArtifactError::Io(format!("missing artifact {hash}")))
    }

    fn inventory(&self) -> Result<ArtifactInventory, ArtifactError> {
        self.store.inventory()
    }

    fn path(&self, hash: &str) -> PathBuf {
        self.store.path(hash)
    }

    fn size(&self, hash: &str) -> Result<u64, ArtifactError> {
        std::fs::metadata(self.store.path(hash))
            .map(|metadata| metadata.len())
            .map_err(|error| ArtifactError::Io(error.to_string()))
    }

    fn delete(&self, hash: &str) -> Result<(), ArtifactError> {
        match std::fs::remove_file(self.store.path(hash)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(ArtifactError::Io(error.to_string())),
        }
    }

    fn open(&self, hash: &str) -> Result<(Box<dyn Read + Send>, u64), ArtifactError> {
        let path = self.store.path(hash);
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|error| ArtifactError::Io(error.to_string()))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(ArtifactError::Io(format!(
                "artifact {hash} is not a regular file"
            )));
        }
        let file =
            std::fs::File::open(&path).map_err(|error| ArtifactError::Io(error.to_string()))?;
        Ok((Box::new(file), metadata.len()))
    }
}

pub trait EvidencePort: Send + Sync {
    fn assess(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        root: &Path,
        tree: TreeSnapshot,
    ) -> Result<CheckReport, EvidenceError>;

    fn read_artifact(&self, root: &Path, relative: &str, expected: &str)
    -> Result<Vec<u8>, String>;

    fn file_hash(&self, root: &Path, file: &str) -> Result<String, EvidenceError>;

    fn evidence_excluded(
        &self,
        relative: &str,
        scope: &EvidenceScope,
    ) -> Result<bool, EvidenceError>;
}

pub struct LocalEvidence;

impl EvidencePort for LocalEvidence {
    fn assess(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        root: &Path,
        tree: TreeSnapshot,
    ) -> Result<CheckReport, EvidenceError> {
        gts_evidence::assess_with_tree(graph, events, root, tree)
    }

    fn read_artifact(
        &self,
        root: &Path,
        relative: &str,
        expected: &str,
    ) -> Result<Vec<u8>, String> {
        gts_evidence::read_evidence_artifact(root, relative, expected)
    }

    fn file_hash(&self, root: &Path, file: &str) -> Result<String, EvidenceError> {
        gts_evidence::file_hash(root, file)
    }

    fn evidence_excluded(
        &self,
        relative: &str,
        scope: &EvidenceScope,
    ) -> Result<bool, EvidenceError> {
        gts_evidence::evidence_excluded(relative, scope)
    }
}

pub trait WorkspacePort: Send + Sync {
    fn read(&self, root: &Path, relative: &str) -> Result<Vec<u8>, crate::AppError>;

    fn exists(&self, root: &Path, relative: &str) -> bool;

    fn is_file(&self, root: &Path, relative: &str) -> bool;

    fn open(
        &self,
        root: &Path,
        relative: &str,
    ) -> Result<(Box<dyn Read + Send>, u64), crate::AppError>;
}

pub struct LocalWorkspace;

impl WorkspacePort for LocalWorkspace {
    fn read(&self, root: &Path, relative: &str) -> Result<Vec<u8>, crate::AppError> {
        crate::read_inside(root, relative)
    }

    fn exists(&self, root: &Path, relative: &str) -> bool {
        root.join(relative).exists()
    }

    fn is_file(&self, root: &Path, relative: &str) -> bool {
        std::fs::symlink_metadata(root.join(relative))
            .map(|metadata| metadata.file_type().is_file())
            .unwrap_or(false)
    }

    fn open(
        &self,
        root: &Path,
        relative: &str,
    ) -> Result<(Box<dyn Read + Send>, u64), crate::AppError> {
        let path = Path::new(relative);
        if path.is_absolute() {
            return Err(crate::reject("path must be workspace-relative"));
        }
        let root = root
            .canonicalize()
            .map_err(|error| crate::AppError::Io(error.to_string()))?;
        let canonical = root
            .join(path)
            .canonicalize()
            .map_err(|error| crate::AppError::Io(error.to_string()))?;
        if !canonical.starts_with(&root) {
            return Err(crate::reject("path escapes workspace"));
        }
        let metadata = std::fs::symlink_metadata(&canonical)
            .map_err(|error| crate::AppError::Io(error.to_string()))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(crate::reject(format!(
                "{relative} is not a regular workspace file"
            )));
        }
        let file = std::fs::File::open(&canonical)
            .map_err(|error| crate::AppError::Io(error.to_string()))?;
        Ok((Box::new(file), metadata.len()))
    }
}

pub trait BundleDestinationPort: Send + Sync {
    fn write_directory(&self, dest: &Path, entries: &[BundleEntry]) -> Result<(), crate::AppError>;

    fn write_archive(&self, dest: &Path, entries: &[BundleEntry]) -> Result<u64, crate::AppError>;
}

pub struct LocalBundleDestination;

impl BundleDestinationPort for LocalBundleDestination {
    fn write_directory(&self, dest: &Path, entries: &[BundleEntry]) -> Result<(), crate::AppError> {
        if dest.exists() {
            let empty = dest
                .read_dir()
                .map_err(|error| crate::AppError::Io(error.to_string()))?
                .next()
                .is_none();
            if !empty {
                return Err(crate::reject(format!(
                    "bundle destination is not empty: {}",
                    dest.display()
                )));
            }
        }
        std::fs::create_dir_all(dest).map_err(|error| crate::AppError::Io(error.to_string()))?;
        std::fs::create_dir_all(dest.join("workspace"))
            .map_err(|error| crate::AppError::Io(error.to_string()))?;
        for entry in entries {
            let target = safe_join(dest, &entry.path)?;
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| crate::AppError::Io(error.to_string()))?;
            }
            match &entry.source {
                BundleEntrySource::Bytes(bytes) => {
                    std::fs::write(target, bytes)
                        .map_err(|error| crate::AppError::Io(format!("{}: {error}", entry.path)))?;
                }
                BundleEntrySource::File(source) => {
                    let mut source = crate::bundle_support::open_regular_file_nofollow(source)
                        .map_err(|error| crate::AppError::Io(format!("{}: {error}", entry.path)))?;
                    let mut target = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(target)
                        .map_err(|error| crate::AppError::Io(format!("{}: {error}", entry.path)))?;
                    std::io::copy(&mut source, &mut target)
                        .map_err(|error| crate::AppError::Io(format!("{}: {error}", entry.path)))?;
                    target
                        .sync_all()
                        .map_err(|error| crate::AppError::Io(format!("{}: {error}", entry.path)))?;
                }
                BundleEntrySource::VerifiedFile(source, expected) => {
                    bundle_archive::copy_verified_file(source, expected, &target)
                        .map_err(|error| crate::AppError::Io(format!("{}: {error}", entry.path)))?;
                }
                BundleEntrySource::Reader(reader) => {
                    bundle_archive::copy_reader(reader, &target)
                        .map_err(|error| crate::AppError::Io(format!("{}: {error}", entry.path)))?;
                }
                BundleEntrySource::VerifiedReader(reader, expected) => {
                    bundle_archive::copy_verified_reader(reader, expected, &target)
                        .map_err(|error| crate::AppError::Io(format!("{}: {error}", entry.path)))?;
                }
            }
        }
        Ok(())
    }

    fn write_archive(&self, dest: &Path, entries: &[BundleEntry]) -> Result<u64, crate::AppError> {
        bundle_archive::write_archive(dest, entries, false).map_err(crate::AppError::Io)
    }
}

fn safe_join(root: &Path, relative: &str) -> Result<PathBuf, crate::AppError> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(crate::reject(format!("unsafe bundle path: {relative}")));
    }
    Ok(root.join(path))
}

pub trait Clock: Send + Sync {
    fn now(&self) -> String;
}

#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> String {
        gts_model::now()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerHealthReport {
    pub active_workers: usize,
    pub idle_workers: usize,
    pub max_workers: usize,
    pub active_requests: usize,
    pub queued_requests: usize,
    pub control_required: bool,
    pub control_connected: bool,
    pub control_version: u64,
}

pub trait TestRunner: Send + Sync {
    fn health(&self) -> Option<RunnerHealthReport> {
        None
    }

    fn run_test(
        &self,
        root: &Path,
        graph: &RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError>;

    fn run_command(
        &self,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError>;

    fn run_command_scoped(
        &self,
        _run_id: Option<&str>,
        _node: Option<&str>,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        self.run_command(argv, root, timeout)
    }
}

#[derive(Debug, Default)]
pub struct LocalTestRunner;

impl TestRunner for LocalTestRunner {
    fn run_test(
        &self,
        root: &Path,
        graph: &RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError> {
        gts_evidence::run_test(root, graph, test_id)
    }

    fn run_command(
        &self,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        gts_evidence::run_command(argv, root, timeout)
    }
}
