use gts_model::{ActorIdentity, ActorRole, EventBody, EventLog};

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
