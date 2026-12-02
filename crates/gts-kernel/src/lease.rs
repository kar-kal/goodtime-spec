//! Work lease issuance, authority keys, and execution binding.

use super::*;
use chrono::{SecondsFormat, Utc};
use ed25519_dalek::SigningKey;
use gts_identity::{
    AuthorityRotation, Checkpoint, CheckpointClaim, WorkLease, WorkLeaseClaim, WorkLeaseExecution,
    WorkerGrant, WorkerGrantClaim, generate_keys, public_key_pem, sign_authority_rotation,
    sign_checkpoint, sign_work_lease, sign_worker_grant, signing_key_from_pem,
    verify_authority_rotation, verify_work_lease, verify_work_lease_use, verify_worker_grant,
    verifying_key_from_pem,
};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use zeroize::Zeroizing;

const AUTHORITY_PRIVATE: &str = "authority.pk8.pem";
const AUTHORITY_PUBLIC: &str = "authority.spki.pem";
const MAX_LEASE_TTL_SECS: i64 = 30 * 24 * 60 * 60;

#[derive(Debug, Clone)]
pub struct WorkLeaseRequest {
    pub node: String,
    pub worker: String,
    pub worker_session: String,
    pub worker_public_key: String,
    pub actions: Vec<String>,
    pub ttl_seconds: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WorkerGrantRequest {
    pub principal: String,
    pub worker_public_key: String,
    pub actions: Vec<String>,
    pub run_id: Option<String>,
    pub node: Option<String>,
    pub ttl_seconds: i64,
}

pub(super) struct WorkLeaseBinding<'a> {
    pub run_id: &'a str,
    pub node: &'a str,
    pub round: u32,
    pub session: &'a str,
    pub action: &'a str,
    pub tree_sha256: Option<&'a str>,
    pub revoked: bool,
    pub events: &'a EventLog,
}

impl App {
    pub fn issue_work_lease(
        &self,
        actor: &ActorIdentity,
        request: WorkLeaseRequest,
    ) -> Result<WorkLease, AppError> {
        authorize(actor, Action::IssueLease)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let declaration = snapshot
            .graph
            .node(&request.node)
            .ok_or_else(|| reject(format!("unknown node {}", request.node)))?;
        if declaration.owner != gts_model::ActorRole::Object {
            return Err(reject(format!(
                "{} is not owned by an object worker",
                request.node
            )));
        }
        if request.worker.trim().is_empty()
            || request.worker_session.trim().is_empty()
            || request.worker_public_key.trim().is_empty()
        {
            return Err(reject("work lease worker fields must not be empty"));
        }
        verifying_key_from_pem(&request.worker_public_key)?;
        if request.ttl_seconds <= 0 || request.ttl_seconds > MAX_LEASE_TTL_SECS {
            return Err(reject(
                "work lease ttl must be between 1 second and 30 days",
            ));
        }
        let actions = if request.actions.is_empty() {
            vec!["start".into(), "produce".into()]
        } else {
            request.actions
        };
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let round = workflow.rounds.get(&request.node).copied().unwrap_or(0) + 1;
        let issued = chrono::DateTime::parse_from_rfc3339(&self.clock.now())
            .map_err(|error| reject(format!("clock returned an invalid timestamp: {error}")))?
            .with_timezone(&Utc);
        let expires = issued + chrono::Duration::seconds(request.ttl_seconds);
        let issued_at = issued.to_rfc3339_opts(SecondsFormat::Secs, true);
        let expires_at = expires.to_rfc3339_opts(SecondsFormat::Secs, true);
        let mut nonce = [0_u8; 16];
        getrandom::getrandom(&mut nonce)
            .map_err(|error| AppError::Rejected(format!("lease entropy: {error}")))?;
        let lease_id = format!("lease-{}", &gts_model::sha256_hex(&nonce)[..16]);
        let claim = WorkLeaseClaim {
            lease_id,
            run_id: snapshot.graph.run.id.clone(),
            node: request.node,
            round,
            tree_sha256: tree.tree_sha256,
            worker: request.worker,
            worker_session: request.worker_session,
            role: "object".into(),
            worker_public_key: request.worker_public_key,
            actions,
            issued_at,
            expires_at,
            issuer: "local-authority".into(),
        };
        let signing = self.load_or_create_authority_key()?;
        self.assert_authority_current(&snapshot.events, &snapshot.graph.run.id, &signing)?;
        sign_work_lease(&signing, claim).map_err(AppError::Identity)
    }

