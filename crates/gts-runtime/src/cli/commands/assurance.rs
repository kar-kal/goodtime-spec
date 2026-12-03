use crate::cli::CliError;
use crate::cli::args::*;
use crate::cli::util::*;
use gts_kernel::App;

pub(crate) fn dispatch_assurance(cli: &Cli, app: &mut App) -> Result<bool, CliError> {
    match &cli.command {
        Command::Check | Command::DeliveryCheck => {
            let report = app.check().map_err(map_app)?;
            emit(cli.json, &report)?;
            if !report.ok {
                return Err(CliError {
                    code: 1,
                    message: String::new(),
                });
            }
        }
        Command::Report { proof } => {
            if *proof {
                emit(cli.json, &app.proof_report().map_err(map_app)?)?;
            } else {
                emit(cli.json, &app.report().map_err(map_app)?)?;
            }
        }
        Command::Next => emit(cli.json, &app.next().map_err(map_app)?)?,
        Command::Doctor => {
            let report = app.doctor().map_err(map_app)?;
            emit(cli.json, &report)?;
            if !report.ok {
                return Err(CliError {
                    code: 1,
                    message: String::new(),
                });
            }
        }
        Command::Journal { dir } => {
            let dir = dir
                .clone()
                .or_else(|| cli.worker_journal.clone())
                .ok_or_else(|| CliError {
                    code: 1,
                    message: "journal directory required: pass --dir or --worker-journal".into(),
                })?;
            let status = crate::journal::status(&crate::journal::JournalConfig::new(dir)).map_err(
                |error| CliError {
                    code: 1,
                    message: error,
                },
            )?;
            emit(cli.json, &status)?;
        }
        Command::Audit { output } => {
            let report = app.audit_report().map_err(map_app)?;
            let mut value = serde_json::to_value(&report).map_err(|error| CliError {
                code: 1,
                message: error.to_string(),
            })?;
            if let Some(dir) = &cli.worker_journal {
                let status =
                    crate::journal::status(&crate::journal::JournalConfig::new(dir.clone()))
                        .map_err(|error| CliError {
                            code: 1,
                            message: error,
                        })?;
                value["journal"] = serde_json::to_value(status).map_err(|error| CliError {
                    code: 1,
                    message: error.to_string(),
                })?;
            }
            match output {
                Some(path) => {
                    let target = if path.is_absolute() {
                        path.clone()
                    } else {
                        cli.root.join(path)
                    };
                    write_json_new(&target, &value)?;
                    emit(
                        cli.json,
                        &serde_json::json!({
                            "path": target.display().to_string(),
                            "events": report.events.len(),
                            "artifacts": report.artifacts.len(),
                        }),
                    )?;
                }
                None => emit(cli.json, &value)?,
            }
        }
        Command::Workers => emit(cli.json, &app.worker_registry().map_err(map_app)?)?,
        Command::Status => emit(cli.json, &app.status().map_err(map_app)?)?,
        Command::Deliver { actor } => emit_event(
            cli,
            app.deliver_with_capability(&actor.identity(), actor.capability())
                .map_err(map_app)?,
        )?,
        Command::Reopen { reason, actor } => emit_event(
            cli,
            app.reopen_with_capability(&actor.identity(), actor.capability(), reason)
                .map_err(map_app)?,
        )?,
        Command::PluginHost | Command::Opencode { .. } | Command::Authority { .. } => {
            unreachable!("handled before application composition")
        }
        _ => return Ok(false),
    }
    Ok(true)
}
