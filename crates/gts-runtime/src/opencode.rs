//! Safe project-local OpenCode configuration installation.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub config: Option<PathBuf>,
    pub adapter: Option<PathBuf>,
    pub binary: Option<PathBuf>,
    pub workspace: PathBuf,
    pub dry_run: bool,
}

#[derive(Debug, Clone)]
pub struct InstallReport {
    pub config: PathBuf,
    pub adapter: PathBuf,
    pub binary: PathBuf,
    pub backup: Option<PathBuf>,
    pub created_plugin: bool,
    pub created_review_agent: bool,
}

pub fn install(options: &InstallOptions) -> Result<InstallReport, String> {
    let workspace = options
        .workspace
        .canonicalize()
        .map_err(|error| format!("workspace: {error}"))?;
    let config = match &options.config {
        Some(path) => path.clone(),
        None => discover_config(&workspace),
    };
    let adapter = match &options.adapter {
        Some(path) => path
            .canonicalize()
            .map_err(|error| format!("adapter: {error}"))?,
        None => discover_adapter(&workspace)?,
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

    let created_plugin = upsert_plugin(&mut root, &adapter, &binary, &workspace);
    let created_review_agent = ensure_review_agent(&mut root);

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
        created_review_agent,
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

fn discover_adapter(workspace: &Path) -> Result<PathBuf, String> {
    if let Ok(value) = std::env::var("GTS_OPENCODE_ADAPTER") {
        let path = PathBuf::from(value);
        if path.is_dir() {
            return path
                .canonicalize()
                .map_err(|error| format!("GTS_OPENCODE_ADAPTER: {error}"));
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let path = PathBuf::from(home).join(".agents/skills/goodtime-spec/opencode");
        if path.is_dir() {
            return path
                .canonicalize()
                .map_err(|error| format!("installed adapter: {error}"));
        }
    }
    let path = workspace.join("adapters/opencode");
    if path.is_dir() {
        return path
            .canonicalize()
            .map_err(|error| format!("workspace adapter: {error}"));
    }
    Err("OpenCode adapter not found; install the release or pass --adapter <path>".into())
}

fn upsert_plugin(root: &mut Value, adapter: &Path, binary: &Path, workspace: &Path) -> bool {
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
            options.insert(
                "workspace".into(),
                Value::String(workspace.display().to_string()),
            );
            let agents = options.entry("agents").or_insert_with(|| json!({}));
            if let Some(agents) = agents.as_object_mut() {
                agents
                    .entry("meta")
                    .or_insert_with(|| Value::String("build".into()));
                agents
                    .entry("object")
                    .or_insert_with(|| Value::String("build".into()));
                agents
                    .entry("review")
                    .or_insert_with(|| Value::String("review".into()));
            }
        }
        false
    } else {
        plugins.push(json!({
            "package": adapter_text,
            "options": {
                "binary": binary.display().to_string(),
                "workspace": workspace.display().to_string(),
                "agents": { "meta": "build", "object": "build", "review": "review" }
            }
        }));
        true
    }
}

fn ensure_review_agent(root: &mut Value) -> bool {
    let object = root.as_object_mut().expect("root object checked");
    let agents = object.entry("agents").or_insert_with(|| json!({}));
    let Some(agents) = agents.as_object_mut() else {
        return false;
    };
    if agents.contains_key("review") {
        return false;
    }
    agents.insert(
        "review".into(),
        json!({
            "description": "Review the produced artifact without changing it",
            "mode": "subagent"
        }),
    );
    true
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
    fn preserves_existing_config_and_adds_plugin_and_review_agent() {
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
            dry_run: false,
        })
        .unwrap();
        assert!(report.created_plugin);
        assert!(report.created_review_agent);
        assert!(report.backup.is_some());
        let value: Value =
            serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(value["model"], "mock/script");
        assert_eq!(value["agents"]["build"]["mode"], "primary");
        assert_eq!(value["agents"]["review"]["mode"], "subagent");
        assert_eq!(value["plugins"].as_array().unwrap().len(), 1);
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
            dry_run: false,
        })
        .unwrap();
        assert!(!report.created_plugin);
        let value: Value =
            serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(value["plugins"].as_array().unwrap().len(), 1);
        assert_eq!(value["plugins"][0]["options"]["allowEvidence"], true);
        assert_eq!(value["plugins"][0]["options"]["agents"]["review"], "review");
    }
}
