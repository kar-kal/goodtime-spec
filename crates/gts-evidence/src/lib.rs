//! Workspace tree anchors, test execution, and assurance projections.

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

pub fn argv_for(test: &TestDecl) -> Result<Vec<String>, EvidenceError> {
    let file = test.file.clone().unwrap_or_default();
    match test.runner {
        RunnerKind::Unittest => {
            let python = python();
            match &test.selector {
                Some(selector) => {
                    let module = module_path(&file);
                    match module {
                        Some(module) => Ok(vec![
                            python,
                            "-m".into(),
                            "unittest".into(),
                            format!("{module}.{selector}"),
                        ]),
                        None => Ok(vec![
                            python,
                            "-m".into(),
                            "unittest".into(),
                            "-k".into(),
                            selector.clone(),
                            file,
                        ]),
                    }
                }
                None => Ok(vec![python, "-m".into(), "unittest".into(), file]),
            }
        }
        RunnerKind::Pytest => {
            let python = python();
            let target = match &test.selector {
                Some(selector) => format!("{file}::{selector}"),
                None => file,
            };
            Ok(vec![
                python,
                "-m".into(),
                "pytest".into(),
                "-q".into(),
                target,
            ])
        }
        RunnerKind::Go => {
            let parent = Path::new(&file)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default();
            let package = if parent.as_os_str().is_empty() {
                "./".into()
            } else {
                format!("./{}", parent.display())
            };
            let mut argv = vec!["go".into(), "test".into(), package];
            if let Some(selector) = &test.selector {
                argv.extend(["-run".into(), format!("^{selector}$")]);
            }
            Ok(argv)
        }
        RunnerKind::Node => {
            let mut argv = vec!["node".into(), "--test".into(), file];
            if let Some(selector) = &test.selector {
                argv.push(format!("--test-name-pattern={selector}"));
            }
            Ok(argv)
        }
        RunnerKind::Custom => Ok(test.custom_argv.clone()),
    }
}

const MAX_COMMAND_OUTPUT_BYTES: usize = 1024 * 1024;
const MAX_COMMAND_FILE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub output_truncated: bool,
    #[doc(hidden)]
    pub output_sha256: Option<String>,
    pub worker_receipt: Option<gts_identity::WorkerReceipt>,
}

impl CommandOutput {
    pub fn combined_sha256(&self) -> String {
        self.output_sha256.clone().unwrap_or_else(|| {
            let mut combined = self.stdout.clone();
            combined.extend_from_slice(&self.stderr);
            gts_model::sha256_hex(&combined)
        })
    }
}

fn configure_runner(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
}

#[cfg(unix)]
struct ProcessInfo {
    pid: u32,
    parent: u32,
    group: u32,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn process_start_identity(pid: u32) -> Option<String> {
    #[cfg(target_os = "linux")]
    let identity = {
        let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let fields = text
            .rsplit_once(')')?
            .1
            .split_whitespace()
            .collect::<Vec<_>>();
        fields.get(19).map(|value| (*value).to_string())
    };
    #[cfg(target_os = "macos")]
    let identity = {
        use std::mem::{MaybeUninit, size_of};
        let mut info = MaybeUninit::<libc::proc_bsdinfo>::uninit();
        let size = size_of::<libc::proc_bsdinfo>() as i32;
        let result = unsafe {
            libc::proc_pidinfo(
                pid as i32,
                libc::PROC_PIDTBSDINFO,
                0,
                info.as_mut_ptr().cast(),
                size,
            )
        };
        if result != size {
            None
        } else {
            let info = unsafe { info.assume_init() };
            Some(format!(
                "{}:{}",
                info.pbi_start_tvsec, info.pbi_start_tvusec
            ))
        }
    };
    identity
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn process_start_identity(pid: u32) -> Option<String> {
    let output = Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "lstart="])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let started = String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!started.is_empty()).then_some(started)
}

#[cfg(unix)]
fn observe_descendants(
    root: u32,
    descendants: &mut BTreeMap<u32, String>,
) -> Result<bool, EvidenceError> {
    let output = Command::new("ps")
        .args(["-eo", "pid=,ppid=,pgid="])
        .output()
        .map_err(|error| EvidenceError::Runner(format!("cannot inspect process tree: {error}")))?;
    if !output.status.success() {
        return Err(EvidenceError::Runner("cannot inspect process tree".into()));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut processes = Vec::new();
    let mut current = BTreeSet::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let Some(pid) = fields.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        let Some(parent) = fields.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        let Some(group) = fields.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        current.insert(pid);
        processes.push(ProcessInfo { pid, parent, group });
    }
    descendants.retain(|pid, started| {
        current.contains(pid) && process_start_identity(*pid).as_deref() == Some(started)
    });
    loop {
        let before = descendants.len();
        for process in &processes {
            if process.pid != root
                && (process.group == root
                    || process.parent == root
                    || descendants.contains_key(&process.parent))
            {
                if let Some(started) = process_start_identity(process.pid) {
                    descendants.insert(process.pid, started);
                }
            }
        }
        if descendants.len() == before {
            break;
        }
    }
    Ok(processes.iter().any(|process| process.group == root))
}

