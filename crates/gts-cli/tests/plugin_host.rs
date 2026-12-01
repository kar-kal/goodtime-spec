use serde_json::{Value, json};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

fn gts() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gts"))
}

fn run(root: &PathBuf, args: &[&str]) {
    let output = Command::new(gts())
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn start(root: &PathBuf) -> Child {
    Command::new(gts())
        .arg("--root")
        .arg(root)
        .arg("plugin-host")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn fake_platform_drives_session_lifecycle_over_stdio() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    run(&root, &["init", "--name", "demo", "--kind", "docs"]);
    run(
        &root,
        &[
            "req",
            "add",
            "--text",
            "The docs SHALL exist",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    run(
        &root,
        &[
            "node",
            "add",
            "--text",
            "Write docs",
            "--implements",
            "FR-001",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );

    let mut child = start(&root);
    let stdin = child.stdin.take().unwrap();
    let mut writer = BufWriter::new(stdin);
    for request in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocol":"goodtime-spec.host/v1","capabilities":["host.sessions"]}}),
        json!({"jsonrpc":"2.0","id":2,"method":"spawn","params":{"actor":{"role":"meta","session":"meta-1"},"session":"worker-1","node":"N-001","parent":"meta-1","operation_id":"spawn-1"}}),
        json!({"jsonrpc":"2.0","id":3,"method":"wait","params":{"session":"worker-1"}}),
        json!({"jsonrpc":"2.0","id":4,"method":"cancel","params":{"actor":{"role":"meta","session":"meta-1"},"session":"worker-1","reason":"stop","operation_id":"cancel-1"}}),
        json!({"jsonrpc":"2.0","id":5,"method":"wait","params":{"session":"worker-1"}}),
    ] {
        writeln!(writer, "{request}").unwrap();
    }
    writer.flush().unwrap();
    drop(writer);
    let reader = BufReader::new(child.stdout.take().unwrap());
    let responses: Vec<Value> = reader
        .lines()
        .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
        .collect();
    assert_eq!(responses.len(), 5);
    assert_eq!(responses[1]["result"]["status"], "active");
    assert_eq!(responses[2]["result"]["status"], "active");
    assert_eq!(responses[3]["result"]["status"], "cancelled");
    assert_eq!(responses[4]["result"]["status"], "cancelled");
    let status = child.wait().unwrap();
    assert!(status.success());
}

#[test]
fn oversized_frame_is_rejected_before_unbounded_allocation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    run(&root, &["init", "--name", "demo"]);
    let mut child = start(&root);
    let mut stdin = child.stdin.take().unwrap();
    let payload = vec![b'x'; gts_host_protocol::MAX_FRAME_BYTES + 2];
    stdin.write_all(&payload).ok();
    stdin.write_all(b"\n").ok();
    drop(stdin);
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(1));
}

#[test]
fn malformed_frame_terminates_plugin_host() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    run(&root, &["init", "--name", "demo"]);
    let mut child = start(&root);
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"{\"id\":1,\"id\":2}\n").unwrap();
    drop(stdin);
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(1));
}
