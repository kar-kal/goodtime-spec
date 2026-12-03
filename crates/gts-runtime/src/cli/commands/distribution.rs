use crate::cli::CliError;
use crate::cli::args::*;
use crate::cli::util::*;
use gts_kernel::App;

pub(crate) fn dispatch_distribution(cli: &Cli, app: &mut App) -> Result<bool, CliError> {
    match &cli.command {
        Command::Init {
            name,
            kind,
            profile,
        } => {
            let graph = app
                .init(name, (*kind).into(), (*profile).into())
                .map_err(map_app)?;
            emit(cli.json, &graph)?;
        }
        Command::Export { output, compress } => {
            let report = if *compress {
                app.export_bundle_compressed(output)
            } else {
                app.export_bundle(output)
            }
            .map_err(map_app)?;
            emit(cli.json, &report)?;
        }
        Command::SignBundle {
            bundle,
            signing_key,
        } => {
            emit(
                cli.json,
                &app.sign_bundle(bundle, signing_key).map_err(map_app)?,
            )?;
        }
        Command::SignFile {
            file,
            signing_key,
            signature,
        } => {
            emit(
                cli.json,
                &app.sign_file(file, signing_key, signature.as_deref())
                    .map_err(map_app)?,
            )?;
        }
        Command::VerifyFile {
            file,
            public_key,
            signature,
        } => {
            let report = app
                .verify_file(file, public_key, signature.as_deref())
                .map_err(map_app)?;
            emit(cli.json, &report)?;
            if !report.ok {
                return Err(CliError {
                    code: 1,
                    message: String::new(),
                });
            }
        }
        Command::VerifyBundle { bundle, public_key } => {
            let report = app
                .verify_bundle_with_public_key(bundle, public_key.as_deref())
                .map_err(map_app)?;
            emit(cli.json, &report)?;
            if !report.ok {
                return Err(CliError {
                    code: 1,
                    message: String::new(),
                });
            }
        }
        Command::Federate {
            node,
            bundle,
            public_key,
            actor,
        } => {
            let report = if let Some(token) = actor.capability.as_deref() {
                app.federate_bundle_with_capability(
                    &actor.identity(),
                    node,
                    bundle,
                    public_key,
                    token,
                )
            } else {
                app.federate_bundle(&actor.identity(), node, bundle, public_key)
            }
            .map_err(map_app)?;
            emit(cli.json, &report)?;
        }
        Command::Snapshot {
            node,
            file,
            summary,
            actor,
        } => {
            let report = if let Some(token) = actor.capability.as_deref() {
                app.attest_snapshot_with_capability(&actor.identity(), node, file, summary, token)
            } else {
                app.attest_snapshot(&actor.identity(), node, file, summary)
            }
            .map_err(map_app)?;
            emit(cli.json, &report)?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}