#[cfg(unix)]
fn process_identity_alive(pid: u32, started: &str) -> bool {
    process_start_identity(pid).as_deref() == Some(started)
}

#[cfg(windows)]
fn windows_process_identity(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut created = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut exited = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut kernel = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut user = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let ok = GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
        windows_sys::Win32::Foundation::CloseHandle(process);
        if ok == 0 {
            return None;
        }
        Some(format!(
            "{}:{}",
            created.dwHighDateTime, created.dwLowDateTime
        ))
    }
}

#[cfg(windows)]
fn observe_descendants(
    root: u32,
    descendants: &mut BTreeMap<u32, String>,
) -> Result<bool, EvidenceError> {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_NO_MORE_FILES, GetLastError, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(EvidenceError::Runner("cannot inspect process tree".into()));
        }
        let result = (|| {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..PROCESSENTRY32W::default()
            };
            if Process32FirstW(snapshot, &mut entry) == 0 {
                return Err(EvidenceError::Runner("cannot inspect process tree".into()));
            }
            let mut processes = Vec::new();
            let mut current = BTreeMap::new();
            loop {
                let pid = entry.th32ProcessID;
                if let Some(started) = windows_process_identity(pid) {
                    current.insert(pid, started.clone());
                    processes.push((pid, entry.th32ParentProcessID, started));
                }
                if Process32NextW(snapshot, &mut entry) == 0 {
                    if GetLastError() != ERROR_NO_MORE_FILES {
                        return Err(EvidenceError::Runner("cannot inspect process tree".into()));
                    }
                    break;
                }
            }
            descendants.retain(|pid, started| current.get(pid) == Some(started));
            loop {
                let before = descendants.len();
                for (pid, parent, started) in &processes {
                    if *pid != root && (*parent == root || descendants.contains_key(parent)) {
                        descendants.insert(*pid, started.clone());
                    }
                }
                if descendants.len() == before {
                    break;
                }
            }
            Ok(false)
        })();
        CloseHandle(snapshot);
        result
    }
}

fn terminate_runner(
    child: &mut Child,
    descendants: &mut BTreeMap<u32, String>,
    group_seen: bool,
) -> Result<(), EvidenceError> {
    #[cfg(unix)]
    {
        if group_seen {
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGSTOP);
            }
        }
        for (&pid, started) in descendants.iter() {
            if process_identity_alive(pid, started) {
                unsafe {
                    libc::kill(pid as i32, libc::SIGSTOP);
                }
            }
        }
        let _ = child.kill();
        if group_seen {
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
        }
        for (&pid, started) in descendants.iter() {
            if process_identity_alive(pid, started) {
                unsafe {
                    libc::kill(pid as i32, libc::SIGKILL);
                }
            }
        }
    }
    #[cfg(windows)]
    {
        let _ = group_seen;
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .output();
        for (&pid, started) in descendants.iter() {
            if windows_process_identity(pid).as_deref() == Some(started) {
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .output();
            }
        }
    }
    let _ = child.wait();
    let cleanup_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let seen = observe_descendants(child.id(), descendants)?;
        if descendants.is_empty() && !seen {
            return Ok(());
        }
        if Instant::now() >= cleanup_deadline {
            return Err(EvidenceError::Runner(
                "runner cleanup did not quiesce within 2 seconds".into(),
            ));
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn command_output_exceeds_limit(
    stdout: &tempfile::NamedTempFile,
    stderr: &tempfile::NamedTempFile,
) -> Result<bool, EvidenceError> {
    let size = |file: &tempfile::NamedTempFile| {
        file.as_file()
            .metadata()
            .map(|metadata| metadata.len())
            .map_err(|error| EvidenceError::Io(error.to_string()))
    };
    Ok(size(stdout)? > MAX_COMMAND_FILE_BYTES || size(stderr)? > MAX_COMMAND_FILE_BYTES)
}

fn poll_interval(elapsed: Duration) -> Duration {
    if elapsed < Duration::from_millis(200) {
        Duration::from_millis(10)
    } else if elapsed < Duration::from_secs(1) {
        Duration::from_millis(50)
    } else {
        Duration::from_millis(100)
    }
}

pub fn run_command(
    argv: &[String],
    root: &Path,
    timeout: Duration,
) -> Result<CommandOutput, EvidenceError> {
    if argv.is_empty() {
        return Err(EvidenceError::Runner("empty argv".into()));
    }
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| EvidenceError::Runner("timeout is too large".into()))?;
    let poll_start = Instant::now();
    let mut stdout_file =
        tempfile::NamedTempFile::new().map_err(|error| EvidenceError::Io(error.to_string()))?;
    let mut stderr_file =
        tempfile::NamedTempFile::new().map_err(|error| EvidenceError::Io(error.to_string()))?;
    let stdout_writer = stdout_file
        .reopen()
        .map_err(|error| EvidenceError::Io(error.to_string()))?;
    let stderr_writer = stderr_file
        .reopen()
        .map_err(|error| EvidenceError::Io(error.to_string()))?;
    let mut command = Command::new(&argv[0]);
    command
        .args(&argv[1..])
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_writer))
        .stderr(Stdio::from(stderr_writer));
    configure_runner(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| EvidenceError::Runner(error.to_string()))?;
    let mut descendants = BTreeMap::new();
    let mut group_seen = false;
    let mut leader_exited_at: Option<Instant> = None;
    let status = loop {
        match observe_descendants(child.id(), &mut descendants) {
            Ok(seen) => group_seen = seen,
            Err(error) => {
                terminate_runner(&mut child, &mut descendants, group_seen)?;
                return Err(error);
            }
        }
        if command_output_exceeds_limit(&stdout_file, &stderr_file)? {
            terminate_runner(&mut child, &mut descendants, group_seen)?;
            return Err(EvidenceError::Runner(
                "runner output exceeded 64 MiB".into(),
            ));
        }
        let now = Instant::now();
        if now >= deadline {
            terminate_runner(&mut child, &mut descendants, group_seen)?;
            return Err(EvidenceError::TimedOut);
        }
        let poll = poll_interval(now.duration_since(poll_start));
        match child.try_wait() {
            Ok(Some(status)) => {
                if !descendants.is_empty() {
                    thread::sleep(poll.min(deadline.saturating_duration_since(now)));
                    continue;
                }
                {
                    let exited_at = *leader_exited_at.get_or_insert(now);
                    if now.duration_since(exited_at) < Duration::from_millis(100) {
                        thread::sleep(poll.min(deadline.saturating_duration_since(now)));
                        continue;
                    }
                }
                break status;
            }
            Ok(None) => {
                thread::sleep(poll.min(deadline.saturating_duration_since(now)));
            }
            Err(error) => {
                terminate_runner(&mut child, &mut descendants, group_seen)?;
                return Err(EvidenceError::Runner(error.to_string()));
            }
        }
    };
    if command_output_exceeds_limit(&stdout_file, &stderr_file)? {
        return Err(EvidenceError::Runner(
            "runner output exceeded 64 MiB".into(),
        ));
    }
    stdout_file
        .seek(SeekFrom::Start(0))
        .map_err(|error| EvidenceError::Io(error.to_string()))?;
    stderr_file
        .seek(SeekFrom::Start(0))
        .map_err(|error| EvidenceError::Io(error.to_string()))?;
    let (stdout, stdout_truncated) = read_bounded(&mut stdout_file);
    let (stderr, stderr_truncated) = read_bounded(&mut stderr_file);
    Ok(CommandOutput {
        exit_code: status.code().unwrap_or(-1),
        stdout,
        stderr,
        output_truncated: stdout_truncated || stderr_truncated,
        output_sha256: None,
        worker_receipt: None,
    })
}

