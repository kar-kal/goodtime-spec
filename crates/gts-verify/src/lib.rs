//! Standalone verification plane. No store, no workflow runtime, no live workspace.

use gts_artifact::ArtifactStore;
use gts_evidence::RuleVerdict;
use gts_evidence::{CheckReport, assess_with_tree};
use gts_proof::BundleManifest;
use serde::Serialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub mod archive;

const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SIGNATURE_BYTES: u64 = 64 * 1024;
const MAX_STATE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_KEY_BYTES: u64 = 1024 * 1024;

mod support;
use support::*;

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Store(#[from] gts_store::StoreError),
    #[error("{0}")]
    Nexus(#[from] gts_nexus::NexusError),
    #[error("{0}")]
    Evidence(#[from] gts_evidence::EvidenceError),
    #[error("{0}")]
    Proof(#[from] gts_model::ModelError),
    #[error("{0}")]
    Identity(#[from] gts_identity::IdentityError),
}

#[derive(Debug, Clone, Serialize)]
pub struct BundleVerification {
    pub ok: bool,
    pub manifest_ok: bool,
    pub delivery_ok: bool,
    pub signature_ok: Option<bool>,
    pub authority_ok: Option<bool>,
    pub checkpoint_ok: Option<bool>,
    pub witness_ok: Option<bool>,
    pub witness_count: usize,
    pub run_id: Option<String>,
    pub graph_sha256: Option<String>,
    pub events_sha256: Option<String>,
    pub artifacts: Vec<String>,
    pub merkle_root: String,
    pub event_head: Option<String>,
    pub problems: Vec<String>,
    pub assessment: CheckReport,
}

pub struct Verifier {
    root: PathBuf,
}

impl Verifier {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn verify(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
    ) -> Result<BundleVerification, VerifyError> {
        self.verify_internal_public(bundle, public_key, None, None, None, &[], 0)
    }

    pub fn verify_trusted(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
        authority_key: &Path,
    ) -> Result<BundleVerification, VerifyError> {
        self.verify_internal_public(bundle, public_key, Some(authority_key), None, None, &[], 0)
    }

    pub fn verify_with_checkpoint(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
        checkpoint: &Path,
    ) -> Result<BundleVerification, VerifyError> {
        self.verify_internal_public(bundle, public_key, None, None, Some(checkpoint), &[], 0)
    }

    pub fn verify_trusted_with_checkpoint(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
        authority_key: &Path,
        checkpoint: &Path,
    ) -> Result<BundleVerification, VerifyError> {
        self.verify_internal_public(
            bundle,
            public_key,
            Some(authority_key),
            None,
            Some(checkpoint),
            &[],
            0,
        )
    }

    pub fn verify_with_witnesses(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
        checkpoint: &Path,
        witnesses: &[PathBuf],
        threshold: usize,
    ) -> Result<BundleVerification, VerifyError> {
        self.verify_internal_public(
            bundle,
            public_key,
            None,
            None,
            Some(checkpoint),
            witnesses,
            threshold,
        )
    }

    pub fn verify_trusted_with_witnesses(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
        authority_key: &Path,
        checkpoint: &Path,
        witnesses: &[PathBuf],
        threshold: usize,
    ) -> Result<BundleVerification, VerifyError> {
        self.verify_internal_public(
            bundle,
            public_key,
            Some(authority_key),
            None,
            Some(checkpoint),
            witnesses,
            threshold,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn verify_internal_public(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
        authority_key: Option<&Path>,
        manifest_bytes: Option<&[u8]>,
        checkpoint: Option<&Path>,
        witnesses: &[PathBuf],
        threshold: usize,
    ) -> Result<BundleVerification, VerifyError> {
        let bundle = resolve(&self.root, bundle);
        let public_key = public_key.map(|path| resolve(&self.root, path));
        let authority_key = authority_key.map(|path| resolve(&self.root, path));
        let checkpoint = match checkpoint {
            Some(path) => Some(read_checkpoint(&resolve(&self.root, path))?),
            None => None,
        };
        let witnesses = witnesses
            .iter()
            .map(|path| read_witness(&resolve(&self.root, path)))
            .collect::<Result<Vec<_>, _>>()?;
        if bundle.is_file() {
            if manifest_bytes.is_some() {
                return Err(VerifyError::Invalid(
                    "verify_with_manifest requires an extracted directory bundle".into(),
                ));
            }
            let temp = tempfile::tempdir()
                .map_err(|error| VerifyError::Io(format!("bundle extraction: {error}")))?;
            archive::extract_archive(&bundle, temp.path()).map_err(VerifyError::Io)?;
            let manifest_bytes =
                read_regular_file(&temp.path().join("manifest.json"), MAX_MANIFEST_BYTES)?;
            return self.verify_internal(
                temp.path(),
                public_key.as_deref(),
                authority_key.as_deref(),
                &manifest_bytes,
                checkpoint.as_ref(),
                &witnesses,
                threshold,
            );
        }
        let manifest_bytes = match manifest_bytes {
            Some(bytes) => bytes,
            None => &read_regular_file(&bundle.join("manifest.json"), MAX_MANIFEST_BYTES)?,
        };
        self.verify_internal(
            &bundle,
            public_key.as_deref(),
            authority_key.as_deref(),
            manifest_bytes,
            checkpoint.as_ref(),
            &witnesses,
            threshold,
        )
    }

    pub fn verify_with_manifest(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
        manifest_bytes: &[u8],
    ) -> Result<BundleVerification, VerifyError> {
        self.verify_internal_public(bundle, public_key, None, Some(manifest_bytes), None, &[], 0)
    }

    #[allow(clippy::too_many_arguments)]
    fn verify_internal(
        &self,
        bundle: &Path,
        public_key: Option<&Path>,
        authority_key: Option<&Path>,
        manifest_bytes: &[u8],
        checkpoint: Option<&gts_identity::Checkpoint>,
        witnesses: &[gts_identity::CheckpointWitness],
        threshold: usize,
    ) -> Result<BundleVerification, VerifyError> {
        let manifest: BundleManifest = serde_json::from_slice(manifest_bytes)?;
        let expected_authority = match authority_key {
            Some(path) => {
                let bytes = read_regular_file(path, MAX_KEY_BYTES)?;
                let text = std::str::from_utf8(&bytes)
                    .map_err(|error| VerifyError::Invalid(error.to_string()))?;
                Some(gts_identity::verifying_key_from_pem(text)?)
            }
            None => None,
        };
        let mut authority_ok = expected_authority.as_ref().map(|_| true);
        let mut problems = Vec::new();
        if manifest.schema != gts_proof::SNAPSHOT_SCHEMA {
            problems.push("unsupported bundle schema".into());
        }
        if manifest.projection_version != gts_proof::PROJECTION_VERSION {
            problems.push("unsupported projection version".into());
        }

        let signature_path = bundle.join(gts_proof::BUNDLE_SIGNATURE_FILE);
        let signature_present = std::fs::symlink_metadata(&signature_path).is_ok();
        let mut signature_ok = if signature_present || public_key.is_some() {
            Some(false)
        } else {
            None
        };
        if signature_present {
            match public_key {
                None => problems.push("bundle is signed but no public key was supplied".into()),
                Some(key) => {
                    let result: Result<(), VerifyError> = (|| {
                        if key_inside_bundle(bundle, key) {
                            return Err(VerifyError::Invalid(
                                "public key must be outside the bundle".into(),
                            ));
                        }
                        let key_bytes = read_regular_file(key, MAX_KEY_BYTES)?;
                        let key_text = std::str::from_utf8(&key_bytes)
                            .map_err(|error| VerifyError::Invalid(error.to_string()))?;
                        let verifying = gts_proof::verifying_key_from_pem(key_text)
                            .map_err(VerifyError::Invalid)?;
                        let sidecar = read_regular_file(&signature_path, MAX_SIGNATURE_BYTES)?;
                        let signature: gts_proof::BundleSignature =
                            serde_json::from_slice(&sidecar)?;
                        signature
                            .verify_strict(&verifying, &manifest)
                            .map_err(VerifyError::Invalid)
                    })();
                    match result {
                        Ok(()) => signature_ok = Some(true),
                        Err(error) => {
                            signature_ok = Some(false);
                            problems.push(format!("bundle signature invalid: {error}"));
                        }
                    }
                }
            }
        } else if public_key.is_some() {
            problems.push("bundle is unsigned but a public key was supplied".into());
        }

        let run_text = read_text(&bundle.join("state/run.nexus"), MAX_STATE_BYTES)?;
        let events_text = read_text(&bundle.join("state/events.ndjson"), MAX_STATE_BYTES)?;
        if gts_proof::sha256_text(&run_text) != manifest.graph_sha256 {
            problems.push("run.nexus hash mismatch".into());
        }
        if gts_proof::sha256_text(&events_text) != manifest.events_sha256 {
            problems.push("events.ndjson hash mismatch".into());
        }
        let graph = gts_nexus::parse(&run_text)?;
        if manifest.run_id != graph.run.id {
            problems.push("manifest run id does not match run graph".into());
        }
        let events = gts_store::parse_events(&events_text, &graph.run.id)?;
        if let Err(error) = events.validate(&graph.run.id) {
            problems.push(format!("event chain invalid: {error}"));
        }
        if gts_proof::event_head(&events) != manifest.event_head {
            problems.push("event head mismatch".into());
        }
        let mut rotations: Vec<gts_identity::AuthorityRotation> = Vec::new();
        for event in &events.events {
            let gts_model::EventBody::AuthorityKeyRotated { rotation } = &event.body else {
                continue;
            };
            if let Err(error) = gts_identity::verify_authority_rotation(rotation) {
                problems.push(format!("authority rotation invalid: {error}"));
                continue;
            }
            if rotation.run_id != manifest.run_id {
                problems.push("authority rotation belongs to another run".into());
                continue;
            }
            if let Some(previous) = rotations.last() {
                if rotation.previous_public_key != previous.next_public_key {
                    problems.push("authority rotation chain is broken".into());
                }
            }
            rotations.push(rotation.clone());
        }
        let mut trusted_keys = expected_authority.as_ref().map(|key| vec![*key]);
        if let Some(keys) = trusted_keys.as_mut() {
            for rotation in &rotations {
                let previous = gts_identity::verifying_key_from_pem(&rotation.previous_public_key)?;
                if keys.last() != Some(&previous) {
                    if authority_ok == Some(true) {
                        authority_ok = Some(false);
                    }
                    problems.push("authority rotation does not chain from the trusted key".into());
                    break;
                }
                keys.push(gts_identity::verifying_key_from_pem(
                    &rotation.next_public_key,
                )?);
            }
        }
        let self_authority = if trusted_keys.is_none() && !rotations.is_empty() {
            let mut keys = vec![gts_identity::verifying_key_from_pem(
                &rotations[0].previous_public_key,
            )?];
            for rotation in &rotations {
                keys.push(gts_identity::verifying_key_from_pem(
                    &rotation.next_public_key,
                )?);
            }
            Some(keys)
        } else {
            None
        };
        let mut worker_grants: std::collections::BTreeMap<
            String,
            (gts_identity::WorkerGrant, u64, Option<u64>),
        > = std::collections::BTreeMap::new();
        for event in &events.events {
            match &event.body {
                gts_model::EventBody::WorkerEnrolled { grant } => {
                    if let Err(error) = gts_identity::verify_worker_grant(grant) {
                        problems.push(format!("worker grant invalid: {error}"));
                        continue;
                    }
                    if let Some(keys) = trusted_keys.as_ref().or(self_authority.as_ref()) {
                        let issuer =
                            match gts_identity::verifying_key_from_pem(&grant.issuer_public_key) {
                                Ok(issuer) => issuer,
                                Err(error) => {
                                    problems.push(format!("worker grant issuer invalid: {error}"));
                                    continue;
                                }
                            };
                        match grant_issuer_trusted(
                            keys,
                            &rotations,
                            &issuer,
                            &grant.claim.issued_at,
                        ) {
                            Ok(true) => {}
                            Ok(false) => {
                                if expected_authority.is_some() {
                                    authority_ok = Some(false);
                                }
                                problems.push(format!(
                                    "worker grant {} issuer is not trusted",
                                    grant.claim.grant_id
                                ));
                                continue;
                            }
                            Err(error) => {
                                problems.push(format!(
                                    "worker grant {} issuer check failed: {error}",
                                    grant.claim.grant_id
                                ));
                                continue;
                            }
                        }
                    }
                    worker_grants.insert(
                        grant.claim.grant_id.clone(),
                        (grant.clone(), event.seq, None),
                    );
                }
                gts_model::EventBody::WorkerRevoked { grant_id, .. } => {
                    if let Some((_, _, revoked)) = worker_grants.get_mut(grant_id) {
                        *revoked = Some(event.seq);
                    }
                }
                _ => {}
            }
        }
        for event in &events.events {
            if let gts_model::EventBody::Started {
                node,
                round,
                tree_sha256,
                lease: Some(execution),
                ..
            } = &event.body
            {
                let verified = gts_identity::verify_work_lease(&execution.lease)
                    .and_then(|()| {
                        gts_identity::verify_work_lease_use(&execution.lease, &execution.proof)
                    })
                    .and_then(|()| {
                        execution.lease.claim.assert_binding(
                            &manifest.run_id,
                            node,
                            *round,
                            &execution.lease.claim.worker_session,
                            "object",
                            "start",
                        )
                    })
                    .and_then(|()| {
                        if tree_sha256.as_deref()
                            != Some(execution.lease.claim.tree_sha256.as_str())
                        {
                            return Err(gts_identity::IdentityError::Invalid(
                                "started event tree does not match its work lease".into(),
                            ));
                        }
                        Ok(())
                    });
                if let Err(error) = verified {
                    problems.push(format!("{node} work lease invalid: {error}"));
                }
                if let Some(revoked) = events.events.iter().find(|candidate| {
                    matches!(
                        &candidate.body,
                        gts_model::EventBody::WorkLeaseRevoked { lease_id, .. }
                            if lease_id == &execution.lease.claim.lease_id
                    )
                }) {
                    if revoked.seq < event.seq {
                        problems.push(format!("{node} work lease was revoked before start"));
                    } else if let Some(produced) = events.events.iter().find(|candidate| {
                        matches!(
                            &candidate.body,
                            gts_model::EventBody::Produced { node: produced_node, round: produced_round }
                                if produced_node == node && produced_round == round
                        )
                    }) {
                        if produced.seq > revoked.seq {
                            problems.push(format!(
                                "{node} work was produced after its lease was revoked"
                            ));
                        }
                    }
                }
                let issuer =
                    gts_identity::verifying_key_from_pem(&execution.lease.issuer_public_key)?;
                let allowed = if let Some(keys) = trusted_keys.as_ref().or(self_authority.as_ref())
                {
                    authority_issuer_allowed(
                        keys,
                        &rotations,
                        &issuer,
                        &execution.lease.claim.issued_at,
                    )
                } else {
                    Ok(true)
                };
                match allowed {
                    Ok(true) => {}
                    Ok(false) => {
                        if expected_authority.is_some() {
                            authority_ok = Some(false);
                        }
                        problems.push(format!("{node} work lease issuer is not trusted"));
                    }
                    Err(error) => {
                        if expected_authority.is_some() {
                            authority_ok = Some(false);
                        }
                        problems.push(format!("{node} work lease issuer check failed: {error}"));
                    }
                }
            }
        }
        for event in &events.events {
            match &event.body {
                gts_model::EventBody::Observation(data)
                | gts_model::EventBody::RedObservation(data) => {
                    let Some(receipt) = &data.worker_receipt else {
                        continue;
                    };
                    let node = graph.test(&data.test).and_then(|test| test.node.as_deref());
                    if let Err(error) = verify_receipt(
                        receipt,
                        ReceiptBinding {
                            run_id: &graph.run.id,
                            node,
                            action: "test",
                            output_sha256: &data.output_sha256,
                            tree_sha256: Some(&data.tree_sha256),
                            event_seq: event.seq,
                        },
                        &worker_grants,
                    ) {
                        problems.push(format!("{} worker receipt invalid: {error}", data.test));
                    }
                }
                gts_model::EventBody::Semantic { run: Some(run), .. } => {
                    let Some(receipt) = &run.worker_receipt else {
                        continue;
                    };
                    if let Err(error) = verify_receipt(
                        receipt,
                        ReceiptBinding {
                            run_id: &graph.run.id,
                            node: None,
                            action: "command",
                            output_sha256: &run.output_sha256,
                            tree_sha256: None,
                            event_seq: event.seq,
                        },
                        &worker_grants,
                    ) {
                        problems.push(format!("semantic worker receipt invalid: {error}"));
                    }
                }
                gts_model::EventBody::EffectExecuted {
                    node,
                    output_sha256,
                    worker_receipt: Some(receipt),
                    ..
                } => {
                    if let Err(error) = verify_receipt(
                        receipt,
                        ReceiptBinding {
                            run_id: &graph.run.id,
                            node: Some(node),
                            action: "command",
                            output_sha256,
                            tree_sha256: None,
                            event_seq: event.seq,
                        },
                        &worker_grants,
                    ) {
                        problems.push(format!("{node} effect worker receipt invalid: {error}"));
                    }
                }
                _ => {}
            }
        }
        for event in &events.events {
            if let gts_model::EventBody::Review {
                node,
                round,
                verdict,
                report_sha256,
                tree_sha256,
                attestation,
                ..
            } = &event.body
            {
                let Some(attestation) = attestation else {
                    continue;
                };
                let verdict_text = match verdict {
                    gts_model::Verdict::Pass => "pass",
                    gts_model::Verdict::Fail => "fail",
                };
                let verified = gts_identity::verify_review(attestation).and_then(|()| {
                    attestation.claim.validate_for(
                        node,
                        *round,
                        verdict_text,
                        report_sha256,
                        tree_sha256,
                    )
                });
                if let Err(error) = verified {
                    problems.push(format!("{node} review attestation invalid: {error}"));
                }
            }
        }

        let workspace_path = bundle.join("workspace");
        let empty_workspace;
        let workspace = if workspace_path.is_dir() {
            workspace_path.as_path()
        } else {
            empty_workspace = tempfile::tempdir()
                .map_err(|error| VerifyError::Io(format!("empty workspace: {error}")))?;
            empty_workspace.path()
        };
        let tree = gts_evidence::capture_bundle_tree(workspace, &graph.scope)?;
        if tree.files != manifest.files {
            problems.push("workspace file set mismatch".into());
        }
        if tree.tree_sha256 != manifest.tree_sha256 {
            problems.push("tree digest mismatch".into());
        }
        if gts_proof::merkle_root(&tree.files) != manifest.merkle_root {
            problems.push("Merkle root mismatch".into());
        }

        let store = ArtifactStore::new(workspace);
        for hash in &manifest.artifacts {
            let path = store.path(hash);
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    problems.push(format!("missing artifact {hash}: {error}"));
                    continue;
                }
            };
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                problems.push(format!("artifact {hash} is not a regular file"));
                continue;
            }
            match store.get(hash) {
                Ok(Some(_)) => {}
                Ok(None) => problems.push(format!("missing artifact {hash}")),
                Err(error) => problems.push(format!("corrupt artifact {hash}: {error}")),
            }
        }

        let checkpoint_ok = match checkpoint {
            Some(checkpoint) => {
                let valid = match verify_checkpoint_for_bundle(
                    checkpoint,
                    &graph,
                    &events,
                    &manifest,
                    expected_authority.as_ref(),
                ) {
                    Ok(()) => true,
                    Err(error) => {
                        problems.push(format!("checkpoint invalid: {error}"));
                        false
                    }
                };
                Some(valid)
            }
            None => None,
        };
        let (witness_ok, witness_count) =
            evaluate_witnesses(checkpoint, witnesses, threshold, &mut problems);
        let manifest_ok = problems.is_empty();
        let assessment = if manifest_ok {
            assess_with_tree(&graph, &events, workspace, tree.clone())?
        } else {
            failed_assessment("bundle manifest or artifact verification failed".into())
        };
        let ok = manifest_ok && assessment.ok;
        Ok(BundleVerification {
            ok,
            manifest_ok,
            delivery_ok: assessment.ok,
            signature_ok,
            authority_ok,
            checkpoint_ok,
            witness_ok,
            witness_count,
            run_id: Some(manifest.run_id.clone()),
            graph_sha256: Some(manifest.graph_sha256),
            events_sha256: Some(manifest.events_sha256),
            artifacts: manifest.artifacts,
            merkle_root: manifest.merkle_root,
            event_head: manifest.event_head,
            problems,
            assessment,
        })
    }
}

pub fn verify_bundle(
    root: impl Into<PathBuf>,
    bundle: &Path,
    public_key: Option<&Path>,
) -> Result<BundleVerification, VerifyError> {
    Verifier::new(root).verify(bundle, public_key)
}
