//! Work lease issuance, authority keys, and execution binding.

use super::*;
use chrono::{SecondsFormat, Utc};
use ed25519_dalek::SigningKey;
use gts_identity::{
    WorkLease, WorkLeaseClaim, WorkLeaseExecution, generate_keys, sign_work_lease,
    signing_key_from_pem, verify_work_lease, verify_work_lease_use, verifying_key_from_pem,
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

pub(super) struct WorkLeaseBinding<'a> {
    pub run_id: &'a str,
    pub node: &'a str,
    pub round: u32,
    pub session: &'a str,
    pub action: &'a str,
    pub tree_sha256: Option<&'a str>,
    pub revoked: bool,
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
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let round = workflow.rounds.get(&request.node).copied().unwrap_or(0) + 1;
        let issued = Utc::now();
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
        sign_work_lease(&self.load_or_create_authority_key()?, claim).map_err(AppError::Identity)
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
        let issuer = verifying_key_from_pem(&lease.issuer_public_key)?;
        if issuer != authority {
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
        let issuer = verifying_key_from_pem(&execution.lease.issuer_public_key)?;
        if issuer != authority {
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
        execution.lease.claim.assert_active_at(&now())?;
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

    fn authority_path(&self, file: &str) -> PathBuf {
        self.root.join(gts_store::STATE_DIR).join(file)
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