    pub fn rotate_authority_key(&self, actor: &ActorIdentity) -> Result<Event, AppError> {
        authorize(actor, Action::RotateAuthorityKey)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let previous = self.existing_authority_signing_key()?;
        self.assert_authority_current(&snapshot.events, &snapshot.graph.run.id, &previous)?;
        let next = generate_keys()?;
        let rotated_at = self.clock.now();
        let rotation = sign_authority_rotation(
            &previous,
            &snapshot.graph.run.id,
            &next.public_pem,
            &rotated_at,
        )?;
        let private_path = self.authority_path(AUTHORITY_PRIVATE);
        let public_path = self.authority_path(AUTHORITY_PUBLIC);
        let old_private = read_regular_text(&private_path)?;
        let old_public = read_regular_text(&public_path)?;
        write_replace(&private_path, next.private_pem.as_bytes(), 0o600)?;
        write_replace(&public_path, next.public_pem.as_bytes(), 0o644)?;
        match self.append(actor, EventBody::AuthorityKeyRotated { rotation }, false) {
            Ok(event) => Ok(event),
            Err(error) => {
                let restored_private = write_replace(&private_path, old_private.as_bytes(), 0o600);
                let restored_public = write_replace(&public_path, old_public.as_bytes(), 0o644);
                if restored_private.is_err() || restored_public.is_err() {
                    return Err(reject(
                        "authority rotation failed and key rollback could not be completed",
                    ));
                }
                Err(error)
            }
        }
    }

    pub fn enroll_worker(
        &self,
        actor: &ActorIdentity,
        request: WorkerGrantRequest,
    ) -> Result<(WorkerGrant, Event), AppError> {
        authorize(actor, Action::EnrollWorker)?;
        if request.principal.trim().is_empty() {
            return Err(reject("worker principal must not be empty"));
        }
        verifying_key_from_pem(&request.worker_public_key)?;
        if request.ttl_seconds <= 0 || request.ttl_seconds > MAX_LEASE_TTL_SECS {
            return Err(reject(
                "worker grant ttl must be between 1 second and 30 days",
            ));
        }
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let issued = chrono::DateTime::parse_from_rfc3339(&self.clock.now())
            .map_err(|error| reject(format!("clock returned an invalid timestamp: {error}")))?
            .with_timezone(&Utc);
        let expires = issued + chrono::Duration::seconds(request.ttl_seconds);
        let issued_at = issued.to_rfc3339_opts(SecondsFormat::Secs, true);
        let expires_at = expires.to_rfc3339_opts(SecondsFormat::Secs, true);
        let mut nonce = [0_u8; 16];
        getrandom::getrandom(&mut nonce)
            .map_err(|error| reject(format!("worker grant entropy: {error}")))?;
        let grant_id = format!("worker-{}", &gts_model::sha256_hex(&nonce)[..16]);
        let claim = WorkerGrantClaim {
            grant_id,
            principal: request.principal,
            actions: request.actions,
            run_id: request.run_id,
            node: request.node,
            worker_public_key: request.worker_public_key,
            issued_at,
            expires_at,
            issuer: "local-authority".into(),
        };
        let signing = self.load_or_create_authority_key()?;
        self.assert_authority_current(&snapshot.events, &snapshot.graph.run.id, &signing)?;
        let grant = sign_worker_grant(&signing, claim)?;
        let event = self.append(
            actor,
            EventBody::WorkerEnrolled {
                grant: grant.clone(),
            },
            false,
        )?;
        Ok((grant, event))
    }

