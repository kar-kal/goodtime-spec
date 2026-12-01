//! Role checks and typed, single-use capability reservations.

use fs2::FileExt;
use gts_model::{ActorIdentity, ActorRole, ModelError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    MutateDeclarations,
    StartWork,
    ProduceWork,
    Review,
    Observe,
    Semantic,
    SemanticReview,
    Approve,
    Deliver,
    Reopen,
    Escalate,
    ResolveEscalation,
    RevisePlan,
    CloseCycle,
    RenewCycle,
    PruneArtifacts,
    Federate,
    AttestSnapshot,
    PrepareEffect,
    ExecuteEffect,
    ManageWorktree,
    IssueLease,
    RevokeLease,
    RotateAuthorityKey,
    EnrollWorker,
    RevokeWorker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityKind {
    Review,
    Observe,
    Semantic,
    SemanticReview,
    Approval,
    Delivery,
    Reopen,
    Escalation,
    PlanRevision,
    CycleClose,
    CycleRenewal,
    ArtifactPrune,
    Federate,
    AttestSnapshot,
    ExecuteEffect,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityRequest {
    pub kind: CapabilityKind,
    pub run: String,
    pub node: Option<String>,
    pub round: Option<u32>,
    pub tree_sha256: Option<String>,
    pub subject: Option<String>,
    pub operation: String,
    pub scope: String,
}

#[derive(Debug, thiserror::Error)]
pub enum CapabilityError {
    #[error("actor {role:?} cannot {action}")]
    Denied { role: ActorRole, action: String },
    #[error("capability not found")]
    NotFound,
    #[error("capability actor does not match")]
    ActorMismatch,
    #[error("capability request does not match")]
    RequestMismatch,
    #[error("capability already consumed")]
    Consumed,
    #[error("capability expired")]
    Expired,
    #[error("capability revoked")]
    Revoked,
    #[error("capability store error: {0}")]
    Store(String),
    #[error(transparent)]
    Model(#[from] ModelError),
}

pub fn authorize(
    actor: &ActorIdentity,
    action: Action,
) -> std::result::Result<(), CapabilityError> {
    actor.validate()?;
    let allowed = match action {
        Action::MutateDeclarations | Action::Deliver | Action::Reopen => {
            matches!(actor.role, ActorRole::Meta | ActorRole::Operator)
        }
        Action::StartWork | Action::ProduceWork => actor.role == ActorRole::Object,
        Action::Review => actor.role == ActorRole::Review,
        Action::Observe | Action::Semantic | Action::Federate | Action::AttestSnapshot => {
            matches!(
                actor.role,
                ActorRole::Review | ActorRole::Operator | ActorRole::Meta
            )
        }
        Action::PrepareEffect => matches!(
            actor.role,
            ActorRole::Object | ActorRole::Meta | ActorRole::Operator
        ),
        Action::ExecuteEffect => matches!(actor.role, ActorRole::Operator | ActorRole::Meta),
        Action::SemanticReview => actor.role == ActorRole::Review,
        Action::Approve => matches!(actor.role, ActorRole::Operator | ActorRole::Meta),
        Action::IssueLease
        | Action::RevokeLease
        | Action::RotateAuthorityKey
        | Action::EnrollWorker
        | Action::RevokeWorker
        | Action::Escalate
        | Action::ResolveEscalation
        | Action::RevisePlan
        | Action::CloseCycle
        | Action::RenewCycle
        | Action::PruneArtifacts
        | Action::ManageWorktree => matches!(actor.role, ActorRole::Meta | ActorRole::Operator),
    };
    if allowed {
        Ok(())
    } else {
        Err(CapabilityError::Denied {
            role: actor.role,
            action: format!("{action:?}").to_ascii_lowercase(),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    actor: ActorIdentity,
    request: CapabilityRequest,
    consumed: bool,
    #[serde(default)]
    expires_at_unix: Option<u64>,
    #[serde(default)]
    revoked: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct RegistrySnapshot {
    entries: BTreeMap<String, Entry>,
    counter: u64,
}

#[derive(Debug, Default)]
struct RegistryState {
    entries: BTreeMap<String, Entry>,
    counter: u64,
    store_path: Option<PathBuf>,
}

#[derive(Debug)]
pub struct CapabilityRegistry {
    inner: Mutex<RegistryState>,
}

impl Default for CapabilityRegistry {
    fn default() -> Self {
        Self {
            inner: Mutex::new(RegistryState::default()),
        }
    }
}

impl CapabilityRegistry {
    pub fn open(path: impl AsRef<Path>) -> std::result::Result<Self, CapabilityError> {
        let path = path.as_ref().to_path_buf();
        let mut state = RegistryState {
            entries: BTreeMap::new(),
            counter: 0,
            store_path: Some(path.clone()),
        };
        if path.exists() {
            let bytes =
                fs::read(&path).map_err(|error| CapabilityError::Store(error.to_string()))?;
            let snapshot: RegistrySnapshot = serde_json::from_slice(&bytes)
                .map_err(|error| CapabilityError::Store(error.to_string()))?;
            state.entries = snapshot.entries;
            state.counter = snapshot.counter;
        }
        Ok(Self {
            inner: Mutex::new(state),
        })
    }

    pub fn issue(&self, actor: ActorIdentity, request: CapabilityRequest) -> Result<String> {
        let (token, _) = self
            .issue_internal(actor, request, None)
            .map_err(|error| ModelError::Invalid(error.to_string()))?;
        Ok(token)
    }

    pub fn issue_with_ttl(
        &self,
        actor: ActorIdentity,
        request: CapabilityRequest,
        ttl_secs: u64,
    ) -> std::result::Result<(String, u64), CapabilityError> {
        if ttl_secs == 0 {
            return Err(CapabilityError::Model(ModelError::Invalid(
                "capability ttl_secs must be positive".into(),
            )));
        }
        let expires_at = unix_now().saturating_add(ttl_secs);
        let (token, _) = self.issue_internal(actor, request, Some(expires_at))?;
        Ok((token, expires_at))
    }

    pub fn revoke(&self, token: &str) -> std::result::Result<(), CapabilityError> {
        let mut state = self.inner.lock().expect("capability registry poisoned");
        let _lock = Self::lock_durable(&state)?;
        Self::reload_if_durable(&mut state)?;
        let hash = token_hash(token);
        let entry = state
            .entries
            .get_mut(&hash)
            .ok_or(CapabilityError::NotFound)?;
        if entry.consumed {
            return Err(CapabilityError::Consumed);
        }
        entry.revoked = true;
        Self::persist_if_durable(&state)?;
        Ok(())
    }

    fn issue_internal(
        &self,
        actor: ActorIdentity,
        request: CapabilityRequest,
        expires_at_unix: Option<u64>,
    ) -> std::result::Result<(String, Option<u64>), CapabilityError> {
        actor.validate()?;
        let mut state = self.inner.lock().expect("capability registry poisoned");
        let _lock = Self::lock_durable(&state)?;
        Self::reload_if_durable(&mut state)?;
        state.counter += 1;
        let token = loop {
            let mut bytes = [0_u8; 32];
            getrandom::getrandom(&mut bytes)
                .map_err(|error| ModelError::Invalid(format!("capability entropy: {error}")))?;
            let candidate: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            if !state.entries.contains_key(&token_hash(&candidate)) {
                break candidate;
            }
        };
        state.entries.insert(
            token_hash(&token),
            Entry {
                actor,
                request,
                consumed: false,
                expires_at_unix,
                revoked: false,
            },
        );
        Self::persist_if_durable(&state)?;
        Ok((token, expires_at_unix))
    }

    pub fn reserve(
        self: &Arc<Self>,
        token: Option<&str>,
        actor: &ActorIdentity,
        request: CapabilityRequest,
    ) -> std::result::Result<CapabilityReservation, CapabilityError> {
        actor.validate()?;
        let auto_issued = token.is_none();
        let mut state = self.inner.lock().expect("capability registry poisoned");
        let _lock = Self::lock_durable(&state)?;
        Self::reload_if_durable(&mut state)?;
        let hash = match token {
            Some(token) => token_hash(token),
            None => {
                state.counter += 1;
                let mut bytes = [0_u8; 32];
                getrandom::getrandom(&mut bytes)
                    .map_err(|error| ModelError::Invalid(format!("capability entropy: {error}")))?;
                let generated: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
                let hash = token_hash(&generated);
                state.entries.insert(
                    hash.clone(),
                    Entry {
                        actor: actor.clone(),
                        request: request.clone(),
                        consumed: false,
                        expires_at_unix: None,
                        revoked: false,
                    },
                );
                hash
            }
        };
        {
            let entry = state
                .entries
                .get_mut(&hash)
                .ok_or(CapabilityError::NotFound)?;
            if entry.revoked {
                return Err(CapabilityError::Revoked);
            }
            if let Some(expires_at) = entry.expires_at_unix {
                if unix_now() >= expires_at {
                    return Err(CapabilityError::Expired);
                }
            }
            if entry.consumed {
                return Err(CapabilityError::Consumed);
            }
            if entry.actor != *actor {
                return Err(CapabilityError::ActorMismatch);
            }
            if entry.request != request {
                return Err(CapabilityError::RequestMismatch);
            }
            entry.consumed = true;
        }
        if auto_issued {
            state.entries.remove(&hash);
        } else {
            Self::persist_if_durable(&state)?;
        }
        Ok(CapabilityReservation {
            registry: Arc::clone(self),
            hash,
            active: true,
        })
    }

    fn restore(&self, hash: &str) {
        if let Ok(mut state) = self.inner.lock() {
            let _lock = Self::lock_durable(&state).ok();
            let _ = Self::reload_if_durable(&mut state);
            if let Some(entry) = state.entries.get_mut(hash) {
                entry.consumed = false;
                let _ = Self::persist_if_durable(&state);
            }
        }
    }

    fn lock_durable(
        state: &RegistryState,
    ) -> std::result::Result<Option<fs::File>, CapabilityError> {
        let Some(path) = state.store_path.as_ref() else {
            return Ok(None);
        };
        let lock_path = path.with_extension("json.lock");
        if let Some(parent) = lock_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)
                .map_err(|error| CapabilityError::Store(error.to_string()))?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|error| CapabilityError::Store(error.to_string()))?;
        file.lock_exclusive()
            .map_err(|error| CapabilityError::Store(error.to_string()))?;
        Ok(Some(file))
    }

    fn reload_if_durable(state: &mut RegistryState) -> std::result::Result<(), CapabilityError> {
        let Some(path) = state.store_path.as_ref() else {
            return Ok(());
        };
        if !path.exists() {
            return Ok(());
        }
        let bytes = fs::read(path).map_err(|error| CapabilityError::Store(error.to_string()))?;
        let snapshot: RegistrySnapshot = serde_json::from_slice(&bytes)
            .map_err(|error| CapabilityError::Store(error.to_string()))?;
        state.entries = snapshot.entries;
        state.counter = snapshot.counter;
        Ok(())
    }

    fn persist_if_durable(state: &RegistryState) -> std::result::Result<(), CapabilityError> {
        let Some(path) = state.store_path.as_ref() else {
            return Ok(());
        };
        let Some(parent) = path.parent() else {
            return Ok(());
        };
        if !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|error| CapabilityError::Store(error.to_string()))?;
        }
        let snapshot = RegistrySnapshot {
            entries: state.entries.clone(),
            counter: state.counter,
        };
        let bytes = serde_json::to_vec_pretty(&snapshot)
            .map_err(|error| CapabilityError::Store(error.to_string()))?;
        let tmp = parent.join(format!(".grants.tmp.{}", std::process::id()));
        let mut file =
            fs::File::create(&tmp).map_err(|error| CapabilityError::Store(error.to_string()))?;
        file.write_all(&bytes)
            .map_err(|error| CapabilityError::Store(error.to_string()))?;
        file.sync_all()
            .map_err(|error| CapabilityError::Store(error.to_string()))?;
        fs::rename(&tmp, path).map_err(|error| CapabilityError::Store(error.to_string()))?;
        Ok(())
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub struct CapabilityReservation {
    registry: Arc<CapabilityRegistry>,
    hash: String,
    active: bool,
}

impl CapabilityReservation {
    pub fn commit(mut self) {
        self.active = false;
    }
}

impl Drop for CapabilityReservation {
    fn drop(&mut self) {
        if self.active {
            self.registry.restore(&self.hash);
        }
    }
}

fn token_hash(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatelessTokenPayload {
    pub id: String,
    pub key_id: String,
    pub actor: ActorIdentity,
    pub request: CapabilityRequest,
    pub issued_at_unix: u64,
    pub expires_at_unix: u64,
}

/// Stateless HMAC-SHA256 capability authority for remote/multi-host workers
/// that do not share a local `.goodtime/grants.json` file.
#[derive(Clone)]
pub struct StatelessCapabilityAuthority {
    active_key_id: String,
    keys: BTreeMap<String, Zeroizing<Vec<u8>>>,
    revoked_ids: BTreeSet<String>,
}

impl fmt::Debug for StatelessCapabilityAuthority {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StatelessCapabilityAuthority")
            .field("active_key_id", &self.active_key_id)
            .field("key_ids", &self.keys.keys().collect::<Vec<_>>())
            .field("revoked_ids", &self.revoked_ids)
            .finish()
    }
}

impl StatelessCapabilityAuthority {
    pub fn new(
        key_id: impl Into<String>,
        secret: Vec<u8>,
    ) -> std::result::Result<Self, CapabilityError> {
        let key_id = key_id.into();
        if key_id.trim().is_empty() {
            return Err(CapabilityError::Store(
                "stateless key_id cannot be empty".into(),
            ));
        }
        if secret.len() < 16 {
            return Err(CapabilityError::Store(
                "stateless HMAC secret must be at least 16 bytes".into(),
            ));
        }
        let mut keys = BTreeMap::new();
        keys.insert(key_id.clone(), Zeroizing::new(secret));
        Ok(Self {
            active_key_id: key_id,
            keys,
            revoked_ids: BTreeSet::new(),
        })
    }

    pub fn add_verification_key(
        &mut self,
        key_id: impl Into<String>,
        secret: Vec<u8>,
    ) -> std::result::Result<(), CapabilityError> {
        let key_id = key_id.into();
        if key_id.trim().is_empty() || secret.len() < 16 {
            return Err(CapabilityError::Store(
                "invalid verification key id or secret length".into(),
            ));
        }
        self.keys.insert(key_id, Zeroizing::new(secret));
        Ok(())
    }

    pub fn revoke_key(&mut self, key_id: &str) {
        self.keys.remove(key_id);
    }

    pub fn revoke_token_id(&mut self, id: impl Into<String>) {
        self.revoked_ids.insert(id.into());
    }

    pub fn issue(
        &self,
        actor: ActorIdentity,
        request: CapabilityRequest,
        ttl_secs: u64,
    ) -> std::result::Result<(String, StatelessTokenPayload), CapabilityError> {
        actor.validate()?;
        if ttl_secs == 0 {
            return Err(CapabilityError::Store(
                "stateless capability ttl_secs must be greater than zero".into(),
            ));
        }
        let secret = self.keys.get(&self.active_key_id).ok_or_else(|| {
            CapabilityError::Store("active signing key missing or revoked".into())
        })?;
        let now = unix_now();
        let payload = StatelessTokenPayload {
            id: random_hex(16)?,
            key_id: self.active_key_id.clone(),
            actor,
            request,
            issued_at_unix: now,
            expires_at_unix: now.saturating_add(ttl_secs),
        };
        let encoded = serde_json::to_vec(&payload)
            .map_err(|err| CapabilityError::Store(format!("encode stateless token: {err}")))?;
        let mac = hmac_sha256(secret.as_slice(), &encoded);
        let token = format!("gts-tok.v1.{}.{}", hex_encode(&encoded), hex_encode(&mac));
        Ok((token, payload))
    }

    pub fn verify(
        &self,
        token: &str,
        actor: &ActorIdentity,
        request: &CapabilityRequest,
    ) -> std::result::Result<StatelessTokenPayload, CapabilityError> {
        actor.validate()?;
        let rest = token
            .strip_prefix("gts-tok.v1.")
            .ok_or(CapabilityError::NotFound)?;
        let (payload_hex, mac_hex) = rest.split_once('.').ok_or(CapabilityError::NotFound)?;
        let payload_bytes = hex_decode(payload_hex).ok_or(CapabilityError::NotFound)?;
        let provided_mac = hex_decode(mac_hex).ok_or(CapabilityError::NotFound)?;
        let payload: StatelessTokenPayload =
            serde_json::from_slice(&payload_bytes).map_err(|_| CapabilityError::NotFound)?;
        let secret = self
            .keys
            .get(&payload.key_id)
            .ok_or(CapabilityError::Revoked)?;
        let expected_mac = hmac_sha256(secret.as_slice(), &payload_bytes);
        if !ct_eq(&expected_mac, &provided_mac) {
            return Err(CapabilityError::NotFound);
        }
        if self.revoked_ids.contains(&payload.id) {
            return Err(CapabilityError::Revoked);
        }
        let now = unix_now();
        if now > payload.expires_at_unix {
            return Err(CapabilityError::Expired);
        }
        if &payload.actor != actor {
            return Err(CapabilityError::ActorMismatch);
        }
        if &payload.request != request {
            return Err(CapabilityError::RequestMismatch);
        }
        Ok(payload)
    }
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut k_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        let hashed = Sha256::digest(key);
        k_block[..32].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn random_hex(bytes_len: usize) -> std::result::Result<String, CapabilityError> {
    let mut buf = vec![0u8; bytes_len];
    getrandom::getrandom(&mut buf)
        .map_err(|err| CapabilityError::Store(format!("rng failed: {err}")))?;
    Ok(hex_encode(&buf))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn hex_decode(hex: &str) -> Option<Vec<u8>> {
    if hex.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    for chunk in hex.as_bytes().chunks_exact(2) {
        let s = std::str::from_utf8(chunk).ok()?;
        let byte = u8::from_str_radix(s, 16).ok()?;
        out.push(byte);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(role: ActorRole) -> ActorIdentity {
        ActorIdentity {
            role,
            session: "s".into(),
        }
    }

    fn request() -> CapabilityRequest {
        CapabilityRequest {
            kind: CapabilityKind::Review,
            run: "001-demo".into(),
            node: Some("N-001".into()),
            round: Some(1),
            tree_sha256: Some("tree".into()),
            subject: None,
            operation: "review".into(),
            scope: "N-001".into(),
        }
    }

    #[test]
    fn token_is_single_use_and_exactly_bound() {
        let registry = Arc::new(CapabilityRegistry::default());
        let actor = actor(ActorRole::Review);
        let token = registry.issue(actor.clone(), request()).unwrap();
        let reservation = registry.reserve(Some(&token), &actor, request()).unwrap();
        assert!(registry.reserve(Some(&token), &actor, request()).is_err());
        drop(reservation);
        assert!(registry.reserve(Some(&token), &actor, request()).is_ok());
    }

    #[test]
    fn wrong_actor_and_scope_are_rejected() {
        let registry = Arc::new(CapabilityRegistry::default());
        let reviewer = actor(ActorRole::Review);
        let token = registry.issue(reviewer.clone(), request()).unwrap();
        assert!(matches!(
            registry.reserve(Some(&token), &actor(ActorRole::Meta), request()),
            Err(CapabilityError::ActorMismatch)
        ));
        let mut wrong = request();
        wrong.node = Some("N-002".into());
        assert!(matches!(
            registry.reserve(Some(&token), &reviewer, wrong),
            Err(CapabilityError::RequestMismatch)
        ));
    }

    #[test]
    fn failed_reservation_is_restored() {
        let registry = Arc::new(CapabilityRegistry::default());
        let actor = actor(ActorRole::Review);
        let token = registry.issue(actor.clone(), request()).unwrap();
        {
            let _reservation = registry.reserve(Some(&token), &actor, request()).unwrap();
        }
        assert!(registry.reserve(Some(&token), &actor, request()).is_ok());
    }

    #[test]
    fn object_cannot_review_or_observe() {
        assert!(authorize(&actor(ActorRole::Object), Action::Review).is_err());
        assert!(authorize(&actor(ActorRole::Object), Action::Observe).is_err());
    }

    #[test]
    fn review_cannot_mutate_declarations() {
        assert!(authorize(&actor(ActorRole::Review), Action::MutateDeclarations).is_err());
    }

    #[test]
    fn durable_grants_survive_reload_and_enforce_ttl_and_revocation() {
        let dir = tempfile::tempdir().unwrap();
        let grants = dir.path().join("grants.json");
        let reviewer = actor(ActorRole::Review);

        let reg1 = Arc::new(CapabilityRegistry::open(&grants).unwrap());
        let (token, expires_at) = reg1
            .issue_with_ttl(reviewer.clone(), request(), 60)
            .unwrap();
        assert!(expires_at > 0);
        let (revoked_token, _) = reg1
            .issue_with_ttl(reviewer.clone(), request(), 60)
            .unwrap();
        reg1.revoke(&revoked_token).unwrap();

        // Simulate a separate process opening the same grant store.
        let reg2 = Arc::new(CapabilityRegistry::open(&grants).unwrap());
        assert!(matches!(
            reg2.reserve(Some(&revoked_token), &reviewer, request()),
            Err(CapabilityError::Revoked)
        ));
        let reservation = reg2.reserve(Some(&token), &reviewer, request()).unwrap();
        reservation.commit();

        // Reloading again sees the token as consumed.
        let reg3 = Arc::new(CapabilityRegistry::open(&grants).unwrap());
        assert!(matches!(
            reg3.reserve(Some(&token), &reviewer, request()),
            Err(CapabilityError::Consumed)
        ));

        // Expired token fails closed.
        let (expired_token, _) = reg3.issue_with_ttl(reviewer.clone(), request(), 1).unwrap();
        {
            let mut state = reg3.inner.lock().unwrap();
            let entry = state.entries.get_mut(&token_hash(&expired_token)).unwrap();
            entry.expires_at_unix = Some(1);
            CapabilityRegistry::persist_if_durable(&state).unwrap();
        }
        assert!(matches!(
            reg3.reserve(Some(&expired_token), &reviewer, request()),
            Err(CapabilityError::Expired)
        ));
    }

    #[test]
    fn automatically_issued_capabilities_do_not_grow_the_durable_store() {
        let dir = tempfile::tempdir().unwrap();
        let grants = dir.path().join("grants.json");
        let reviewer = actor(ActorRole::Review);
        let registry = Arc::new(CapabilityRegistry::open(&grants).unwrap());
        let _reservation = registry.reserve(None, &reviewer, request()).unwrap();
        assert!(!grants.exists());
    }

    #[test]
    fn only_review_actors_can_dispose_survivors() {
        assert!(authorize(&actor(ActorRole::Review), Action::SemanticReview).is_ok());
        assert!(authorize(&actor(ActorRole::Object), Action::SemanticReview).is_err());
        assert!(authorize(&actor(ActorRole::Meta), Action::SemanticReview).is_err());
        assert!(authorize(&actor(ActorRole::Operator), Action::SemanticReview).is_err());
    }

    #[test]
    fn stateless_authority_debug_output_redacts_secrets() {
        let authority =
            StatelessCapabilityAuthority::new("k1", b"super-secret-hmac-key".to_vec()).unwrap();
        let rendered = format!("{authority:?}");
        assert!(!rendered.contains("super-secret-hmac-key"));
        assert!(rendered.contains("k1"));
    }

    #[test]
    fn stateless_hmac_tokens_verify_across_authorities_and_fail_closed() {
        let secret_k1 = b"remote-worker-secret-key-0001".to_vec();
        let secret_k2 = b"remote-worker-secret-key-0002".to_vec();
        let issuer = StatelessCapabilityAuthority::new("k1", secret_k1.clone()).unwrap();
        let mut verifier = StatelessCapabilityAuthority::new("k2", secret_k2).unwrap();
        verifier.add_verification_key("k1", secret_k1).unwrap();

        let reviewer = actor(ActorRole::Review);
        let (token, payload) = issuer.issue(reviewer.clone(), request(), 60).unwrap();
        let verified = verifier.verify(&token, &reviewer, &request()).unwrap();
        assert_eq!(verified, payload);

        // Tampered token fails closed.
        let mut tampered = token.clone();
        let last = tampered.pop().unwrap();
        tampered.push(if last == '0' { '1' } else { '0' });
        assert!(matches!(
            verifier.verify(&tampered, &reviewer, &request()),
            Err(CapabilityError::NotFound)
        ));

        // Actor and request mismatches fail closed.
        assert!(matches!(
            verifier.verify(&token, &actor(ActorRole::Operator), &request()),
            Err(CapabilityError::ActorMismatch)
        ));
        let mut other_req = request();
        other_req.scope = "other".into();
        assert!(matches!(
            verifier.verify(&token, &reviewer, &other_req),
            Err(CapabilityError::RequestMismatch)
        ));

        // Token-id revocation and key-id revocation fail closed.
        let mut revoked_verifier = verifier.clone();
        revoked_verifier.revoke_token_id(payload.id);
        assert!(matches!(
            revoked_verifier.verify(&token, &reviewer, &request()),
            Err(CapabilityError::Revoked)
        ));
        verifier.revoke_key("k1");
        assert!(matches!(
            verifier.verify(&token, &reviewer, &request()),
            Err(CapabilityError::Revoked)
        ));
    }
}