fn read_bounded(mut reader: impl std::io::Read) -> (Vec<u8>, bool) {
    let mut captured = Vec::with_capacity(MAX_COMMAND_OUTPUT_BYTES + 1);
    let mut buffer = [0_u8; 8192];
    while captured.len() <= MAX_COMMAND_OUTPUT_BYTES {
        let wanted = buffer
            .len()
            .min(MAX_COMMAND_OUTPUT_BYTES + 1 - captured.len());
        let read = match reader.read(&mut buffer[..wanted]) {
            Ok(read) => read,
            Err(_) => break,
        };
        if read == 0 {
            break;
        }
        captured.extend_from_slice(&buffer[..read]);
    }
    let truncated = captured.len() > MAX_COMMAND_OUTPUT_BYTES;
    captured.truncate(MAX_COMMAND_OUTPUT_BYTES);
    (captured, truncated)
}

pub fn run_test(
    root: &Path,
    graph: &RunGraph,
    test_id: &str,
) -> Result<ObservationData, EvidenceError> {
    let test = graph.test(test_id).ok_or_else(|| {
        EvidenceError::Model(gts_model::ModelError::Invalid(format!(
            "unknown test {test_id}"
        )))
    })?;
    if test.timeout_secs == 0 {
        return Err(EvidenceError::Model(gts_model::ModelError::Invalid(
            format!("{} timeout_secs must be positive", test.id),
        )));
    }
    let argv = argv_for(test)?;
    let before = capture_tree_scoped(root, &graph.scope)?;
    let output = run_command(&argv, root, Duration::from_secs(test.timeout_secs))?;
    let after = capture_tree_scoped(root, &graph.scope)?;
    if before.tree_sha256 != after.tree_sha256 {
        return Err(EvidenceError::TreeChanged(diff(&before, &after)));
    }
    let mut stdout = output.stdout;
    let mut stderr = output.stderr;
    let mut combined = Vec::new();
    combined.append(&mut stdout);
    combined.append(&mut stderr);
    Ok(ObservationData {
        test: test.id.clone(),
        argv,
        exit_code: output.exit_code,
        tree_sha256: before.tree_sha256,
        file_sha256: test
            .file
            .as_ref()
            .map(|file| file_hash(root, file))
            .transpose()?,
        output_sha256: gts_model::sha256_hex(&combined),
        commit: before.commit,
        dirty: before.files,
        scenarios_sha256: Some(scenario_hash(graph, test)?),
        worker_receipt: None,
    })
}

