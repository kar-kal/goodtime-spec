//! Ed25519 principal keys and signed review attestations.

use ed25519_dalek::pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use pkcs8::LineEnding;
use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::Zeroizing;

pub const REVIEW_ATTESTATION_SCHEMA: &str = "goodtime-spec/review-attestation/v1";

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

    #[test]
    fn debug_does_not_expose_private_key() {
        let keys = generate_keys().unwrap();
        let rendered = format!("{keys:?}");
        assert!(!rendered.contains("BEGIN PRIVATE KEY"));
    }
}
