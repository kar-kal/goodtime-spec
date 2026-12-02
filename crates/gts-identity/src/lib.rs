//! Ed25519 principal keys and signed review attestations.

use ed25519_dalek::pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use pkcs8::LineEnding;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use zeroize::Zeroizing;

pub const REVIEW_ATTESTATION_SCHEMA: &str = "goodtime-spec/review-attestation/v1";
pub const WORK_LEASE_SCHEMA: &str = "goodtime-spec/work-lease/v1";
pub const WORK_LEASE_USE_SCHEMA: &str = "goodtime-spec/work-lease-use/v1";
pub const AUTHORITY_ROTATION_SCHEMA: &str = "goodtime-spec/authority-rotation/v1";
pub const WORKER_GRANT_SCHEMA: &str = "goodtime-spec/worker-grant/v1";
pub const WORKER_RECEIPT_SCHEMA: &str = "goodtime-spec/worker-receipt/v1";
pub const CHECKPOINT_SCHEMA: &str = "goodtime-spec/checkpoint/v1";
pub const CHECKPOINT_WITNESS_SCHEMA: &str = "goodtime-spec/checkpoint-witness/v1";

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

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Crypto(String),
    #[error("{0}")]
    Encoding(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewClaim {
    pub principal: String,
    pub node: String,
    pub round: u32,
    pub verdict: String,
    pub report_sha256: String,
    pub tree_sha256: String,
    pub issued_at: String,
}

impl ReviewClaim {
    pub fn validate_for(
        &self,
        node: &str,
        round: u32,
        verdict: &str,
        report_sha256: &str,
        tree_sha256: &str,
    ) -> Result<(), IdentityError> {
        if self.node != node
            || self.round != round
            || self.verdict != verdict
            || self.report_sha256 != report_sha256
            || self.tree_sha256 != tree_sha256
        {
            return Err(IdentityError::Invalid(
                "review claim does not match the node, round, verdict, report, or tree".into(),
            ));
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), IdentityError> {
        if self.principal.trim().is_empty()
            || self.node.trim().is_empty()
            || self.report_sha256.trim().is_empty()
            || self.tree_sha256.trim().is_empty()
            || self.issued_at.trim().is_empty()
        {
            return Err(IdentityError::Invalid(
                "review claim fields must not be empty".into(),
            ));
        }
        if !matches!(self.verdict.as_str(), "pass" | "fail") {
            return Err(IdentityError::Invalid(
                "review verdict must be pass or fail".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewAttestation {
    pub schema: String,
    pub claim: ReviewClaim,
    pub public_key: String,
    pub signature: String,
}

#[derive(Serialize)]
struct SignedReview<'a> {
    schema: &'a str,
    claim: &'a ReviewClaim,
    public_key: &'a str,
}

pub struct KeyMaterial {
    pub private_pem: Zeroizing<String>,
    pub public_pem: String,
}

impl fmt::Debug for KeyMaterial {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KeyMaterial")
            .field("private_pem", &"[redacted]")
            .field("public_pem", &self.public_pem)
            .finish()
    }
}

pub fn generate_keys() -> Result<KeyMaterial, IdentityError> {
    let mut bytes = [0_u8; 32];
    getrandom::getrandom(&mut bytes)
        .map_err(|error| IdentityError::Crypto(format!("entropy: {error}")))?;
    let signing = SigningKey::from_bytes(&bytes);
    bytes.fill(0);
    let private_pem = signing
        .to_pkcs8_pem(LineEnding::LF)
        .map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let public_pem = signing
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .map_err(|error| IdentityError::Encoding(error.to_string()))?;
    Ok(KeyMaterial {
        private_pem,
        public_pem,
    })
}

pub fn signing_key_from_pem(pem: &str) -> Result<SigningKey, IdentityError> {
    SigningKey::from_pkcs8_pem(pem)
        .map_err(|error| IdentityError::Encoding(format!("invalid PKCS#8 key: {error}")))
}

pub fn verifying_key_from_pem(pem: &str) -> Result<VerifyingKey, IdentityError> {
    VerifyingKey::from_public_key_pem(pem)
        .map_err(|error| IdentityError::Encoding(format!("invalid SPKI key: {error}")))
}

pub fn public_key_pem(key: &VerifyingKey) -> Result<String, IdentityError> {
    key.to_public_key_pem(LineEnding::LF)
        .map_err(|error| IdentityError::Encoding(error.to_string()))
}

pub fn sign_review(
    signing_key: &SigningKey,
    claim: ReviewClaim,
) -> Result<ReviewAttestation, IdentityError> {
    claim.validate()?;
    let public_key = signing_key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let signed = SignedReview {
        schema: REVIEW_ATTESTATION_SCHEMA,
        claim: &claim,
        public_key: &public_key,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let signature = signing_key.sign(&payload);
    Ok(ReviewAttestation {
        schema: REVIEW_ATTESTATION_SCHEMA.into(),
        claim,
        public_key,
        signature: hex_encode(&signature.to_bytes()),
    })
}

pub fn verify_review(attestation: &ReviewAttestation) -> Result<(), IdentityError> {
    if attestation.schema != REVIEW_ATTESTATION_SCHEMA {
        return Err(IdentityError::Invalid(
            "unsupported review attestation schema".into(),
        ));
    }
    attestation.claim.validate()?;
    let verifying = verifying_key_from_pem(&attestation.public_key)?;
    let signed = SignedReview {
        schema: REVIEW_ATTESTATION_SCHEMA,
        claim: &attestation.claim,
        public_key: &attestation.public_key,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let bytes = hex_decode(&attestation.signature)?;
    let array: [u8; 64] = bytes
        .as_slice()
        .try_into()
        .map_err(|_| IdentityError::Invalid("review signature length".into()))?;
    let signature = Signature::from_bytes(&array);
    verifying
        .verify_strict(&payload, &signature)
        .map_err(|error| IdentityError::Crypto(format!("review signature invalid: {error}")))
}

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerReceiptClaim {
    pub request_id: u64,
    pub run_id: String,
    pub node: Option<String>,
    pub action: String,
    pub output_sha256: String,
    pub tree_sha256: Option<String>,
    pub grant_id: Option<String>,
    pub issued_at: String,
    pub worker_public_key: String,
}

impl WorkerReceiptClaim {
    pub fn validate(&self) -> Result<(), IdentityError> {
        if self.run_id.trim().is_empty()
            || self.output_sha256.trim().is_empty()
            || self.issued_at.trim().is_empty()
        {
            return Err(IdentityError::Invalid(
                "worker receipt fields must not be empty".into(),
            ));
        }
        if !matches!(self.action.as_str(), "test" | "command") {
            return Err(IdentityError::Invalid(
                "worker receipt action must be test or command".into(),
            ));
        }
        if self
            .node
            .as_deref()
            .is_some_and(|node| node.trim().is_empty())
            || self
                .tree_sha256
                .as_deref()
                .is_some_and(|tree| tree.trim().is_empty())
        {
            return Err(IdentityError::Invalid(
                "worker receipt scope fields must not be empty".into(),
            ));
        }
        verifying_key_from_pem(&self.worker_public_key)?;
        parse_time(&self.issued_at)?;
        Ok(())
    }

    pub fn assert_binding(
        &self,
        run_id: &str,
        node: Option<&str>,
        action: &str,
        output_sha256: &str,
        tree_sha256: Option<&str>,
    ) -> Result<(), IdentityError> {
        if self.run_id != run_id
            || self.node.as_deref() != node
            || self.action != action
            || self.output_sha256 != output_sha256
            || self.tree_sha256.as_deref() != tree_sha256
        {
            return Err(IdentityError::Invalid(
                "worker receipt does not match the evidence".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerReceipt {
    pub schema: String,
    pub claim: WorkerReceiptClaim,
    pub signature: String,
}

#[derive(Serialize)]
struct SignedWorkerReceipt<'a> {
    schema: &'a str,
    claim: &'a WorkerReceiptClaim,
}

pub fn sign_worker_receipt(
    worker_key: &SigningKey,
    claim: WorkerReceiptClaim,
) -> Result<WorkerReceipt, IdentityError> {
    claim.validate()?;
    if verifying_key_from_pem(&claim.worker_public_key)? != worker_key.verifying_key() {
        return Err(IdentityError::Invalid(
            "worker receipt key does not match the signing key".into(),
        ));
    }
    let signed = SignedWorkerReceipt {
        schema: WORKER_RECEIPT_SCHEMA,
        claim: &claim,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let signature = worker_key.sign(&payload);
    Ok(WorkerReceipt {
        schema: WORKER_RECEIPT_SCHEMA.into(),
        claim,
        signature: hex_encode(&signature.to_bytes()),
    })
}

pub fn verify_worker_receipt(receipt: &WorkerReceipt) -> Result<(), IdentityError> {
    if receipt.schema != WORKER_RECEIPT_SCHEMA {
        return Err(IdentityError::Invalid(
            "unsupported worker receipt schema".into(),
        ));
    }
    receipt.claim.validate()?;
    let verifying = verifying_key_from_pem(&receipt.claim.worker_public_key)?;
    let signed = SignedWorkerReceipt {
        schema: WORKER_RECEIPT_SCHEMA,
        claim: &receipt.claim,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    verify_signature(&verifying, &payload, &receipt.signature, "worker receipt")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerGrantClaim {
    pub grant_id: String,
    pub principal: String,
    pub actions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    pub worker_public_key: String,
    pub issued_at: String,
    pub expires_at: String,
    pub issuer: String,
}

impl WorkerGrantClaim {
    pub fn validate(&self) -> Result<(), IdentityError> {
        if self.grant_id.trim().is_empty()
            || self.principal.trim().is_empty()
            || self.issuer.trim().is_empty()
        {
            return Err(IdentityError::Invalid(
                "worker grant fields must not be empty".into(),
            ));
        }
        if self.actions.is_empty() {
            return Err(IdentityError::Invalid(
                "worker grant must allow at least one action".into(),
            ));
        }
        if self
            .run_id
            .as_deref()
            .is_some_and(|id| id.trim().is_empty())
            || self
                .node
                .as_deref()
                .is_some_and(|node| node.trim().is_empty())
        {
            return Err(IdentityError::Invalid(
                "worker grant scope fields must not be empty".into(),
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for action in &self.actions {
            if !matches!(action.as_str(), "test" | "command") {
                return Err(IdentityError::Invalid(format!(
                    "unsupported worker action {action}"
                )));
            }
            if !seen.insert(action) {
                return Err(IdentityError::Invalid(format!(
                    "duplicate worker action {action}"
                )));
            }
        }
        verifying_key_from_pem(&self.worker_public_key)?;
        let issued = parse_time(&self.issued_at)?;
        let expires = parse_time(&self.expires_at)?;
        if expires <= issued {
            return Err(IdentityError::Invalid(
                "worker grant expires_at must be after issued_at".into(),
            ));
        }
        Ok(())
    }

    pub fn assert_active_at(&self, at: &str) -> Result<(), IdentityError> {
        let at = parse_time(at)?;
        let issued = parse_time(&self.issued_at)?;
        let expires = parse_time(&self.expires_at)?;
        if at < issued || at > expires {
            return Err(IdentityError::Invalid(
                "worker grant is not active at the requested time".into(),
            ));
        }
        Ok(())
    }

    pub fn assert_action(&self, action: &str) -> Result<(), IdentityError> {
        if !self.actions.iter().any(|allowed| allowed == action) {
            return Err(IdentityError::Invalid(format!(
                "worker grant does not allow {action}"
            )));
        }
        Ok(())
    }

    pub fn assert_scope(
        &self,
        run_id: Option<&str>,
        node: Option<&str>,
    ) -> Result<(), IdentityError> {
        if self.run_id.as_deref().is_some_and(|id| Some(id) != run_id) {
            return Err(IdentityError::Invalid(
                "worker grant is scoped to another run".into(),
            ));
        }
        if self
            .node
            .as_deref()
            .is_some_and(|scope| Some(scope) != node)
        {
            return Err(IdentityError::Invalid(
                "worker grant is scoped to another node".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerGrant {
    pub schema: String,
    pub claim: WorkerGrantClaim,
    pub issuer_public_key: String,
    pub signature: String,
}

#[derive(Serialize)]
struct SignedWorkerGrant<'a> {
    schema: &'a str,
    claim: &'a WorkerGrantClaim,
    issuer_public_key: &'a str,
}

pub fn sign_worker_grant(
    issuer_key: &SigningKey,
    claim: WorkerGrantClaim,
) -> Result<WorkerGrant, IdentityError> {
    claim.validate()?;
    let issuer_public_key = public_key_pem(&issuer_key.verifying_key())?;
    let signed = SignedWorkerGrant {
        schema: WORKER_GRANT_SCHEMA,
        claim: &claim,
        issuer_public_key: &issuer_public_key,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let signature = issuer_key.sign(&payload);
    Ok(WorkerGrant {
        schema: WORKER_GRANT_SCHEMA.into(),
        claim,
        issuer_public_key,
        signature: hex_encode(&signature.to_bytes()),
    })
}

pub fn verify_worker_grant_trusted(
    grant: &WorkerGrant,
    trusted_issuers: &[ed25519_dalek::VerifyingKey],
) -> Result<(), IdentityError> {
    verify_worker_grant(grant)?;
    let issuer = verifying_key_from_pem(&grant.issuer_public_key)?;
    if trusted_issuers.contains(&issuer) {
        Ok(())
    } else {
        Err(IdentityError::Invalid(
            "worker grant issuer is not trusted".into(),
        ))
    }
}

pub fn verify_worker_grant(grant: &WorkerGrant) -> Result<(), IdentityError> {
    if grant.schema != WORKER_GRANT_SCHEMA {
        return Err(IdentityError::Invalid(
            "unsupported worker grant schema".into(),
        ));
    }
    grant.claim.validate()?;
    let verifying = verifying_key_from_pem(&grant.issuer_public_key)?;
    let signed = SignedWorkerGrant {
        schema: WORKER_GRANT_SCHEMA,
        claim: &grant.claim,
        issuer_public_key: &grant.issuer_public_key,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    verify_signature(&verifying, &payload, &grant.signature, "worker grant")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkLeaseClaim {
    pub lease_id: String,
    pub run_id: String,
    pub node: String,
    pub round: u32,
    pub tree_sha256: String,
    pub worker: String,
    pub worker_session: String,
    pub role: String,
    pub worker_public_key: String,
    pub actions: Vec<String>,
    pub issued_at: String,
    pub expires_at: String,
    pub issuer: String,
}

impl WorkLeaseClaim {
    pub fn validate(&self) -> Result<(), IdentityError> {
        if self.lease_id.trim().is_empty()
            || self.run_id.trim().is_empty()
            || self.node.trim().is_empty()
            || self.tree_sha256.trim().is_empty()
            || self.worker.trim().is_empty()
            || self.worker_session.trim().is_empty()
            || self.role.trim().is_empty()
            || self.issuer.trim().is_empty()
        {
            return Err(IdentityError::Invalid(
                "work lease fields must not be empty".into(),
            ));
        }
        if self.actions.is_empty() {
            return Err(IdentityError::Invalid(
                "work lease must allow at least one action".into(),
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for action in &self.actions {
            if !matches!(action.as_str(), "start" | "produce") {
                return Err(IdentityError::Invalid(format!(
                    "unsupported work lease action {action}"
                )));
            }
            if !seen.insert(action) {
                return Err(IdentityError::Invalid(format!(
                    "duplicate work lease action {action}"
                )));
            }
        }
        verifying_key_from_pem(&self.worker_public_key)?;
        let issued = parse_time(&self.issued_at)?;
        let expires = parse_time(&self.expires_at)?;
        if expires <= issued {
            return Err(IdentityError::Invalid(
                "work lease expires_at must be after issued_at".into(),
            ));
        }
        Ok(())
    }

    pub fn assert_binding(
        &self,
        run_id: &str,
        node: &str,
        round: u32,
        session: &str,
        role: &str,
        action: &str,
    ) -> Result<(), IdentityError> {
        if self.run_id != run_id
            || self.node != node
            || self.round != round
            || self.worker_session != session
            || self.role != role
            || !self.actions.iter().any(|allowed| allowed == action)
        {
            return Err(IdentityError::Invalid(
                "work lease does not match the run, node, round, session, role, or action".into(),
            ));
        }
        Ok(())
    }

    pub fn assert_tree(&self, tree_sha256: &str) -> Result<(), IdentityError> {
        if self.tree_sha256 != tree_sha256 {
            return Err(IdentityError::Invalid(
                "work lease does not match the current tree".into(),
            ));
        }
        Ok(())
    }

    pub fn assert_active_at(&self, at: &str) -> Result<(), IdentityError> {
        let at = parse_time(at)?;
        let issued = parse_time(&self.issued_at)?;
        let expires = parse_time(&self.expires_at)?;
        if at < issued || at > expires {
            return Err(IdentityError::Invalid(
                "work lease is not active at the requested time".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkLease {
    pub schema: String,
    pub claim: WorkLeaseClaim,
    pub issuer_public_key: String,
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkLeaseUse {
    pub schema: String,
    pub lease_sha256: String,
    pub node: String,
    pub round: u32,
    pub tree_sha256: String,
    pub used_at: String,
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkLeaseExecution {
    pub lease: WorkLease,
    pub proof: WorkLeaseUse,
}

#[derive(Serialize)]
struct SignedWorkLease<'a> {
    schema: &'a str,
    claim: &'a WorkLeaseClaim,
    issuer_public_key: &'a str,
}

#[derive(Serialize)]
struct SignedWorkLeaseUse<'a> {
    schema: &'a str,
    lease_sha256: &'a str,
    node: &'a str,
    round: u32,
    tree_sha256: &'a str,
    used_at: &'a str,
}

pub fn sign_work_lease(
    issuer_key: &SigningKey,
    claim: WorkLeaseClaim,
) -> Result<WorkLease, IdentityError> {
    claim.validate()?;
    let issuer_public_key = issuer_key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let signed = SignedWorkLease {
        schema: WORK_LEASE_SCHEMA,
        claim: &claim,
        issuer_public_key: &issuer_public_key,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let signature = issuer_key.sign(&payload);
    Ok(WorkLease {
        schema: WORK_LEASE_SCHEMA.into(),
        claim,
        issuer_public_key,
        signature: hex_encode(&signature.to_bytes()),
    })
}

pub fn verify_work_lease(lease: &WorkLease) -> Result<(), IdentityError> {
    if lease.schema != WORK_LEASE_SCHEMA {
        return Err(IdentityError::Invalid(
            "unsupported work lease schema".into(),
        ));
    }
    lease.claim.validate()?;
    let verifying = verifying_key_from_pem(&lease.issuer_public_key)?;
    let signed = SignedWorkLease {
        schema: WORK_LEASE_SCHEMA,
        claim: &lease.claim,
        issuer_public_key: &lease.issuer_public_key,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    verify_signature(&verifying, &payload, &lease.signature, "work lease")
}

pub fn work_lease_sha256(lease: &WorkLease) -> Result<String, IdentityError> {
    let bytes =
        serde_json::to_vec(lease).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

pub fn sign_work_lease_use(
    worker_key: &SigningKey,
    lease: &WorkLease,
    used_at: &str,
) -> Result<WorkLeaseUse, IdentityError> {
    verify_work_lease(lease)?;
    let expected = verifying_key_from_pem(&lease.claim.worker_public_key)?;
    if expected != worker_key.verifying_key() {
        return Err(IdentityError::Invalid(
            "work lease worker key does not match the signing key".into(),
        ));
    }
    lease.claim.assert_active_at(used_at)?;
    let lease_sha256 = work_lease_sha256(lease)?;
    let signed = SignedWorkLeaseUse {
        schema: WORK_LEASE_USE_SCHEMA,
        lease_sha256: &lease_sha256,
        node: &lease.claim.node,
        round: lease.claim.round,
        tree_sha256: &lease.claim.tree_sha256,
        used_at,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    let signature = worker_key.sign(&payload);
    Ok(WorkLeaseUse {
        schema: WORK_LEASE_USE_SCHEMA.into(),
        lease_sha256,
        node: lease.claim.node.clone(),
        round: lease.claim.round,
        tree_sha256: lease.claim.tree_sha256.clone(),
        used_at: used_at.into(),
        signature: hex_encode(&signature.to_bytes()),
    })
}

pub fn verify_work_lease_use(lease: &WorkLease, proof: &WorkLeaseUse) -> Result<(), IdentityError> {
    verify_work_lease(lease)?;
    if proof.schema != WORK_LEASE_USE_SCHEMA {
        return Err(IdentityError::Invalid(
            "unsupported work lease use schema".into(),
        ));
    }
    let expected_hash = work_lease_sha256(lease)?;
    if proof.lease_sha256 != expected_hash
        || proof.node != lease.claim.node
        || proof.round != lease.claim.round
        || proof.tree_sha256 != lease.claim.tree_sha256
    {
        return Err(IdentityError::Invalid(
            "work lease use does not match the lease".into(),
        ));
    }
    lease.claim.assert_active_at(&proof.used_at)?;
    let verifying = verifying_key_from_pem(&lease.claim.worker_public_key)?;
    let signed = SignedWorkLeaseUse {
        schema: WORK_LEASE_USE_SCHEMA,
        lease_sha256: &proof.lease_sha256,
        node: &proof.node,
        round: proof.round,
        tree_sha256: &proof.tree_sha256,
        used_at: &proof.used_at,
    };
    let payload =
        serde_json::to_vec(&signed).map_err(|error| IdentityError::Encoding(error.to_string()))?;
    verify_signature(&verifying, &payload, &proof.signature, "work lease use")
}

fn verify_signature(
    verifying: &VerifyingKey,
    payload: &[u8],
    signature: &str,
    label: &str,
) -> Result<(), IdentityError> {
    let bytes = hex_decode(signature)?;
    let array: [u8; 64] = bytes
        .as_slice()
        .try_into()
        .map_err(|_| IdentityError::Invalid(format!("{label} signature length")))?;
    let signature = Signature::from_bytes(&array);
    verifying
        .verify_strict(payload, &signature)
        .map_err(|error| IdentityError::Crypto(format!("{label} signature invalid: {error}")))
}

fn parse_time(text: &str) -> Result<OffsetDateTime, IdentityError> {
    OffsetDateTime::parse(text, &Rfc3339)
        .map_err(|error| IdentityError::Invalid(format!("invalid RFC3339 time {text}: {error}")))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn hex_decode(text: &str) -> Result<Vec<u8>, IdentityError> {
    if text.len() % 2 != 0 {
        return Err(IdentityError::Invalid("invalid hex signature".into()));
    }
    let bytes = text.as_bytes();
    let mut output = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let high = hex_nibble(pair[0])?;
        let low = hex_nibble(pair[1])?;
        output.push((high << 4) | low);
    }
    Ok(output)
}

fn hex_nibble(byte: u8) -> Result<u8, IdentityError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(IdentityError::Invalid("invalid hex signature".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim() -> ReviewClaim {
        ReviewClaim {
            principal: "reviewer@example".into(),
            node: "N-001".into(),
            round: 1,
            verdict: "pass".into(),
            report_sha256: "0".repeat(64),
            tree_sha256: "1".repeat(64),
            issued_at: "2026-12-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn signed_review_verifies_and_tampering_fails() {
        let keys = generate_keys().unwrap();
        let signing = signing_key_from_pem(&keys.private_pem).unwrap();
        let attestation = sign_review(&signing, claim()).unwrap();
        verify_review(&attestation).unwrap();

        let mut tampered = attestation.clone();
        tampered.claim.tree_sha256 = "2".repeat(64);
        assert!(verify_review(&tampered).is_err());

        let mut bad_signature = attestation.clone();
        bad_signature.signature = "00".repeat(64);
        assert!(verify_review(&bad_signature).is_err());
    }

    fn work_lease_claim(worker_public_key: String) -> WorkLeaseClaim {
        WorkLeaseClaim {
            lease_id: "lease-1".into(),
            run_id: "001-demo".into(),
            node: "N-001".into(),
            round: 1,
            tree_sha256: "1".repeat(64),
            worker: "worker@example".into(),
            worker_session: "worker-1".into(),
            role: "object".into(),
            worker_public_key,
            actions: vec!["start".into(), "produce".into()],
            issued_at: "2026-12-01T00:00:00Z".into(),
            expires_at: "2026-12-02T00:00:00Z".into(),
            issuer: "authority@example".into(),
        }
    }

    #[test]
    fn work_lease_binds_issuer_worker_and_tree() {
        let issuer = generate_keys().unwrap();
        let worker = generate_keys().unwrap();
        let issuer_key = signing_key_from_pem(&issuer.private_pem).unwrap();
        let worker_key = signing_key_from_pem(&worker.private_pem).unwrap();
        let lease =
            sign_work_lease(&issuer_key, work_lease_claim(worker.public_pem.clone())).unwrap();
        verify_work_lease(&lease).unwrap();
        lease
            .claim
            .assert_binding("001-demo", "N-001", 1, "worker-1", "object", "start")
            .unwrap();
        lease.claim.assert_tree(&"1".repeat(64)).unwrap();
        lease
            .claim
            .assert_active_at("2026-12-01T12:00:00Z")
            .unwrap();

        let proof = sign_work_lease_use(&worker_key, &lease, "2026-12-01T12:00:00Z").unwrap();
        verify_work_lease_use(&lease, &proof).unwrap();

        let mut tampered = lease.clone();
        tampered.claim.tree_sha256 = "2".repeat(64);
        assert!(verify_work_lease(&tampered).is_err());

        let mut tampered_proof = proof.clone();
        tampered_proof.tree_sha256 = "2".repeat(64);
        assert!(verify_work_lease_use(&lease, &tampered_proof).is_err());

        let error = sign_work_lease_use(&issuer_key, &lease, "2026-12-01T12:00:00Z").unwrap_err();
        assert!(error.to_string().contains("worker key"));
    }

    #[test]
    fn work_lease_use_rejects_expired_or_mismatched_leases() {
        let issuer = generate_keys().unwrap();
        let worker = generate_keys().unwrap();
        let issuer_key = signing_key_from_pem(&issuer.private_pem).unwrap();
        let worker_key = signing_key_from_pem(&worker.private_pem).unwrap();
        let lease = sign_work_lease(&issuer_key, work_lease_claim(worker.public_pem)).unwrap();
        assert!(sign_work_lease_use(&worker_key, &lease, "2026-12-03T00:00:00Z").is_err());
        let proof = sign_work_lease_use(&worker_key, &lease, "2026-12-01T12:00:00Z").unwrap();
        let error = lease
            .claim
            .assert_binding("001-demo", "N-001", 1, "worker-2", "object", "start")
            .unwrap_err();
        assert!(error.to_string().contains("does not match"));
        assert!(
            lease
                .claim
                .assert_binding("001-demo", "N-001", 1, "worker-1", "object", "produce")
                .is_ok()
        );
        assert!(verify_work_lease_use(&lease, &proof).is_ok());
    }

    #[test]
    fn authority_rotation_chains_previous_and_next_keys() {
        let previous = generate_keys().unwrap();
        let next = generate_keys().unwrap();
        let previous_key = signing_key_from_pem(&previous.private_pem).unwrap();
        let rotation = sign_authority_rotation(
            &previous_key,
            "001-demo",
            &next.public_pem,
            "2026-12-01T00:00:00Z",
        )
        .unwrap();
        verify_authority_rotation(&rotation).unwrap();

        let mut tampered = rotation.clone();
        tampered.next_public_key = generate_keys().unwrap().public_pem;
        assert!(verify_authority_rotation(&tampered).is_err());
        assert!(
            sign_authority_rotation(
                &previous_key,
                "001-demo",
                &previous.public_pem,
                "2026-12-01T00:00:00Z",
            )
            .is_err()
        );
        assert!(verify_authority_rotation(&rotation).is_ok());
    }

    #[test]
    fn worker_grant_binds_principal_key_and_expiry() {
        let issuer = generate_keys().unwrap();
        let worker = generate_keys().unwrap();
        let issuer_key = signing_key_from_pem(&issuer.private_pem).unwrap();
        let claim = WorkerGrantClaim {
            grant_id: "grant-1".into(),
            principal: "worker@example".into(),
            actions: vec!["test".into(), "command".into()],
            run_id: None,
            node: None,
            worker_public_key: worker.public_pem.clone(),
            issued_at: "2026-12-01T00:00:00Z".into(),
            expires_at: "2026-12-02T00:00:00Z".into(),
            issuer: "authority@example".into(),
        };
        let grant = sign_worker_grant(&issuer_key, claim).unwrap();
        verify_worker_grant(&grant).unwrap();
        grant
            .claim
            .assert_active_at("2026-12-01T12:00:00Z")
            .unwrap();
        assert!(
            grant
                .claim
                .assert_active_at("2026-12-03T00:00:00Z")
                .is_err()
        );
        let mut tampered = grant.clone();
        tampered.claim.worker_public_key = generate_keys().unwrap().public_pem;
        assert!(verify_worker_grant(&tampered).is_err());
    }

    #[test]
    fn worker_grant_issuer_must_be_trusted() {
        let issuer = generate_keys().unwrap();
        let worker = generate_keys().unwrap();
        let issuer_key = signing_key_from_pem(&issuer.private_pem).unwrap();
        let grant = sign_worker_grant(
            &issuer_key,
            WorkerGrantClaim {
                grant_id: "grant-trusted".into(),
                principal: "worker@example".into(),
                actions: vec!["command".into()],
                run_id: None,
                node: None,
                worker_public_key: worker.public_pem.clone(),
                issued_at: "2026-12-01T00:00:00Z".into(),
                expires_at: "2099-12-01T00:00:00Z".into(),
                issuer: "authority@example".into(),
            },
        )
        .unwrap();
        let trusted = verifying_key_from_pem(&issuer.public_pem).unwrap();
        verify_worker_grant_trusted(&grant, &[trusted]).unwrap();
        let foreign = verifying_key_from_pem(&generate_keys().unwrap().public_pem).unwrap();
        let error = verify_worker_grant_trusted(&grant, &[foreign]).unwrap_err();
        assert!(error.to_string().contains("not trusted"), "{error}");
    }

    #[test]
    fn checkpoint_binds_authority_and_history() {
        let authority = generate_keys().unwrap();
        let key = signing_key_from_pem(&authority.private_pem).unwrap();
        let checkpoint = sign_checkpoint(
            &key,
            CheckpointClaim {
                run_id: "001-demo".into(),
                seq: 7,
                event_head: "a".repeat(64),
                tree_sha256: "b".repeat(64),
                merkle_root: "c".repeat(64),
                authority_public_key: authority.public_pem.clone(),
                issued_at: "2026-12-02T00:00:00Z".into(),
            },
        )
        .unwrap();
        verify_checkpoint(&checkpoint).unwrap();
        let mut tampered = checkpoint.clone();
        tampered.claim.event_head = "d".repeat(64);
        assert!(verify_checkpoint(&tampered).is_err());

        let witness = generate_keys().unwrap();
        let witness_key = signing_key_from_pem(&witness.private_pem).unwrap();
        let hash = checkpoint_sha256(&checkpoint).unwrap();
        let witness = sign_checkpoint_witness(
            &witness_key,
            CheckpointWitnessClaim {
                checkpoint_sha256: hash.clone(),
                principal: "witness-1".into(),
                witness_public_key: witness.public_pem.clone(),
                issued_at: "2026-12-02T00:00:00Z".into(),
            },
        )
        .unwrap();
        verify_checkpoint_witness(&witness).unwrap();
        let mut wrong = witness.clone();
        wrong.claim.checkpoint_sha256 = "e".repeat(64);
        assert!(verify_checkpoint_witness(&wrong).is_err());
    }

    #[test]
    fn worker_receipt_binds_request_and_output() {
        let worker = generate_keys().unwrap();
        let worker_key = signing_key_from_pem(&worker.private_pem).unwrap();
        let claim = WorkerReceiptClaim {
            request_id: 7,
            run_id: "001-demo".into(),
            node: Some("N-001".into()),
            action: "test".into(),
            output_sha256: "1".repeat(64),
            tree_sha256: Some("2".repeat(64)),
            grant_id: Some("grant-1".into()),
            issued_at: "2026-12-02T00:00:00Z".into(),
            worker_public_key: worker.public_pem.clone(),
        };
        let receipt = sign_worker_receipt(&worker_key, claim).unwrap();
        verify_worker_receipt(&receipt).unwrap();
        receipt
            .claim
            .assert_binding(
                "001-demo",
                Some("N-001"),
                "test",
                &"1".repeat(64),
                Some(&"2".repeat(64)),
            )
            .unwrap();
        let mut tampered = receipt.clone();
        tampered.claim.output_sha256 = "3".repeat(64);
        assert!(verify_worker_receipt(&tampered).is_err());
    }

    #[test]
    fn debug_does_not_expose_private_key() {
        let keys = generate_keys().unwrap();
        let rendered = format!("{keys:?}");
        assert!(!rendered.contains("BEGIN PRIVATE KEY"));
    }
}
