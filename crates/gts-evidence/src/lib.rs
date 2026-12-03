//! Workspace tree anchors, test execution, and assurance projections.
mod assess;
mod runner;

use crate::assess::{collect_walk, git};
pub use assess::{
    CheckReport, RuleVerdict, SemanticAssessment, TestAssessment, TestState, assess,
    assess_with_tree, evidence_excluded, read_evidence_artifact,
};
pub use runner::{CommandOutput, argv_for, run_command, run_test};

use glob::Pattern;
use gts_model::{
    EventBody, EventLog, EvidenceScope, EvidenceStrength, ObservationData, RunGraph, RunnerKind,
    SemanticDisposition, SemanticKind, TestDecl, Verdict,
};
use gts_workflow::{NodeStatus, Projection, project};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const SAFETY_DIRS: &[&str] = &[".git", ".goodtime", "reviews"];
const MAX_TREE_FILE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_EVIDENCE_READ_BYTES: u64 = 512 * 1024 * 1024;
const DEFAULT_EXCLUDED: &[&str] = &[
    "target",
    ".venv",
    "node_modules",
    "dist",
    "build",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    "__pycache__",
];

struct ScopeMatcher {
    include: Vec<Pattern>,
    exclude: Vec<Pattern>,
    reinclude: Vec<Pattern>,
}

impl ScopeMatcher {
    fn new(scope: &EvidenceScope) -> Result<Self, EvidenceError> {
        let include = compile_patterns(&scope.include)?;
        let mut exclude_patterns: Vec<String> =
            DEFAULT_EXCLUDED.iter().map(|item| (*item).into()).collect();
        exclude_patterns.extend(scope.exclude.iter().cloned());
        let exclude = compile_patterns(&exclude_patterns)?;
        let reinclude = compile_patterns(&scope.reinclude)?;
        Ok(Self {
            include,
            exclude,
            reinclude,
        })
    }

    fn holds(&self, rel: &str) -> bool {
        let rel = rel.replace('\\', "/");
        if safety_path(&rel) {
            return false;
        }
        if self.reinclude.iter().any(|pattern| pattern.matches(&rel)) {
            return true;
        }
        if !self.include.iter().any(|pattern| pattern.matches(&rel)) {
            return false;
        }
        !self
            .exclude
            .iter()
            .any(|pattern| matches_path_or_parent(pattern, &rel))
    }
}

fn compile_patterns(patterns: &[String]) -> Result<Vec<Pattern>, EvidenceError> {
    patterns
        .iter()
        .map(|pattern| {
            Pattern::new(pattern)
                .map_err(|error| EvidenceError::Scope(format!("{pattern}: {error}")))
        })
        .collect()
}

fn matches_path_or_parent(pattern: &Pattern, rel: &str) -> bool {
    if pattern.matches(rel) || rel.split('/').any(|part| pattern.matches(part)) {
        return true;
    }
    let mut parent = String::new();
    for part in rel
        .split('/')
        .take(rel.split('/').count().saturating_sub(1))
    {
        if !parent.is_empty() {
            parent.push('/');
        }
        parent.push_str(part);
        if pattern.matches(&parent) {
            return true;
        }
    }
    false
}

