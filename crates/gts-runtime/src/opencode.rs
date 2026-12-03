//! Safe project-local OpenCode configuration installation.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub config: Option<PathBuf>,
    pub adapter: Option<PathBuf>,
    pub binary: Option<PathBuf>,
    pub workspace: PathBuf,
    pub global: bool,
    pub dry_run: bool,
}

#[derive(Debug, Clone)]
pub struct InstallReport {
    pub config: PathBuf,
    pub adapter: PathBuf,
    pub binary: PathBuf,
    pub backup: Option<PathBuf>,
    pub created_plugin: bool,
}

pub fn install(options: &InstallOptions) -> Result<InstallReport, String> {
    let workspace = if options.global {
        None
    } else {
        Some(
            options
                .workspace
                .canonicalize()
                .map_err(|error| format!("workspace: {error}"))?,
        )
    };
    let config = match &options.config {
        Some(path) => path.clone(),
        None => match &workspace {
            Some(workspace) => discover_config(workspace),
            None => discover_global_config()?,
        },
    };
    let adapter = match &options.adapter {
        Some(path) => path
            .canonicalize()
            .map_err(|error| format!("adapter: {error}"))?,
        None => discover_adapter(workspace.as_deref())?,
    };
    if !adapter.join("package.json").is_file() || !adapter.join("src/index.ts").is_file() {
        return Err(format!(
            "adapter does not look like the OpenCode plugin: {}",
            adapter.display()
        ));
    }
    let binary = match &options.binary {
        Some(path) => path
            .canonicalize()
            .map_err(|error| format!("binary: {error}"))?,
        None => std::env::current_exe()
            .map_err(|error| format!("current executable: {error}"))?
            .canonicalize()
            .map_err(|error| format!("current executable: {error}"))?,
    };

    let existing = match std::fs::read_to_string(&config) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("{}: {error}", config.display())),
    };
    let mut root = match &existing {
        Some(text) if !text.trim().is_empty() => json5::from_str::<Value>(text)
            .map_err(|error| format!("{}: {error}", config.display()))?,
        _ => json!({}),
    };
    if !root.is_object() {
        return Err(format!("{}: root must be an object", config.display()));
    }

    let created_plugin = upsert_plugin(&mut root, &adapter, &binary, workspace.as_deref());

    let rendered = serde_json::to_string_pretty(&root)
        .map_err(|error| format!("config serialize: {error}"))?;
    let mut backup = None;
    if !options.dry_run {
        if let Some(text) = &existing {
            let path = config.with_file_name(format!(
                "{}.bak",
                config
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("opencode.jsonc")
            ));
            std::fs::write(&path, text)
                .map_err(|error| format!("backup {}: {error}", path.display()))?;
            backup = Some(path);
        }
        write_atomic(&config, rendered.as_bytes())?;
    }

    Ok(InstallReport {
        config,
        adapter,
        binary,
        backup,
        created_plugin,
    })
}

fn discover_config(workspace: &Path) -> PathBuf {
    for name in ["opencode.jsonc", "opencode.json"] {
        let path = workspace.join(name);
        if path.is_file() {
            return path;
        }
    }
    workspace.join("opencode.jsonc")
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|home| home.join(".config")))
}

fn discover_global_config() -> Result<PathBuf, String> {
    let directory = config_home()
        .ok_or_else(|| "cannot determine the OpenCode config directory".to_string())?
        .join("opencode");
    for name in ["opencode.jsonc", "opencode.json"] {
        let path = directory.join(name);
        if path.is_file() {
            return Ok(path);
        }
    }
    Ok(directory.join("opencode.json"))
}