    pub fn revoke_worker(
        &self,
        actor: &ActorIdentity,
        grant_id: &str,
        reason: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::RevokeWorker)?;
        if reason.trim().is_empty() {
            return Err(reject("worker revocation requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let exists = snapshot.events.events.iter().any(|event| {
            matches!(
                &event.body,
                EventBody::WorkerEnrolled { grant } if grant.claim.grant_id == grant_id
            )
        });
        if !exists {
            return Err(reject(format!("unknown worker grant {grant_id}")));
        }
        if let Some(event) = snapshot.events.events.iter().find(|event| {
            matches!(
                &event.body,
                EventBody::WorkerRevoked { grant_id: seen, .. } if seen == grant_id
            )
        }) {
            return match &event.body {
                EventBody::WorkerRevoked {
                    reason: seen_reason,
                    ..
                } if seen_reason == reason => Ok(event.clone()),
                EventBody::WorkerRevoked { .. } => Err(reject(
                    "worker grant was already revoked with a different reason",
                )),
                _ => unreachable!("matched worker revocation"),
            };
        }
        self.append(
            actor,
            EventBody::WorkerRevoked {
                grant_id: grant_id.into(),
                reason: reason.into(),
            },
            false,
        )
    }

    pub fn checkpoint(&self) -> Result<Checkpoint, AppError> {
        let snapshot = self.snapshot()?;
        let last = snapshot
            .events
            .events
            .last()
            .ok_or_else(|| reject("checkpoint requires at least one event"))?;
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let authority = self.load_or_create_authority_key()?;
        let claim = CheckpointClaim {
            run_id: snapshot.graph.run.id,
            seq: last.seq,
            event_head: last.hash.clone(),
            tree_sha256: tree.tree_sha256,
            merkle_root: gts_proof::merkle_root(&tree.files),
            authority_public_key: public_key_pem(&authority.verifying_key())?,
            issued_at: self.clock.now(),
        };
        Ok(sign_checkpoint(&authority, claim)?)
    }

    pub fn worker_registry(&self) -> Result<WorkerRegistryReport, AppError> {
        let snapshot = self.snapshot()?;
        let now = self.clock.now();
        let authority = TrustAnchorReport {
            current_public_key: self
                .authority_verifying_key()
                .ok()
                .and_then(|key| public_key_pem(&key).ok()),
            rotations: snapshot
                .events
                .events
                .iter()
                .filter_map(|event| {
                    let EventBody::AuthorityKeyRotated { rotation } = &event.body else {
                        return None;
                    };
                    Some(AuthorityRotationEntry {
                        previous_public_key: rotation.previous_public_key.clone(),
                        next_public_key: rotation.next_public_key.clone(),
                        rotated_at: rotation.rotated_at.clone(),
                        seq: event.seq,
                    })
                })
                .collect(),
        };
        let mut entries: BTreeMap<String, WorkerRegistryEntry> = BTreeMap::new();
        for event in &snapshot.events.events {
            match &event.body {
                EventBody::WorkerEnrolled { grant } => {
                    entries.insert(
                        grant.claim.grant_id.clone(),
                        WorkerRegistryEntry {
                            grant_id: grant.claim.grant_id.clone(),
                            principal: grant.claim.principal.clone(),
                            worker_public_key: grant.claim.worker_public_key.clone(),
                            actions: grant.claim.actions.clone(),
                            run_id: grant.claim.run_id.clone(),
                            node: grant.claim.node.clone(),
                            issued_at: grant.claim.issued_at.clone(),
                            expires_at: grant.claim.expires_at.clone(),
                            status: "active".into(),
                            enrolled_seq: event.seq,
                            revoked_seq: None,
                            revoked_reason: None,
                        },
                    );
                }
                EventBody::WorkerRevoked {
                    grant_id, reason, ..
                } => {
                    if let Some(entry) = entries.get_mut(grant_id) {
                        entry.status = "revoked".into();
                        entry.revoked_seq = Some(event.seq);
                        entry.revoked_reason = Some(reason.clone());
                    }
                }
                _ => {}
            }
        }
        for entry in entries.values_mut() {
            if entry.status == "revoked" {
                continue;
            }
            entry.status = match (
                chrono::DateTime::parse_from_rfc3339(&entry.expires_at),
                chrono::DateTime::parse_from_rfc3339(&now),
            ) {
                (Ok(expires), Ok(now)) if expires <= now => "expired".into(),
                (Ok(_), Ok(_)) => "active".into(),
                _ => "invalid".into(),
            };
        }
        let active_grants = self
            .worker_grants()?
            .into_iter()
            .filter(|grant| grant.claim.assert_active_at(&now).is_ok())
            .collect();
        Ok(WorkerRegistryReport {
            run: snapshot.graph.run.id,
            authority,
            workers: entries.into_values().collect(),
            active_grants,
        })
    }

