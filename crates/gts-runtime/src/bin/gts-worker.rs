use gts_runtime::worker::{
    WORKER_PROTOCOL, WorkerCommandOutput, WorkerRequest, WorkerRequestKind, WorkerResponse,
    hex_encode,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

const MAX_CACHED_RESPONSES: usize = 1024;
const MAX_CACHED_BYTES: usize = 64 * 1024 * 1024;
const MAX_CACHE_ENTRY_BYTES: usize = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct JournalEntry {
    payload_sha256: String,
    response: WorkerResponse,
}

struct Journal {
    dir: PathBuf,
}

impl Journal {
    fn open(dir: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&dir).map_err(|error| format!("journal dir: {error}"))?;
        Ok(Self { dir })
    }

    fn response_path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id}.response.json"))
    }

    fn started_path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id}.started"))
    }

    fn lookup(&self, id: u64, payload_sha256: &str) -> Result<Option<WorkerResponse>, String> {
        let response_path = self.response_path(id);
        if let Ok(bytes) = std::fs::read(&response_path) {
            let entry: JournalEntry = serde_json::from_slice(&bytes)
                .map_err(|error| format!("journal response: {error}"))?;
            if entry.payload_sha256 != payload_sha256 {
                return Err("request id reused with a different payload".into());
            }
            return Ok(Some(entry.response));
        }
        let started_path = self.started_path(id);
        if let Ok(bytes) = std::fs::read(&started_path) {
            let started = String::from_utf8_lossy(&bytes);
            if started.trim() != payload_sha256 {
                return Err("request id reused with a different payload".into());
            }
            return Err(
                "request id was started but no response was journaled; refusing replay".into(),
            );
        }
        Ok(None)
    }

    fn mark_started(&self, id: u64, payload_sha256: &str) -> Result<(), String> {
        let path = self.started_path(id);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => file
                .write_all(payload_sha256.as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(|error| format!("journal started: {error}")),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let bytes =
                    std::fs::read(&path).map_err(|error| format!("journal started: {error}"))?;
                if String::from_utf8_lossy(&bytes).trim() == payload_sha256 {
                    Ok(())
                } else {
                    Err("request id reused with a different payload".into())
                }
            }
            Err(error) => Err(format!("journal started: {error}")),
        }
    }

    fn store(
        &self,
        id: u64,
        payload_sha256: &str,
        response: &WorkerResponse,
    ) -> Result<(), String> {
        let entry = JournalEntry {
            payload_sha256: payload_sha256.into(),
            response: response.clone(),
        };
        let bytes =
            serde_json::to_vec(&entry).map_err(|error| format!("journal entry: {error}"))?;
        let path = self.response_path(id);
        let temp = self.dir.join(format!(".{id}.{}.tmp", std::process::id()));
        std::fs::write(&temp, bytes).map_err(|error| format!("journal write: {error}"))?;
        std::fs::rename(&temp, &path).map_err(|error| format!("journal rename: {error}"))?;
        let _ = std::fs::remove_file(self.started_path(id));
        Ok(())
    }
}

fn journal_from_args() -> Result<Option<Journal>, String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--journal-dir" {
            let path = args
                .next()
                .ok_or_else(|| "--journal-dir requires a path".to_string())?;
            return Journal::open(Path::new(&path).to_path_buf()).map(Some);
        }
    }
    Ok(None)
}

