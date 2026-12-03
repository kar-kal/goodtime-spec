use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityRotation {
    pub schema: String,
    pub run_id: String,
    pub previous_public_key: String,
    pub next_public_key: String,
    pub rotated_at: String,
    pub signature: String,
}

#[derive(Serialize)]
struct SignedAuthorityRotation<'a> {
    schema: &'a str,
    run_id: &'a str,
    previous_public_key: &'a str,
    next_public_key: &'a str,
    rotated_at: &'a str,
}

pub fn sign_authority_rotation(
    previous_key: &SigningKey,
    run_id: &str,
    next_public_key: &str,
    rotated_at: &str,
) -> Result<AuthorityRotation, IdentityError> {
    if run_id.trim().is_empty() {
        return Err(IdentityError::Invalid(
            "rotation run id must not be empty".into(),
        ));
    }
    let previous_public_key = public_key_pem(&previous_key.verifying_key())?;
    let previous = verifying_key_from_pem(&previous_public_key)?;
    let next = verifying_key_from_pem(next_public_key)?;
    if previous == next {
        return Err(IdentityError::Invalid(
            "authority rotation must change the public key".into(),
        ));
    }
    parse_time(rotated_at)?;
    let signed = SignedAuthorityRotation {
        schema: AUTHORITY_ROTATION_SCHEMA,
        run_id,
        previous_public_key: &previous_public_key,
        next_public_key,
        rotated_at,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let signature = previous_key.sign(&payload);
    Ok(AuthorityRotation {
        schema: AUTHORITY_ROTATION_SCHEMA.into(),
        run_id: run_id.into(),
        previous_public_key,
        next_public_key: next_public_key.into(),
        rotated_at: rotated_at.into(),
        signature: hex_encode(&signature.to_bytes()),
    })
}

pub fn verify_authority_rotation(rotation: &AuthorityRotation) -> Result<(), IdentityError> {
    if rotation.schema != AUTHORITY_ROTATION_SCHEMA {
        return Err(IdentityError::Invalid(
            "unsupported authority rotation schema".into(),
        ));
    }
    if rotation.run_id.trim().is_empty() {
        return Err(IdentityError::Invalid(
            "rotation run id must not be empty".into(),
        ));
    }
    let previous = verifying_key_from_pem(&rotation.previous_public_key)?;
    let next = verifying_key_from_pem(&rotation.next_public_key)?;
    if previous == next {
        return Err(IdentityError::Invalid(
            "authority rotation must change the public key".into(),
        ));
    }
    parse_time(&rotation.rotated_at)?;
    let signed = SignedAuthorityRotation {
        schema: AUTHORITY_ROTATION_SCHEMA,
        run_id: &rotation.run_id,
        previous_public_key: &rotation.previous_public_key,
        next_public_key: &rotation.next_public_key,
        rotated_at: &rotation.rotated_at,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    verify_signature(
        &previous,
        &payload,
        &rotation.signature,
        "authority rotation",
    )
}