    pub fn worker_grants(&self) -> Result<Vec<WorkerGrant>, AppError> {
        let snapshot = self.snapshot()?;
        let mut grants: BTreeMap<String, WorkerGrant> = BTreeMap::new();
        for event in &snapshot.events.events {
            match &event.body {
                EventBody::WorkerEnrolled { grant } => {
                    verify_worker_grant(grant)?;
                    grants.insert(grant.claim.grant_id.clone(), grant.clone());
                }
                EventBody::WorkerRevoked { grant_id, .. } => {
                    grants.remove(grant_id);
                }
                _ => {}
            }
        }
        if grants.is_empty() {
            return Ok(Vec::new());
        }
        let authority = self.authority_verifying_key()?;
        let rotations = authority_rotations(&snapshot.events, &snapshot.graph.run.id)?;
        for grant in grants.values() {
            let issuer = verifying_key_from_pem(&grant.issuer_public_key)?;
            if !authority_allows_issuer(&rotations, &authority, &issuer, &grant.claim.issued_at)? {
                return Err(reject("worker grant was not issued by the local authority"));
            }
        }
        Ok(grants.into_values().collect())
    }

    pub fn revoke_work_lease(
        &self,
        actor: &ActorIdentity,
        lease: &WorkLease,
        reason: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::RevokeLease)?;
        if reason.trim().is_empty() {
            return Err(reject("lease revocation requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        verify_work_lease(lease)?;
        let authority = self.authority_verifying_key()?;
        let rotations = authority_rotations(&snapshot.events, &snapshot.graph.run.id)?;
        if let Some(last) = rotations.last() {
            if verifying_key_from_pem(&last.next_public_key)? != authority {
                return Err(reject(
                    "authority key file does not match the recorded rotation history",
                ));
            }
        }
        let issuer = verifying_key_from_pem(&lease.issuer_public_key)?;
        if !authority_allows_issuer(&rotations, &authority, &issuer, &lease.claim.issued_at)? {
            return Err(reject("work lease was not issued by the local authority"));
        }
        if lease.claim.run_id != snapshot.graph.run.id {
            return Err(reject("work lease belongs to another run"));
        }
        if snapshot.graph.node(&lease.claim.node).is_none() {
            return Err(reject(format!("unknown node {}", lease.claim.node)));
        }
        if let Some(event) = snapshot.events.events.iter().find(|event| {
            matches!(
                &event.body,
                EventBody::WorkLeaseRevoked { lease_id, .. }
                    if lease_id == &lease.claim.lease_id
            )
        }) {
            return match &event.body {
                EventBody::WorkLeaseRevoked {
                    reason: seen_reason,
                    ..
                } if seen_reason == reason => Ok(event.clone()),
                EventBody::WorkLeaseRevoked { .. } => Err(reject(
                    "work lease was already revoked with a different reason",
                )),
                _ => unreachable!("matched work lease revocation"),
            };
        }
        self.append(
            actor,
            EventBody::WorkLeaseRevoked {
                lease_id: lease.claim.lease_id.clone(),
                node: lease.claim.node.clone(),
                round: lease.claim.round,
                reason: reason.into(),
            },
            false,
        )
    }

    pub(super) fn verify_work_lease_execution(
        &self,
        execution: &WorkLeaseExecution,
        binding: WorkLeaseBinding<'_>,
    ) -> Result<(), AppError> {
        if binding.revoked {
            return Err(reject("work lease has been revoked"));
        }
        let authority = self.authority_verifying_key()?;
        let rotations = authority_rotations(binding.events, binding.run_id)?;
        if let Some(last) = rotations.last() {
            if verifying_key_from_pem(&last.next_public_key)? != authority {
                return Err(reject(
                    "authority key file does not match the recorded rotation history",
                ));
            }
        }
        let issuer = verifying_key_from_pem(&execution.lease.issuer_public_key)?;
        if !authority_allows_issuer(
            &rotations,
            &authority,
            &issuer,
            &execution.lease.claim.issued_at,
        )? {
            return Err(reject("work lease was not issued by the local authority"));
        }
        verify_work_lease(&execution.lease)?;
        verify_work_lease_use(&execution.lease, &execution.proof)?;
        execution.lease.claim.assert_binding(
            binding.run_id,
            binding.node,
            binding.round,
            binding.session,
            "object",
            binding.action,
        )?;
        if let Some(tree) = binding.tree_sha256 {
            execution.lease.claim.assert_tree(tree)?;
        }
        execution.lease.claim.assert_active_at(&self.clock.now())?;
        Ok(())
    }

    fn existing_authority_signing_key(&self) -> Result<SigningKey, AppError> {
        let private = self.authority_path(AUTHORITY_PRIVATE);
        let text = Zeroizing::new(read_regular_text(&private).map_err(|error| {
            if error.to_string().contains("No such file") {
                reject("authority key is missing; issue a work lease before rotating")
            } else {
                error
            }
        })?);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&private)
                .map_err(|error| AppError::Io(format!("{}: {error}", private.display())))?
                .permissions()
                .mode()
                & 0o777;
            if mode & 0o077 != 0 {
                return Err(reject(format!(
                    "authority private key {} must not be group or world readable",
                    private.display()
                )));
            }
        }
        signing_key_from_pem(&text).map_err(AppError::Identity)
    }

