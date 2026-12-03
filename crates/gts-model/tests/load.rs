use gts_model::{ActorIdentity, ActorRole, EventBody, EventLog};
use std::time::Instant;

#[test]
fn ten_thousand_events_validate_without_quadratic_blowup() {
    let mut log = EventLog::empty("001-load");
    let actor = ActorIdentity {
        role: ActorRole::Meta,
        session: "load-1".into(),
    };
    let started = Instant::now();
    for index in 0..10_000 {
        log.append(
            actor.clone(),
            EventBody::DeclarationMutated {
                summary: format!("event {index}"),
            },
        )
        .unwrap();
    }
    log.validate("001-load").unwrap();
    let elapsed = started.elapsed();
    assert!(elapsed.as_secs() < 30, "10k event chain took {elapsed:?}");
}
