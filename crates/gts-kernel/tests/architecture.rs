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
        root().join("crates/gts-kernel/Cargo.toml"),
        root().join("crates/gts-runtime/Cargo.toml"),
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
    for path in ["crates/gts-app/Cargo.toml", "crates/gts-kernel/Cargo.toml"] {
        let manifest = fs::read_to_string(root().join(path)).unwrap();
        assert!(!manifest.contains("gts-cli"), "{path} depends on the CLI");
        assert!(
            !manifest.contains("gts-broker"),
            "{path} depends on the broker"
        );
        assert!(!manifest.contains("clap"), "{path} depends on clap");
        assert!(
            !manifest.to_lowercase().contains("opencode"),
            "{path} depends on the OpenCode adapter"
        );
    }
}

#[test]
fn runtime_facade_depends_on_the_kernel_and_policy_does_not_depend_on_the_facade() {
    let app = fs::read_to_string(root().join("crates/gts-app/Cargo.toml")).unwrap();
    assert!(app.contains("gts-kernel"));
    let kernel = fs::read_to_string(root().join("crates/gts-kernel/Cargo.toml")).unwrap();
    assert!(!kernel.contains("gts-app"));
    assert!(!kernel.contains("gts-runtime"));
}

#[test]
fn cli_delegates_plugin_host_composition_to_the_runtime() {
    let cli = fs::read_to_string(root().join("crates/gts-cli/Cargo.toml")).unwrap();
    let binary_deps = cli.split("[dev-dependencies]").next().unwrap();
    assert!(binary_deps.contains("gts-runtime"));
    assert!(!binary_deps.contains("gts-broker"));
    assert!(!binary_deps.contains("gts-app"));
    assert!(!binary_deps.contains("clap"));
    assert!(!cli.contains("gts-broker"));
    let runtime = fs::read_to_string(root().join("crates/gts-runtime/Cargo.toml")).unwrap();
    assert!(runtime.contains("gts-broker"));
    assert!(runtime.contains("clap"));
    assert!(!runtime.contains("gts-cli"));
}
