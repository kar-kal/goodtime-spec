use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn gts() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gts"))
}

fn run(root: &Path, args: &[&str]) -> Value {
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
    serde_json::from_slice(&output.stdout).unwrap_or(Value::Null)
}

#[test]
fn capability_issued_by_plugin_host_is_consumed_by_a_separate_cli_process() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    run(root, &["init", "--name", "durable", "--kind", "docs"]);
    run(
        root,
        &[
            "req",
            "add",
            "--text",
            "The guide SHALL exist",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    run(
        root,
        &[
            "req",
            "clarify",
            "FR-001",
            "--question",
            "What?",
            "--answer",
            "A guide",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    run(
        root,
        &[
            "scenario",
            "add",
            "--requirement",
            "FR-001",
            "--given",
            "nothing",
            "--when",
            "delivered",
            "--then",
            "guide exists",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    run(
        root,
        &[
            "node",
            "add",
            "--text",
            "Write guide",
            "--implements",
            "FR-001",
            "--artifact",
            "GUIDE.md",
            "--actor",
            "meta",
            "--actor-session",
            "meta-1",
        ],
    );
    std::fs::write(root.join("GUIDE.md"), "# Guide\n").unwrap();
    run(
        root,
        &[
            "start",
            "N-001",
            "--actor",
            "object",
            "--actor-session",
            "object-1",
        ],
    );
    run(
        root,
        &[
            "produce",
            "N-001",
            "--actor",
            "object",
            "--actor-session",
            "object-1",
        ],
    );
    std::fs::create_dir_all(root.join("reviews")).unwrap();
    std::fs::write(root.join("reviews/N-001.md"), "PASS\n").unwrap();

    let report = run(root, &["report", "--json"]);
    let tree = report["tree_sha256"]
        .as_str()
        .expect("tree digest")
        .to_string();

    let mut child = Command::new(gts())
        .arg("--root")
        .arg(root)
        .arg("plugin-host")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(
        stdin,
        "{}",
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {"protocol": "goodtime-spec.host/v1", "capabilities": ["host.capabilities"]}
        })
    )
    .unwrap();
    writeln!(
        stdin,
        "{}",
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "capability.issue",
            "params": {
                "actor": {"role": "review", "session": "review-1"},
                "kind": "review",
                "node": "N-001",
                "round": 1,
                "tree_sha256": tree,
                "subject": "reviews/N-001.md",
                "operation": "review",
                "scope": "N-001",
                "ttl_secs": 60
            }
        })
    )
    .unwrap();
    drop(stdin);
    let responses: Vec<Value> = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
        .collect();
    assert!(child.wait().unwrap().success());
    let token = responses[1]["result"]["token"]
        .as_str()
        .expect("issued capability token")
        .to_string();

    let reviewed = Command::new(gts())
        .arg("--root")
        .arg(root)
        .args([
            "review",
            "N-001",
            "--report",
            "reviews/N-001.md",
            "--actor",
            "review",
            "--actor-session",
            "review-1",
            "--capability",
            &token,
        ])
        .output()
        .unwrap();
    assert!(
        reviewed.status.success(),
        "durable capability was not consumed by the CLI: {}",
        String::from_utf8_lossy(&reviewed.stderr)
    );
    assert_eq!(run(root, &["status", "--json"])["nodes"]["N-001"], "passed");
}
