use crate::cli::CliError;
use crate::cli::args::*;
use crate::cli::util::*;
use gts_kernel::App;

pub(crate) fn dispatch_lease(cli: &Cli, app: &mut App) -> Result<bool, CliError> {
    match &cli.command {
        Command::Lease { command } => match command {
            LeaseCommand::Rotate { actor } => {
                let event = app
                    .rotate_authority_key(&actor.identity())
                    .map_err(map_app)?;
                emit_event(cli, event)?;
            }
            LeaseCommand::Revoke {
                lease,
                reason,
                actor,
            } => {
                let lease: gts_kernel::WorkLease = read_json(lease)?;
                let event = app
                    .revoke_work_lease(&actor.identity(), &lease, reason)
                    .map_err(map_app)?;
                emit_event(cli, event)?;
            }
            LeaseCommand::Issue {
                node,
                worker,
                worker_session,
                worker_key,
                actions,
                ttl_seconds,
                out,
                actor,
            } => {
                let worker_public_key =
                    std::fs::read_to_string(worker_key).map_err(|error| CliError {
                        code: 1,
                        message: format!("{}: {error}", worker_key.display()),
                    })?;
                let actions: Vec<String> = actions
                    .split(',')
                    .map(str::trim)
                    .filter(|action| !action.is_empty())
                    .map(str::to_string)
                    .collect();
                let lease = app
                    .issue_work_lease(
                        &actor.identity(),
                        gts_kernel::WorkLeaseRequest {
                            node: node.clone(),
                            worker: worker.clone(),
                            worker_session: worker_session.clone(),
                            worker_public_key,
                            actions,
                            ttl_seconds: *ttl_seconds,
                        },
                    )
                    .map_err(map_app)?;
                write_json_new(out, &lease)?;
                if cli.json {
                    emit(
                        true,
                        &serde_json::json!({
                            "lease_id": lease.claim.lease_id,
                            "node": lease.claim.node,
                            "round": lease.claim.round,
                            "path": out.display().to_string(),
                        }),
                    )?;
                } else {
                    println!("{}", out.display());
                }
            }
        },
        _ => return Ok(false),
    }
    Ok(true)
}
