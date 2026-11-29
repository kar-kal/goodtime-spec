use gts_model::{ActorIdentity, ActorRole};
use gts_port::{HostLifecycle, PortError, SpawnRequest, SpawnResult};
use gts_workflow::{SessionState, SessionStatus};
use std::collections::BTreeMap;

struct FakeHost {
    sessions: BTreeMap<String, SessionState>,
}

impl HostLifecycle for FakeHost {
    fn spawn(&mut self, request: SpawnRequest) -> Result<SpawnResult, PortError> {
        if request.actor.role != ActorRole::Meta {
            return Err(PortError::Rejected("only meta can spawn".into()));
        }
        self.sessions.insert(
            request.session.clone(),
            SessionState {
                node: request.node.clone(),
                round: 1,
                parent: request.parent,
                status: SessionStatus::Active,
            },
        );
        Ok(SpawnResult {
            session: request.session,
            node: request.node,
            round: 1,
            status: "active".into(),
        })
    }

    fn wait(&self, session: &str) -> Result<SessionState, PortError> {
        self.sessions
            .get(session)
            .cloned()
            .ok_or_else(|| PortError::Rejected("unknown session".into()))
    }

    fn cancel(
        &mut self,
        _actor: &ActorIdentity,
        session: &str,
        _reason: &str,
    ) -> Result<(), PortError> {
        let state = self
            .sessions
            .get_mut(session)
            .ok_or_else(|| PortError::Rejected("unknown session".into()))?;
        state.status = SessionStatus::Cancelled;
        Ok(())
    }

    fn notify(&mut self, _message: &str) -> Result<(), PortError> {
        Ok(())
    }
}

#[test]
fn fake_host_enforces_role_and_lifecycle() {
    let mut host = FakeHost {
        sessions: BTreeMap::new(),
    };
    let meta = ActorIdentity {
        role: ActorRole::Meta,
        session: "m".into(),
    };
    let object = ActorIdentity {
        role: ActorRole::Object,
        session: "o".into(),
    };
    assert!(
        host.spawn(SpawnRequest {
            actor: object,
            session: "w".into(),
            node: "N-001".into(),
            parent: "m".into()
        })
        .is_err()
    );
    host.spawn(SpawnRequest {
        actor: meta,
        session: "w".into(),
        node: "N-001".into(),
        parent: "m".into(),
    })
    .unwrap();
    assert_eq!(host.wait("w").unwrap().status, SessionStatus::Active);
    host.cancel(
        &ActorIdentity {
            role: ActorRole::Meta,
            session: "m".into(),
        },
        "w",
        "stop",
    )
    .unwrap();
    assert_eq!(host.wait("w").unwrap().status, SessionStatus::Cancelled);
}
