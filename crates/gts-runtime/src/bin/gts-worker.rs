use gts_runtime::worker::{
    WORKER_PROTOCOL, WorkerCommandOutput, WorkerRequest, WorkerRequestKind, WorkerResponse,
    hex_encode,
};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::time::Duration;

const MAX_CACHED_RESPONSES: usize = 1024;
const MAX_CACHED_BYTES: usize = 64 * 1024 * 1024;
const MAX_CACHE_ENTRY_BYTES: usize = 4 * 1024 * 1024;

fn main() -> ExitCode {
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
