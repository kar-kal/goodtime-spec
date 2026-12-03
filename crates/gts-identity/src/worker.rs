use super::*;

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
