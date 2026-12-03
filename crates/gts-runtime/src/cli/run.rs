use super::*;
use crate::cli::args::*;
use crate::cli::checkpoint::dispatch_checkpoint;
use crate::cli::commands::{
    artifacts::dispatch_artifacts, assurance::dispatch_assurance,
    distribution::dispatch_distribution, flow::dispatch_flow, workflow::dispatch_workflow,
    workforce::dispatch_workforce,
};
use crate::cli::entrypoints::{dispatch_authority, dispatch_opencode, run_plugin_host};
use crate::cli::util::*;
use gts_kernel::App;

pub(crate) fn dispatch(cli: &Cli) -> Result<(), CliError> {
    if matches!(cli.command, Command::PluginHost) {
        return run_plugin_host(&cli.root);
    }
    if let Command::Opencode { command } = &cli.command {
        return dispatch_opencode(command, &cli.root, cli.json);
    }
    if let Command::Authority { command } = &cli.command {
        return dispatch_authority(command, cli.json);
    }
    let mut app = App::open_with_durable_grants(&cli.root).map_err(map_app)?;
    if let Some(worker) = &cli.worker_command {
        let mut command = vec![worker.display().to_string()];
        if let Some(journal) = &cli.worker_journal {
            command.push("--journal-dir".into());
            command.push(journal.display().to_string());
        }
        let mut runner = crate::worker::RemoteTestRunner::new(command);
        if let Some(seconds) = cli.worker_timeout_secs {
            runner = runner.with_timeout(std::time::Duration::from_secs(seconds));
        }
        if let Some(size) = cli.worker_pool_size {
            runner = runner.with_pool_size(size);
        }
        if let Some(max) = cli.worker_max_response_bytes {
            runner = runner.with_max_response_bytes(max);
        }
        if let Some(retries) = cli.worker_retries {
            runner = runner.with_retries(retries);
        }
        if let Ok(token) = std::env::var("GTS_WORKER_TOKEN") {
            runner = runner.with_auth_token(token);
        }
        if let Some(path) = &cli.worker_authority_key {
            let pem = std::fs::read_to_string(path).map_err(|error| CliError {
                code: 1,
                message: format!("{}: {error}", path.display()),
            })?;
            runner = runner
                .with_authority_key_pem(&pem)
                .map_err(|error| CliError {
                    code: 1,
                    message: error.to_string(),
                })?;
        }
        if let Some(path) = &cli.worker_public_key {
            let pem = std::fs::read_to_string(path).map_err(|error| CliError {
                code: 1,
                message: format!("{}: {error}", path.display()),
            })?;
            runner = runner.with_worker_key_pem(&pem).map_err(|error| CliError {
                code: 1,
                message: error.to_string(),
            })?;
        }
        let root = cli.root.clone();
        runner = runner.with_grant_source(std::sync::Arc::new(move || {
            gts_kernel::App::open(&root)
                .worker_grants()
                .map_err(|error| error.to_string())
        }));
        app = app.with_test_runner(std::sync::Arc::new(runner));
    }
    app.set_operation_id(cli.operation_id.clone());
    dispatch_command(cli, &mut app)
}

fn dispatch_command(cli: &Cli, app: &mut App) -> Result<(), CliError> {
    if dispatch_distribution(cli, app)? {
        return Ok(());
    }
    if dispatch_artifacts(cli, app)? {
        return Ok(());
    }
    if dispatch_workflow(cli, app)? {
        return Ok(());
    }
    if dispatch_workforce(cli, app)? {
        return Ok(());
    }
    if dispatch_flow(cli, app)? {
        return Ok(());
    }
    if dispatch_assurance(cli, app)? {
        return Ok(());
    }
    if dispatch_checkpoint(cli, app)? {
        return Ok(());
    }
    unreachable!("unhandled command")
}
