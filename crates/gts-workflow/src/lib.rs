//! Workflow state is projected from the append-only event log.

use gts_model::{EventBody, EventLog, ModelError, RunGraph, SessionOutcome, Verdict};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeStatus {
    Todo,
    Producing,
    Reviewing,
    Passed,
    Unmet,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Active,
    Delivered,
    Reopened,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Active,
    Completed,
    Cancelled,
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionState {
    pub node: String,
    pub round: u32,
    pub parent: String,
    pub status: SessionStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EscalationState {
    pub node: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projection {
    pub statuses: BTreeMap<String, NodeStatus>,
    pub rounds: BTreeMap<String, u32>,
    pub sessions: BTreeMap<String, SessionState>,
    pub escalations: BTreeMap<String, EscalationState>,
    pub plan_revisions: u32,
    pub run_status: RunStatus,
}

#[derive(Debug, thiserror::Error)]
pub enum WorkflowError {
    #[error("{0}")]
    Model(#[from] ModelError),
    #[error("node {node}: {message}")]
    Transition { node: String, message: String },
    #[error("{message}")]
    Run { message: String },
}

pub fn project(
    graph: &RunGraph,
    events: &EventLog,
) -> std::result::Result<Projection, WorkflowError> {
    events.validate(&graph.run.id)?;
    let mut statuses = BTreeMap::new();
    let mut rounds = BTreeMap::new();
    for node in &graph.nodes {
        statuses.insert(node.id.clone(), NodeStatus::Todo);
        rounds.insert(node.id.clone(), 0);
    }
    let mut run_status = RunStatus::Active;
    let mut review_passes: BTreeMap<(String, u32), BTreeSet<String>> = BTreeMap::new();
    let mut review_fails: BTreeSet<(String, u32)> = BTreeSet::new();
    let mut sessions: BTreeMap<String, SessionState> = BTreeMap::new();
    let mut escalations: BTreeMap<String, EscalationState> = BTreeMap::new();
    let mut plan_revisions = 0;

    for event in &events.events {
        match &event.body {
            EventBody::Started { node, round, .. }
            | EventBody::Produced { node, round }
            | EventBody::Review { node, round, .. }
            | EventBody::Retried { node, round } => {
                let current = *statuses
                    .get(node)
                    .ok_or_else(|| WorkflowError::Transition {
                        node: node.clone(),
                        message: "unknown node".into(),
                    })?;
                if run_status == RunStatus::Delivered
                    && !matches!(&event.body, EventBody::Review { .. })
                {
                    return Err(WorkflowError::Run {
                        message: "delivered run must be reopened before more work".into(),
                    });
                }
                let current_round = rounds[node];
                let expected_round = match &event.body {
                    EventBody::Started { .. } | EventBody::Retried { .. } => current_round + 1,
                    EventBody::Produced { .. } | EventBody::Review { .. } => current_round,
                    _ => unreachable!(),
                };
                if *round != expected_round {
                    return Err(WorkflowError::Transition {
                        node: node.clone(),
                        message: format!("round {round} is not expected round {expected_round}"),
                    });
                }
                let next = match &event.body {
                    EventBody::Started { .. } => {
                        if current != NodeStatus::Todo && current != NodeStatus::Unmet {
                            return Err(invalid(node, "started", current));
                        }
                        NodeStatus::Producing
                    }
                    EventBody::Produced { .. } => {
                        if current != NodeStatus::Producing {
                            return Err(invalid(node, "produced", current));
                        }
                        NodeStatus::Reviewing
                    }
                    EventBody::Review { verdict, .. } => {
                        if !matches!(current, NodeStatus::Reviewing | NodeStatus::Passed) {
                            return Err(invalid(node, "review", current));
                        }
                        let key = (node.clone(), *round);
                        if *verdict == Verdict::Fail {
                            review_fails.insert(key.clone());
                            NodeStatus::Reviewing
                        } else {
                            review_passes
                                .entry(key.clone())
                                .or_default()
                                .insert(event.actor.session.clone());
                            if review_fails.contains(&key) {
                                NodeStatus::Reviewing
                            } else if review_passes[&key].len()
                                >= required_reviews(graph.run.profile)
                            {
                                NodeStatus::Passed
                            } else {
                                NodeStatus::Reviewing
                            }
                        }
                    }
                    EventBody::Retried { .. } => {
                        if !matches!(
                            current,
                            NodeStatus::Reviewing | NodeStatus::Unmet | NodeStatus::Blocked
                        ) {
                            return Err(invalid(node, "retried", current));
                        }
                        NodeStatus::Producing
                    }
                    _ => unreachable!(),
                };
                statuses.insert(node.clone(), next);
                rounds.insert(node.clone(), *round);
                if run_status == RunStatus::Reopened {
                    run_status = RunStatus::Active;
                }
            }
            EventBody::Blocked { node, .. } => {
                if !statuses.contains_key(node) {
                    return Err(WorkflowError::Transition {
                        node: node.clone(),
                        message: "unknown node".into(),
                    });
                }
                if run_status == RunStatus::Delivered {
                    return Err(WorkflowError::Run {
                        message: "delivered run must be reopened before blocking work".into(),
                    });
                }
                statuses.insert(node.clone(), NodeStatus::Blocked);
            }
            EventBody::Reopened { .. } => {
                if run_status != RunStatus::Delivered {
                    return Err(WorkflowError::Run {
                        message: "only a delivered run can be reopened".into(),
                    });
                }
                run_status = RunStatus::Reopened;
            }
            EventBody::Delivered => {
                if !matches!(run_status, RunStatus::Active | RunStatus::Reopened) {
                    return Err(WorkflowError::Run {
                        message: "run is not active or reopened".into(),
                    });
                }
                if graph.nodes.is_empty()
                    || statuses
                        .values()
                        .any(|status| *status != NodeStatus::Passed)
                {
                    return Err(WorkflowError::Run {
                        message: "all nodes must pass before delivery".into(),
                    });
                }
                run_status = RunStatus::Delivered;
            }
            EventBody::SessionStarted {
                session,
                node,
                round,
                parent,
            } => {
                if !statuses.contains_key(node) {
                    return Err(WorkflowError::Transition {
                        node: node.clone(),
                        message: "unknown node".into(),
                    });
                }
                if sessions
                    .get(session)
                    .is_some_and(|state| state.status == SessionStatus::Active)
                {
                    return Err(WorkflowError::Transition {
                        node: node.clone(),
                        message: "session already active".into(),
                    });
                }
                sessions.insert(
                    session.clone(),
                    SessionState {
                        node: node.clone(),
                        round: *round,
                        parent: parent.clone(),
                        status: SessionStatus::Active,
                    },
                );
            }
            EventBody::SessionFinished {
                session,
                node,
                round,
                outcome,
                ..
            } => {
                let state = sessions
                    .get_mut(session)
                    .ok_or_else(|| WorkflowError::Transition {
                        node: node.clone(),
                        message: "unknown session".into(),
                    })?;
                if state.status != SessionStatus::Active
                    || state.node != *node
                    || state.round != *round
                {
                    return Err(WorkflowError::Transition {
                        node: node.clone(),
                        message: "session binding is not active".into(),
                    });
                }
                state.status = match outcome {
                    SessionOutcome::Completed => SessionStatus::Completed,
                    SessionOutcome::Cancelled => SessionStatus::Cancelled,
                    SessionOutcome::TimedOut => SessionStatus::TimedOut,
                };
                if !matches!(outcome, SessionOutcome::Completed) {
                    statuses.insert(node.clone(), NodeStatus::Blocked);
                }
            }
            EventBody::Escalated { id, node, .. } => {
                if !statuses.contains_key(node) {
                    return Err(WorkflowError::Transition {
                        node: node.clone(),
                        message: "unknown node".into(),
                    });
                }
                statuses.insert(node.clone(), NodeStatus::Unmet);
                escalations.insert(
                    id.clone(),
                    EscalationState {
                        node: node.clone(),
                        status: "pending".into(),
                    },
                );
            }
            EventBody::EscalationResolved { id, node, .. } => {
                let state = escalations
                    .get_mut(id)
                    .ok_or_else(|| WorkflowError::Transition {
                        node: node.clone(),
                        message: "unknown escalation".into(),
                    })?;
                if state.node != *node || state.status != "pending" {
                    return Err(WorkflowError::Transition {
                        node: node.clone(),
                        message: "escalation is not pending".into(),
                    });
                }
                state.status = "decided".into();
            }
            EventBody::PlanRevised { .. } => plan_revisions += 1,
            EventBody::CycleClosed { .. } => run_status = RunStatus::Closed,
            EventBody::Observation(_)
            | EventBody::RedObservation(_)
            | EventBody::Semantic { .. }
            | EventBody::SemanticReviewed { .. }
            | EventBody::Approved { .. }
            | EventBody::DeclarationMutated { .. }
            | EventBody::ArtifactsPruned { .. }
            | EventBody::FederatedAttested { .. }
            | EventBody::SnapshotAttested { .. }
            | EventBody::EffectPrepared { .. }
            | EventBody::EffectExecuted { .. }
            | EventBody::WorktreeAssigned { .. }
            | EventBody::WorktreeReconciled { .. }
            | EventBody::WorktreeConflictDetected { .. }
            | EventBody::WorktreeConflictResolved { .. }
            | EventBody::WorkLeaseRevoked { .. }
            | EventBody::AuthorityKeyRotated { .. }
            | EventBody::WorkerEnrolled { .. }
            | EventBody::WorkerRevoked { .. }
            | EventBody::PolicyChanged { .. } => {}
        }
    }

    Ok(Projection {
        statuses,
        rounds,
        sessions,
        escalations,
        plan_revisions,
        run_status,
    })
}

pub fn required_reviews(profile: gts_model::Profile) -> usize {
    match profile {
        gts_model::Profile::Strict => 2,
        gts_model::Profile::Light | gts_model::Profile::Standard => 1,
    }
}

fn invalid(node: &str, event: &str, status: NodeStatus) -> WorkflowError {
    WorkflowError::Transition {
        node: node.into(),
        message: format!("{event} is invalid from {status:?}"),
    }
}

impl Projection {
    pub fn status(&self, node: &str) -> Option<NodeStatus> {
        self.statuses.get(node).copied()
    }
}
