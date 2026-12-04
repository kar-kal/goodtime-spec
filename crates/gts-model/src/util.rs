use super::*;

pub fn format_time(value: time::OffsetDateTime) -> String {
    let value = value.replace_nanosecond(0).unwrap_or(value);
    value
        .format(&time::format_description::well_known::Rfc3339)
        .expect("RFC3339 timestamp")
}

pub fn now() -> String {
    format_time(time::OffsetDateTime::now_utc())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn next_numeric_id(prefix: &str, existing: impl IntoIterator<Item = String>) -> Result<String> {
    let highest = existing
        .into_iter()
        .filter_map(|id| {
            id.strip_prefix(prefix)
                .and_then(|rest| rest.parse::<u32>().ok())
        })
        .max()
        .unwrap_or(0);
    if highest >= 999 {
        return Err(ModelError::Invalid(format!("{prefix} id space exhausted")));
    }
    Ok(format!("{prefix}{:03}", highest + 1))
}

pub fn next_scenario_id(fr: &str, existing: &[Scenario]) -> Result<String> {
    let prefix = format!("{fr}-S");
    let highest = existing
        .iter()
        .filter_map(|scenario| {
            scenario
                .id
                .strip_prefix(&prefix)
                .and_then(|rest| rest.parse::<u32>().ok())
        })
        .max()
        .unwrap_or(0);
    if highest >= 99 {
        return Err(ModelError::Invalid(format!(
            "{fr} scenario space exhausted"
        )));
    }
    Ok(format!("{prefix}{:02}", highest + 1))
}

pub(crate) fn validate_run_id(id: &str) -> Result<()> {
    let mut parts = id.split('-');
    let number = parts.next().unwrap_or("");
    let slug = parts.next().unwrap_or("");
    if number.len() != 3
        || !number.bytes().all(|byte| byte.is_ascii_digit())
        || slug.is_empty()
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(ModelError::Invalid(format!("invalid run id {id}")));
    }
    Ok(())
}

pub(crate) fn validate_fr_id(id: &str) -> Result<()> {
    if !is_fixed_numeric_id(id, "FR-", 3) {
        return Err(ModelError::Invalid(format!("invalid requirement id {id}")));
    }
    Ok(())
}

pub(crate) fn validate_scenario_id(id: &str) -> Result<()> {
    let Some((fr, scenario)) = id.split_once("-S") else {
        return Err(ModelError::Invalid(format!("invalid scenario id {id}")));
    };
    if !is_fixed_numeric_id(fr, "FR-", 3) || !is_fixed_numeric_id(scenario, "", 2) {
        return Err(ModelError::Invalid(format!("invalid scenario id {id}")));
    }
    Ok(())
}

pub(crate) fn validate_node_id(id: &str) -> Result<()> {
    if !is_fixed_numeric_id(id, "N-", 3) {
        return Err(ModelError::Invalid(format!("invalid node id {id}")));
    }
    Ok(())
}

pub(crate) fn validate_test_id(id: &str) -> Result<()> {
    if !is_fixed_numeric_id(id, "TEST-", 3) {
        return Err(ModelError::Invalid(format!("invalid test id {id}")));
    }
    Ok(())
}

pub(crate) fn is_fixed_numeric_id(id: &str, prefix: &str, width: usize) -> bool {
    let Some(rest) = id.strip_prefix(prefix) else {
        return false;
    };
    rest.len() == width && rest.bytes().all(|byte| byte.is_ascii_digit())
}

pub(crate) fn is_timestamp(value: &str) -> bool {
    time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339).is_ok()
}

impl fmt::Display for RunKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            serde_json::to_value(self).unwrap().as_str().unwrap()
        )
    }
}

impl fmt::Display for RunnerKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            serde_json::to_value(self).unwrap().as_str().unwrap()
        )
    }
}
