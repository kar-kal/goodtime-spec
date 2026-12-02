use gts_kernel::App;
use gts_model::{Profile, RunKind};

#[test]
fn empty_workspace_bundles_verify_in_directory_and_archive_form() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(dir.path());
    app.init("empty workspace", RunKind::Docs, Profile::Standard)
        .unwrap();

    let directory = dir.path().join("proof");
    app.export_bundle(&directory).unwrap();
    assert!(directory.join("workspace").is_dir());
    let directory_report = gts_verify::Verifier::new(dir.path())
        .verify(&directory, None)
        .unwrap();
    assert!(directory_report.manifest_ok, "{directory_report:?}");
    assert!(directory_report.problems.is_empty(), "{directory_report:?}");

    let archive = dir.path().join("proof.tar.gz");
    app.export_bundle_compressed(&archive).unwrap();
    let archive_report = gts_verify::Verifier::new(dir.path())
        .verify(&archive, None)
        .unwrap();
    assert!(archive_report.manifest_ok, "{archive_report:?}");
    assert!(archive_report.problems.is_empty(), "{archive_report:?}");
}