fn main() -> ExitCode {
    let journal = match journal_from_args() {
        Ok(journal) => journal,
        Err(error) => {
            eprintln!("worker journal: {error}");
            return ExitCode::from(1);
        }
    };
    let stdin = std::io::stdin();
    let mut reader = stdin.lock();
    let mut line = String::new();
    let mut cache: HashMap<u64, (String, WorkerResponse)> = HashMap::new();
    let mut cache_bytes = 0_usize;
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                eprintln!("worker stdin: {error}");
                return ExitCode::from(1);
            }
        }
        let request: WorkerRequest = match serde_json::from_str(line.trim()) {
            Ok(request) => request,
            Err(error) => {
                let response = WorkerResponse::failure(0, format!("worker request: {error}"));
                if write_response(&response).is_err() {
                    return ExitCode::from(1);
                }
                continue;
            }
        };
        if request.protocol != WORKER_PROTOCOL {
            let response = WorkerResponse::failure(
                request.id,
                format!("unsupported worker protocol: {}", request.protocol),
            );
            if write_response(&response).is_err() {
                return ExitCode::from(1);
            }
            continue;
        }
        let id = request.id;
        let payload_hash = gts_model::sha256_hex(line.trim().as_bytes());
        if let Some((seen_hash, cached)) = cache.get(&id) {
            if seen_hash != &payload_hash {
                let response =
                    WorkerResponse::failure(id, "request id reused with a different payload");
                if write_response(&response).is_err() {
                    return ExitCode::from(1);
                }
                continue;
            }
            if write_response(cached).is_err() {
                return ExitCode::from(1);
            }
            continue;
        }
        if let Some(journal) = &journal {
            match journal.lookup(id, &payload_hash) {
                Ok(Some(cached)) => {
                    if write_response(&cached).is_err() {
                        return ExitCode::from(1);
                    }
                    continue;
                }
                Ok(None) => {}
                Err(error) => {
                    let response = WorkerResponse::failure(id, error);
                    if write_response(&response).is_err() {
                        return ExitCode::from(1);
                    }
                    continue;
                }
            }
            if let Err(error) = journal.mark_started(id, &payload_hash) {
                let response = WorkerResponse::failure(id, error);
                if write_response(&response).is_err() {
                    return ExitCode::from(1);
                }
                continue;
            }
        }
        let response = match request.request {
            WorkerRequestKind::Test {
                graph,
                test_id,
                workspace,
                ..
            } => match gts_evidence::run_test(std::path::Path::new(&workspace), &graph, &test_id) {
                Ok(observation) => WorkerResponse::test(id, observation),
                Err(error) => WorkerResponse::failure(id, error.to_string()),
            },
            WorkerRequestKind::Command {
                argv,
                workspace,
                timeout_secs,
            } => match gts_evidence::run_command(
                &argv,
                std::path::Path::new(&workspace),
                Duration::from_secs(timeout_secs),
            ) {
                Ok(output) => {
                    let mut combined = output.stdout;
                    combined.extend_from_slice(&output.stderr);
                    WorkerResponse::command(
                        id,
                        WorkerCommandOutput {
                            exit_code: output.exit_code,
                            output_sha256: gts_model::sha256_hex(&combined),
                            output_hex: hex_encode(&combined),
                            output_truncated: output.output_truncated,
                        },
                    )
                }
                Err(error) => WorkerResponse::failure(id, error.to_string()),
            },
        };
        if let Some(journal) = &journal {
            if let Err(error) = journal.store(id, &payload_hash, &response) {
                eprintln!("worker journal: {error}");
                return ExitCode::from(1);
            }
        }
        let response_bytes = serde_json::to_vec(&response)
            .map(|bytes| bytes.len())
            .unwrap_or(0);
        if response_bytes <= MAX_CACHE_ENTRY_BYTES {
            if cache.len() >= MAX_CACHED_RESPONSES
                || cache_bytes + response_bytes > MAX_CACHED_BYTES
            {
                cache.clear();
                cache_bytes = 0;
            }
            cache.insert(id, (payload_hash, response.clone()));
            cache_bytes += response_bytes;
        }
        if write_response(&response).is_err() {
            return ExitCode::from(1);
        }
    }
    ExitCode::SUCCESS
}

fn write_response(response: &WorkerResponse) -> Result<(), ()> {
    let bytes = serde_json::to_vec(response).map_err(|error| {
        eprintln!("worker response: {error}");
    })?;
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&bytes)
        .and_then(|()| stdout.write_all(b"\n"))
        .and_then(|()| stdout.flush())
        .map_err(|error| eprintln!("worker stdout: {error}"))
}
