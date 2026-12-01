use gts_kernel::{App, NewTest};
use gts_model::{
    ActorIdentity, ActorRole, DeliveryDefinition, Profile, RunKind, RunnerKind,
    SemanticDisposition, Verdict,
};
use std::fs;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn python_available() -> bool {
    std::process::Command::new("python3")
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[test]
fn code_vertical_slice_and_stale_refresh_without_reopen() {
    if !python_available() {
        eprintln!("python3 unavailable; skipping code vertical slice");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");

    app.init("group photos", RunKind::Code, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "System SHALL group photos by date", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "By what?", "By date")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "photos", "grouped", "by date")
        .unwrap();
    app.add_node(
        &meta,
        "Implement grouping",
        vec!["FR-001".into()],
        Some("app.py".into()),
        vec![],
    )
    .unwrap();

    fs::create_dir_all(root.join("tests")).unwrap();
    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::create_dir_all(root.join("dist")).unwrap();
    fs::write(
        root.join("tests/test_grouping.py"),
        r#"
import unittest
from app import group
class GroupingTest(unittest.TestCase):
    def test_group(self):
        self.assertEqual(group(["b", "a"]), ["a", "b"])
"#,
    )
    .unwrap();
    app.add_test(
        &meta,
        NewTest {
            text: "grouping unit test".into(),
            node: Some("N-001".into()),
            verifies: vec!["FR-001".into()],
            scenarios: vec!["FR-001-S01".into()],
            runner: RunnerKind::Unittest,
            file: Some("tests/test_grouping.py".into()),
            selector: None,
            external: false,
            custom_argv: vec![],
            timeout_secs: gts_model::DEFAULT_TEST_TIMEOUT_SECS,
        },
    )
    .unwrap();

    let (_, red) = app.red(&review, "TEST-001").unwrap();
    assert_ne!(red.exit_code, 0);
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    fs::write(
        root.join("app.py"),
        "def group(items):\n    return sorted(items)\n",
    )
    .unwrap();
    let (_, green) = app.observe(&review, "TEST-001").unwrap();
    assert_eq!(green.exit_code, 0);

    fs::write(
        root.join("dist/mutation.json"),
        r#"{"frs":["FR-001"],"mutants":[{"mutant":"app.py:2:return","file":"app.py","line":2,"status":"killed"}]}"#,
    )
    .unwrap();
    app.semantic_record(&review, "dist/mutation.json").unwrap();
    fs::write(
        root.join("dist/mutation-red.json"),
        r#"{"frs":["FR-001"],"mutants":[{"mutant":"app.py:2:return","file":"app.py","line":2,"status":"survived"}]}"#,
    )
    .unwrap();
    app.semantic_record(&review, "dist/mutation-red.json")
        .unwrap();
    let red_semantic = app.check().unwrap();
    assert!(!red_semantic.ok);
    assert!(
        red_semantic
            .failures
            .iter()
            .any(|item| { item.rule == "R16" && item.detail.contains("no survivor disposition") })
    );
    assert!(
        app.semantic_review(
            &review,
            "SEM-002",
            "missing-mutant",
            SemanticDisposition::Accepted,
            "not a real mutant",
            "review-1",
        )
        .unwrap_err()
        .to_string()
        .contains("unknown mutant")
    );
    app.semantic_review(
        &review,
        "SEM-002",
        "app.py:2:return",
        SemanticDisposition::TestGap,
        "known missing assertion",
        "review-1",
    )
    .unwrap();
    assert!(app.check().unwrap().failures.iter().any(|item| {
        item.rule == "R16" && item.detail.contains("blocking survivor disposition")
    }));
    app.semantic_review(
        &review,
        "SEM-002",
        "app.py:2:return",
        SemanticDisposition::Unknown,
        "not enough information",
        "review-1",
    )
    .unwrap();
    assert!(app.check().unwrap().failures.iter().any(|item| {
        item.rule == "R16" && item.detail.contains("blocking survivor disposition")
    }));
    app.semantic_review(
        &review,
        "SEM-002",
        "app.py:2:return",
        SemanticDisposition::Accepted,
        "equivalent ordering for unique dates",
        "review-1",
    )
    .unwrap();
    assert!(
        !app.check()
            .unwrap()
            .failures
            .iter()
            .any(|item| item.rule == "R16")
    );

    fs::write(
        root.join("dist/mutation-second.json"),
        r#"{"frs":["FR-001"],"mutants":[{"mutant":"app.py:2:return","file":"app.py","line":2,"status":"survived"}]}"#,
    )
    .unwrap();
    app.semantic_record(&review, "dist/mutation-second.json")
        .unwrap();
    assert!(
        app.check()
            .unwrap()
            .failures
            .iter()
            .any(|item| { item.rule == "R16" && item.detail.contains("no survivor disposition") })
    );
    app.semantic_review(
        &review,
        "SEM-003",
        "app.py:2:return",
        SemanticDisposition::Equivalent,
        "same mutant and unchanged file",
        "review-1",
    )
    .unwrap();
    assert!(
        !app.check()
            .unwrap()
            .failures
            .iter()
            .any(|item| item.rule == "R16")
    );

    fs::write(
        root.join("dist/mutation-no-tests.json"),
        r#"{"frs":["FR-001"],"mutants":[{"mutant":"app.py:2:return","file":"app.py","line":2,"status":"no_tests"}]}"#,
    )
    .unwrap();
    app.semantic_record(&review, "dist/mutation-no-tests.json")
        .unwrap();
    assert!(
        app.semantic_review(
            &review,
            "SEM-004",
            "app.py:2:return",
            SemanticDisposition::Accepted,
            "cannot waive missing tests",
            "review-1",
        )
        .unwrap_err()
        .to_string()
        .contains("cannot be reviewed away")
    );
    assert!(
        app.check()
            .unwrap()
            .failures
            .iter()
            .any(|item| { item.rule == "R16" && item.detail.contains("cannot be reviewed away") })
    );

    fs::write(
        root.join("dist/mutation-green.json"),
        r#"{"frs":["FR-001"],"mutants":[{"mutant":"app.py:2:return","file":"app.py","line":2,"status":"killed"}]}"#,
    )
    .unwrap();
    app.semantic_record(&review, "dist/mutation-green.json")
        .unwrap();
    fs::write(root.join("reviews/N-001.md"), "节点: N-001\n结论: PASS\n").unwrap();
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    app.set_delivery(
        &meta,
        DeliveryDefinition {
            final_artifacts: vec!["app.py".into()],
            global_acceptance: vec!["FR-001 verified".into()],
            ..DeliveryDefinition::default()
        },
    )
    .unwrap();
    let review_bytes = fs::read(root.join("reviews/N-001.md")).unwrap();
    let semantic_bytes = fs::read(root.join("dist/mutation-green.json")).unwrap();
    fs::remove_file(root.join("reviews/N-001.md")).unwrap();
    fs::remove_file(root.join("dist/mutation-green.json")).unwrap();
    assert!(
        app.check().unwrap().ok,
        "content-addressed artifacts should verify without source paths"
    );
    fs::write(root.join("reviews/N-001.md"), review_bytes).unwrap();
    fs::write(root.join("dist/mutation-green.json"), semantic_bytes).unwrap();
    assert!(app.check().unwrap().ok);
    app.deliver(&operator).unwrap();

    fs::write(
        root.join("app.py"),
        "def group(items):\n    return sorted(items, key=lambda value: value)\n",
    )
    .unwrap();
    let stale = app.check().unwrap();
    assert!(!stale.ok);
    assert!(stale.failures.iter().any(|item| item.rule == "R14"));
    assert!(stale.failures.iter().any(|item| item.rule == "R16"));
    assert!(
        app.semantic_review(
            &review,
            "SEM-002",
            "app.py:2:return",
            SemanticDisposition::Accepted,
            "must not attach to stale evidence",
            "review-1",
        )
        .unwrap_err()
        .to_string()
        .contains("stale")
    );

    let (_, refreshed) = app.observe(&review, "TEST-001").unwrap();
    assert_eq!(refreshed.exit_code, 0);
    fs::write(
        root.join("dist/mutation-2.json"),
        r#"{"frs":["FR-001"],"mutants":[{"mutant":"app.py:2:return","file":"app.py","line":2,"status":"killed"}]}"#,
    )
    .unwrap();
    app.semantic_record(&review, "dist/mutation-2.json")
        .unwrap();
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    let refreshed_report = app.check().unwrap();
    assert!(refreshed_report.ok, "{refreshed_report:?}");
    let status = app.status().unwrap();
    assert_eq!(status["run_status"], "delivered");
}

#[test]
fn docs_vertical_slice_uses_tree_bound_exemption() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object = actor(ActorRole::Object, "object-1");
    let review = actor(ActorRole::Review, "review-1");
    let operator = actor(ActorRole::Operator, "operator-1");

    app.init("write guide", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "The guide SHALL explain setup", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "Which setup?", "Local setup")
        .unwrap();
    app.add_scenario(
        &meta,
        "FR-001",
        "a new user",
        "following the guide",
        "starts locally",
    )
    .unwrap();
    app.add_node(
        &meta,
        "Write setup guide",
        vec!["FR-001".into()],
        Some("GUIDE.md".into()),
        vec![],
    )
    .unwrap();
    fs::write(root.join("GUIDE.md"), "# Setup\n").unwrap();
    app.start(&object, "N-001").unwrap();
    app.produce(&object, "N-001").unwrap();
    fs::create_dir_all(root.join("reviews")).unwrap();
    fs::write(root.join("reviews/N-001.md"), "节点: N-001\n结论: PASS\n").unwrap();
    app.review(&review, "N-001", Verdict::Pass, "reviews/N-001.md")
        .unwrap();
    app.semantic_exempt(
        &review,
        vec!["FR-001".into()],
        "documentation-only",
        "docs-owner",
    )
    .unwrap();
    app.set_delivery(
        &meta,
        DeliveryDefinition {
            final_artifacts: vec!["GUIDE.md".into()],
            global_acceptance: vec!["guide reviewed".into()],
            ..DeliveryDefinition::default()
        },
    )
    .unwrap();
    assert!(app.check().unwrap().ok);
    app.deliver(&operator).unwrap();
}

#[test]
fn semantic_report_inside_evidence_scope_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    app.init("demo", RunKind::Code, Profile::Standard).unwrap();
    fs::write(
        dir.path().join("mutation.json"),
        r#"{"frs":["FR-001"],"mutants":[{"mutant":"app.py:1:module","file":"app.py","line":1,"status":"killed"}]}"#,
    )
    .unwrap();
    let error = app
        .semantic_record(&actor(ActorRole::Review, "review-1"), "mutation.json")
        .unwrap_err();
    assert!(error.to_string().contains("outside the evidence scope"));
}

#[test]
fn object_cannot_self_review() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    app.init("demo", RunKind::Docs, Profile::Light).unwrap();
    fs::write(dir.path().join("review.md"), "PASS").unwrap();
    let error = app
        .review(
            &actor(ActorRole::Object, "object-1"),
            "N-001",
            Verdict::Pass,
            "review.md",
        )
        .unwrap_err();
    assert!(error.to_string().contains("cannot"));
}
