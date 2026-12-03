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

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Crypto(String),
    #[error("{0}")]
    Encoding(String),
}

mod checkpoint;
mod lease;
mod review;
mod rotation;
mod worker;

pub use checkpoint::*;
pub use lease::*;
pub use review::*;
pub use rotation::*;
pub use worker::*;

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
mod tests;
