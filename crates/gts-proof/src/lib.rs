//! Deterministic Merkle snapshots, bundle manifests, and detached signatures.

use ed25519_dalek::pkcs8::{DecodePrivateKey, DecodePublicKey};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use gts_model::EventLog;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const SNAPSHOT_SCHEMA: &str = "goodtime-spec/snapshot/v1";
pub const PROJECTION_VERSION: &str = gts_model::PROJECTION_VERSION;
pub const BUNDLE_SIGNATURE_SCHEMA: &str = "goodtime-spec/bundle-signature/v1";
pub const BUNDLE_SIGNATURE_ALGORITHM: &str = "ed25519";
pub const BUNDLE_SIGNATURE_FILE: &str = "bundle.sig.json";
pub const FILE_SIGNATURE_SCHEMA: &str = "goodtime-spec/file-signature/v1";

pub fn sha256_text(text: &str) -> String {
    sha256_bytes(text.as_bytes())
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn merkle_root(files: &BTreeMap<String, String>) -> String {
    if files.is_empty() {
        return gts_model::sha256_hex(b"");
    }
    let mut level: Vec<String> = files
        .iter()
        .map(|(path, id)| {
            let mut hasher = Sha256::new();
            hasher.update(path.as_bytes());
            hasher.update([0]);
            hasher.update(id.as_bytes());
            hasher.update([0]);
            format!("{:x}", hasher.finalize())
        })
        .collect();
    while level.len() > 1 {
        let mut next = Vec::new();
        for pair in level.chunks(2) {
            let mut hasher = Sha256::new();
            hasher.update(pair[0].as_bytes());
            hasher.update([0]);
            if pair.len() == 2 {
                hasher.update(pair[1].as_bytes());
            } else {
                hasher.update(pair[0].as_bytes());
            }
            next.push(format!("{:x}", hasher.finalize()));
        }
        level = next;
    }
    level.remove(0)
}

pub fn event_head(events: &EventLog) -> Option<String> {
    events.events.last().map(|event| event.hash.clone())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleManifest {
    pub schema: String,
    pub projection_version: String,
    pub run_id: String,
    pub graph_sha256: String,
    pub events_sha256: String,
    pub event_head: Option<String>,
    pub tree_sha256: String,
    pub merkle_root: String,
    pub files: BTreeMap<String, String>,
    pub artifacts: Vec<String>,
}

impl BundleManifest {
    pub fn new(
        run_id: &str,
        run_nexus: &str,
        events_ndjson: &str,
        events: &EventLog,
        tree_sha256: &str,
        files: BTreeMap<String, String>,
        artifacts: Vec<String>,
    ) -> Self {
        Self {
            schema: SNAPSHOT_SCHEMA.into(),
            projection_version: PROJECTION_VERSION.into(),
            run_id: run_id.into(),
            graph_sha256: sha256_text(run_nexus),
            events_sha256: sha256_text(events_ndjson),
            event_head: event_head(events),
            tree_sha256: tree_sha256.into(),
            merkle_root: merkle_root(&files),
            files,
            artifacts,
        }
    }

    /// Canonical signed payload: compact Serde JSON in declaration order.
    pub fn signing_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("bundle manifest serialization is infallible")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleSignature {
    pub schema: String,
    pub algorithm: String,
    pub manifest_sha256: String,
    pub public_key_sha256: String,
    pub signature: String,
}

impl BundleSignature {
    pub fn sign(signing_key: &SigningKey, manifest: &BundleManifest) -> Self {
        let payload = manifest.signing_bytes();
        let signature = signing_key.sign(&payload);
        Self {
            schema: BUNDLE_SIGNATURE_SCHEMA.into(),
            algorithm: BUNDLE_SIGNATURE_ALGORITHM.into(),
            manifest_sha256: sha256_bytes(&payload),
            public_key_sha256: sha256_bytes(signing_key.verifying_key().as_bytes()),
            signature: hex_encode(&signature.to_bytes()),
        }
    }

    pub fn verify_strict(
        &self,
        verifying_key: &VerifyingKey,
        manifest: &BundleManifest,
    ) -> Result<(), String> {
        if self.schema != BUNDLE_SIGNATURE_SCHEMA {
            return Err("unsupported bundle signature schema".into());
        }
        if self.algorithm != BUNDLE_SIGNATURE_ALGORITHM {
            return Err("unsupported bundle signature algorithm".into());
        }
        let payload = manifest.signing_bytes();
        if self.manifest_sha256 != sha256_bytes(&payload) {
            return Err("bundle signature manifest hash mismatch".into());
        }
        if self.public_key_sha256 != sha256_bytes(verifying_key.as_bytes()) {
            return Err("bundle signature public key mismatch".into());
        }
        let bytes = hex_decode(&self.signature)?;
        let signature_array: [u8; 64] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| "invalid bundle signature length".to_string())?;
        let signature = Signature::from_bytes(&signature_array);
        verifying_key
            .verify_strict(&payload, &signature)
            .map_err(|error| format!("bundle signature verification failed: {error}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileSignature {
    pub schema: String,
    pub algorithm: String,
    pub file_sha256: String,
    pub public_key_sha256: String,
    pub signature: String,
}

impl FileSignature {
    pub fn sign(signing_key: &SigningKey, bytes: &[u8]) -> Self {
        let signature = signing_key.sign(bytes);
        Self {
            schema: FILE_SIGNATURE_SCHEMA.into(),
            algorithm: BUNDLE_SIGNATURE_ALGORITHM.into(),
            file_sha256: sha256_bytes(bytes),
            public_key_sha256: sha256_bytes(signing_key.verifying_key().as_bytes()),
            signature: hex_encode(&signature.to_bytes()),
        }
    }

    pub fn verify_strict(&self, verifying_key: &VerifyingKey, bytes: &[u8]) -> Result<(), String> {
        if self.schema != FILE_SIGNATURE_SCHEMA {
            return Err("unsupported file signature schema".into());
        }
        if self.algorithm != BUNDLE_SIGNATURE_ALGORITHM {
            return Err("unsupported file signature algorithm".into());
        }
        if self.file_sha256 != sha256_bytes(bytes) {
            return Err("file signature hash mismatch".into());
        }
        if self.public_key_sha256 != sha256_bytes(verifying_key.as_bytes()) {
            return Err("file signature public key mismatch".into());
        }
        let signature_bytes = hex_decode(&self.signature)?;
        let signature_array: [u8; 64] = signature_bytes
            .as_slice()
            .try_into()
            .map_err(|_| "invalid file signature length".to_string())?;
        let signature = Signature::from_bytes(&signature_array);
        verifying_key
            .verify_strict(bytes, &signature)
            .map_err(|error| format!("file signature verification failed: {error}"))
    }
}

pub fn signing_key_from_pem(pem: &str) -> Result<SigningKey, String> {
    SigningKey::from_pkcs8_pem(pem).map_err(|error| format!("invalid PKCS#8 signing key: {error}"))
}

pub fn verifying_key_from_pem(pem: &str) -> Result<VerifyingKey, String> {
    VerifyingKey::from_public_key_pem(pem)
        .map_err(|error| format!("invalid SPKI public key: {error}"))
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

fn hex_decode(text: &str) -> Result<Vec<u8>, String> {
    if text.len() % 2 != 0 {
        return Err("invalid bundle signature encoding".into());
    }
    let bytes = text.as_bytes();
    let mut output = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let high =
            hex_nibble(pair[0]).ok_or_else(|| "invalid bundle signature encoding".to_string())?;
        let low =
            hex_nibble(pair[1]).ok_or_else(|| "invalid bundle signature encoding".to_string())?;
        output.push((high << 4) | low);
    }
    Ok(output)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merkle_root_is_deterministic_and_order_independent() {
        let mut files = BTreeMap::new();
        files.insert("b.py".into(), "2".into());
        files.insert("a.py".into(), "1".into());
        let first = merkle_root(&files);
        let mut reversed = BTreeMap::new();
        reversed.insert("a.py".into(), "1".into());
        reversed.insert("b.py".into(), "2".into());
        assert_eq!(first, merkle_root(&reversed));
        files.insert("a.py".into(), "changed".into());
        assert_ne!(first, merkle_root(&files));
    }
}
