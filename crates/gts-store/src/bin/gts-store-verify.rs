use gts_store::Store;

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().expect("root argument");
    let store = Store::new(root);
    let snapshot = store.load().expect("load after reattach");
    let events = snapshot.events.events.len();
    let name = snapshot.graph.run.name.clone();
    if std::env::var_os("GTS_EXPECT_EITHER").is_some() {
        let original = std::env::var("GTS_ORIGINAL_NAME").unwrap_or_else(|_| "initial".into());
        let committed = std::env::var("GTS_COMMITTED_NAME")
            .unwrap_or_else(|_| "committed-after-block-loss".into());
        let valid = (name == original && events == 0) || (name == committed && events == 1);
        assert!(
            valid,
            "mixed state after reattach: name={name} events={events}"
        );
    } else if let Ok(expected) = std::env::var("GTS_EXPECT_NAME") {
        assert_eq!(name, expected);
    }
    assert!(!store.paths().2.exists(), "journal not recovered");
    println!("name={} events={} journal=false", name, events);
}
