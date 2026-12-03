use super::*;
use crate::assess::{diff, scenario_hash};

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
pub(crate) fn process_start_identity(pid: u32) -> Option<String> {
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
pub(crate) fn process_start_identity(pid: u32) -> Option<String> {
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
pub(crate) fn observe_descendants(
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
pub(crate) fn process_identity_alive(pid: u32, started: &str) -> bool {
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
pub(crate) fn observe_descendants(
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
