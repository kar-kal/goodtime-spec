use super::*;
use crate::cli::args::*;
use crate::cli::util::emit;
use std::path::{Path, PathBuf};

pub(crate) fn dispatch_opencode(
    command: &OpencodeCommand,
    root: &Path,
    json: bool,
) -> Result<(), CliError> {
    match command {
        OpencodeCommand::Install {
            config,
            adapter,
            binary,
            dry_run,
        } => {
            let report = crate::opencode::install(&crate::opencode::InstallOptions {
                config: config.clone(),
                adapter: adapter.clone(),
                binary: binary.clone(),
                workspace: root.to_path_buf(),
                dry_run: *dry_run,
            })
            .map_err(|message| CliError { code: 1, message })?;
            emit(
                json,
                &serde_json::json!({
                    "ok": true,
                    "dry_run": dry_run,
                    "config": report.config.display().to_string(),
                    "adapter": report.adapter.display().to_string(),
                    "binary": report.binary.display().to_string(),
                    "backup": report.backup.map(|path| path.display().to_string()),
                    "created_plugin": report.created_plugin,
                    "created_review_agent": report.created_review_agent,
                }),
            )?;
        }
    }
    Ok(())
}

pub(crate) fn dispatch_authority(command: &AuthorityCommand, json: bool) -> Result<(), CliError> {
    let map = |error: crate::authority::AuthorityError| CliError {
        code: 1,
        message: error.to_string(),
    };
    match command {
        AuthorityCommand::Create {
            name,
            kind,
            profile,
            authority_root,
        } => {
            let authority =
                crate::authority::MultiRunAuthority::open(authority_root).map_err(map)?;
            let run = authority
                .create_run(name, (*kind).into(), (*profile).into())
                .map_err(map)?;
            emit(json, &run)?;
        }
        AuthorityCommand::List { authority_root } => {
            let authority =
                crate::authority::MultiRunAuthority::open(authority_root).map_err(map)?;
            emit(json, &authority.list_runs().map_err(map)?)?;
        }
    }
    Ok(())
}

pub(crate) fn run_plugin_host(root: &PathBuf) -> Result<(), CliError> {
    let runtime = crate::Runtime::open(root).map_err(|error| CliError {
        code: error.exit_code(),
        message: format!("FAIL: {error}"),
    })?;
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    runtime
        .serve_plugin_host(stdin.lock(), stdout.lock())
        .map_err(|error| CliError {
            code: error.exit_code(),
            message: format!("ERROR: {error}"),
        })
}
