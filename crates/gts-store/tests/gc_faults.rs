use gts_model::{EventBody, Profile, Run, RunGraph, RunKind, now};
use gts_store::Store;
use std::process::Command;

#[test]
fn artifact_gc_restore_failure_preserves_the_only_trash_copy() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let store = Store::new(root);
    let graph = RunGraph::new(Run {
        id: "001-gc-restore".into(),
        name: "initial".into(),
        kind: RunKind::Docs,
        profile: Profile::Light,
        workspace: ".".into(),
        created: now(),
    });
    store.init(&graph).unwrap();
    let helper = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!(
            "gts-store-gc-helper{}",
            std::env::consts::EXE_SUFFIX
        ));
    let status = Command::new(helper)
        .arg(root)
        .env("GTS_STORE_FAULT_POINT", "before-journal")
        .env("GTS_STORE_GC_RESTORE_FAIL", "1")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(2));
    let hash = gts_model::sha256_hex(b"gc fault evidence");
    assert!(!root.join(".goodtime/artifacts/sha256").join(&hash).exists());
    let trash_copy = std::fs::read_dir(root.join(".goodtime/artifacts"))
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("gc-"))
        .map(|entry| entry.path().join(&hash))
        .find(|path| path.exists())
        .expect("trash copy");
    assert_eq!(std::fs::read(trash_copy).unwrap(), b"gc fault evidence");
    assert!(
        !store
            .load()
            .unwrap()
            .events
            .events
            .iter()
            .any(|event| matches!(event.body, EventBody::ArtifactsPruned { .. }))
    );
}

#[test]
fn artifact_gc_checkpoint_faults_keep_files_and_events_consistent() {
    let cases = [
        ("before-journal", false),
        ("after-journal", true),
        ("before-run", true),
        ("after-run", true),
        ("before-events", true),
        ("after-events", true),
        ("before-journal-remove", true),
        ("after-journal-remove", true),
        ("before-dir-sync", true),
    ];
    for (point, committed) in cases {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = Store::new(root);
        let graph = RunGraph::new(Run {
            id: "001-gc-fault".into(),
            name: "initial".into(),
            kind: RunKind::Docs,
            profile: Profile::Light,
            workspace: ".".into(),
            created: now(),
        });
        store.init(&graph).unwrap();
        let helper = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!(
                "gts-store-gc-helper{}",
                std::env::consts::EXE_SUFFIX
            ));
        let status = Command::new(helper)
            .arg(root)
            .env("GTS_STORE_FAULT_POINT", point)
            .status()
            .unwrap();
        assert_eq!(
            status.code(),
            Some(if committed { 0 } else { 2 }),
            "fault point {point}"
        );

        let recovered = store.load().unwrap();
        let pruned = recovered
            .events
            .events
            .iter()
            .filter(|event| matches!(event.body, EventBody::ArtifactsPruned { .. }))
            .count();
        assert_eq!(pruned, usize::from(committed), "event at {point}");
        let hash = gts_model::sha256_hex(b"gc fault evidence");
        let artifact = root.join(".goodtime/artifacts/sha256").join(hash);
        assert_eq!(artifact.exists(), !committed, "artifact at {point}");
    }
}