    fn assert_authority_current(
        &self,
        events: &EventLog,
        run_id: &str,
        signing: &SigningKey,
    ) -> Result<(), AppError> {
        let rotations = authority_rotations(events, run_id)?;
        if let Some(last) = rotations.last() {
            if verifying_key_from_pem(&last.next_public_key)? != signing.verifying_key() {
                return Err(reject(
                    "authority key file does not match the recorded rotation history",
                ));
            }
        }
        Ok(())
    }

    fn load_or_create_authority_key(&self) -> Result<SigningKey, AppError> {
        let private = self.authority_path(AUTHORITY_PRIVATE);
        let public = self.authority_path(AUTHORITY_PUBLIC);
        if !private.exists() {
            if public.exists() {
                return Err(reject(
                    "authority public key exists without its private key; remove it to regenerate",
                ));
            }
            let keys = generate_keys()?;
            match write_new_private(&private, keys.private_pem.as_bytes()) {
                Ok(()) => {
                    write_new_public(&public, keys.public_pem.as_bytes())?;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(AppError::Io(format!("{}: {error}", private.display())));
                }
            }
        }
        let text = Zeroizing::new(read_regular_text(&private)?);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&private)
                .map_err(|error| AppError::Io(format!("{}: {error}", private.display())))?
                .permissions()
                .mode()
                & 0o777;
            if mode & 0o077 != 0 {
                return Err(reject(format!(
                    "authority private key {} must not be group or world readable",
                    private.display()
                )));
            }
        }
        let signing = signing_key_from_pem(&text)?;
        let derived = gts_identity::public_key_pem(&signing.verifying_key())?;
        match fs::read_to_string(&public) {
            Ok(existing) if existing == derived => {}
            Ok(_) => {
                return Err(reject(format!(
                    "authority public key {} does not match the private key",
                    public.display()
                )));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                write_new_public(&public, derived.as_bytes())?;
            }
            Err(error) => {
                return Err(AppError::Io(format!("{}: {error}", public.display())));
            }
        }
        Ok(signing)
    }

    fn authority_verifying_key(&self) -> Result<ed25519_dalek::VerifyingKey, AppError> {
        let public = self.authority_path(AUTHORITY_PUBLIC);
        let text = read_regular_text(&public).map_err(|error| {
            if error.to_string().contains("No such file") {
                reject("authority key is missing; issue a work lease before starting leased work")
            } else {
                error
            }
        })?;
        Ok(verifying_key_from_pem(&text)?)
    }

    pub fn authority_private_key_path(&self) -> PathBuf {
        self.authority_path(AUTHORITY_PRIVATE)
    }

    pub fn authority_public_key_path(&self) -> PathBuf {
        self.authority_path(AUTHORITY_PUBLIC)
    }

    fn authority_path(&self, file: &str) -> PathBuf {
        let override_path = match file {
            AUTHORITY_PRIVATE => self.authority_private_path.as_ref(),
            AUTHORITY_PUBLIC => self.authority_public_path.as_ref(),
            _ => None,
        };
        override_path
            .cloned()
            .unwrap_or_else(|| self.root.join(gts_store::STATE_DIR).join(file))
    }
}

