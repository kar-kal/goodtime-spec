use super::*;

pub(crate) fn arg_str(args: &Value, key: &str) -> Result<String, gts_kernel::AppError> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| gts_kernel::AppError::Rejected(format!("{key} must be a non-empty string")))
}

pub(crate) fn arg_str_or(
    args: &Value,
    key: &str,
    default: &str,
) -> Result<String, gts_kernel::AppError> {
    Ok(arg_opt_str(args, key)?.unwrap_or_else(|| default.to_string()))
}

pub(crate) fn arg_opt_str(args: &Value, key: &str) -> Result<Option<String>, gts_kernel::AppError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() => Ok(Some(value.clone())),
        Some(_) => Err(gts_kernel::AppError::Rejected(format!(
            "{key} must be a string or null"
        ))),
    }
}

pub(crate) fn arg_list(args: &Value, key: &str) -> Result<Vec<String>, gts_kernel::AppError> {
    let values = args.get(key).and_then(Value::as_array).ok_or_else(|| {
        gts_kernel::AppError::Rejected(format!("{key} must be an array of strings"))
    })?;
    if !values.iter().all(Value::is_string) {
        return Err(gts_kernel::AppError::Rejected(format!(
            "{key} must be an array of strings"
        )));
    }
    Ok(values
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect())
}

pub(crate) fn arg_list_or_empty(
    args: &Value,
    key: &str,
) -> Result<Vec<String>, gts_kernel::AppError> {
    if args.get(key).is_none() {
        Ok(Vec::new())
    } else {
        arg_list(args, key)
    }
}

pub(crate) fn arg_json<T: serde::de::DeserializeOwned>(
    args: &Value,
    key: &str,
) -> Result<T, gts_kernel::AppError> {
    let value = args
        .get(key)
        .ok_or_else(|| gts_kernel::AppError::Rejected(format!("{key} must be an object")))?;
    serde_json::from_value(value.clone())
        .map_err(|error| gts_kernel::AppError::Rejected(format!("{key}: {error}")))
}

pub(crate) fn arg_opt_json<T: serde::de::DeserializeOwned>(
    args: &Value,
    key: &str,
) -> Result<Option<T>, gts_kernel::AppError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|error| gts_kernel::AppError::Rejected(format!("{key}: {error}"))),
    }
}

pub(crate) fn arg_bool_or(
    args: &Value,
    key: &str,
    default: bool,
) -> Result<bool, gts_kernel::AppError> {
    match args.get(key) {
        None => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(gts_kernel::AppError::Rejected(format!(
            "{key} must be a boolean"
        ))),
    }
}

pub(crate) fn arg_u64_or(
    args: &Value,
    key: &str,
    default: u64,
) -> Result<u64, gts_kernel::AppError> {
    match args.get(key) {
        None => Ok(default),
        Some(Value::Number(value)) => value.as_u64().ok_or_else(|| {
            gts_kernel::AppError::Rejected(format!("{key} must be a non-negative integer"))
        }),
        Some(_) => Err(gts_kernel::AppError::Rejected(format!(
            "{key} must be a non-negative integer"
        ))),
    }
}

pub(crate) fn parse_kind(value: &str) -> Result<gts_model::RunKind, gts_kernel::AppError> {
    match value {
        "code" => Ok(gts_model::RunKind::Code),
        "docs" => Ok(gts_model::RunKind::Docs),
        "research" => Ok(gts_model::RunKind::Research),
        "operation" => Ok(gts_model::RunKind::Operation),
        _ => Err(gts_kernel::AppError::Rejected(
            "kind must be code or docs".into(),
        )),
    }
}

pub(crate) fn parse_profile(value: &str) -> Result<gts_model::Profile, gts_kernel::AppError> {
    match value {
        "light" => Ok(gts_model::Profile::Light),
        "standard" => Ok(gts_model::Profile::Standard),
        "strict" => Ok(gts_model::Profile::Strict),
        _ => Err(gts_kernel::AppError::Rejected(
            "profile must be light, standard, or strict".into(),
        )),
    }
}

pub(crate) fn parse_runner(value: &str) -> Result<gts_model::RunnerKind, gts_kernel::AppError> {
    match value {
        "unittest" => Ok(gts_model::RunnerKind::Unittest),
        "pytest" => Ok(gts_model::RunnerKind::Pytest),
        "go" => Ok(gts_model::RunnerKind::Go),
        "node" => Ok(gts_model::RunnerKind::Node),
        "custom" => Ok(gts_model::RunnerKind::Custom),
        _ => Err(gts_kernel::AppError::Rejected("unknown runner".into())),
    }
}

pub(crate) fn parse_verdict(value: &str) -> Result<gts_model::Verdict, gts_kernel::AppError> {
    match value {
        "pass" | "PASS" => Ok(gts_model::Verdict::Pass),
        "fail" | "FAIL" => Ok(gts_model::Verdict::Fail),
        _ => Err(gts_kernel::AppError::Rejected(
            "verdict must be pass or fail".into(),
        )),
    }
}

pub(crate) fn parse_disposition(
    value: &str,
) -> Result<gts_model::SemanticDisposition, gts_kernel::AppError> {
    match value {
        "equivalent" => Ok(gts_model::SemanticDisposition::Equivalent),
        "accepted" => Ok(gts_model::SemanticDisposition::Accepted),
        "test_gap" => Ok(gts_model::SemanticDisposition::TestGap),
        "unknown" => Ok(gts_model::SemanticDisposition::Unknown),
        _ => Err(gts_kernel::AppError::Rejected(
            "unknown semantic disposition".into(),
        )),
    }
}

pub(crate) fn challenge_json(challenge: ApprovalChallenge) -> Value {
    json!({"token": challenge.token, "details": challenge.details, "tree_sha256": challenge.tree_sha256})
}
