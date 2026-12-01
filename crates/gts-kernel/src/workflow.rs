//! Node execution, review, session, delivery, and reopen workflows.

use super::*;
use crate::evidence::ensure_red;

impl App {
    pub fn start(&self, actor: &ActorIdentity, node: &str) -> Result<Event, AppError> {
        self.start_inner(actor, node, None)
    }

    pub fn start_with_lease(
        &self,
        actor: &ActorIdentity,
        node: &str,
        execution: gts_identity::WorkLeaseExecution,
    ) -> Result<Event, AppError> {
        self.start_inner(actor, node, Some(execution))
    }

    fn start_inner(
        &self,
        actor: &ActorIdentity,
        node: &str,
        lease: Option<gts_identity::WorkLeaseExecution>,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::StartWork)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if let Some(id) = self.current_operation_id() {
            if let Some(event) = snapshot.events.events.iter().find(|event| {
                event.operation_id.as_deref() == Some(&id)
                    && event.actor == *actor
                    && matches!(&event.body, EventBody::Started { node: started, .. } if started == node)
            }) {
                return Ok(event.clone());
            }
        }
        let declaration = snapshot
            .graph
            .node(node)
            .ok_or_else(|| reject(format!("unknown node {node}")))?;
        if declaration.owner != actor.role {
            return Err(reject(format!(
                "{node} is owned by {:?}",
                declaration.owner
            )));
        }
        let round = workflow.rounds.get(node).copied().unwrap_or(0) + 1;
        let tree = match &lease {
            Some(execution) => {
                let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
                self.verify_work_lease_execution(
                    execution,
                    crate::lease::WorkLeaseBinding {
                        run_id: &snapshot.graph.run.id,
                        node,
                        round,
                        session: &actor.session,
                        action: "start",
                        tree_sha256: Some(&tree.tree_sha256),
                        revoked: lease_revoked(&snapshot.events, &execution.lease.claim.lease_id),
                        events: &snapshot.events,
                    },
                )?;
                Some(tree)
            }
            None if snapshot.graph.run.profile == gts_model::Profile::Strict => {
                return Err(reject("strict start requires a signed work lease"));
            }
            None => None,
        };
        if snapshot.graph.run.kind == RunKind::Code {
            for test in snapshot
                .graph
                .tests
                .iter()
                .filter(|test| test.node.as_deref() == Some(node))
            {
                ensure_red(&snapshot, test, &self.root, self.evidence.as_ref())?;
            }
        }
        let mut bodies = vec![EventBody::Started {
            node: node.into(),
            round,
            tree_sha256: tree.map(|tree| tree.tree_sha256),
            lease: lease.map(Box::new),
        }];
        match workflow.sessions.get(&actor.session) {
            Some(state)
                if state.status == gts_workflow::SessionStatus::Active
                    && state.node == node
                    && state.round == round => {}
            Some(state) if state.parent == "local-cli" => bodies.insert(
                0,
                EventBody::SessionStarted {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    parent: "local-cli".into(),
                },
            ),
            Some(_) => {
                return Err(reject(format!(
                    "actor session {} is not actively bound to {node} round {round}",
                    actor.session
                )));
            }
            None => bodies.insert(
                0,
                EventBody::SessionStarted {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    parent: "local-cli".into(),
                },
            ),
        }
        let mut added = self.append_many(actor, bodies, false)?;
        Ok(added.pop().expect("start event"))
    }

    pub fn produce(&self, actor: &ActorIdentity, node: &str) -> Result<Event, AppError> {
        authorize(actor, Action::ProduceWork)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if let Some(id) = self.current_operation_id() {
            if let Some(event) = snapshot.events.events.iter().find(|event| {
                event.operation_id.as_deref() == Some(&id)
                    && event.actor == *actor
                    && matches!(&event.body, EventBody::Produced { node: produced, .. } if produced == node)
            }) {
                return Ok(event.clone());
            }
        }
        let round = workflow.rounds.get(node).copied().unwrap_or(0);
        let execution = snapshot
            .events
            .events
            .iter()
            .rev()
            .find_map(|event| match &event.body {
                EventBody::Started {
                    node: started,
                    round: started_round,
                    lease,
                    ..
                } if started == node && *started_round == round => lease.clone(),
                _ => None,
            });
        match &execution {
            Some(execution) => self.verify_work_lease_execution(
                execution,
                crate::lease::WorkLeaseBinding {
                    run_id: &snapshot.graph.run.id,
                    node,
                    round,
                    session: &actor.session,
                    action: "produce",
                    tree_sha256: None,
                    revoked: lease_revoked(&snapshot.events, &execution.lease.claim.lease_id),
                    events: &snapshot.events,
                },
            )?,
            None if snapshot.graph.run.profile == gts_model::Profile::Strict => {
                return Err(reject("strict produce requires a leased start"));
            }
            None => {}
        }
        let mut added = self.append_many(
            actor,
            vec![
                EventBody::SessionFinished {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    outcome: SessionOutcome::Completed,
                    reason: String::new(),
                },
                EventBody::Produced {
                    node: node.into(),
                    round,
                },
            ],
            false,
        )?;
        Ok(added.remove(1))
    }

    pub fn review(
        &self,
        actor: &ActorIdentity,
        node: &str,
        verdict: Verdict,
        report: &str,
    ) -> Result<Event, AppError> {
        self.review_with_capability(actor, None, node, verdict, report)
    }

    pub fn review_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        node: &str,
        verdict: Verdict,
        report: &str,
    ) -> Result<Event, AppError> {
        self.review_inner(
            actor,
            token,
            ReviewRequest {
                node,
                verdict,
                report,
                expected_report_sha256: None,
                attestation: None,
            },
        )
    }

    pub fn review_with_attestation(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        node: &str,
        verdict: Verdict,
        report: &str,
        attestation: &gts_identity::ReviewAttestation,
    ) -> Result<Event, AppError> {
        self.review_inner(
            actor,
            token,
            ReviewRequest {
                node,
                verdict,
                report,
                expected_report_sha256: None,
                attestation: Some(attestation),
            },
        )
    }

    pub fn review_attested(
        &self,
        actor: &ActorIdentity,
        node: &str,
        verdict: Verdict,
        report: &str,
        expected_report_sha256: &str,
    ) -> Result<Event, AppError> {
        self.review_inner(
            actor,
            None,
            ReviewRequest {
                node,
                verdict,
                report,
                expected_report_sha256: Some(expected_report_sha256),
                attestation: None,
            },
        )
    }

    fn review_inner(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        request: ReviewRequest<'_>,
    ) -> Result<Event, AppError> {
        let ReviewRequest {
            node,
            verdict,
            report,
            expected_report_sha256,
            attestation,
        } = request;
        authorize(actor, Action::Review)?;
        let snapshot = self.snapshot()?;
        if let Some(id) = self.current_operation_id() {
            if let Some(event) = snapshot.events.events.iter().find(|event| {
                event.operation_id.as_deref() == Some(&id)
                    && event.actor == *actor
                    && matches!(&event.body, EventBody::Review {
                        node: reviewed,
                        verdict: seen_verdict,
                        report: seen_report,
                        report_sha256,
                        ..
                    } if reviewed == node
                        && *seen_verdict == verdict
                        && seen_report == report
                        && expected_report_sha256.is_none_or(|expected| expected == report_sha256))
            }) {
                return Ok(event.clone());
            }
        }
        if !self
            .evidence
            .evidence_excluded(report, &snapshot.graph.scope)?
        {
            return Err(reject(
                "review report must be outside the evidence scope (for example reviews/N-001.md)",
            ));
        }
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let round = workflow.rounds.get(node).copied().unwrap_or(0);
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let (report_hash, _report_bytes) = read_report_hash(
            &self.root,
            report,
            self.artifacts.as_ref(),
            self.workspace.as_ref(),
        )?;
        if expected_report_sha256.is_some_and(|expected| expected != report_hash) {
            return Err(reject("review report hash does not match attestation"));
        }
        if let Some(attestation) = attestation {
            verify_review_attestation(
                attestation,
                node,
                round,
                verdict,
                &report_hash,
                &tree.tree_sha256,
            )?;
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Review,
            Some(node),
            Some(round),
            Some(&tree.tree_sha256),
            Some(report),
            "review",
            node,
        )?;
        let mut bodies = Vec::new();
        if let Some(state) = workflow.sessions.get(&actor.session) {
            if state.parent != "local-cli" {
                if state.status != gts_workflow::SessionStatus::Active
                    || state.node != node
                    || state.round != round
                {
                    return Err(reject(format!(
                        "review session {} is not actively bound to {node} round {round}",
                        actor.session
                    )));
                }
                bodies.push(EventBody::SessionFinished {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    outcome: SessionOutcome::Completed,
                    reason: String::new(),
                });
            }
        }
        bodies.push(EventBody::Review {
            node: node.into(),
            round,
            verdict,
            report: report.into(),
            report_sha256: report_hash,
            tree_sha256: tree.tree_sha256.clone(),
            attestation: attestation.cloned(),
        });
        let mut added = self.append_many_with_tree(actor, bodies, true, Some(&tree.tree_sha256))?;
        reservation.commit();
        Ok(added.pop().expect("review event"))
    }

    pub fn block(
        &self,
        actor: &ActorIdentity,
        node: &str,
        reason: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.append(
            actor,
            EventBody::Blocked {
                node: node.into(),
                reason: reason.into(),
            },
            false,
        )
    }

    pub fn retry(&self, actor: &ActorIdentity, node: &str) -> Result<Event, AppError> {
        authorize(actor, Action::StartWork)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if let Some(id) = self.current_operation_id() {
            if let Some(event) = snapshot.events.events.iter().find(|event| {
                event.operation_id.as_deref() == Some(&id)
                    && event.actor == *actor
                    && matches!(&event.body, EventBody::Retried { node: retried, .. } if retried == node)
            }) {
                return Ok(event.clone());
            }
        }
        let round = workflow.rounds.get(node).copied().unwrap_or(0) + 1;
        let mut bodies = vec![EventBody::Retried {
            node: node.into(),
            round,
        }];
        match workflow.sessions.get(&actor.session) {
            Some(state)
                if state.status == gts_workflow::SessionStatus::Active
                    && state.node == node
                    && state.round == round => {}
            Some(state) if state.parent == "local-cli" => bodies.insert(
                0,
                EventBody::SessionStarted {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    parent: "local-cli".into(),
                },
            ),
            Some(_) => {
                return Err(reject(format!(
                    "actor session {} is not actively bound to {node} round {round}",
                    actor.session
                )));
            }
            None => bodies.insert(
                0,
                EventBody::SessionStarted {
                    session: actor.session.clone(),
                    node: node.into(),
                    round,
                    parent: "local-cli".into(),
                },
            ),
        }
        let mut added = self.append_many(actor, bodies, false)?;
        Ok(added.pop().expect("retry event"))
    }

    pub fn spawn_session(
        &self,
        actor: &ActorIdentity,
        node: &str,
        session: &str,
        parent: &str,
    ) -> Result<Event, AppError> {
        self.spawn_session_for_role(actor, gts_model::ActorRole::Object, node, session, parent)
    }

    pub fn spawn_session_for_role(
        &self,
        actor: &ActorIdentity,
        role: gts_model::ActorRole,
        node: &str,
        session: &str,
        parent: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if let Some(id) = self.current_operation_id() {
            if let Some(event) = snapshot.events.events.iter().find(|event| {
                event.operation_id.as_deref() == Some(&id)
                    && event.actor == *actor
                    && matches!(&event.body, EventBody::SessionStarted {
                        session: started,
                        node: started_node,
                        parent: started_parent,
                        ..
                    } if started == session && started_node == node && started_parent == parent)
            }) {
                return Ok(event.clone());
            }
        }
        let declaration = snapshot
            .graph
            .node(node)
            .ok_or_else(|| reject(format!("unknown node {node}")))?;
        if session.trim().is_empty() || parent.trim().is_empty() || session == parent {
            return Err(reject("session and parent must be non-empty and distinct"));
        }
        if parent != actor.session {
            return Err(reject("parent session must match the spawning actor"));
        }
        let current_round = workflow.rounds.get(node).copied().unwrap_or(0);
        let status = workflow
            .statuses
            .get(node)
            .copied()
            .ok_or_else(|| reject(format!("unknown node {node}")))?;
        let round = match role {
            gts_model::ActorRole::Object => {
                if declaration.owner != role {
                    return Err(reject(format!("{node} is not owned by object actors")));
                }
                if !matches!(
                    status,
                    gts_workflow::NodeStatus::Todo
                        | gts_workflow::NodeStatus::Unmet
                        | gts_workflow::NodeStatus::Reviewing
                ) {
                    return Err(reject(format!(
                        "{node} cannot spawn an object session from {status:?}"
                    )));
                }
                if workflow.sessions.values().any(|state| {
                    state.status == gts_workflow::SessionStatus::Active && state.node == node
                }) {
                    return Err(reject(format!("{node} already has an active session")));
                }
                current_round + 1
            }
            gts_model::ActorRole::Review => {
                if status != gts_workflow::NodeStatus::Reviewing || current_round == 0 {
                    return Err(reject(format!("{node} is not ready for review")));
                }
                current_round
            }
            _ => return Err(reject("child session role must be object or review")),
        };
        self.append(
            actor,
            EventBody::SessionStarted {
                session: session.into(),
                node: node.into(),
                round,
                parent: parent.into(),
            },
            false,
        )
    }

    pub fn session_wait(&self, session: &str) -> Result<gts_workflow::SessionState, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        workflow
            .sessions
            .get(session)
            .cloned()
            .ok_or_else(|| reject(format!("unknown session {session}")))
    }

    pub fn cancel_session(
        &self,
        actor: &ActorIdentity,
        session: &str,
        reason: &str,
    ) -> Result<Event, AppError> {
        self.finish_session(actor, session, SessionOutcome::Cancelled, reason)
    }

    pub fn timeout_session(
        &self,
        actor: &ActorIdentity,
        session: &str,
        reason: &str,
    ) -> Result<Event, AppError> {
        self.finish_session(actor, session, SessionOutcome::TimedOut, reason)
    }

    fn finish_session(
        &self,
        actor: &ActorIdentity,
        session: &str,
        outcome: SessionOutcome,
        reason: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let state = workflow
            .sessions
            .get(session)
            .ok_or_else(|| reject(format!("unknown session {session}")))?;
        if state.status != gts_workflow::SessionStatus::Active {
            return Err(reject("session is not active"));
        }
        if state.parent != "local-cli" && state.parent != actor.session {
            return Err(reject(
                "only the parent session can finish this child session",
            ));
        }
        let node = state.node.clone();
        let round = state.round;
        let mut added = self.append_many(
            actor,
            vec![
                EventBody::SessionFinished {
                    session: session.into(),
                    node: node.clone(),
                    round,
                    outcome,
                    reason: reason.into(),
                },
                EventBody::Blocked {
                    node,
                    reason: reason.into(),
                },
            ],
            false,
        )?;
        Ok(added.remove(1))
    }

    pub fn deliver(&self, actor: &ActorIdentity) -> Result<Event, AppError> {
        self.deliver_with_capability(actor, None)
    }

    pub fn deliver_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Deliver)?;
        let report = self.check()?;
        if !report.ok {
            return Err(reject(format!(
                "delivery blocked by {} failing rule(s)",
                report.failures.len()
            )));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Delivery,
            None,
            None,
            Some(&report.tree_sha256),
            None,
            "deliver",
            &report.tree_sha256,
        )?;
        let mut events = self.append_many_with_tree(
            actor,
            vec![EventBody::Delivered],
            false,
            Some(&report.tree_sha256),
        )?;
        reservation.commit();
        Ok(events.remove(0))
    }

    pub fn reopen(&self, actor: &ActorIdentity, reason: &str) -> Result<Event, AppError> {
        self.reopen_with_capability(actor, None, reason)
    }

    pub fn reopen_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        reason: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Reopen)?;
        if reason.trim().is_empty() {
            return Err(reject("reopen requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status != RunStatus::Delivered {
            return Err(reject("only a delivered run can be reopened"));
        }
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Reopen,
            None,
            None,
            Some(&tree.tree_sha256),
            None,
            "reopen",
            reason,
        )?;
        let event = self.append(
            actor,
            EventBody::Reopened {
                reason: reason.into(),
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
    }
}

struct ReviewRequest<'a> {
    node: &'a str,
    verdict: Verdict,
    report: &'a str,
    expected_report_sha256: Option<&'a str>,
    attestation: Option<&'a gts_identity::ReviewAttestation>,
}

fn verify_review_attestation(
    attestation: &gts_identity::ReviewAttestation,
    node: &str,
    round: u32,
    verdict: Verdict,
    report_sha256: &str,
    tree_sha256: &str,
) -> Result<(), AppError> {
    gts_identity::verify_review(attestation)?;
    let claim = &attestation.claim;
    let expected_verdict = match verdict {
        Verdict::Pass => "pass",
        Verdict::Fail => "fail",
    };
    claim
        .validate_for(node, round, expected_verdict, report_sha256, tree_sha256)
        .map_err(|error| reject(error.to_string()))?;
    Ok(())
}

fn lease_revoked(events: &EventLog, lease_id: &str) -> bool {
    events.events.iter().any(|event| {
        matches!(
            &event.body,
            EventBody::WorkLeaseRevoked { lease_id: seen, .. } if seen == lease_id
        )
    })
}