fn read_regular_text(path: &Path) -> Result<String, AppError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| AppError::Io(format!("{}: {error}", path.display())))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(reject(format!("{} is not a regular file", path.display())));
    }
    fs::read_to_string(path).map_err(|error| AppError::Io(format!("{}: {error}", path.display())))
}

fn write_new_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_new(path, bytes, 0o600)
}

fn write_new_public(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    write_new(path, bytes, 0o644)
        .map_err(|error| AppError::Io(format!("{}: {error}", path.display())))
}

fn write_new(path: &Path, bytes: &[u8], mode: u32) -> std::io::Result<()> {
    #[cfg(not(unix))]
    let _ = mode;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

fn authority_rotations(
    events: &EventLog,
    run_id: &str,
) -> Result<Vec<AuthorityRotation>, AppError> {
    let mut rotations: Vec<AuthorityRotation> = Vec::new();
    for event in &events.events {
        let EventBody::AuthorityKeyRotated { rotation } = &event.body else {
            continue;
        };
        verify_authority_rotation(rotation)?;
        if rotation.run_id != run_id {
            return Err(reject("authority rotation belongs to another run"));
        }
        if let Some(previous) = rotations.last() {
            if rotation.previous_public_key != previous.next_public_key {
                return Err(reject("authority rotation chain is broken"));
            }
        }
        rotations.push(rotation.clone());
    }
    Ok(rotations)
}

fn authority_allows_issuer(
    rotations: &[AuthorityRotation],
    current: &ed25519_dalek::VerifyingKey,
    issuer: &ed25519_dalek::VerifyingKey,
    issued_at: &str,
) -> Result<bool, AppError> {
    if issuer == current {
        return Ok(true);
    }
    let issued_at = chrono::DateTime::parse_from_rfc3339(issued_at)
        .map_err(|error| reject(format!("lease issued_at is invalid: {error}")))?;
    for rotation in rotations {
        if verifying_key_from_pem(&rotation.previous_public_key)? == *issuer {
            let rotated_at = chrono::DateTime::parse_from_rfc3339(&rotation.rotated_at)
                .map_err(|error| reject(format!("rotation time is invalid: {error}")))?;
            if issued_at <= rotated_at {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn write_replace(path: &Path, bytes: &[u8], mode: u32) -> Result<(), AppError> {
    #[cfg(not(unix))]
    let _ = mode;
    let parent = path
        .parent()
        .ok_or_else(|| AppError::Io(format!("{} has no parent", path.display())))?;
    let mut nonce = [0_u8; 16];
    getrandom::getrandom(&mut nonce)
        .map_err(|error| AppError::Io(format!("authority key entropy: {error}")))?;
    let temp = parent.join(format!(
        ".{}.{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("authority"),
        &gts_model::sha256_hex(&nonce)[..12]
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    let mut file = options
        .open(&temp)
        .map_err(|error| AppError::Io(format!("{}: {error}", temp.display())))?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&temp);
        return Err(AppError::Io(format!("{}: {error}", temp.display())));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temp, fs::Permissions::from_mode(mode))
            .map_err(|error| AppError::Io(format!("{}: {error}", temp.display())))?;
    }
    drop(file);
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(AppError::Io(format!("{}: {error}", path.display())));
    }
    Ok(())
}
