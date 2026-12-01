use gts_runtime::worker::{WORKER_PROTOCOL, WorkerRequest, WorkerResponse};
use std::io::{BufRead, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    if let Err(error) = read {
        eprintln!("worker stdin: {error}");
        return ExitCode::from(1);
    }
    let request: WorkerRequest = match serde_json::from_str(line.trim()) {
        Ok(request) => request,
        Err(error) => {
            eprintln!("worker request: {error}");
            return ExitCode::from(1);
        }
    };
    if request.protocol != WORKER_PROTOCOL {
        eprintln!("unsupported worker protocol: {}", request.protocol);
        return ExitCode::from(1);
    }
    let response = match gts_evidence::run_test(
        std::path::Path::new(&request.workspace),
        &request.graph,
        &request.test_id,
    ) {
        Ok(observation) => WorkerResponse::success(observation),
        Err(error) => WorkerResponse::failure(error.to_string()),
    };
    let bytes = match serde_json::to_vec(&response) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("worker response: {error}");
            return ExitCode::from(1);
        }
    };
    let mut stdout = std::io::stdout().lock();
    if let Err(error) = stdout
        .write_all(&bytes)
        .and_then(|()| stdout.write_all(b"\n"))
    {
        eprintln!("worker stdout: {error}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
