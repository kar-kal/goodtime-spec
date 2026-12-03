use super::*;

pub(crate) fn verify_worker_response(
    response: &WorkerResponse,
    allowed: &[VerifyingKey],
    grants: &[WorkerGrant],
    action: &str,
    run_id: Option<&str>,
    node: Option<&str>,
) -> Result<(), IdentityError> {
    let public_key = response
        .worker_public_key
        .as_deref()
        .ok_or_else(|| IdentityError::Invalid("worker response is unsigned".into()))?;
    let signature = response
        .signature
        .as_deref()
        .ok_or_else(|| IdentityError::Invalid("worker response is unsigned".into()))?;
    let key = verifying_key_from_pem(public_key)?;
    let grant_allows = grants.iter().any(|grant| {
        verifying_key_from_pem(&grant.claim.worker_public_key)
            .map(|grant_key| grant_key == key)
            .unwrap_or(false)
            && grant.claim.assert_active_at(&gts_model::now()).is_ok()
            && grant.claim.assert_action(action).is_ok()
            && grant.claim.assert_scope(run_id, node).is_ok()
    });
    if !allowed.contains(&key) && !grant_allows {
        return Err(IdentityError::Invalid(format!(
            "worker response key is not authorized for {action}"
        )));
    }
    let payload = response_payload(response)?;
    let bytes = hex_decode(signature).map_err(|error| IdentityError::Invalid(error.to_string()))?;
    let array: [u8; 64] = bytes
        .as_slice()
        .try_into()
        .map_err(|_| IdentityError::Invalid("worker signature length".into()))?;
    key.verify_strict(&payload, &ed25519_dalek::Signature::from_bytes(&array))
        .map_err(|error| IdentityError::Crypto(format!("worker signature invalid: {error}")))
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

pub fn hex_decode(text: &str) -> Result<Vec<u8>, EvidenceError> {
    if text.len() % 2 != 0 {
        return Err(EvidenceError::Runner("invalid worker hex output".into()));
    }
    let mut output = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().chunks_exact(2) {
        let high = hex_nibble(pair[0])?;
        let low = hex_nibble(pair[1])?;
        output.push((high << 4) | low);
    }
    Ok(output)
}

pub(crate) fn hex_nibble(byte: u8) -> Result<u8, EvidenceError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(EvidenceError::Runner("invalid worker hex output".into())),
    }
}
