use super::*;

pub(crate) fn failed_assessment(message: String) -> CheckReport {
    CheckReport {
        projection_version: gts_model::PROJECTION_VERSION.into(),
        ok: false,
        run_status: "invalid".into(),
        tree_sha256: String::new(),
        nodes: Default::default(),
        tests: Vec::new(),
        semantics: Vec::new(),
        failures: vec![RuleVerdict {
            rule: "BUNDLE".into(),
            ok: false,
            detail: message,
        }],
        warnings: Vec::new(),
    }
}

pub(crate) fn resolve(root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

pub(crate) fn read_witness(path: &Path) -> Result<gts_identity::CheckpointWitness, VerifyError> {
    let bytes = read_regular_file(path, 1024 * 1024)?;
    serde_json::from_slice(&bytes)
        .map_err(|error| VerifyError::Invalid(format!("checkpoint witness: {error}")))
}

pub(crate) fn evaluate_witnesses(
    checkpoint: Option<&gts_identity::Checkpoint>,
    witnesses: &[gts_identity::CheckpointWitness],
    threshold: usize,
    problems: &mut Vec<String>,
) -> (Option<bool>, usize) {
    if witnesses.is_empty() && threshold == 0 {
        return (None, 0);
    }
    let Some(checkpoint) = checkpoint else {
        problems.push("checkpoint witnesses require a checkpoint".into());
        return (Some(false), 0);
    };
    if threshold == 0 {
        problems.push("checkpoint witness threshold must be positive".into());
        return (Some(false), 0);
    }
    let expected = match gts_identity::checkpoint_sha256(checkpoint) {
        Ok(expected) => expected,
        Err(error) => {
            problems.push(format!("checkpoint witness hash: {error}"));
            return (Some(false), 0);
        }
    };
    let mut principals = std::collections::BTreeSet::new();
    let mut keys = std::collections::BTreeSet::new();
    let mut count = 0;
    for (index, witness) in witnesses.iter().enumerate() {
        if let Err(error) = gts_identity::verify_checkpoint_witness(witness) {
            problems.push(format!("checkpoint witness {} invalid: {error}", index + 1));
            continue;
        }
        if witness.claim.checkpoint_sha256 != expected {
            problems.push(format!(
                "checkpoint witness {} signs another checkpoint",
                index + 1
            ));
            continue;
        }
        if !principals.insert(witness.claim.principal.clone()) {
            problems.push(format!(
                "checkpoint witness {} repeats principal {}",
                index + 1,
                witness.claim.principal
            ));
            continue;
        }
        if !keys.insert(witness.claim.witness_public_key.clone()) {
            problems.push(format!(
                "checkpoint witness {} repeats a public key",
                index + 1
            ));
            continue;
        }
        count += 1;
    }
    let ok = count >= threshold;
    if !ok {
        problems.push(format!(
            "checkpoint witness quorum failed: {count} valid of {threshold} required"
        ));
    }
    (Some(ok), count)
}

pub(crate) fn read_checkpoint(path: &Path) -> Result<gts_identity::Checkpoint, VerifyError> {
    let bytes = read_regular_file(path, 1024 * 1024)?;
    serde_json::from_slice(&bytes)
        .map_err(|error| VerifyError::Invalid(format!("checkpoint: {error}")))
}

pub(crate) fn verify_checkpoint_for_bundle(
    checkpoint: &gts_identity::Checkpoint,
    graph: &gts_model::RunGraph,
    events: &gts_model::EventLog,
    manifest: &gts_proof::BundleManifest,
    expected_authority: Option<&ed25519_dalek::VerifyingKey>,
) -> Result<(), String> {
    gts_identity::verify_checkpoint(checkpoint).map_err(|error| error.to_string())?;
    if checkpoint.claim.run_id != graph.run.id {
        return Err("checkpoint run does not match bundle".into());
    }
    let event = events
        .events
        .iter()
        .find(|event| event.seq == checkpoint.claim.seq)
        .ok_or_else(|| "checkpoint seq is not present in the bundle".to_string())?;
    if event.hash != checkpoint.claim.event_head {
        return Err("checkpoint event head does not match the bundle".into());
    }
    if let Some(expected) = expected_authority {
        let issuer = gts_identity::verifying_key_from_pem(&checkpoint.claim.authority_public_key)
            .map_err(|error| error.to_string())?;
        if issuer != *expected {
            return Err("checkpoint authority key does not match the trusted key".into());
        }
    }
    let bundle_seq = events.events.last().map(|event| event.seq).unwrap_or(0);
    if bundle_seq == checkpoint.claim.seq {
        if checkpoint.claim.tree_sha256 != manifest.tree_sha256 {
            return Err("checkpoint tree does not match the bundle".into());
        }
        if checkpoint.claim.merkle_root != manifest.merkle_root {
            return Err("checkpoint Merkle root does not match the bundle".into());
        }
    }
    Ok(())
}

pub(crate) fn grant_issuer_trusted(
    keys: &[ed25519_dalek::VerifyingKey],
    rotations: &[gts_identity::AuthorityRotation],
    issuer: &ed25519_dalek::VerifyingKey,
    issued_at: &str,
) -> Result<bool, String> {
    if !keys.contains(issuer) {
        return Ok(false);
    }
    if keys.last() == Some(issuer) {
        return Ok(true);
    }
    let issued = OffsetDateTime::parse(issued_at, &Rfc3339)
        .map_err(|error| format!("worker grant issued_at is invalid: {error}"))?;
    for rotation in rotations {
        let previous = gts_identity::verifying_key_from_pem(&rotation.previous_public_key)
            .map_err(|error| error.to_string())?;
        if previous == *issuer {
            let rotated_at = OffsetDateTime::parse(&rotation.rotated_at, &Rfc3339)
                .map_err(|error| format!("rotation time is invalid: {error}"))?;
            return Ok(issued <= rotated_at);
        }
    }
    Ok(false)
}

pub(crate) fn read_text(path: &Path, limit: u64) -> Result<String, VerifyError> {
    let bytes = read_regular_file(path, limit)?;
    String::from_utf8(bytes).map_err(|error| VerifyError::Invalid(error.to_string()))
}

pub(crate) fn read_regular_file(path: &Path, limit: u64) -> Result<Vec<u8>, VerifyError> {
    let file = open_regular_file_nofollow(path)?;
    let metadata = file
        .metadata()
        .map_err(|error| VerifyError::Io(error.to_string()))?;
    if metadata.len() > limit {
        return Err(VerifyError::Invalid(format!(
            "{} exceeds {limit} bytes",
            path.display()
        )));
    }
    let mut file = file;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| VerifyError::Io(error.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(VerifyError::Invalid(format!(
            "{} exceeds {limit} bytes",
            path.display()
        )));
    }
    Ok(bytes)
}

pub(crate) fn open_regular_file_nofollow(path: &Path) -> Result<std::fs::File, VerifyError> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options
        .open(path)
        .map_err(|error| VerifyError::Io(format!("{}: {error}", path.display())))?;
    let metadata = file
        .metadata()
        .map_err(|error| VerifyError::Io(error.to_string()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(VerifyError::Invalid(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    Ok(file)
}

pub(crate) fn key_inside_bundle(bundle: &Path, key: &Path) -> bool {
    match (std::fs::canonicalize(bundle), std::fs::canonicalize(key)) {
        (Ok(bundle), Ok(key)) => key.starts_with(bundle),
        _ => false,
    }
}

pub(crate) struct ReceiptBinding<'a> {
    pub(crate) run_id: &'a str,
    pub(crate) node: Option<&'a str>,
    pub(crate) action: &'a str,
    pub(crate) output_sha256: &'a str,
    pub(crate) tree_sha256: Option<&'a str>,
    pub(crate) event_seq: u64,
}

pub(crate) fn verify_receipt(
    receipt: &gts_identity::WorkerReceipt,
    binding: ReceiptBinding<'_>,
    grants: &std::collections::BTreeMap<String, (gts_identity::WorkerGrant, u64, Option<u64>)>,
) -> Result<(), String> {
    gts_identity::verify_worker_receipt(receipt).map_err(|error| error.to_string())?;
    receipt
        .claim
        .assert_binding(
            binding.run_id,
            binding.node,
            binding.action,
            binding.output_sha256,
            binding.tree_sha256,
        )
        .map_err(|error| error.to_string())?;
    if let Some(grant_id) = &receipt.claim.grant_id {
        let (grant, enrolled, revoked) = grants
            .get(grant_id)
            .ok_or_else(|| format!("worker grant {grant_id} is missing"))?;
        if *enrolled >= binding.event_seq {
            return Err(format!(
                "worker grant {grant_id} was enrolled after the evidence"
            ));
        }
        if revoked.is_some_and(|revoked| revoked < binding.event_seq) {
            return Err(format!(
                "worker grant {grant_id} was revoked before the evidence"
            ));
        }
        grant
            .claim
            .assert_active_at(&receipt.claim.issued_at)
            .map_err(|error| error.to_string())?;
        grant
            .claim
            .assert_action(binding.action)
            .map_err(|error| error.to_string())?;
        grant
            .claim
            .assert_scope(Some(binding.run_id), binding.node)
            .map_err(|error| error.to_string())?;
        let grant_key = gts_identity::verifying_key_from_pem(&grant.claim.worker_public_key)
            .map_err(|error| error.to_string())?;
        let receipt_key = gts_identity::verifying_key_from_pem(&receipt.claim.worker_public_key)
            .map_err(|error| error.to_string())?;
        if grant_key != receipt_key {
            return Err("worker receipt key does not match its grant".into());
        }
    }
    Ok(())
}

pub(crate) fn authority_issuer_allowed(
    keys: &[ed25519_dalek::VerifyingKey],
    rotations: &[gts_identity::AuthorityRotation],
    issuer: &ed25519_dalek::VerifyingKey,
    issued_at: &str,
) -> Result<bool, String> {
    if keys.last() == Some(issuer) {
        return Ok(true);
    }
    if !keys.contains(issuer) {
        return Ok(false);
    }
    let issued_at = OffsetDateTime::parse(issued_at, &Rfc3339)
        .map_err(|error| format!("invalid lease issued_at: {error}"))?;
    for rotation in rotations {
        let previous = gts_identity::verifying_key_from_pem(&rotation.previous_public_key)
            .map_err(|error| error.to_string())?;
        if previous != *issuer {
            continue;
        }
        let rotated_at = OffsetDateTime::parse(&rotation.rotated_at, &Rfc3339)
            .map_err(|error| format!("invalid rotation time: {error}"))?;
        if issued_at <= rotated_at {
            return Ok(true);
        }
    }
    Ok(false)
}
