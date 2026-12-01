use gts_app::{App, TestRunner, WorkerGrantRequest};
use gts_evidence::{CommandOutput, EvidenceError};
use gts_identity::{
    WorkerReceipt, WorkerReceiptClaim, generate_keys, public_key_pem, sign_worker_receipt,
};
use gts_model::{ActorIdentity, ActorRole, ObservationData, Profile, RunKind, RunnerKind};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

struct ReceiptRunner {
    worker: ed25519_dalek::SigningKey,
    grant_id: String,
    valid: bool,
    semantic: bool,
}

impl ReceiptRunner {
    fn receipt(
        &self,
        run_id: &str,
        node: Option<&str>,
        action: &str,
        output_sha256: &str,
        tree_sha256: Option<&str>,
    ) -> WorkerReceipt {
        let claim = WorkerReceiptClaim {
            request_id: 1,
            run_id: run_id.into(),
            node: node.map(str::to_string),
            action: action.into(),
            output_sha256: output_sha256.into(),
            tree_sha256: tree_sha256.map(str::to_string),
            grant_id: Some(self.grant_id.clone()),
            issued_at: gts_model::now(),
            worker_public_key: public_key_pem(&self.worker.verifying_key()).unwrap(),
        };
        let mut receipt = sign_worker_receipt(&self.worker, claim).unwrap();
        if !self.valid {
            receipt.signature = "00".repeat(64);
        }
        receipt
    }
}

impl TestRunner for ReceiptRunner {
    fn run_test(
        &self,
        _root: &Path,
        graph: &gts_model::RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError> {
        let output_sha256 = "a".repeat(64);
        let tree_sha256 = "b".repeat(64);
        let receipt = self.receipt(
            &graph.run.id,
            graph.test(test_id).and_then(|test| test.node.as_deref()),
            "test",
            &output_sha256,
            Some(&tree_sha256),
        );
        Ok(ObservationData {
            test: test_id.into(),
            argv: vec!["receipt-runner".into()],
            exit_code: 0,
            tree_sha256,
            file_sha256: None,
            output_sha256,
            commit: None,
            dirty: Default::default(),
            scenarios_sha256: None,
            worker_receipt: Some(receipt),
        })
    }

    fn run_command(
        &self,
        _argv: &[String],
        root: &Path,
        _timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        if !self.semantic {
            return Err(EvidenceError::Runner("not used".into()));
        }
        std::fs::create_dir_all(root.join("dist")).unwrap();
        std::fs::write(
            root.join("dist/mutation.json"),
            r#"{"frs":["FR-001"],"mutants":[{"mutant":"M1","file":"src/grouping.py","line":1,"status":"killed"}]}"#,
        )
        .unwrap();
        let output_sha256 = gts_model::sha256_hex(b"ok");
        let receipt = self.receipt("001-receipts", None, "command", &output_sha256, None);
        Ok(CommandOutput {
            exit_code: 0,
            stdout: b"ok".to_vec(),
            stderr: Vec::new(),
            output_truncated: false,
            output_sha256: Some(output_sha256),
            worker_receipt: Some(receipt),
        })
    }
}

fn fixture(root: &Path, valid: bool, semantic: bool) -> gts_verify::BundleVerification {
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let review = actor(ActorRole::Review, "review-1");
    app.init("receipts", RunKind::Code, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "The value SHALL be grouped", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "How?", "By key")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "values", "grouped", "keys match")
        .unwrap();
    app.add_node(
        &meta,
        "Implement grouping",
        vec!["FR-001".into()],
        Some("src/grouping.py".into()),
        vec![],
    )
    .unwrap();
    app.add_test(
        &meta,
        gts_app::NewTest {
            text: "grouping unit test".into(),
            node: Some("N-001".into()),
            verifies: vec!["FR-001".into()],
            scenarios: vec!["FR-001-S01".into()],
            runner: RunnerKind::Unittest,
            file: Some("tests/test_grouping.py".into()),
            selector: None,
            external: false,
            custom_argv: Vec::new(),
            timeout_secs: 5,
        },
    )
    .unwrap();
    let worker = generate_keys().unwrap();
    let worker_signing = gts_identity::signing_key_from_pem(&worker.private_pem).unwrap();
    let (grant, _) = app
        .enroll_worker(
            &meta,
            WorkerGrantRequest {
                principal: "worker@example".into(),
                worker_public_key: worker.public_pem.clone(),
                actions: vec!["test".into(), "command".into()],
                run_id: None,
                node: None,
                ttl_seconds: 3600,
            },
        )
        .unwrap();
    let app = app.with_test_runner(Arc::new(ReceiptRunner {
        worker: worker_signing,
        grant_id: grant.claim.grant_id,
        valid,
        semantic,
    }));
    std::fs::create_dir_all(root.join("tests")).unwrap();
    std::fs::write(
        root.join("tests/test_grouping.py"),
        "# test
",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("src/grouping.py"),
        "line one
",
    )
    .unwrap();
    app.observe(&review, "TEST-001").unwrap();
    if semantic {
        app.semantic_run(
            &review,
            vec!["true".into()],
            "dist/mutation.json",
            Duration::from_secs(5),
        )
        .unwrap();
    }
    let output = root.join("proof");
    app.export_bundle(&output).unwrap();
    gts_verify::Verifier::new(root)
        .verify(&output, None)
        .unwrap()
}

#[test]
fn valid_worker_receipt_survives_offline_verification() {
    let dir = tempfile::tempdir().unwrap();
    let report = fixture(dir.path(), true, false);
    assert!(report.manifest_ok, "{report:?}");
    assert!(report.problems.is_empty(), "{report:?}");
}

#[test]
fn invalid_worker_receipt_fails_offline_verification() {
    let dir = tempfile::tempdir().unwrap();
    let report = fixture(dir.path(), false, false);
    assert!(!report.manifest_ok);
    assert!(
        report
            .problems
            .iter()
            .any(|problem| problem.contains("worker receipt invalid"))
    );
}

#[test]
fn valid_semantic_worker_receipt_survives_offline_verification() {
    let dir = tempfile::tempdir().unwrap();
    let report = fixture(dir.path(), true, true);
    assert!(report.manifest_ok, "{report:?}");
    assert!(report.problems.is_empty(), "{report:?}");
}
