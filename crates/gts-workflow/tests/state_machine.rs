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
            },
        )
        .unwrap();
    let projection = project(&graph, &events).unwrap();
    assert_eq!(projection.status("N-001"), Some(NodeStatus::Passed));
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
