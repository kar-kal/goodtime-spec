use gts_kernel::App;
use gts_model::{ActorIdentity, ActorRole, Profile, RunKind};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

#[test]
fn checkpoint_anchors_bundle_history_and_tree() {
    let dir = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    app.init("checkpoint", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();
    let checkpoint = app.checkpoint().unwrap();
    let checkpoint_path = state.path().join("checkpoint.json");
    fs::write(
        &checkpoint_path,
        serde_json::to_vec_pretty(&checkpoint).unwrap(),
    )
    .unwrap();

    let first = root.join("proof-first");
    app.export_bundle(&first).unwrap();
    let report = gts_verify::Verifier::new(root)
        .verify_with_checkpoint(&first, None, &checkpoint_path)
        .unwrap();
    assert_eq!(report.checkpoint_ok, Some(true), "{report:?}");
    assert!(report.manifest_ok, "{report:?}");
    assert!(report.problems.is_empty(), "{report:?}");

    app.add_requirement(&meta, "A later requirement", "P1")
        .unwrap();
    let later = root.join("proof-later");
    app.export_bundle(&later).unwrap();
    let report = gts_verify::Verifier::new(root)
        .verify_with_checkpoint(&later, None, &checkpoint_path)
        .unwrap();
    assert_eq!(report.checkpoint_ok, Some(true), "{report:?}");
    assert!(report.manifest_ok, "{report:?}");

    let mut tampered = checkpoint.clone();
    tampered.claim.tree_sha256 = "d".repeat(64);
    let tampered_path = state.path().join("checkpoint-tampered.json");
    fs::write(
        &tampered_path,
        serde_json::to_vec_pretty(&tampered).unwrap(),
    )
    .unwrap();
    let report = gts_verify::Verifier::new(root)
        .verify_with_checkpoint(&first, None, &tampered_path)
        .unwrap();
    assert_eq!(report.checkpoint_ok, Some(false), "{report:?}");
    assert!(
        report
            .problems
            .iter()
            .any(|problem| problem.contains("checkpoint"))
    );

    let authority_key = gts_identity::signing_key_from_pem(
        &fs::read_to_string(root.join(".goodtime/authority.pk8.pem")).unwrap(),
    )
    .unwrap();
    let mut rewritten = checkpoint.clone();
    rewritten.claim.event_head = "e".repeat(64);
    let rewritten = gts_identity::sign_checkpoint(&authority_key, rewritten.claim).unwrap();
    let rewritten_path = state.path().join("checkpoint-rewritten.json");
    fs::write(
        &rewritten_path,
        serde_json::to_vec_pretty(&rewritten).unwrap(),
    )
    .unwrap();
    let report = gts_verify::Verifier::new(root)
        .verify_with_checkpoint(&first, None, &rewritten_path)
        .unwrap();
    assert_eq!(report.checkpoint_ok, Some(false), "{report:?}");
    assert!(
        report
            .problems
            .iter()
            .any(|problem| problem.contains("event head"))
    );

    let mut missing = checkpoint.clone();
    missing.claim.seq = 999;
    let missing = gts_identity::sign_checkpoint(&authority_key, missing.claim).unwrap();
    let missing_path = state.path().join("checkpoint-missing.json");
    fs::write(&missing_path, serde_json::to_vec_pretty(&missing).unwrap()).unwrap();
    let report = gts_verify::Verifier::new(root)
        .verify_with_checkpoint(&first, None, &missing_path)
        .unwrap();
    assert_eq!(report.checkpoint_ok, Some(false), "{report:?}");
    assert!(
        report
            .problems
            .iter()
            .any(|problem| problem.contains("seq is not present"))
    );

    let foreign = gts_identity::generate_keys().unwrap();
    let foreign_path = state.path().join("foreign.spki.pem");
    fs::write(&foreign_path, foreign.public_pem).unwrap();
    let report = gts_verify::Verifier::new(root)
        .verify_trusted_with_checkpoint(&first, None, &foreign_path, &checkpoint_path)
        .unwrap();
    assert_eq!(report.checkpoint_ok, Some(false), "{report:?}");
    assert!(
        report
            .problems
            .iter()
            .any(|problem| problem.contains("authority key"))
    );
}

fn write_witness(
    dir: &std::path::Path,
    checkpoint: &gts_identity::Checkpoint,
    principal: &str,
    name: &str,
) -> std::path::PathBuf {
    let keys = gts_identity::generate_keys().unwrap();
    let key = gts_identity::signing_key_from_pem(&keys.private_pem).unwrap();
    let witness = gts_identity::sign_checkpoint_witness(
        &key,
        gts_identity::CheckpointWitnessClaim {
            checkpoint_sha256: gts_identity::checkpoint_sha256(checkpoint).unwrap(),
            principal: principal.into(),
            witness_public_key: keys.public_pem,
            issued_at: gts_model::now(),
        },
    )
    .unwrap();
    let path = dir.join(format!("{name}.witness.json"));
    fs::write(&path, serde_json::to_vec_pretty(&witness).unwrap()).unwrap();
    path
}

#[test]
fn witness_quorum_requires_unique_valid_signers() {
    let dir = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    app.init("witness", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "The guide SHALL exist", "P1")
        .unwrap();
    let checkpoint = app.checkpoint().unwrap();
    let checkpoint_path = state.path().join("checkpoint.json");
    fs::write(
        &checkpoint_path,
        serde_json::to_vec_pretty(&checkpoint).unwrap(),
    )
    .unwrap();
    let proof = root.join("proof");
    app.export_bundle(&proof).unwrap();

    let witness_a = write_witness(state.path(), &checkpoint, "witness-a", "a");
    let witness_b = write_witness(state.path(), &checkpoint, "witness-b", "b");
    let report = gts_verify::Verifier::new(root)
        .verify_with_witnesses(
            &proof,
            None,
            &checkpoint_path,
            &[witness_a.clone(), witness_b.clone()],
            2,
        )
        .unwrap();
    assert_eq!(report.witness_ok, Some(true), "{report:?}");
    assert_eq!(report.witness_count, 2);
    assert!(report.manifest_ok, "{report:?}");

    let report = gts_verify::Verifier::new(root)
        .verify_with_witnesses(
            &proof,
            None,
            &checkpoint_path,
            &[witness_a.clone(), witness_b.clone()],
            3,
        )
        .unwrap();
    assert_eq!(report.witness_ok, Some(false), "{report:?}");
    assert!(
        report
            .problems
            .iter()
            .any(|problem| problem.contains("witness quorum"))
    );

    let duplicate = write_witness(state.path(), &checkpoint, "witness-a", "duplicate");
    let report = gts_verify::Verifier::new(root)
        .verify_with_witnesses(
            &proof,
            None,
            &checkpoint_path,
            &[witness_a.clone(), duplicate.clone()],
            2,
        )
        .unwrap();
    assert_eq!(report.witness_ok, Some(false), "{report:?}");
    assert!(
        report
            .problems
            .iter()
            .any(|problem| problem.contains("repeats principal"))
    );

    let wrong = {
        let keys = gts_identity::generate_keys().unwrap();
        let key = gts_identity::signing_key_from_pem(&keys.private_pem).unwrap();
        let witness = gts_identity::sign_checkpoint_witness(
            &key,
            gts_identity::CheckpointWitnessClaim {
                checkpoint_sha256: "e".repeat(64),
                principal: "witness-c".into(),
                witness_public_key: keys.public_pem,
                issued_at: gts_model::now(),
            },
        )
        .unwrap();
        let path = state.path().join("wrong.witness.json");
        fs::write(&path, serde_json::to_vec_pretty(&witness).unwrap()).unwrap();
        path
    };
    let report = gts_verify::Verifier::new(root)
        .verify_with_witnesses(&proof, None, &checkpoint_path, &[witness_a, wrong], 2)
        .unwrap();
    assert_eq!(report.witness_ok, Some(false), "{report:?}");
    assert!(
        report
            .problems
            .iter()
            .any(|problem| problem.contains("signs another checkpoint"))
    );
}
