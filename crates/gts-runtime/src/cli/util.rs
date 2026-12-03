use super::*;
use crate::cli::args::*;
use gts_kernel::AppError;
use gts_model::Event;
use std::path::PathBuf;

pub(crate) fn emit_event(cli: &Cli, event: Event) -> Result<(), CliError> {
    emit(cli.json, &event)
}

pub(crate) fn emit(json: bool, value: &impl serde::Serialize) -> Result<(), CliError> {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(value).map_err(|error| rejected(error.to_string()))?
        );
    } else {
        println!(
            "{}",
            serde_json::to_string(value).map_err(|error| rejected(error.to_string()))?
        );
    }
    Ok(())
}

pub(crate) fn split(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

pub(crate) fn bundle_trusts(
    bundles: Vec<PathBuf>,
    public_keys: Vec<PathBuf>,
) -> Result<Vec<gts_kernel::BundleTrust>, CliError> {
    if bundles.len() != public_keys.len() {
        return Err(CliError {
            code: 2,
            message: "--bundle and --public-key must be paired".into(),
        });
    }
    Ok(bundles
        .into_iter()
        .zip(public_keys)
        .map(|(bundle, public_key)| gts_kernel::BundleTrust { bundle, public_key })
        .collect())
}

pub(crate) fn split_opt(value: &Option<String>) -> Vec<String> {
    value.as_deref().map(split).unwrap_or_default()
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(
    path: &std::path::Path,
) -> Result<T, CliError> {
    let text = std::fs::read_to_string(path).map_err(|error| CliError {
        code: 1,
        message: format!("{}: {error}", path.display()),
    })?;
    serde_json::from_str(&text).map_err(|error| CliError {
        code: 1,
        message: format!("{}: {error}", path.display()),
    })
}

pub(crate) fn write_json_new<T: serde::Serialize>(
    path: &std::path::Path,
    value: &T,
) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| CliError {
            code: 1,
            message: format!("{}: {error}", parent.display()),
        })?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| CliError {
        code: 1,
        message: error.to_string(),
    })?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| CliError {
            code: 1,
            message: format!("{}: {error}", path.display()),
        })?;
    use std::io::Write;
    file.write_all(&bytes).map_err(|error| CliError {
        code: 1,
        message: format!("{}: {error}", path.display()),
    })?;
    file.sync_all().map_err(|error| CliError {
        code: 1,
        message: format!("{}: {error}", path.display()),
    })?;
    Ok(())
}

pub(crate) fn map_app(error: AppError) -> CliError {
    match error {
        AppError::Rejected(message) => rejected(message),
        AppError::Conflict => rejected("workspace changed during operation; retry"),
        AppError::Io(message) => CliError {
            code: 3,
            message: format!("ERROR: {message}"),
        },
        AppError::Evidence(gts_evidence::EvidenceError::Runner(message)) => CliError {
            code: 3,
            message: format!("ERROR: runner failed: {message}"),
        },
        AppError::Capability(error) => rejected(error.to_string()),
        other => rejected(other.to_string()),
    }
}

pub(crate) fn rejected(message: impl Into<String>) -> CliError {
    CliError {
        code: 1,
        message: format!("FAIL: {}", message.into()),
    }
}
