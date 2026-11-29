//! Role and capability checks at the execution boundary.

use gts_model::{ActorIdentity, ActorRole, ModelError};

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
}

#[derive(Debug, thiserror::Error)]
pub enum CapabilityError {
    #[error("actor {role:?} cannot {action}")]
    Denied { role: ActorRole, action: String },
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
        Action::Observe | Action::Semantic => {
            matches!(
                actor.role,
                ActorRole::Review | ActorRole::Operator | ActorRole::Meta
            )
        }
        Action::SemanticReview => actor.role == ActorRole::Review,
        Action::Approve => matches!(actor.role, ActorRole::Operator | ActorRole::Meta),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(role: ActorRole) -> ActorIdentity {
        ActorIdentity {
            role,
            session: "s".into(),
        }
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
