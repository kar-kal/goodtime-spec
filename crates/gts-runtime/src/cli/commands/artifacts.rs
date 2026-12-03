use crate::cli::CliError;
use crate::cli::args::*;
use crate::cli::util::*;
use gts_kernel::App;

pub(crate) fn dispatch_artifacts(cli: &Cli, app: &mut App) -> Result<bool, CliError> {
    match &cli.command {
        Command::Artifact { command } => match command {
            ArtifactCommand::Plan {
                bundles,
                public_keys,
            } => {
                let trusts = bundle_trusts(bundles.clone(), public_keys.clone())?;
                emit(
                    cli.json,
                    &app.artifact_retention_plan(&trusts).map_err(map_app)?,
                )?;
            }
            ArtifactCommand::Prune {
                bundles,
                public_keys,
                apply,
                reason,
                details,
                actor,
            } => {
                let trusts = bundle_trusts(bundles.clone(), public_keys.clone())?;
                if !apply {
                    emit(
                        cli.json,
                        &app.artifact_retention_plan(&trusts).map_err(map_app)?,
                    )?;
                } else {
                    let reason = reason.clone().ok_or_else(|| CliError {
                        code: 2,
                        message: "artifact prune --apply requires --reason".into(),
                    })?;
                    let actor = actor.as_ref().ok_or_else(|| CliError {
                        code: 2,
                        message: "artifact prune --apply requires --actor".into(),
                    })?;
                    let report = if let Some(token) = actor.capability() {
                        let details = details.as_deref().ok_or_else(|| CliError {
                            code: 2,
                            message: "artifact prune capability requires --details".into(),
                        })?;
                        app.artifact_gc_apply_with_capability(
                            &actor.identity(),
                            token,
                            details,
                            &trusts,
                            &reason,
                        )
                    } else {
                        app.artifact_gc_apply(&actor.identity(), &trusts, &reason)
                    }
                    .map_err(map_app)?;
                    emit(cli.json, &report)?;
                }
            }
        },
        Command::Effect { command } => match command {
            EffectCommand::Prepare {
                node,
                argv,
                rollback,
                timeout,
                actor,
            } => {
                let command: Vec<String> =
                    serde_json::from_str(argv).map_err(|error| CliError {
                        code: 2,
                        message: format!("invalid effect argv JSON: {error}"),
                    })?;
                let report = app
                    .prepare_effect(&actor.identity(), node, command, rollback, *timeout)
                    .map_err(map_app)?;
                emit(cli.json, &report)?;
            }
            EffectCommand::Execute {
                id,
                digest,
                gate,
                actor,
            } => {
                let report = if let Some(token) = actor.capability.as_deref() {
                    app.execute_effect_with_capability(&actor.identity(), id, digest, gate, token)
                } else {
                    app.execute_effect(&actor.identity(), id, digest, gate)
                }
                .map_err(map_app)?;
                emit(cli.json, &report)?;
            }
        },
        Command::Worktree { command } => match command {
            WorktreeCommand::Allocate {
                node,
                session,
                actor,
            } => {
                let report = app
                    .allocate_worktree(&actor.identity(), node, session)
                    .map_err(map_app)?;
                emit(cli.json, &report)?;
            }
            WorktreeCommand::Sync {
                node,
                session,
                actor,
            } => {
                let report = app
                    .sync_worktree(&actor.identity(), node, session)
                    .map_err(map_app)?;
                emit(cli.json, &report)?;
            }
            WorktreeCommand::Reconcile {
                node,
                session,
                strategy,
                actor,
            } => {
                let strategy =
                    gts_kernel::WorktreeConflictStrategy::parse(strategy).map_err(map_app)?;
                let report = app
                    .reconcile_worktree_with_strategy(&actor.identity(), node, session, strategy)
                    .map_err(map_app)?;
                emit(cli.json, &report)?;
            }
        },
        _ => return Ok(false),
    }
    Ok(true)
}
