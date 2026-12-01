use gts_runtime::worker::{
    WORKER_PROTOCOL, WorkerCommandOutput, WorkerRequest, WorkerRequestKind, WorkerResponse,
    hex_encode,
};
use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::time::Duration;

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
    let response = match request.request {
        WorkerRequestKind::Test {
            graph,
            test_id,
            workspace,
            ..
        } => match gts_evidence::run_test(std::path::Path::new(&workspace), &graph, &test_id) {
            Ok(observation) => WorkerResponse::test(observation),
            Err(error) => WorkerResponse::failure(error.to_string()),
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
                WorkerResponse::command(WorkerCommandOutput {
                    exit_code: output.exit_code,
                    output_sha256: gts_model::sha256_hex(&combined),
                    output_hex: hex_encode(&combined),
                    output_truncated: output.output_truncated,
                })
            }
            Err(error) => WorkerResponse::failure(error.to_string()),
        },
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