fn discover_adapter(workspace: Option<&Path>) -> Result<PathBuf, String> {
    if let Ok(value) = std::env::var("GTS_OPENCODE_ADAPTER") {
        let path = PathBuf::from(value);
        if path.is_dir() {
            return path
                .canonicalize()
                .map_err(|error| format!("GTS_OPENCODE_ADAPTER: {error}"));
        }
    }
    let mut candidates = Vec::new();
    if let Some(home) = home_dir() {
        candidates.push(home.join(".local/share/goodtime-spec/opencode"));
        candidates.push(home.join(".agents/skills/goodtime-spec/opencode"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join("gts")
                .join("share/goodtime-spec/opencode"),
        );
    }
    if let Some(workspace) = workspace {
        candidates.push(workspace.join("adapters/opencode"));
    }
    for path in candidates {
        if path.is_dir() {
            return path
                .canonicalize()
                .map_err(|error| format!("installed adapter {}: {error}", path.display()));
        }
    }
    Err("OpenCode adapter not found; install the release or pass --adapter <path>".into())
}

fn upsert_plugin(
    root: &mut Value,
    adapter: &Path,
    binary: &Path,
    workspace: Option<&Path>,
) -> bool {
    let object = root.as_object_mut().expect("root object checked");
    let plugins = object
        .entry("plugins")
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(plugins) = plugins.as_array_mut() else {
        return false;
    };
    let adapter_text = adapter.display().to_string();
    let found = plugins.iter_mut().find(|plugin| {
        plugin
            .get("package")
            .and_then(Value::as_str)
            .map(|package| {
                package == adapter_text
                    || package.contains("goodtime-spec/opencode")
                    || package.ends_with("adapters/opencode")
            })
            .unwrap_or(false)
    });
    if let Some(plugin) = found {
        let Some(plugin) = plugin.as_object_mut() else {
            return false;
        };
        plugin.insert("package".into(), Value::String(adapter_text));
        let options = plugin
            .entry("options")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(options) = options.as_object_mut() {
            options.insert("binary".into(), Value::String(binary.display().to_string()));
            if let Some(workspace) = workspace {
                options.insert(
                    "workspace".into(),
                    Value::String(workspace.display().to_string()),
                );
            } else {
                options.remove("workspace");
            }
        }
        false
    } else {
        let mut options = Map::new();
        options.insert("binary".into(), Value::String(binary.display().to_string()));
        if let Some(workspace) = workspace {
            options.insert(
                "workspace".into(),
                Value::String(workspace.display().to_string()),
            );
        }
        plugins.push(json!({
            "package": adapter_text,
            "options": Value::Object(options),
        }));
        true
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "config path has no parent".to_string())?;
    std::fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let temporary = parent.join(format!(".gts-opencode-{}.tmp", std::process::id()));
    std::fs::write(&temporary, bytes)
        .map_err(|error| format!("{}: {error}", temporary.display()))?;
    std::fs::rename(&temporary, path).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("{}: {error}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(root: &Path) -> PathBuf {
        let path = root.join("adapter");
        std::fs::create_dir_all(path.join("src")).unwrap();
        std::fs::write(path.join("package.json"), "{}").unwrap();
        std::fs::write(path.join("src/index.ts"), "export default {}").unwrap();
        path
    }

    #[test]
    fn preserves_existing_agents_and_adds_only_the_plugin() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let adapter = adapter(root);
        let binary = root.join("gts");
        std::fs::write(&binary, "").unwrap();
        let config = root.join("opencode.jsonc");
        std::fs::write(
            &config,
            "{\n  // keep this comment\n  \"model\": \"mock/script\",\n  \"agents\": { \"build\": { \"mode\": \"primary\" } },\n}\n",
        )
        .unwrap();
        let report = install(&InstallOptions {
            config: Some(config.clone()),
            adapter: Some(adapter),
            binary: Some(binary),
            workspace: root.to_path_buf(),
            global: false,
            dry_run: false,
        })
        .unwrap();
        assert!(report.created_plugin);
        assert!(report.backup.is_some());
        let value: Value =
            serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(value["model"], "mock/script");
        assert_eq!(value["agents"]["build"]["mode"], "primary");
        assert!(value["agents"].get("review").is_none());
        assert_eq!(value["plugins"].as_array().unwrap().len(), 1);
        assert_eq!(
            value["plugins"][0]["options"]["workspace"],
            root.canonicalize().unwrap().to_str().unwrap()
        );
        assert!(value["plugins"][0]["options"].get("agents").is_none());
    }

    #[test]
    fn updates_the_existing_plugin_without_duplicating_it() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let adapter = adapter(root);
        let binary = root.join("gts");
        std::fs::write(&binary, "").unwrap();
        let config = root.join("opencode.jsonc");
        std::fs::write(
            &config,
            r#"{"plugins":[{"package":"/old/adapters/opencode","options":{"allowEvidence":true}}]}"#,
        )
        .unwrap();
        let report = install(&InstallOptions {
            config: Some(config.clone()),
            adapter: Some(adapter),
            binary: Some(binary),
            workspace: root.to_path_buf(),
            global: false,
            dry_run: false,
        })
        .unwrap();
        assert!(!report.created_plugin);
        let value: Value =
            serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(value["plugins"].as_array().unwrap().len(), 1);
        assert_eq!(value["plugins"][0]["options"]["allowEvidence"], true);
        assert!(value["plugins"][0]["options"].get("agents").is_none());
    }

    #[test]
    fn global_install_omits_the_workspace_and_does_not_create_agents() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let adapter = adapter(root);
        let binary = root.join("gts");
        std::fs::write(&binary, "").unwrap();
        let config = root.join("opencode.json");
        std::fs::write(&config, "{}").unwrap();
        let report = install(&InstallOptions {
            config: Some(config.clone()),
            adapter: Some(adapter),
            binary: Some(binary),
            workspace: root.to_path_buf(),
            global: true,
            dry_run: false,
        })
        .unwrap();
        assert!(report.created_plugin);
        let value: Value =
            serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
        assert!(value.get("agents").is_none());
        assert_eq!(value["plugins"].as_array().unwrap().len(), 1);
        assert!(value["plugins"][0]["options"].get("workspace").is_none());
    }
}
