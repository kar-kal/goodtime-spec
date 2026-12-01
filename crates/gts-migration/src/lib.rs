//! Explicit, evidence-preserving schema migrations.

use gts_model::{EVENT_SCHEMA, EventLog, RUN_SCHEMA, RunGraph};
use gts_store::Store;
use std::path::Path;

pub const LEGACY_RUN_SCHEMA: &str = "goodtime-spec/run/v0";

#[derive(Debug, thiserror::Error)]
pub enum MigrationError {
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Nexus(#[from] gts_nexus::NexusError),
    #[error("{0}")]
    Store(#[from] gts_store::StoreError),
    #[error("{0}")]
    Model(#[from] gts_model::ModelError),
    #[error("unsupported run schema {0}")]
    UnsupportedRun(String),
    #[error("unsupported event schema {0}")]
    UnsupportedEvent(String),
}

#[derive(Debug, Clone)]
pub struct MigrationPlan {
    pub changed: bool,
    pub labels: Vec<String>,
    pub graph: RunGraph,
    pub events: EventLog,
    pub original_run: String,
    pub original_events: String,
    pub migrated_run: String,
    pub migrated_events: String,
}

pub fn plan(root: &Path) -> Result<MigrationPlan, MigrationError> {
    let store = Store::new(root);
    let (run_path, events_path, _) = store.paths();
    let original_run = std::fs::read_to_string(&run_path)
        .map_err(|error| MigrationError::Io(format!("{}: {error}", run_path.display())))?;
    let original_events = std::fs::read_to_string(&events_path)
        .map_err(|error| MigrationError::Io(format!("{}: {error}", events_path.display())))?;

    let run_schema = run_schema(&original_run)?;
    let mut labels = Vec::new();
    let migrated_run = if run_schema == LEGACY_RUN_SCHEMA {
        labels.push(format!(
            "{LEGACY_RUN_SCHEMA} -> {RUN_SCHEMA}: materialized default execution policy and evidence scope"
        ));
        let upgraded = replace_run_schema(&original_run, RUN_SCHEMA);
        gts_nexus::serialize(&gts_nexus::parse(&upgraded)?)?
    } else {
        original_run.clone()
    };
    let graph = gts_nexus::parse(&migrated_run)?;

    let mut legacy = gts_store::parse_legacy_events(&original_events, &graph.run.id)?;
    let migrated_events = if legacy.schema == EVENT_SCHEMA {
        original_events.clone()
    } else {
        labels.push(format!(
            "{} -> {EVENT_SCHEMA}: bound run id into every event hash",
            legacy.schema
        ));
        legacy.rehash(&graph.run.id)?;
        gts_store::serialize_events(&legacy)?
    };
    let events = gts_store::parse_events(&migrated_events, &graph.run.id)?;
    events.validate(&graph.run.id)?;

    Ok(MigrationPlan {
        changed: !labels.is_empty(),
        labels,
        graph,
        events,
        original_run,
        original_events,
        migrated_run,
        migrated_events,
    })
}

fn run_schema(text: &str) -> Result<String, MigrationError> {
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("schema ") {
            let schema = rest.split_whitespace().next().unwrap_or_default();
            if schema != RUN_SCHEMA && schema != LEGACY_RUN_SCHEMA {
                return Err(MigrationError::UnsupportedRun(schema.into()));
            }
            return Ok(schema.into());
        }
    }
    Err(MigrationError::Io(
        "run.nexus has no schema declaration".into(),
    ))
}

fn replace_run_schema(text: &str, schema: &str) -> String {
    let mut out = Vec::new();
    let mut replaced = false;
    for line in text.lines() {
        if !replaced && line.trim_start().starts_with("schema ") {
            out.push(format!("schema {schema}"));
            replaced = true;
        } else {
            out.push(line.to_string());
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use gts_model::{Profile, Run, RunKind, now};

    #[test]
    fn legacy_run_and_headerless_events_migrate_without_rewriting_rows() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(".goodtime")).unwrap();
        let graph = RunGraph::new(Run {
            id: "001-demo".into(),
            name: "Demo".into(),
            kind: RunKind::Code,
            profile: Profile::Standard,
            workspace: ".".into(),
            created: now(),
        });
        let current = gts_nexus::serialize(&graph).unwrap();
        let legacy_run = current.replace(RUN_SCHEMA, LEGACY_RUN_SCHEMA);
        std::fs::write(root.join(".goodtime/run.nexus"), &legacy_run).unwrap();
        std::fs::write(root.join(".goodtime/events.ndjson"), "").unwrap();
        let plan = plan(root).unwrap();
        assert!(plan.changed);
        assert_eq!(plan.labels.len(), 2);
        assert!(!plan.graph.policy.allow_custom_runner);
        assert_eq!(plan.graph.scope.include, vec!["*"]);
    }
}
