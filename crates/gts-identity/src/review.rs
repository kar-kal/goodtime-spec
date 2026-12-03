use super::*;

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
