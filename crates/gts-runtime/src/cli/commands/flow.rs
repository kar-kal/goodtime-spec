use crate::cli::CliError;
use crate::cli::args::*;
use crate::cli::util::*;
use gts_kernel::App;
use std::time::Duration;

pub(crate) fn dispatch_flow(cli: &Cli, app: &mut App) -> Result<bool, CliError> {
    match &cli.command {
        Command::Produce { node, actor } => {
            emit_event(cli, app.produce(&actor.identity(), node).map_err(map_app)?)?
        }
        Command::Review {
            node,
            verdict,
            report,
            attestation,
            actor,
        } => {
            let event = match attestation {
                Some(path) => {
                    let text =
                        std::fs::read_to_string(path.as_path()).map_err(|error| CliError {
                            code: 1,
                            message: format!("{}: {error}", path.display()),
                        })?;
                    let attestation: gts_kernel::ReviewAttestation = serde_json::from_str(&text)
                        .map_err(|error| CliError {
                            code: 1,
                            message: format!("{}: {error}", path.display()),
                        })?;
                    app.review_with_attestation(
                        &actor.identity(),
                        actor.capability(),
                        node,
                        (*verdict).into(),
                        report,
                        &attestation,
                    )
                }
                None => app.review_with_capability(
                    &actor.identity(),
                    actor.capability(),
                    node,
                    (*verdict).into(),
                    report,
                ),
            }
            .map_err(map_app)?;
            emit_event(cli, event)?
        }
        Command::Block {
            node,
            reason,
            actor,
        } => emit_event(
            cli,
            app.block(&actor.identity(), node, reason)
                .map_err(map_app)?,
        )?,
        Command::Retry { node, actor } => {
            emit_event(cli, app.retry(&actor.identity(), node).map_err(map_app)?)?
        }
        Command::Red { test, actor } => {
            let (_event, data) = app
                .red_with_capability(&actor.identity(), actor.capability(), test)
                .map_err(map_app)?;
            emit(
                cli.json,
                &serde_json::json!({"test": test, "exit_code": data.exit_code, "red": true}),
            )?;
        }
        Command::Observe { test, actor } => {
            let (_event, data) = app
                .observe_with_capability(&actor.identity(), actor.capability(), test)
                .map_err(map_app)?;
            emit(
                cli.json,
                &serde_json::json!({"test": test, "exit_code": data.exit_code, "green": data.exit_code == 0, "tree_sha256": data.tree_sha256}),
            )?;
            if data.exit_code != 0 {
                return Err(CliError {
                    code: 1,
                    message: String::new(),
                });
            }
        }
        Command::Semantic { command } => match command {
            SemanticCommand::Record { report, actor } => emit_event(
                cli,
                app.semantic_record_with_capability(&actor.identity(), actor.capability(), report)
                    .map_err(map_app)?,
            )?,
            SemanticCommand::Run {
                argv,
                report,
                timeout,
                actor,
            } => {
                let argv: Vec<String> = serde_json::from_str(argv)
                    .map_err(|error| rejected(format!("invalid semantic argv JSON: {error}")))?;
                emit_event(
                    cli,
                    app.semantic_run_with_capability(
                        &actor.identity(),
                        actor.capability(),
                        argv,
                        report,
                        Duration::from_secs(*timeout),
                    )
                    .map_err(map_app)?,
                )?;
            }
            SemanticCommand::Exempt {
                frs,
                reason,
                owner,
                actor,
            } => emit_event(
                cli,
                app.semantic_exempt_with_capability(
                    &actor.identity(),
                    actor.capability(),
                    split(frs),
                    reason,
                    owner,
                )
                .map_err(map_app)?,
            )?,
            SemanticCommand::Review {
                provider,
                mutant,
                disposition,
                reason,
                reviewed_by,
                actor,
            } => emit_event(
                cli,
                app.semantic_review_with_capability(
                    &actor.identity(),
                    actor.capability(),
                    provider,
                    mutant,
                    (*disposition).into(),
                    reason,
                    reviewed_by,
                )
                .map_err(map_app)?,
            )?,
        },
        Command::Approve {
            gate,
            approved_by,
            details,
            actor,
        } => emit_event(
            cli,
            app.approve_with_capability(
                &actor.identity(),
                actor.capability(),
                details.as_deref().unwrap_or(""),
                gate,
                approved_by,
            )
            .map_err(map_app)?,
        )?,
        _ => return Ok(false),
    }
    Ok(true)
}
