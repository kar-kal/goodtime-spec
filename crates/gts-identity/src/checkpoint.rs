use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointClaim {
    pub run_id: String,
    pub seq: u64,
    pub event_head: String,
    pub tree_sha256: String,
    pub merkle_root: String,
    pub authority_public_key: String,
    pub issued_at: String,
}

impl CheckpointClaim {
    pub fn validate(&self) -> Result<(), IdentityError> {
        if self.run_id.trim().is_empty() {
            return Err(IdentityError::Invalid("checkpoint run_id is empty".into()));
        }
        if self.seq == 0 {
            return Err(IdentityError::Invalid(
                "checkpoint seq must be positive".into(),
            ));
        }
        for (label, value) in [
            ("event_head", &self.event_head),
            ("tree_sha256", &self.tree_sha256),
            ("merkle_root", &self.merkle_root),
        ] {
            if value.len() != 64
                || !value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return Err(IdentityError::Invalid(format!(
                    "checkpoint {label} must be 64 lowercase hex characters"
                )));
            }
        }
        if self.issued_at.trim().is_empty() {
            return Err(IdentityError::Invalid(
                "checkpoint issued_at is empty".into(),
            ));
        }
        verifying_key_from_pem(&self.authority_public_key)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub schema: String,
    pub claim: CheckpointClaim,
    pub signature: String,
}

#[derive(Serialize)]
struct SignedCheckpoint<'a> {
    schema: &'a str,
    claim: &'a CheckpointClaim,
}

pub fn sign_checkpoint(
    authority_key: &SigningKey,
    claim: CheckpointClaim,
) -> Result<Checkpoint, IdentityError> {
    claim.validate()?;
    let signed = SignedCheckpoint {
        schema: CHECKPOINT_SCHEMA,
        claim: &claim,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let signature = authority_key.sign(&payload);
    Ok(Checkpoint {
        schema: CHECKPOINT_SCHEMA.into(),
        claim,
        signature: hex_encode(&signature.to_bytes()),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointWitnessClaim {
    pub checkpoint_sha256: String,
    pub principal: String,
    pub witness_public_key: String,
    pub issued_at: String,
}

impl CheckpointWitnessClaim {
    pub fn validate(&self) -> Result<(), IdentityError> {
        if self.principal.trim().is_empty() {
            return Err(IdentityError::Invalid("witness principal is empty".into()));
        }
        if self.checkpoint_sha256.len() != 64
            || !self
                .checkpoint_sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(IdentityError::Invalid(
                "witness checkpoint_sha256 must be 64 lowercase hex characters".into(),
            ));
        }
        if self.issued_at.trim().is_empty() {
            return Err(IdentityError::Invalid("witness issued_at is empty".into()));
        }
        verifying_key_from_pem(&self.witness_public_key)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointWitness {
    pub schema: String,
    pub claim: CheckpointWitnessClaim,
    pub signature: String,
}

#[derive(Serialize)]
struct SignedCheckpointWitness<'a> {
    schema: &'a str,
    claim: &'a CheckpointWitnessClaim,
}

pub fn checkpoint_sha256(checkpoint: &Checkpoint) -> Result<String, IdentityError> {
    let bytes = serde_json::to_vec(checkpoint)
        .map_err(|error| IdentityError::Encoding(error.to_string()))?;
    Ok(hex_encode(Sha256::digest(bytes).as_slice()))
}

pub fn sign_checkpoint_witness(
    witness_key: &SigningKey,
    claim: CheckpointWitnessClaim,
) -> Result<CheckpointWitness, IdentityError> {
    claim.validate()?;
    let signed = SignedCheckpointWitness {
        schema: CHECKPOINT_WITNESS_SCHEMA,
        claim: &claim,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let signature = witness_key.sign(&payload);
    Ok(CheckpointWitness {
        schema: CHECKPOINT_WITNESS_SCHEMA.into(),
        claim,
        signature: hex_encode(&signature.to_bytes()),
    })
}

pub fn verify_checkpoint_witness(witness: &CheckpointWitness) -> Result<(), IdentityError> {
    if witness.schema != CHECKPOINT_WITNESS_SCHEMA {
        return Err(IdentityError::Invalid(
            "unsupported checkpoint witness schema".into(),
        ));
    }
    witness.claim.validate()?;
    let verifying = verifying_key_from_pem(&witness.claim.witness_public_key)?;
    let signed = SignedCheckpointWitness {
        schema: CHECKPOINT_WITNESS_SCHEMA,
        claim: &witness.claim,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    verify_signature(
        &verifying,
        &payload,
        &witness.signature,
        "checkpoint witness",
    )
}

pub fn verify_checkpoint(checkpoint: &Checkpoint) -> Result<(), IdentityError> {
    if checkpoint.schema != CHECKPOINT_SCHEMA {
        return Err(IdentityError::Invalid(
            "unsupported checkpoint schema".into(),
        ));
    }
    checkpoint.claim.validate()?;
    let verifying = verifying_key_from_pem(&checkpoint.claim.authority_public_key)?;
    let signed = SignedCheckpoint {
        schema: CHECKPOINT_SCHEMA,
        claim: &checkpoint.claim,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    verify_signature(&verifying, &payload, &checkpoint.signature, "checkpoint")
}