pub fn scenario_hash(graph: &RunGraph, test: &TestDecl) -> Result<String, EvidenceError> {
    let mut scenarios = Vec::new();
    for requirement in &graph.requirements {
        for scenario in &requirement.scenarios {
            if test.scenarios.contains(&scenario.id) {
                scenarios.push(serde_json::json!({
                    "id": scenario.id,
                    "given": scenario.given,
                    "when": scenario.when,
                    "then": scenario.then,
                }));
            }
        }
    }
    let bytes =
        serde_json::to_vec(&scenarios).map_err(|error| EvidenceError::Io(error.to_string()))?;
    Ok(gts_model::sha256_hex(&bytes))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleVerdict {
    pub rule: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestState {
    Current,
    Stale,
    Failing,
    Untested,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestAssessment {
    pub test: String,
    pub state: TestState,
    pub exit_code: Option<i32>,
    pub tree_sha256: Option<String>,
    pub verifier: Vec<String>,
    pub red_current: bool,
    pub stale_reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticAssessment {
    pub provider: String,
    pub kind: SemanticKind,
    pub strength: EvidenceStrength,
    pub observed: bool,
    pub frs: Vec<String>,
    pub current: bool,
    pub survivors: usize,
    pub unresolved: usize,
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckReport {
    pub projection_version: String,
    pub ok: bool,
    pub run_status: String,
    pub tree_sha256: String,
    pub nodes: BTreeMap<String, NodeStatus>,
    pub tests: Vec<TestAssessment>,
    pub semantics: Vec<SemanticAssessment>,
    pub failures: Vec<RuleVerdict>,
    pub warnings: Vec<RuleVerdict>,
}

pub fn assess(
    graph: &RunGraph,
    events: &EventLog,
    root: &Path,
) -> Result<CheckReport, EvidenceError> {
    graph.validate()?;
    let tree = capture_tree_scoped(root, &graph.scope)?;
    assess_with_tree(graph, events, root, tree)
}

pub fn assess_with_tree(
    graph: &RunGraph,
    events: &EventLog,
    root: &Path,
    tree: TreeSnapshot,
) -> Result<CheckReport, EvidenceError> {
    graph.validate()?;
    let workflow: Projection = project(graph, events)?;
    let mut failures = Vec::new();
    let mut warnings = Vec::new();
    if graph.requirements.is_empty() {
        failures.push(rule("R3", "feature has no requirements"));
    }
    if graph.nodes.is_empty() {
        failures.push(rule("R10", "feature has no nodes"));
    }
    if workflow.run_status == gts_workflow::RunStatus::Closed {
        failures.push(rule("R10", "run is closed"));
    }
    let mut observations = BTreeMap::new();
    let mut reds = BTreeMap::new();
    let mut reviews = BTreeMap::new();
    let mut current_review_passes: BTreeMap<(String, u32), BTreeMap<String, (String, String)>> =
        BTreeMap::new();
    let mut current_review_fails: BTreeSet<(String, u32)> = BTreeSet::new();
    let mut fragile_nodes: BTreeSet<String> = BTreeSet::new();
    let mut dispositions: BTreeMap<(String, String), (SemanticDisposition, String)> =
        BTreeMap::new();
    let mut approvals = BTreeSet::new();
    let mut needs_plan_revision = false;
    let mut latest_snapshot: Option<(&str, &str, &str)> = None;

    for event in &events.events {
        match &event.body {
            EventBody::Observation(data) => {
                observations.insert(data.test.clone(), data);
            }
            EventBody::RedObservation(data) => {
                reds.insert(data.test.clone(), data);
            }
            EventBody::Review {
                node,
                round,
                verdict,
                report,
                report_sha256,
                tree_sha256,
                attestation,
            } => {
                let verdict_text = match verdict {
                    Verdict::Pass => "pass",
                    Verdict::Fail => "fail",
                };
                let mut valid_attestation = false;
                let mut reviewer = event.actor.session.clone();
                match attestation {
                    Some(attestation) => {
                        let verified = gts_identity::verify_review(attestation).and_then(|()| {
                            attestation.claim.validate_for(
                                node,
                                *round,
                                verdict_text,
                                report_sha256,
                                tree_sha256,
                            )
                        });
                        match verified {
                            Ok(()) => {
                                valid_attestation = true;
                                reviewer = attestation.claim.principal.clone();
                            }
                            Err(error) => failures.push(rule(
                                "R8",
                                format!("{node} review attestation invalid: {error}"),
                            )),
                        }
                    }
                    None if graph.run.profile == gts_model::Profile::Strict => {
                        failures.push(rule(
                            "R8",
                            format!("{node} strict review must carry a principal attestation"),
                        ));
                    }
                    None => {}
                }
                if attestation.is_some() && !valid_attestation {
                    // An invalid attestation never counts toward quorum.
                } else if *tree_sha256 == tree.tree_sha256 {
                    let key = (node.clone(), *round);
                    if *verdict == Verdict::Pass {
                        current_review_passes
                            .entry(key)
                            .or_default()
                            .insert(reviewer, (report.clone(), report_sha256.clone()));
                    } else {
                        current_review_fails.insert(key);
                    }
                }
                if *verdict == Verdict::Fail {
                    fragile_nodes.insert(node.clone());
                }
                reviews.insert(node.clone(), (verdict, report, report_sha256, tree_sha256));
            }
            EventBody::SemanticReviewed {
                provider,
                mutant,
                tree_sha256,
                disposition,
                ..
            } => {
                dispositions.insert(
                    (provider.clone(), mutant.clone()),
                    (*disposition, tree_sha256.clone()),
                );
            }
            EventBody::Approved { gate, .. } => {
                approvals.insert(gate.clone());
            }
            EventBody::EscalationResolved { .. } => needs_plan_revision = true,
            EventBody::PlanRevised { .. } => needs_plan_revision = false,
            EventBody::SnapshotAttested {
                subject_kind: gts_model::EvidenceSubjectKind::ExternalSnapshot,
                snapshot_path,
                snapshot_sha256,
                tree_sha256,
                ..
            } => {
                latest_snapshot = Some((
                    snapshot_path.as_str(),
                    snapshot_sha256.as_str(),
                    tree_sha256.as_str(),
                ));
            }
            _ => {}
        }
    }

    if needs_plan_revision {
        failures.push(rule(
            "R12",
            "resolved escalation requires a later plan revision",
        ));
    }

    for requirement in &graph.requirements {
        if !requirement.clarified {
            failures.push(rule("R3", format!("{} is not clarified", requirement.id)));
        }
        if requirement.scenarios.is_empty() {
            failures.push(rule("R3", format!("{} has no scenarios", requirement.id)));
        }
        let nodes: Vec<_> = graph
            .nodes
            .iter()
            .filter(|node| node.implements.contains(&requirement.id))
            .collect();
        if nodes.is_empty() {
            failures.push(rule(
                "R4",
                format!("{} has no implementing node", requirement.id),
            ));
        }
        for scenario in &requirement.scenarios {
            let tests: Vec<_> = graph
                .tests
                .iter()
                .filter(|test| test.scenarios.contains(&scenario.id))
                .collect();
            if graph.run.kind == gts_model::RunKind::Code && tests.is_empty() {
                failures.push(rule("R15", format!("{} has no covering test", scenario.id)));
            }
        }
    }

    let mut checked_review_artifacts = BTreeSet::new();
    for node in &graph.nodes {
        if workflow.status(&node.id) != Some(NodeStatus::Passed) {
            failures.push(rule("R10", format!("{} has not passed", node.id)));
        }
        let Some((verdict, report, hash, review_tree)) = reviews.get(&node.id) else {
            failures.push(rule("R8", format!("{} has no passing review", node.id)));
            continue;
        };
        if **verdict != Verdict::Pass {
            failures.push(rule("R8", format!("{} latest review failed", node.id)));
            continue;
        }
        if **review_tree != tree.tree_sha256 {
            failures.push(rule("R8", format!("{} review is stale", node.id)));
        }
        let round = workflow.rounds.get(&node.id).copied().unwrap_or(0);
        let review_key = (node.id.clone(), round);
        let passing = current_review_passes
            .get(&review_key)
            .map(BTreeMap::len)
            .unwrap_or(0);
        let required_passes = if fragile_nodes.contains(&node.id) {
            gts_workflow::required_reviews(graph.run.profile).max(2)
        } else {
            gts_workflow::required_reviews(graph.run.profile)
        };
        if current_review_fails.contains(&review_key) || passing < required_passes {
            failures.push(rule(
                "R8",
                format!("{} lacks enough current-tree passing reviews", node.id),
            ));
        }
        if checked_review_artifacts.insert((report.to_string(), hash.to_string())) {
            match read_evidence_artifact(root, report, hash) {
                Ok(_) => {}
                Err(error) => failures.push(rule(
                    "R8",
                    format!("{} review unreadable or corrupt: {error}", node.id),
                )),
            }
        }
        if let Some(passes) = current_review_passes.get(&review_key) {
            for (report, hash) in passes.values() {
                if !checked_review_artifacts.insert((report.clone(), hash.clone())) {
                    continue;
                }
                if let Err(error) = read_evidence_artifact(root, report, hash) {
                    failures.push(rule(
                        "R8",
                        format!("{} review unreadable or corrupt: {error}", node.id),
                    ));
                }
            }
        }
    }

    if graph.run.kind == gts_model::RunKind::Code {
        for test in &graph.tests {
            if test.node.is_none() && !test.external {
                failures.push(rule("R4", format!("{} has no implementing node", test.id)));
            }
            let argv = argv_for(test)?;
            let current_file = test
                .file
                .as_ref()
                .map(|file| file_hash(root, file))
                .transpose()?;
            let Some(red) = reds.get(&test.id) else {
                failures.push(rule("R17", format!("{} has no red evidence", test.id)));
                continue;
            };
            if red.exit_code == 0 {
                failures.push(rule("R17", format!("{} red evidence is green", test.id)));
            }
            if red.argv != argv || red.file_sha256 != current_file {
                failures.push(rule(
                    "R17",
                    format!(
                        "{} red evidence no longer matches its verifier or file",
                        test.id
                    ),
                ));
            }
            let Some(observation) = observations.get(&test.id) else {
                failures.push(rule("R7", format!("{} has no observation", test.id)));
                continue;
            };
            if observation.exit_code != 0 {
                failures.push(rule("R7", format!("{} latest observation is red", test.id)));
            }
            if observation.tree_sha256 != tree.tree_sha256 {
                failures.push(rule("R14", format!("{} evidence is stale", test.id)));
            }
            if observation.argv != argv {
                failures.push(rule("R14", format!("{} verifier changed", test.id)));
            }
            if let Some(file) = &test.file {
                if observation.file_sha256.as_deref() != Some(file_hash(root, file)?.as_str()) {
                    failures.push(rule("R14", format!("{} test file changed", test.id)));
                }
            }
        }
    }

    if graph.run.kind == gts_model::RunKind::Operation && graph.gates.is_empty() {
        failures.push(rule(
            "R17",
            "operation run requires at least one declared approval gate",
        ));
    }

    let snapshot_valid = match latest_snapshot {
        Some((snapshot_path, snapshot_sha256, snap_tree)) => {
            if snap_tree != tree.tree_sha256 {
                Err(rule("R16", "external snapshot evidence is stale"))
            } else if !snapshot_matches(root, snapshot_path, snapshot_sha256) {
                Err(rule("R16", "external snapshot file changed or missing"))
            } else {
                Ok(true)
            }
        }
        None => Ok(false),
    };

    let required_kind = match graph.run.kind {
        gts_model::RunKind::Code => Some(SemanticKind::Mutation),
        gts_model::RunKind::Docs => Some(SemanticKind::Exemption),
        gts_model::RunKind::Research => match &snapshot_valid {
            Ok(true) => None,
            Ok(false) => Some(SemanticKind::Exemption),
            Err(failure) => {
                failures.push(failure.clone());
                None
            }
        },
        gts_model::RunKind::Operation => {
            match &snapshot_valid {
                Ok(true) => {}
                Ok(false) => failures.push(rule(
                    "R16",
                    "operation run has no external preflight snapshot",
                )),
                Err(failure) => failures.push(failure.clone()),
            }
            None
        }
    };
    if let Some(required_kind) = required_kind {
        for requirement in &graph.requirements {
            let latest = events.events.iter().rev().find(|event| {
                matches!(
                    &event.body,
                    EventBody::Semantic { frs, .. } if frs.contains(&requirement.id)
                )
            });
            let Some(event) = latest else {
                failures.push(rule(
                    "R16",
                    format!("{} has no current semantic evidence", requirement.id),
                ));
                continue;
            };
            let EventBody::Semantic {
                provider,
                kind,
                frs,
                tree_sha256,
                report_sha256,
                report,
                ..
            } = &event.body
            else {
                continue;
            };
            if *kind != required_kind {
                failures.push(rule("R16", "semantic kind does not match run kind"));
            } else if *tree_sha256 != tree.tree_sha256 {
                failures.push(rule("R16", "semantic evidence is stale"));
            } else if *kind == SemanticKind::Mutation {
                match read_evidence_artifact(root, report, report_sha256) {
                    Err(error) => {
                        failures.push(rule("R16", format!("semantic report unreadable: {error}")))
                    }
                    Ok(bytes) => match serde_json::from_slice::<SemanticReportFile>(&bytes) {
                        Err(error) => failures
                            .push(rule("R16", format!("semantic report malformed: {error}"))),
                        Ok(parsed) if parsed.frs != *frs => {
                            failures.push(rule("R16", "semantic report requirements changed"));
                        }
                        Ok(parsed) => {
                            for mutant in &parsed.mutants {
                                match mutant.status.as_str() {
                                    "killed" => {}
                                    "survived" => {
                                        let review = dispositions
                                            .get(&(provider.clone(), mutant.mutant.clone()));
                                        match review {
                                            Some((disposition, review_tree))
                                                if matches!(
                                                    disposition,
                                                    SemanticDisposition::Equivalent
                                                        | SemanticDisposition::Accepted
                                                ) && review_tree == tree_sha256 => {}
                                            Some(_) => failures.push(rule(
                                                "R16",
                                                format!(
                                                    "{} has a blocking survivor disposition",
                                                    mutant.mutant
                                                ),
                                            )),
                                            None => failures.push(rule(
                                                "R16",
                                                format!(
                                                    "{} has no survivor disposition",
                                                    mutant.mutant
                                                ),
                                            )),
                                        }
                                    }
                                    "no_tests" | "other" => failures.push(rule(
                                        "R16",
                                        format!("{} cannot be reviewed away", mutant.mutant),
                                    )),
                                    _ => failures.push(rule(
                                        "R16",
                                        format!("{} has invalid status", mutant.mutant),
                                    )),
                                }
                            }
                        }
                    },
                }
            }
        }
    }

    let test_assessments = graph
        .tests
        .iter()
        .map(|test| {
            test_assessment(
                graph,
                test,
                observations.get(&test.id),
                reds.get(&test.id),
                &tree,
                root,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let semantic_assessments = semantic_assessments(graph, events, root, &tree, &dispositions)?;

    for gate in &graph.gates {
        if !approvals.contains(&gate.id) {
            failures.push(rule("R12", format!("{} is not approved", gate.id)));
        }
    }
    for artifact in &graph.delivery.final_artifacts {
        if !tree.files.contains_key(artifact) && !root.join(artifact).exists() {
            failures.push(rule("R10", format!("final artifact missing: {artifact}")));
        }
    }
    if graph.delivery.global_acceptance.is_empty() {
        warnings.push(rule("R10", "global acceptance is empty"));
    }

    let ok = failures.is_empty();
    Ok(CheckReport {
        projection_version: gts_model::PROJECTION_VERSION.into(),
        ok,
        run_status: format!("{:?}", workflow.run_status).to_ascii_lowercase(),
        tree_sha256: tree.tree_sha256,
        nodes: workflow.statuses,
        tests: test_assessments,
        semantics: semantic_assessments,
        failures,
        warnings,
    })
}

fn test_assessment(
    _graph: &RunGraph,
    test: &TestDecl,
    observation: Option<&&ObservationData>,
    red: Option<&&ObservationData>,
    tree: &TreeSnapshot,
    root: &Path,
) -> Result<TestAssessment, EvidenceError> {
    let argv = argv_for(test)?;
    let current_file = test
        .file
        .as_ref()
        .map(|file| file_hash(root, file))
        .transpose()?;
    let red_current = red.is_some_and(|entry| {
        entry.exit_code != 0 && entry.argv == argv && entry.file_sha256 == current_file
    });
    let mut stale_reasons = Vec::new();
    let (state, exit_code, tree_sha256) = match observation {
        None => (TestState::Untested, None, None),
        Some(entry) => {
            if entry.tree_sha256 != tree.tree_sha256 {
                stale_reasons.push("project tree changed".into());
            }
            if entry.argv != argv {
                stale_reasons.push("verifier changed".into());
            }
            if let Some(file) = &test.file {
                if entry.file_sha256.as_deref() != Some(file_hash(root, file)?.as_str()) {
                    stale_reasons.push("test file changed".into());
                }
            }
            let state = if entry.exit_code != 0 {
                TestState::Failing
            } else if stale_reasons.is_empty() {
                TestState::Current
            } else {
                TestState::Stale
            };
            (
                state,
                Some(entry.exit_code),
                Some(entry.tree_sha256.clone()),
            )
        }
    };
    Ok(TestAssessment {
        test: test.id.clone(),
        state,
        exit_code,
        tree_sha256,
        verifier: argv,
        red_current,
        stale_reasons,
    })
}

fn semantic_assessments(
    graph: &RunGraph,
    events: &EventLog,
    root: &Path,
    tree: &TreeSnapshot,
    dispositions: &BTreeMap<(String, String), (SemanticDisposition, String)>,
) -> Result<Vec<SemanticAssessment>, EvidenceError> {
    let mut latest: BTreeMap<String, &EventBody> = BTreeMap::new();
    for event in &events.events {
        if let EventBody::Semantic { provider, .. } = &event.body {
            latest.insert(provider.clone(), &event.body);
        }
    }
    let required_kind = match graph.run.kind {
        gts_model::RunKind::Code => SemanticKind::Mutation,
        gts_model::RunKind::Docs | gts_model::RunKind::Research | gts_model::RunKind::Operation => {
            SemanticKind::Exemption
        }
    };
    let mut out = Vec::new();
    for (provider, body) in latest {
        let EventBody::Semantic {
            kind,
            frs,
            tree_sha256,
            report_sha256,
            report,
            strength,
            run,
            ..
        } = body
        else {
            continue;
        };
        let mut problems = Vec::new();
        let mut current = *kind == required_kind && *tree_sha256 == tree.tree_sha256;
        if *kind != required_kind {
            problems.push("semantic kind does not match run".into());
        }
        if *tree_sha256 != tree.tree_sha256 {
            problems.push("semantic evidence is stale".into());
        }
        let mut survivors = 0;
        let mut unresolved = 0;
        if *kind == SemanticKind::Mutation {
            match read_evidence_artifact(root, report, report_sha256) {
                Err(error) => problems.push(format!("report unreadable: {error}")),
                Ok(bytes) => match serde_json::from_slice::<SemanticReportFile>(&bytes) {
                    Err(error) => problems.push(format!("report malformed: {error}")),
                    Ok(parsed) if parsed.frs != *frs => {
                        problems.push("report requirements changed".into());
                    }
                    Ok(parsed) => {
                        for mutant in &parsed.mutants {
                            match mutant.status.as_str() {
                                "killed" => {}
                                "survived" => {
                                    survivors += 1;
                                    let review = dispositions
                                        .get(&(provider.clone(), mutant.mutant.clone()));
                                    let accepted = matches!(
                                        review,
                                        Some((disposition, review_tree))
                                            if matches!(
                                                disposition,
                                                SemanticDisposition::Equivalent
                                                    | SemanticDisposition::Accepted
                                            ) && review_tree == tree_sha256
                                    );
                                    if !accepted {
                                        unresolved += 1;
                                        problems.push(format!(
                                            "{} has no accepting survivor review",
                                            mutant.mutant
                                        ));
                                    }
                                }
                                "no_tests" | "other" => {
                                    survivors += 1;
                                    unresolved += 1;
                                    problems
                                        .push(format!("{} cannot be reviewed away", mutant.mutant));
                                }
                                _ => {
                                    unresolved += 1;
                                    problems.push(format!("{} has invalid status", mutant.mutant));
                                }
                            }
                        }
                    }
                },
            }
        }
        if !problems.is_empty() {
            current = false;
        }
        out.push(SemanticAssessment {
            provider,
            kind: *kind,
            strength: *strength,
            observed: run.is_some(),
            frs: frs.clone(),
            current,
            survivors,
            unresolved,
            problems,
        });
    }
    Ok(out)
}

#[derive(Debug, Deserialize)]
struct SemanticReportFile {
    frs: Vec<String>,
    mutants: Vec<SemanticMutant>,
}

#[derive(Debug, Deserialize)]
struct SemanticMutant {
    mutant: String,
    status: String,
}

fn snapshot_matches(root: &Path, relative: &str, expected_hash: &str) -> bool {
    match read_workspace_file(root, relative) {
        Ok(bytes) => gts_model::sha256_hex(&bytes) == expected_hash,
        Err(_) => gts_artifact::ArtifactStore::new(root)
            .get(expected_hash)
            .ok()
            .flatten()
            .is_some(),
    }
}

pub fn read_evidence_artifact(
    root: &Path,
    relative: &str,
    expected_hash: &str,
) -> std::result::Result<Vec<u8>, String> {
    if let Ok(bytes) = read_workspace_file(root, relative) {
        if gts_model::sha256_hex(&bytes) == expected_hash {
            return Ok(bytes);
        }
    }
    gts_artifact::ArtifactStore::new(root)
        .get(expected_hash)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "artifact not found".into())
}

fn read_workspace_file(root: &Path, relative: &str) -> std::result::Result<Vec<u8>, String> {
    let path = Path::new(relative);
    if path.is_absolute() {
        return Err("path must be workspace-relative".into());
    }
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let canonical = root
        .join(path)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if !canonical.starts_with(&root) {
        return Err("path escapes workspace".into());
    }
    let metadata = std::fs::metadata(&canonical).map_err(|error| error.to_string())?;
    if metadata.len() > MAX_EVIDENCE_READ_BYTES {
        return Err(format!(
            "evidence file exceeds the {MAX_EVIDENCE_READ_BYTES}-byte read limit"
        ));
    }
    std::fs::read(canonical).map_err(|error| error.to_string())
}

fn rule(id: &str, detail: impl Into<String>) -> RuleVerdict {
    RuleVerdict {
        rule: id.into(),
        ok: false,
        detail: detail.into(),
    }
}

fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

fn collect_walk(
    root: &Path,
    dir: &Path,
    paths: &mut BTreeSet<String>,
) -> Result<(), EvidenceError> {
    for entry in std::fs::read_dir(dir).map_err(|error| EvidenceError::Io(error.to_string()))? {
        let entry = entry.map_err(|error| EvidenceError::Io(error.to_string()))?;
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|error| EvidenceError::Io(format!("{rel}: {error}")))?;
        if metadata.file_type().is_symlink() {
            paths.insert(rel);
        } else if metadata.is_dir() {
            if !SAFETY_DIRS.contains(&entry.file_name().to_string_lossy().as_ref()) {
                collect_walk(root, &path, paths)?;
            }
        } else {
            paths.insert(rel);
        }
    }
    Ok(())
}

pub fn evidence_excluded(rel: &str, scope: &EvidenceScope) -> Result<bool, EvidenceError> {
    Ok(!ScopeMatcher::new(scope)?.holds(rel))
}

fn diff(before: &TreeSnapshot, after: &TreeSnapshot) -> String {
    let mut changed = Vec::new();
    for (path, hash) in &before.files {
        if after.files.get(path) != Some(hash) {
            changed.push(path.clone());
        }
    }
    for path in after.files.keys() {
        if !before.files.contains_key(path) {
            changed.push(path.clone());
        }
    }
    changed.truncate(8);
    changed.join(", ")
}

fn python() -> String {
    for candidate in ["python3", "python"] {
        if Command::new(candidate).arg("--version").output().is_ok() {
            return candidate.into();
        }
    }
    "python3".into()
}

fn module_path(file: &str) -> Option<String> {
    let path = Path::new(file);
    if path.extension().and_then(|ext| ext.to_str()) != Some("py") {
        return None;
    }
    let parts: Vec<String> = path
        .with_extension("")
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts
        .iter()
        .all(|part| part.chars().all(|ch| ch.is_alphanumeric() || ch == '_'))
    {
        Some(parts.join("."))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
