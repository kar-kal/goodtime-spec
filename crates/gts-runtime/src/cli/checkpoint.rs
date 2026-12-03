use super::CliError;
use crate::cli::args::*;
use crate::cli::util::{emit, map_app, read_json, write_json_new};
use gts_kernel::App;
use std::path::PathBuf;

pub(crate) fn verify_checkpoint_witnesses(
    checkpoint: &gts_identity::Checkpoint,
    witnesses: &[PathBuf],
    threshold: usize,
) -> Result<(Option<bool>, usize), CliError> {
    if witnesses.is_empty() && threshold == 0 {
        return Ok((None, 0));
    }
    if threshold == 0 {
        return Err(CliError {
            code: 1,
            message: "FAIL: witness threshold must be positive".into(),
        });
    }
    let expected = gts_identity::checkpoint_sha256(checkpoint).map_err(|error| CliError {
        code: 1,
        message: error.to_string(),
    })?;
    let mut principals = std::collections::BTreeSet::new();
    let mut keys = std::collections::BTreeSet::new();
    let mut count = 0;
    for path in witnesses {
        let witness: gts_identity::CheckpointWitness = read_json(path)?;
        gts_identity::verify_checkpoint_witness(&witness).map_err(|error| CliError {
            code: 1,
            message: format!("{}: {error}", path.display()),
        })?;
        if witness.claim.checkpoint_sha256 != expected
            || !principals.insert(witness.claim.principal.clone())
            || !keys.insert(witness.claim.witness_public_key.clone())
        {
            continue;
        }
        count += 1;
    }
    let ok = count >= threshold;
    if !ok {
        return Err(CliError {
            code: 1,
            message: format!("FAIL: witness quorum not met: {count} valid of {threshold} required"),
        });
    }
    Ok((Some(ok), count))
}

pub(crate) fn dispatch_checkpoint(cli: &Cli, app: &mut App) -> Result<bool, CliError> {
    match &cli.command {
        Command::Checkpoint { command } => match command {
            CheckpointCommand::Create { output } => {
                let checkpoint = app.checkpoint().map_err(map_app)?;
                write_json_new(output, &checkpoint)?;
                emit(
                    cli.json,
                    &serde_json::json!({
                        "path": output.display().to_string(),
                        "run_id": checkpoint.claim.run_id,
                        "seq": checkpoint.claim.seq,
                        "event_head": checkpoint.claim.event_head,
                    }),
                )?;
            }
            CheckpointCommand::Verify {
                checkpoint,
                authority_key,
                witnesses,
                witness_threshold,
            } => {
                let checkpoint: gts_identity::Checkpoint = read_json(checkpoint)?;
                gts_identity::verify_checkpoint(&checkpoint).map_err(|error| CliError {
                    code: 1,
                    message: format!("FAIL: {error}"),
                })?;
                if let Some(path) = authority_key {
                    let pem = std::fs::read_to_string(path).map_err(|error| CliError {
                        code: 1,
                        message: format!("{}: {error}", path.display()),
                    })?;
                    let expected =
                        gts_identity::verifying_key_from_pem(&pem).map_err(|error| CliError {
                            code: 1,
                            message: error.to_string(),
                        })?;
                    let actual = gts_identity::verifying_key_from_pem(
                        &checkpoint.claim.authority_public_key,
                    )
                    .map_err(|error| CliError {
                        code: 1,
                        message: error.to_string(),
                    })?;
                    if expected != actual {
                        return Err(CliError {
                            code: 1,
                            message: "FAIL: checkpoint authority key does not match".into(),
                        });
                    }
                }
                let (witness_ok, witness_count) =
                    verify_checkpoint_witnesses(&checkpoint, witnesses, *witness_threshold)?;
                emit(
                    cli.json,
                    &serde_json::json!({
                        "ok": true,
                        "run_id": checkpoint.claim.run_id,
                        "seq": checkpoint.claim.seq,
                        "event_head": checkpoint.claim.event_head,
                        "witness_ok": witness_ok,
                        "witness_count": witness_count,
                    }),
                )?;
            }
            CheckpointCommand::Witness {
                checkpoint,
                key,
                principal,
                output,
            } => {
                let checkpoint: gts_identity::Checkpoint = read_json(checkpoint)?;
                gts_identity::verify_checkpoint(&checkpoint).map_err(|error| CliError {
                    code: 1,
                    message: format!("FAIL: {error}"),
                })?;
                let pem = std::fs::read_to_string(key).map_err(|error| CliError {
                    code: 1,
                    message: format!("{}: {error}", key.display()),
                })?;
                let signing =
                    gts_identity::signing_key_from_pem(&pem).map_err(|error| CliError {
                        code: 1,
                        message: error.to_string(),
                    })?;
                let claim = gts_identity::CheckpointWitnessClaim {
                    checkpoint_sha256: gts_identity::checkpoint_sha256(&checkpoint).map_err(
                        |error| CliError {
                            code: 1,
                            message: error.to_string(),
                        },
                    )?,
                    principal: principal.clone(),
                    witness_public_key: gts_identity::public_key_pem(&signing.verifying_key())
                        .map_err(|error| CliError {
                            code: 1,
                            message: error.to_string(),
                        })?,
                    issued_at: gts_model::now(),
                };
                let witness =
                    gts_identity::sign_checkpoint_witness(&signing, claim).map_err(|error| {
                        CliError {
                            code: 1,
                            message: error.to_string(),
                        }
                    })?;
                write_json_new(output, &witness)?;
                emit(
                    cli.json,
                    &serde_json::json!({
                        "path": output.display().to_string(),
                        "principal": witness.claim.principal,
                        "checkpoint_sha256": witness.claim.checkpoint_sha256,
                    }),
                )?;
            }
        },
        _ => return Ok(false),
    }
    Ok(true)
}
