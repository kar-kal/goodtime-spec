use gts_model::{
    ActorIdentity, ActorRole, EventBody, EventLog, Node, Profile, Run, RunGraph, RunKind, now,
};
use gts_workflow::{NodeStatus, project};

fn fixture() -> (RunGraph, EventLog, ActorIdentity) {
    let mut graph = RunGraph::new(Run {
        id: "001-demo".into(),
        name: "Demo".into(),
        kind: RunKind::Code,
        profile: Profile::Standard,
        workspace: ".".into(),
        created: now(),
    });
    graph.nodes.push(Node {
        id: "N-001".into(),
        text: "work".into(),
        implements: vec!["FR-001".into()],
        artifact: None,
        depends_on: vec![],
        owner: ActorRole::Object,
    });
    let actor = ActorIdentity {
        role: ActorRole::Object,
        session: "o".into(),
    };
    (graph, EventLog::empty("001-demo"), actor)
}

#[test]
fn production_and_review_share_one_round() {
    let (graph, mut events, actor) = fixture();
    events
        .append(
            actor.clone(),
            EventBody::Started {
                node: "N-001".into(),
                round: 1,
                tree_sha256: None,
                lease: None,
            },
        )
        .unwrap();
    events
        .append(
            actor.clone(),
            EventBody::Produced {
                node: "N-001".into(),
                round: 1,
            },
        )
        .unwrap();
    let reviewer = ActorIdentity {
        role: ActorRole::Review,
        session: "r".into(),
    };
    events
        .append(
            reviewer,
            EventBody::Review {
                node: "N-001".into(),
                round: 1,
                verdict: gts_model::Verdict::Pass,
                report: "reviews/N-001.md".into(),
                report_sha256: "0".repeat(64),
                tree_sha256: "tree".into(),
                attestation: None,
            },
        )
        .unwrap();
    let projection = project(&graph, &events).unwrap();
    assert_eq!(projection.status("N-001"), Some(NodeStatus::Passed));
}

#[test]
fn strict_profile_requires_two_distinct_reviewers() {
    let (mut graph, mut events, actor) = fixture();
    graph.run.profile = gts_model::Profile::Strict;
    events
        .append(
            actor,
            EventBody::Started {
                node: "N-001".into(),
                round: 1,
                tree_sha256: None,
                lease: None,
            },
        )
        .unwrap();
    events
        .append(
            ActorIdentity {
                role: ActorRole::Object,
                session: "o".into(),
            },
            EventBody::Produced {
                node: "N-001".into(),
                round: 1,
            },
        )
        .unwrap();
    let review = |session: &str| ActorIdentity {
        role: ActorRole::Review,
        session: session.into(),
    };
    let body = |verdict| EventBody::Review {
        node: "N-001".into(),
        round: 1,
        verdict,
        report: format!(
            "reviews/{}.md",
            if verdict == gts_model::Verdict::Pass {
                "pass"
            } else {
                "fail"
            }
        ),
        report_sha256: "0".repeat(64),
        tree_sha256: "tree".into(),
        attestation: None,
    };
    events
        .append(review("r1"), body(gts_model::Verdict::Pass))
        .unwrap();
    assert_eq!(
        project(&graph, &events).unwrap().status("N-001"),
        Some(NodeStatus::Reviewing)
    );
    events
        .append(review("r1"), body(gts_model::Verdict::Pass))
        .unwrap();
    assert_eq!(
        project(&graph, &events).unwrap().status("N-001"),
        Some(NodeStatus::Reviewing)
    );
    events
        .append(review("r2"), body(gts_model::Verdict::Pass))
        .unwrap();
    assert_eq!(
        project(&graph, &events).unwrap().status("N-001"),
        Some(NodeStatus::Passed)
    );
}

#[test]
fn failed_review_vetoes_strict_round() {
    let (mut graph, mut events, actor) = fixture();
    graph.run.profile = gts_model::Profile::Strict;
    events
        .append(
            actor,
            EventBody::Started {
                node: "N-001".into(),
                round: 1,
                tree_sha256: None,
                lease: None,
            },
        )
        .unwrap();
    events
        .append(
            ActorIdentity {
                role: ActorRole::Object,
                session: "o".into(),
            },
            EventBody::Produced {
                node: "N-001".into(),
                round: 1,
            },
        )
        .unwrap();
    for (session, verdict) in [
        ("r1", gts_model::Verdict::Pass),
        ("r2", gts_model::Verdict::Fail),
        ("r3", gts_model::Verdict::Pass),
    ] {
        events
            .append(
                ActorIdentity {
                    role: ActorRole::Review,
                    session: session.into(),
                },
                EventBody::Review {
                    node: "N-001".into(),
                    round: 1,
                    verdict,
                    report: format!("reviews/{session}.md"),
                    report_sha256: "0".repeat(64),
                    tree_sha256: "tree".into(),
                    attestation: None,
                },
            )
            .unwrap();
    }
    assert_eq!(
        project(&graph, &events).unwrap().status("N-001"),
        Some(NodeStatus::Reviewing)
    );
}

#[test]
fn session_finish_must_match_node_and_round() {
    let (graph, mut events, _actor) = fixture();
    events
        .append(
            ActorIdentity {
                role: ActorRole::Meta,
                session: "meta".into(),
            },
            EventBody::SessionStarted {
                session: "worker-1".into(),
                node: "N-001".into(),
                round: 1,
                parent: "meta".into(),
            },
        )
        .unwrap();
    events
        .append(
            ActorIdentity {
                role: ActorRole::Meta,
                session: "meta".into(),
            },
            EventBody::SessionFinished {
                session: "worker-1".into(),
                node: "N-002".into(),
                round: 1,
                outcome: gts_model::SessionOutcome::Cancelled,
                reason: "wrong binding".into(),
            },
        )
        .unwrap();
    assert!(project(&graph, &events).is_err());
}

#[test]
fn impossible_history_is_rejected() {
    let (graph, mut events, actor) = fixture();
    events
        .append(
            actor,
            EventBody::Produced {
                node: "N-001".into(),
                round: 1,
            },
        )
        .unwrap();
    assert!(project(&graph, &events).is_err());
}
