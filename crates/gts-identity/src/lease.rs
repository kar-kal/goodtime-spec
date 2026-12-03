use super::*;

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
