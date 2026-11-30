//! Role checks and typed, single-use capability reservations.

use gts_model::{ActorIdentity, ActorRole, ModelError, Result};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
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
        Action::SemanticReview => actor.role == ActorRole::Review,
        Action::Approve => matches!(actor.role, ActorRole::Operator | ActorRole::Meta),
        Action::Escalate
        | Action::ResolveEscalation
        | Action::RevisePlan
        | Action::CloseCycle
        | Action::RenewCycle
        | Action::PruneArtifacts => matches!(actor.role, ActorRole::Meta | ActorRole::Operator),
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

#[derive(Debug, Clone)]
struct Entry {
    actor: ActorIdentity,
    request: CapabilityRequest,
    consumed: bool,
}

#[derive(Debug, Default)]
struct RegistryState {
    entries: BTreeMap<String, Entry>,
    counter: u64,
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
    pub fn issue(&self, actor: ActorIdentity, request: CapabilityRequest) -> Result<String> {
        actor.validate()?;
        let mut state = self.inner.lock().expect("capability registry poisoned");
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
            },
        );
        Ok(token)
    }

    pub fn reserve(
        self: &Arc<Self>,
        token: Option<&str>,
        actor: &ActorIdentity,
        request: CapabilityRequest,
    ) -> std::result::Result<CapabilityReservation, CapabilityError> {
        actor.validate()?;
        let mut state = self.inner.lock().expect("capability registry poisoned");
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
                    },
                );
                hash
            }
        };
        let entry = state
            .entries
            .get_mut(&hash)
            .ok_or(CapabilityError::NotFound)?;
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
        Ok(CapabilityReservation {
            registry: Arc::clone(self),
            hash,
            active: true,
        })
    }

    fn restore(&self, hash: &str) {
        if let Ok(mut state) = self.inner.lock() {
            if let Some(entry) = state.entries.get_mut(hash) {
                entry.consumed = false;
            }
        }
    }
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
    fn only_review_actors_can_dispose_survivors() {
        assert!(authorize(&actor(ActorRole::Review), Action::SemanticReview).is_ok());
        assert!(authorize(&actor(ActorRole::Object), Action::SemanticReview).is_err());
        assert!(authorize(&actor(ActorRole::Meta), Action::SemanticReview).is_err());
        assert!(authorize(&actor(ActorRole::Operator), Action::SemanticReview).is_err());
    }
}