fn safety_path(rel: &str) -> bool {
    rel == ".goodtime.lock"
        || rel
            .split('/')
            .any(|part| SAFETY_DIRS.contains(&part) || part == ".goodtime.lock")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeSnapshot {
    pub tree_sha256: String,
    pub files: BTreeMap<String, String>,
    pub commit: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum EvidenceError {
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Model(#[from] gts_model::ModelError),
    #[error("{0}")]
    Workflow(#[from] gts_workflow::WorkflowError),
    #[error("project files changed during test execution: {0}")]
    TreeChanged(String),
    #[error("runner failed to start: {0}")]
    Runner(String),
    #[error("command timed out")]
    TimedOut,
    #[error("invalid evidence scope: {0}")]
    Scope(String),
}

pub fn capture_tree(root: &Path) -> Result<TreeSnapshot, EvidenceError> {
    capture_tree_scoped(root, &EvidenceScope::default())
}

pub fn capture_tree_scoped(
    root: &Path,
    scope: &EvidenceScope,
) -> Result<TreeSnapshot, EvidenceError> {
    capture_tree_scoped_with_git(root, scope, true)
}

/// Capture a bundle workspace without consulting an enclosing git repository.
pub fn capture_bundle_tree(
    root: &Path,
    scope: &EvidenceScope,
) -> Result<TreeSnapshot, EvidenceError> {
    capture_tree_scoped_with_git(root, scope, false)
}

fn capture_tree_scoped_with_git(
    root: &Path,
    scope: &EvidenceScope,
    use_git: bool,
) -> Result<TreeSnapshot, EvidenceError> {
    let matcher = ScopeMatcher::new(scope)?;
    let root = root
        .canonicalize()
        .map_err(|error| EvidenceError::Io(error.to_string()))?;
    let mut paths = BTreeSet::new();
    let in_git = use_git && git(&root, &["rev-parse", "--is-inside-work-tree"]).is_some();
    if in_git {
        if let Some(output) = git(
            &root,
            &[
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
            ],
        ) {
            for raw in output
                .split(|byte| *byte == 0)
                .filter(|item| !item.is_empty())
            {
                paths.insert(String::from_utf8_lossy(raw).into_owned());
            }
        }
    } else {
        collect_walk(&root, &root, &mut paths)?;
    }
    let mut files = BTreeMap::new();
    for rel in paths {
        if !matcher.holds(&rel) {
            continue;
        }
        let path = root.join(&rel);
        if path.is_symlink() {
            let target = std::fs::read_link(&path)
                .map_err(|error| EvidenceError::Io(format!("{rel}: {error}")))?;
            files.insert(
                rel,
                format!(
                    "link:{}",
                    gts_model::sha256_hex(target.as_os_str().as_encoded_bytes())
                ),
            );
        } else if path.is_file() {
            let hash =
                hash_file(&path).map_err(|error| EvidenceError::Io(format!("{rel}: {error}")))?;
            files.insert(rel, hash);
        }
    }
    let commit = use_git
        .then(|| {
            git(&root, &["rev-parse", "--verify", "HEAD"])
                .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string())
        })
        .flatten();
    let mut snapshot = tree_snapshot_from_files(files, scope)?;
    snapshot.commit = commit;
    Ok(snapshot)
}

pub fn tree_snapshot_from_files(
    raw_files: BTreeMap<String, String>,
    scope: &EvidenceScope,
) -> Result<TreeSnapshot, EvidenceError> {
    let matcher = ScopeMatcher::new(scope)?;
    let mut files = BTreeMap::new();
    for (rel, hash) in raw_files {
        if matcher.holds(&rel) {
            files.insert(rel, hash);
        }
    }
    let mut hasher = sha2::Sha256::new();
    use sha2::Digest;
    for (path, hash) in &files {
        hasher.update(path.as_bytes());
        hasher.update([0]);
        hasher.update(hash.as_bytes());
        hasher.update([0]);
    }
    let digest = format!("{:x}", hasher.finalize());
    Ok(TreeSnapshot {
        tree_sha256: digest,
        files,
        commit: None,
    })
}

fn hash_file(path: &Path) -> std::result::Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if metadata.len() > MAX_TREE_FILE_BYTES {
        return Err(format!(
            "file exceeds the {MAX_TREE_FILE_BYTES}-byte evidence limit"
        ));
    }
    use sha2::Digest;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut total = 0_u64;
    loop {
        let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if total > MAX_TREE_FILE_BYTES {
            return Err(format!(
                "file exceeds the {MAX_TREE_FILE_BYTES}-byte evidence limit"
            ));
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn file_hash(root: &Path, file: &str) -> Result<String, EvidenceError> {
    hash_file(&root.join(file)).map_err(|error| EvidenceError::Io(format!("{file}: {error}")))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::assess::read_workspace_file;
    #[cfg(unix)]
    use crate::runner::{observe_descendants, process_identity_alive, process_start_identity};

    #[test]
    fn tree_digest_changes_with_content() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one").unwrap();
        let first = capture_tree(dir.path()).unwrap();
        std::fs::write(dir.path().join("a.txt"), "two").unwrap();
        let second = capture_tree(dir.path()).unwrap();
        assert_ne!(first.tree_sha256, second.tree_sha256);
    }

    #[test]
    fn include_narrows_the_effective_file_set() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app.py"), "x=1").unwrap();
        std::fs::write(dir.path().join("notes.txt"), "notes").unwrap();
        let scope = EvidenceScope {
            include: vec!["*.py".into()],
            ..EvidenceScope::default()
        };
        let snapshot = capture_tree_scoped(dir.path(), &scope).unwrap();
        assert_eq!(
            snapshot
                .files
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["app.py"]
        );
    }

    #[test]
    fn exclude_removes_code_and_changes_the_digest() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app.py"), "x=1").unwrap();
        std::fs::write(dir.path().join("keep.py"), "y=2").unwrap();
        let default = capture_tree(dir.path()).unwrap();
        let scope = EvidenceScope {
            exclude: vec!["app.py".into()],
            ..EvidenceScope::default()
        };
        let excluded = capture_tree_scoped(dir.path(), &scope).unwrap();
        assert!(!excluded.files.contains_key("app.py"));
        assert!(excluded.files.contains_key("keep.py"));
        assert_ne!(default.tree_sha256, excluded.tree_sha256);
    }

    #[test]
    fn precise_reinclude_restores_a_generated_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("dist")).unwrap();
        std::fs::write(dir.path().join("dist/generated.py"), "generated=True").unwrap();
        std::fs::write(dir.path().join("app.py"), "x=1").unwrap();
        let scope = EvidenceScope {
            reinclude: vec!["dist/generated.py".into()],
            ..EvidenceScope::default()
        };
        let snapshot = capture_tree_scoped(dir.path(), &scope).unwrap();
        assert!(snapshot.files.contains_key("dist/generated.py"));
        assert!(snapshot.files.contains_key("app.py"));
    }

    #[test]
    fn safety_paths_cannot_be_reincluded() {
        let dir = tempfile::tempdir().unwrap();
        for path in [
            ".git/config",
            ".goodtime/run.nexus",
            "reviews/N-001.md",
            "dist/generated.py",
        ] {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "content").unwrap();
        }
        let scope = EvidenceScope {
            reinclude: vec![
                ".git/**".into(),
                ".goodtime/**".into(),
                "reviews/**".into(),
                "dist/**".into(),
            ],
            ..EvidenceScope::default()
        };
        let snapshot = capture_tree_scoped(dir.path(), &scope).unwrap();
        assert!(!snapshot.files.keys().any(|path| path.starts_with(".git")));
        assert!(
            !snapshot
                .files
                .keys()
                .any(|path| path.starts_with(".goodtime"))
        );
        assert!(
            !snapshot
                .files
                .keys()
                .any(|path| path.starts_with("reviews"))
        );
        assert!(snapshot.files.contains_key("dist/generated.py"));
    }

    #[test]
    fn default_scope_excludes_cache_directories() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("tests/__pycache__");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("test.pyc"), "cache").unwrap();
        std::fs::write(dir.path().join("tests/test_value.py"), "pass").unwrap();
        let snapshot = capture_tree(dir.path()).unwrap();
        assert!(!snapshot.files.contains_key("tests/__pycache__/test.pyc"));
        assert!(snapshot.files.contains_key("tests/test_value.py"));
    }

    #[cfg(unix)]
    #[test]
    fn process_identity_rejects_reused_pid() {
        let pid = std::process::id();
        let started = process_start_identity(pid).unwrap();
        assert!(process_identity_alive(pid, &started));
        assert!(!process_identity_alive(pid, "not the process start time"));
        let mut tracked = BTreeMap::from([(pid, "not the process start time".to_string())]);
        observe_descendants(pid, &mut tracked).unwrap();
        assert!(!tracked.contains_key(&pid));
    }

    #[test]
    fn invalid_scope_pattern_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let scope = EvidenceScope {
            include: vec!["[".into()],
            ..EvidenceScope::default()
        };
        assert!(matches!(
            capture_tree_scoped(dir.path(), &scope),
            Err(EvidenceError::Scope(_))
        ));
    }

    #[test]
    fn oversized_evidence_reads_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let file = std::fs::File::create(dir.path().join("report.json")).unwrap();
        file.set_len(MAX_EVIDENCE_READ_BYTES + 1).unwrap();
        let error = read_workspace_file(dir.path(), "report.json").unwrap_err();
        assert!(error.contains("exceeds"), "{error}");
    }

    #[test]
    fn oversized_tree_files_fail_closed_without_being_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = std::fs::File::create(dir.path().join("big.bin")).unwrap();
        file.set_len(MAX_TREE_FILE_BYTES + 1).unwrap();
        let error = capture_tree_scoped(dir.path(), &EvidenceScope::default()).unwrap_err();
        assert!(error.to_string().contains("exceeds"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_directories_are_not_traversed() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        std::fs::write(external.path().join("secret.txt"), "outside").unwrap();
        symlink(external.path(), dir.path().join("link")).unwrap();

        let snapshot = capture_tree_scoped(dir.path(), &EvidenceScope::default()).unwrap();
        assert!(snapshot.files.contains_key("link"));
        assert!(snapshot.files["link"].starts_with("link:"));
        assert!(
            !snapshot.files.keys().any(|path| path.starts_with("link/")),
            "symlinked directory content escaped: {:?}",
            snapshot.files.keys().collect::<Vec<_>>()
        );
    }
}
