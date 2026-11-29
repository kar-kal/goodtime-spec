//! Workflow state is projected from the append-only event log.

use gts_model::{EventBody, EventLog, ModelError, RunGraph, Verdict};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projection {
    pub statuses: BTreeMap<String, NodeStatus>,
    pub rounds: BTreeMap<String, u32>,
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

    for event in &events.events {
        match &event.body {
            EventBody::Started { node, round }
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
                        if current == NodeStatus::Passed {
                            match verdict {
                                Verdict::Pass => NodeStatus::Passed,
                                Verdict::Fail => NodeStatus::Reviewing,
                            }
                        } else {
                            if current != NodeStatus::Reviewing {
                                return Err(invalid(node, "review", current));
                            }
                            match verdict {
                                Verdict::Pass => NodeStatus::Passed,
                                Verdict::Fail => NodeStatus::Reviewing,
                            }
                        }
                    }
                    EventBody::Retried { .. } => {
                        if !matches!(current, NodeStatus::Reviewing | NodeStatus::Unmet) {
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
            EventBody::Observation(_)
            | EventBody::RedObservation(_)
            | EventBody::Semantic { .. }
            | EventBody::SemanticReviewed { .. }
            | EventBody::Approved { .. } => {}
        }
    }

    Ok(Projection {
        statuses,
        rounds,
        run_status,
    })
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
