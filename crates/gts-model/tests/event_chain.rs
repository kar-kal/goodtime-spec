use gts_model::{ActorIdentity, ActorRole, Event, EventBody, EventLog};

#[test]
fn editing_an_event_breaks_the_chain() {
    let mut log = EventLog::empty("001-demo");
    log.append(
        ActorIdentity {
            role: ActorRole::Meta,
            session: "m".into(),
        },
        EventBody::Reopened {
            reason: "first".into(),
        },
    )
    .unwrap();
    log.append(
        ActorIdentity {
            role: ActorRole::Meta,
            session: "m".into(),
        },
        EventBody::Delivered,
    )
    .unwrap();
    assert!(log.validate("001-demo").is_ok());
    log.events[0].body = EventBody::Reopened {
        reason: "tampered".into(),
    };
    assert!(log.validate("001-demo").is_err());
}

#[test]
fn legacy_effect_prepared_events_without_timeout_remain_hash_compatible() {
    let actor = ActorIdentity {
        role: ActorRole::Object,
        session: "o".into(),
    };
    let mut log = EventLog::empty("001-demo");
    log.append(
        actor.clone(),
        EventBody::EffectPrepared {
            id: "EFF-001".into(),
            node: "N-001".into(),
            command: vec!["true".into()],
            effect_sha256: "0".repeat(64),
            rollback_hint: "noop".into(),
            timeout_secs: None,
        },
    )
    .unwrap();
    let legacy = serde_json::to_string(&log.events[0]).unwrap();
    assert!(!legacy.contains("timeout_secs"));
    let event: Event = serde_json::from_str(&legacy).unwrap();
    let mut parsed = EventLog::empty("001-demo");
    parsed.events.push(event);
    parsed.validate("001-demo").unwrap();

    let mut current = EventLog::empty("001-demo");
    current
        .append(
            actor,
            EventBody::EffectPrepared {
                id: "EFF-001".into(),
                node: "N-001".into(),
                command: vec!["true".into()],
                effect_sha256: "0".repeat(64),
                rollback_hint: "noop".into(),
                timeout_secs: Some(600),
            },
        )
        .unwrap();
    assert!(
        serde_json::to_string(&current.events[0])
            .unwrap()
            .contains("timeout_secs")
    );
}

#[test]
fn legacy_semantic_events_without_exemption_details_remain_hash_compatible() {
    let actor = ActorIdentity {
        role: ActorRole::Review,
        session: "r".into(),
    };
    let mut log = EventLog::empty("001-demo");
    log.append(
        actor,
        EventBody::Semantic {
            provider: "SEM-001".into(),
            kind: gts_model::SemanticKind::Mutation,
            frs: vec!["FR-001".into()],
            tree_sha256: "tree".into(),
            report_sha256: "0".repeat(64),
            report: "dist/mutation.json".into(),
            strength: gts_model::EvidenceStrength::Attested,
            run: None,
            exemption: None,
        },
    )
    .unwrap();
    let legacy = serde_json::to_string(&log.events[0]).unwrap();
    assert!(!legacy.contains("exemption"));
    let event: Event = serde_json::from_str(&legacy).unwrap();
    let mut parsed = EventLog::empty("001-demo");
    parsed.events.push(event);
    parsed.validate("001-demo").unwrap();
}

#[test]
fn run_id_is_part_of_the_hash_chain() {
    let mut log = EventLog::empty("001-a");
    log.append(
        ActorIdentity {
            role: ActorRole::Meta,
            session: "m".into(),
        },
        EventBody::Delivered,
    )
    .unwrap();
    let mut forged = log.clone();
    forged.run_id = "001-b".into();
    assert!(forged.validate("001-b").is_err());
}

#[test]
fn operation_id_is_part_of_the_hash_chain() {
    let mut log = EventLog::empty("001-demo");
    log.append_with_operation(
        ActorIdentity {
            role: ActorRole::Meta,
            session: "m".into(),
        },
        EventBody::Delivered,
        Some("op-1".into()),
    )
    .unwrap();
    assert!(log.validate("001-demo").is_ok());
    log.events[0].operation_id = Some("op-2".into());
    assert!(log.validate("001-demo").is_err());
}
