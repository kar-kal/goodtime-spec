use gts_evidence::{EvidenceError, run_command, run_test};
use gts_model::{EvidenceScope, ExecutionPolicy, Run, RunGraph, RunKind, RunnerKind, TestDecl};
use std::fs;
#[cfg(unix)]
use std::process::Command;
use std::time::{Duration, Instant};

fn graph(root: &str, timeout_secs: u64) -> RunGraph {
    let mut graph = RunGraph::new(Run {
        id: "001-bounded".into(),
        name: "bounded".into(),
        kind: RunKind::Code,
        profile: gts_model::Profile::Standard,
        workspace: root.into(),
        created: "2026-11-30T00:00:00Z".into(),
    });
    graph.scope = EvidenceScope::default();
    graph.policy = ExecutionPolicy::default();
    graph.tests.push(TestDecl {
        id: "TEST-001".into(),
        text: "bounded runner".into(),
        node: None,
        verifies: vec!["FR-001".into()],
        scenarios: vec![],
        runner: RunnerKind::Custom,
        file: None,
        selector: None,
        external: false,
        custom_argv: vec!["sh".into(), "-c".into(), "sleep 5".into()],
        timeout_secs,
    });
    graph
}

#[test]
fn run_test_uses_the_declared_timeout() {
    let root = tempfile::tempdir().unwrap();
    let graph = graph(root.path().to_str().unwrap(), 1);
    let started = Instant::now();
    let error = run_test(root.path(), &graph, "TEST-001").unwrap_err();
    assert!(matches!(error, EvidenceError::TimedOut));
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[cfg(unix)]
fn assert_process_dead(pid_file: &std::path::Path) {
    let pid = fs::read_to_string(pid_file).unwrap();
    let pid = pid.trim().to_string();
    for _ in 0..100 {
        let status = Command::new("kill").arg("-0").arg(&pid).output().unwrap();
        if !status.status.success() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("descendant {pid} survived runner timeout");
}

#[test]
fn large_sparse_output_is_bounded_without_draining() {
    let root = tempfile::tempdir().unwrap();
    let argv = vec![
        "python3".to_string(),
        "-c".to_string(),
        "import os; os.ftruncate(1, 16 * 1024**3)".to_string(),
    ];
    let started = Instant::now();
    let error = run_command(&argv, root.path(), Duration::from_secs(1)).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(error.to_string().contains("output exceeded"));
}

#[cfg(windows)]
fn wait_for_process_exit(pid: u32, timeout: Duration) -> bool {
    use std::ffi::c_void;

    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_OBJECT_0: u32 = 0;

    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return true;
        }
        let millis = timeout.as_millis().min(u32::MAX as u128) as u32;
        let result = WaitForSingleObject(handle, millis);
        CloseHandle(handle);
        result == WAIT_OBJECT_0
    }
}

#[cfg(windows)]
#[test]
fn leader_exit_waits_for_windows_descendants() {
    let root = tempfile::tempdir().unwrap();
    let pid_file = root.path().join("child.pid");
    let script = format!(
        "$p = Start-Process -FilePath \"$env:SystemRoot\\System32\\ping.exe\" -ArgumentList '-n','30','127.0.0.1' -PassThru; Set-Content -Path '{}' -Value $p.Id; exit 0",
        pid_file.display()
    );
    let argv = vec![
        "powershell.exe".to_string(),
        "-NoProfile".to_string(),
        "-Command".to_string(),
        script,
    ];
    let started = Instant::now();
    let error = run_command(&argv, root.path(), Duration::from_secs(15)).unwrap_err();
    assert!(matches!(error, EvidenceError::TimedOut));
    assert!(started.elapsed() < Duration::from_secs(25));
    let mut pid = String::new();
    for _ in 0..100 {
        if let Ok(text) = fs::read_to_string(&pid_file) {
            pid = text.trim().to_string();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!pid.is_empty(), "leader did not report the child pid");
    let pid: u32 = pid.parse().expect("child pid");
    assert!(
        wait_for_process_exit(pid, Duration::from_secs(5)),
        "Windows descendant {pid} survived runner timeout"
    );
}

#[cfg(unix)]
#[test]
fn timeout_terminates_descendant_processes() {
    let root = tempfile::tempdir().unwrap();
    let pid_file = root.path().join("child.pid");
    let script = format!("sleep 30 & echo $! > '{}'; wait", pid_file.display());
    let argv = vec!["sh".to_string(), "-c".to_string(), script];
    let started = Instant::now();
    let error = run_command(&argv, root.path(), Duration::from_millis(200)).unwrap_err();
    assert!(matches!(error, EvidenceError::TimedOut));
    assert!(started.elapsed() < Duration::from_secs(4));
    assert_process_dead(&pid_file);
}

#[cfg(unix)]
#[test]
fn timeout_clears_the_same_process_group_after_fanout() {
    let root = tempfile::tempdir().unwrap();
    let leader_file = root.path().join("leader.pid");
    let script = format!(
        "echo $$ > '{}'; for i in $(seq 1 40); do sleep 30 & done; wait",
        leader_file.display()
    );
    let argv = vec!["sh".to_string(), "-c".to_string(), script];
    let error = run_command(&argv, root.path(), Duration::from_millis(200)).unwrap_err();
    assert!(matches!(error, EvidenceError::TimedOut), "{error:?}");
    let leader = fs::read_to_string(leader_file).unwrap();
    let leader = leader.trim().to_string();
    let output = Command::new("ps")
        .args(["-eo", "pid=,pgid="])
        .output()
        .unwrap();
    let surviving = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?, fields.next()?))
        })
        .any(|(_, group)| group == leader);
    assert!(!surviving, "same-group process survived timeout");
}

#[cfg(unix)]
#[test]
fn leader_exit_does_not_bypass_the_deadline() {
    let root = tempfile::tempdir().unwrap();
    let pid_file = root.path().join("child.pid");
    let script = format!("sleep 30 & echo $! > '{}'; sleep 0.1", pid_file.display());
    let argv = vec!["sh".to_string(), "-c".to_string(), script];
    let started = Instant::now();
    let error = run_command(&argv, root.path(), Duration::from_millis(300)).unwrap_err();
    assert!(matches!(error, EvidenceError::TimedOut));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_process_dead(&pid_file);
}

#[cfg(unix)]
#[test]
fn timeout_terminates_detached_descendants() {
    let root = tempfile::tempdir().unwrap();
    let pid_file = root.path().join("child.pid");
    let script = format!(
        "python3 -c 'import os,time; os.setsid(); time.sleep(30)' & echo $! > '{}'; sleep 0.1",
        pid_file.display()
    );
    let argv = vec!["sh".to_string(), "-c".to_string(), script];
    let started = Instant::now();
    let error = run_command(&argv, root.path(), Duration::from_millis(300)).unwrap_err();
    assert!(matches!(error, EvidenceError::TimedOut));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_process_dead(&pid_file);
}
