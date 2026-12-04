use super::*;
use crate::cli::args::*;
use crate::cli::checkpoint::dispatch_checkpoint;
use crate::cli::commands::{
    artifacts::dispatch_artifacts, assurance::dispatch_assurance,
    distribution::dispatch_distribution, flow::dispatch_flow, lease::dispatch_lease,
    workflow::dispatch_workflow,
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
    if dispatch_lease(cli, app)? {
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
