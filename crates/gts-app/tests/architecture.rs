use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn workspace_has_no_external_workflow_dependency() {
    for manifest in [
        root().join("Cargo.toml"),
        root().join("crates/gts-app/Cargo.toml"),
        root().join("crates/gts-cli/Cargo.toml"),
    ] {
        let text = fs::read_to_string(manifest).unwrap();
        assert!(
            !text.contains("goodtime-go"),
            "external workflow dependency in {text}"
        );
        assert!(
            !text.contains("specd ="),
            "external assurance dependency in {text}"
        );
    }
}

#[test]
fn runtime_never_invokes_external_workflow_clis() {
    for entry in fs::read_dir(root().join("crates")).unwrap() {
        let crate_dir = entry.unwrap().path();
        let src = crate_dir.join("src");
        if !src.is_dir() {
            continue;
        }
        for file in fs::read_dir(src).unwrap() {
            let path = file.unwrap().path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
                continue;
            }
            let text = fs::read_to_string(&path).unwrap();
            assert!(
                !text.contains(r#"Command::new("specd")"#),
                "specd CLI invocation in {}",
                path.display()
            );
            assert!(
                !text.contains(r#"Command::new("goodtime-go")"#),
                "goodtime-go CLI invocation in {}",
                path.display()
            );
        }
    }
}

#[test]
fn application_core_does_not_depend_on_cli_or_agent_platform() {
    let manifest = fs::read_to_string(root().join("crates/gts-app/Cargo.toml")).unwrap();
    assert!(!manifest.contains("gts-cli"));
    assert!(!manifest.contains("clap"));
    assert!(!manifest.to_lowercase().contains("opencode"));
}
