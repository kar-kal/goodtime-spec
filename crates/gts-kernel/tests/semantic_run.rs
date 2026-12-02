use gts_kernel::App;
use gts_model::{ActorIdentity, ActorRole, EventBody, EvidenceStrength, Profile, RunKind};
use std::fs;
use std::time::Duration;

fn actor() -> ActorIdentity {
    ActorIdentity {
        role: ActorRole::Review,
        session: "review-1".into(),
    }
}

fn python_available() -> bool {
    std::process::Command::new("python3")
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

fn setup() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("dist")).unwrap();
    fs::write(
        dir.path().join("app.py"),
        "def value():
    return 1
",
    )
    .unwrap();
    let app = App::open(dir.path());
    app.init("demo", RunKind::Code, Profile::Standard).unwrap();
    let meta = ActorIdentity {
        role: ActorRole::Meta,
        session: "meta-1".into(),
    };
    app.add_requirement(&meta, "System SHALL return one", "P1")
        .unwrap();
    (dir, app)
}

fn semantic_count(app: &App) -> usize {
    app.snapshot()
        .unwrap()
        .events
        .events
        .iter()
        .filter(|event| matches!(&event.body, gts_model::EventBody::Semantic { .. }))
        .count()
}

fn report_script() -> &'static str {
    r#"import json
json.dump({"frs":["FR-001"],"mutants":[{"mutant":"app.py:2:return","file":"app.py","line":2,"status":"killed"}]}, open("dist/report.json","w"))
import sys; sys.stdout.buffer.write(b"gate ok\n")
"#
}

#[test]
fn successful_gate_records_observed_provenance() {
    if !python_available() {
        return;
    }
    let (_dir, app) = setup();
    let argv = vec!["python3".into(), "-c".into(), report_script().into()];
    let event = app
        .semantic_run(
            &actor(),
            argv.clone(),
            "dist/report.json",
            Duration::from_secs(10),
        )
        .unwrap();
    let EventBody::Semantic { strength, run, .. } = &event.body else {
        panic!("expected semantic event");
    };
    assert_eq!(*strength, EvidenceStrength::Observed);
    let run = run.as_ref().unwrap();
    assert_eq!(run.argv, argv);
    assert_eq!(run.exit_code, 0);
    assert_eq!(
        run.output_sha256,
        gts_model::sha256_hex(
            b"gate ok
"
        )
    );
    assert!(!run.output_truncated);
}

#[test]
fn attested_and_observed_evidence_are_distinguishable() {
    if !python_available() {
        return;
    }
    let (dir, app) = setup();
    fs::write(
        dir.path().join("dist/attested.json"),
        r#"{"frs":["FR-001"],"mutants":[{"mutant":"app.py:2:return","file":"app.py","line":2,"status":"killed"}]}"#,
    )
    .unwrap();
    app.semantic_record(&actor(), "dist/attested.json").unwrap();
    app.semantic_run(
        &actor(),
        vec!["python3".into(), "-c".into(), report_script().into()],
        "dist/report.json",
        Duration::from_secs(10),
    )
    .unwrap();
    let strengths: Vec<_> = app
        .snapshot()
        .unwrap()
        .events
        .events
        .iter()
        .filter_map(|event| match &event.body {
            EventBody::Semantic { strength, .. } => Some(*strength),
            _ => None,
        })
        .collect();
    assert_eq!(
        strengths,
        vec![EvidenceStrength::Attested, EvidenceStrength::Observed]
    );
    let status = app.status().unwrap();
    assert_eq!(status["semantic"][0]["strength"], "attested");
    assert_eq!(status["semantic"][0]["observed"], false);
    assert_eq!(status["semantic"][1]["strength"], "observed");
    assert_eq!(status["semantic"][1]["observed"], true);
}

#[test]
fn nonzero_gate_records_nothing() {
    if !python_available() {
        return;
    }
    let (_dir, app) = setup();
    let error = app
        .semantic_run(
            &actor(),
            vec![
                "python3".into(),
                "-c".into(),
                "import sys; print('bad', file=sys.stderr); sys.exit(2)".into(),
            ],
            "dist/report.json",
            Duration::from_secs(10),
        )
        .unwrap_err();
    assert!(error.to_string().contains("exited 2"));
    assert_eq!(semantic_count(&app), 0);
}

#[test]
fn tree_changing_gate_records_nothing() {
    if !python_available() {
        return;
    }
    let (_dir, app) = setup();
    let script = r#"from pathlib import Path
Path("app.py").write_text('''def value():
    return 2
''')
import json
json.dump({"frs":["FR-001"],"mutants":[{"mutant":"app.py:2:return","file":"app.py","line":2,"status":"killed"}]}, open("dist/report.json","w"))
"#;
    let error = app
        .semantic_run(
            &actor(),
            vec!["python3".into(), "-c".into(), script.into()],
            "dist/report.json",
            Duration::from_secs(10),
        )
        .unwrap_err();
    assert!(
        error.to_string().contains("changed project files"),
        "{error}"
    );
    assert_eq!(semantic_count(&app), 0);
}

#[test]
fn timeout_terminates_gate_and_records_nothing() {
    if !python_available() {
        return;
    }
    let (_dir, app) = setup();
    let error = app
        .semantic_run(
            &actor(),
            vec![
                "python3".into(),
                "-c".into(),
                "import time; time.sleep(5)".into(),
            ],
            "dist/report.json",
            Duration::from_millis(50),
        )
        .unwrap_err();
    assert!(error.to_string().contains("timed out"));
    assert_eq!(semantic_count(&app), 0);
}

#[test]
fn existing_report_is_rejected_before_execution() {
    if !python_available() {
        return;
    }
    let (dir, app) = setup();
    fs::write(dir.path().join("dist/report.json"), "existing").unwrap();
    let error = app
        .semantic_run(
            &actor(),
            vec!["python3".into(), "-c".into(), report_script().into()],
            "dist/report.json",
            Duration::from_secs(10),
        )
        .unwrap_err();
    assert!(error.to_string().contains("already exists"));
    assert_eq!(semantic_count(&app), 0);
}

#[test]
fn declaration_change_during_gate_rejects_receipt() {
    if !python_available() {
        return;
    }
    let (_dir, app) = setup();
    let script = r#"from pathlib import Path
path = Path(".goodtime/run.nexus")
path.write_text(path.read_text().replace('name="demo"', 'name="changed"'))
import json
json.dump({"frs":["FR-001"],"mutants":[{"mutant":"app.py:2:return","file":"app.py","line":2,"status":"killed"}]}, open("dist/report.json","w"))
"#;
    let error = app
        .semantic_run(
            &actor(),
            vec!["python3".into(), "-c".into(), script.into()],
            "dist/report.json",
            Duration::from_secs(10),
        )
        .unwrap_err();
    assert!(error.to_string().contains("declarations changed"));
    assert_eq!(semantic_count(&app), 0);
}

#[test]
fn in_scope_report_is_rejected_before_execution() {
    let (_dir, app) = setup();
    let error = app
        .semantic_run(
            &actor(),
            vec!["python3".into(), "-c".into(), report_script().into()],
            "mutation.json",
            Duration::from_secs(10),
        )
        .unwrap_err();
    assert!(error.to_string().contains("outside the evidence scope"));
    assert_eq!(semantic_count(&app), 0);
}
