use gts_model::{EventBody, Profile, Run, RunGraph, RunKind, now};
use gts_store::{JOURNAL_FILE, Store};
use std::fs;
use std::process::Command;

fn initial() -> RunGraph {
    RunGraph::new(Run {
        id: "001-fault".into(),
        name: "initial".into(),
        kind: RunKind::Docs,
        profile: Profile::Light,
        workspace: ".".into(),
        created: now(),
    })
}

#[test]
fn checkpoint_io_faults_never_expose_mixed_state() {
    let cases = [
        ("before-journal", "initial"),
        ("after-journal", "committed-after-fault"),
        ("before-run", "committed-after-fault"),
        ("after-run", "committed-after-fault"),
        ("before-events", "committed-after-fault"),
        ("after-events", "committed-after-fault"),
        ("before-journal-remove", "committed-after-fault"),
        ("after-journal-remove", "committed-after-fault"),
        ("before-dir-sync", "committed-after-fault"),
    ];
    for (point, expected) in cases {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = Store::new(root);
        let original = initial();
        store.init(&original).unwrap();
        let helper = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!(
                "gts-store-crash-helper{}",
                std::env::consts::EXE_SUFFIX
            ));
        let status = Command::new(helper)
            .arg(root)
            .env("GTS_STORE_FAULT_POINT", point)
            .env_remove("GTS_CRASH_POINT")
            .env("GTS_HELPER_NAME", "committed-after-fault")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(2), "fault point {point}");
        let recovered = store.load().unwrap();
        let mut expected_graph = original.clone();
        expected_graph.run.name = expected.into();
        assert_eq!(recovered.graph, expected_graph, "graph recovery at {point}");
        if expected == "initial" {
            assert!(recovered.events.events.is_empty(), "old events at {point}");
        } else {
            assert_eq!(recovered.events.events.len(), 1, "new events at {point}");
            let event = &recovered.events.events[0];
            assert_eq!(event.actor.session, "fault-helper");
            assert!(matches!(
                &event.body,
                EventBody::DeclarationMutated { summary } if summary == "helper commit"
            ));
        }
        assert!(
            !root.join(".goodtime").join(JOURNAL_FILE).exists(),
            "journal cleaned at {point}"
        );
        let debris = fs::read_dir(root.join(".goodtime"))
            .unwrap()
            .filter_map(|entry| entry.ok())
            .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"));
        assert!(!debris, "temp debris at {point}");
    }
}

#[test]
fn io_faults_leave_the_previous_state_intact() {
    for mode in ["disk-full", "fsync", "read-only"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = Store::new(root);
        let original = initial();
        store.init(&original).unwrap();
        let helper = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!(
                "gts-store-crash-helper{}",
                std::env::consts::EXE_SUFFIX
            ));
        let status = Command::new(helper)
            .arg(root)
            .env("GTS_STORE_IO_FAULT", mode)
            .env_remove("GTS_STORE_FAULT_POINT")
            .env_remove("GTS_CRASH_POINT")
            .env("GTS_HELPER_NAME", "should-not-commit")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(2), "io fault {mode}");
        let recovered = store.load().unwrap();
        assert_eq!(recovered.graph, original, "graph at {mode}");
        assert!(recovered.events.events.is_empty(), "events at {mode}");
        assert!(
            !root.join(".goodtime").join(JOURNAL_FILE).exists(),
            "journal at {mode}"
        );
    }
}
