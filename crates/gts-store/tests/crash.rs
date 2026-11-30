use gts_model::{Profile, Run, RunGraph, RunKind, now};
use gts_store::{JOURNAL_FILE, Store};
use std::fs;
use std::process::Command;

fn initial() -> RunGraph {
    RunGraph::new(Run {
        id: "001-crash".into(),
        name: "initial".into(),
        kind: RunKind::Docs,
        profile: Profile::Light,
        workspace: ".".into(),
        created: now(),
    })
}

#[test]
fn real_process_crash_matrix_recovers_committed_state() {
    for point in [
        "after-journal",
        "after-run",
        "after-events",
        "after-journal-remove",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = Store::new(root);
        store.init(&initial()).unwrap();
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
            .env("GTS_CRASH_POINT", point)
            .env_remove("GTS_STORE_FAULT_POINT")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(99), "crash point {point}");
        let journal = root.join(".goodtime").join(JOURNAL_FILE);
        assert_eq!(
            journal.exists(),
            point != "after-journal-remove",
            "journal at {point}"
        );
        let recovered = store.load().unwrap();
        assert_eq!(
            recovered.graph.run.name, "committed-after-crash",
            "recovery at {point}"
        );
        assert!(!journal.exists(), "journal cleaned at {point}");
        let debris = fs::read_dir(root.join(".goodtime"))
            .unwrap()
            .filter_map(|entry| entry.ok())
            .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"));
        assert!(!debris, "temp debris at {point}");
    }
}
