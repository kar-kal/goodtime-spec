//! Durable, atomic storage for Nexus declarations and the event log.

use fs2::FileExt;
use gts_model::{EventLog, RunGraph};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

pub const STATE_DIR: &str = ".goodtime";
pub const RUN_FILE: &str = "run.nexus";
pub const EVENTS_FILE: &str = "events.ndjson";
pub const JOURNAL_FILE: &str = ".txn.json";
pub const LOCK_FILE: &str = ".goodtime.lock";

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub graph: RunGraph,
    pub events: EventLog,
}

impl Snapshot {
    pub fn fingerprint(&self) -> Result<String, StoreError> {
        let run = gts_nexus::serialize(&self.graph)?;
        let events = serialize_events(&self.events)?;
        let mut hasher = sha2::Sha256::new();
        use sha2::Digest;
        hasher.update(run.as_bytes());
        hasher.update([0]);
        hasher.update(events.as_bytes());
        Ok(format!("{:x}", hasher.finalize()))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Model(#[from] gts_model::ModelError),
    #[error("{0}")]
    Nexus(#[from] gts_nexus::NexusError),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("run already exists at {0}")]
    AlreadyExists(PathBuf),
    #[error("run not found at {0}")]
    NotFound(PathBuf),
    #[error("workspace changed during operation; retry")]
    Conflict,
}

#[derive(Debug, Serialize, Deserialize)]
struct EventHeader {
    schema: String,
    run_id: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Journal {
    schema: String,
    run_nexus: String,
    events_ndjson: String,
}

pub struct Store {
    pub root: PathBuf,
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn paths(&self) -> (PathBuf, PathBuf, PathBuf) {
        let dir = self.root.join(STATE_DIR);
        (
            dir.join(RUN_FILE),
            dir.join(EVENTS_FILE),
            dir.join(JOURNAL_FILE),
        )
    }

    pub fn init(&self, graph: &RunGraph) -> Result<(), StoreError> {
        let _lock = self.lock()?;
        self.recover()?;
        let (run_path, _, _) = self.paths();
        if run_path.exists() {
            return Err(StoreError::AlreadyExists(run_path));
        }
        let events = EventLog::empty(&graph.run.id);
        self.commit_unlocked(graph, &events)
    }

    pub fn recover_journal(&self) -> Result<(), StoreError> {
        let _lock = self.lock()?;
        self.recover()
    }

    pub fn load(&self) -> Result<Snapshot, StoreError> {
        let _lock = self.lock()?;
        self.recover()?;
        self.load_unlocked()
    }

    pub fn commit(&self, graph: &RunGraph, events: &EventLog) -> Result<(), StoreError> {
        let _lock = self.lock()?;
        self.recover()?;
        self.commit_unlocked(graph, events)
    }

    pub fn commit_expected(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
    ) -> Result<(), StoreError> {
        let _lock = self.lock()?;
        self.recover()?;
        let current = self.load_unlocked()?;
        if current.fingerprint()? != expected {
            return Err(StoreError::Conflict);
        }
        self.commit_unlocked(graph, events)
    }

    pub fn commit_expected_checked<E>(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected: &str,
        check: impl FnOnce() -> Result<(), E>,
    ) -> Result<(), E>
    where
        E: From<StoreError>,
    {
        let _lock = self.lock()?;
        self.recover()?;
        let current = self.load_unlocked()?;
        if current.fingerprint()? != expected {
            return Err(StoreError::Conflict.into());
        }
        check()?;
        self.commit_unlocked(graph, events)?;
        Ok(())
    }

    pub fn backup(&self, run_id: &str, run: &str, events: &str) -> Result<PathBuf, StoreError> {
        let stamp = gts_model::now().replace(':', "").replace('+', "Z");
        let dir = self
            .root
            .join(STATE_DIR)
            .join("backups")
            .join(run_id)
            .join(stamp);
        std::fs::create_dir_all(&dir).map_err(|error| StoreError::Io(error.to_string()))?;
        atomic_write(&dir.join(RUN_FILE), run.as_bytes())?;
        atomic_write(&dir.join(EVENTS_FILE), events.as_bytes())?;
        Ok(dir)
    }

    pub fn archive(&self, run_id: &str, run: &str, events: &str) -> Result<PathBuf, StoreError> {
        let _lock = self.lock()?;
        let stamp = gts_model::now().replace(':', "").replace('+', "Z");
        let root = self
            .root
            .canonicalize()
            .map_err(|error| StoreError::Io(format!("archive root: {error}")))?;
        let state = root.join(STATE_DIR);
        Self::ensure_plain_directory(&state)?;
        let archive_root = state.join("archive");
        Self::ensure_plain_directory(&archive_root)?;
        let archive_root = archive_root
            .canonicalize()
            .map_err(|error| StoreError::Io(format!("archive root: {error}")))?;
        let dir = tempfile::Builder::new()
            .prefix(&format!("{run_id}-{stamp}-"))
            .tempdir_in(&archive_root)
            .map_err(|error| StoreError::Io(format!("archive directory: {error}")))?
            .keep();
        atomic_write(&dir.join(RUN_FILE), run.as_bytes())?;
        atomic_write(&dir.join(EVENTS_FILE), events.as_bytes())?;
        Ok(dir)
    }

    fn ensure_plain_directory(path: &Path) -> Result<(), StoreError> {
        if path.exists() {
            let metadata = std::fs::symlink_metadata(path)
                .map_err(|error| StoreError::Io(format!("directory metadata: {error}")))?;
            if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
                return Err(StoreError::Io(format!(
                    "{} must be a non-symlink directory",
                    path.display()
                )));
            }
        } else {
            std::fs::create_dir_all(path).map_err(|error| StoreError::Io(error.to_string()))?;
        }
        Ok(())
    }

    pub fn commit_migration(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        expected_run: &str,
        expected_events: &str,
        migrated_run: &str,
        migrated_events: &str,
    ) -> Result<(), StoreError> {
        let _lock = self.lock()?;
        self.recover()?;
        let (run_path, events_path, _) = self.paths();
        let current_run = std::fs::read_to_string(&run_path)
            .map_err(|error| StoreError::Io(format!("{}: {error}", run_path.display())))?;
        let current_events = std::fs::read_to_string(&events_path)
            .map_err(|error| StoreError::Io(format!("{}: {error}", events_path.display())))?;
        if current_run != expected_run || current_events != expected_events {
            return Err(StoreError::Conflict);
        }
        self.commit_text_unlocked(graph, events, migrated_run, migrated_events)
    }

    fn commit_unlocked(&self, graph: &RunGraph, events: &EventLog) -> Result<(), StoreError> {
        graph.validate()?;
        events.validate(&graph.run.id)?;
        let run = gts_nexus::serialize(graph)?;
        let event_text = serialize_events(events)?;
        self.commit_text_unlocked(graph, events, &run, &event_text)
    }

    fn commit_text_unlocked(
        &self,
        graph: &RunGraph,
        events: &EventLog,
        run: &str,
        event_text: &str,
    ) -> Result<(), StoreError> {
        graph.validate()?;
        events.validate(&graph.run.id)?;
        let (run_path, events_path, journal_path) = self.paths();
        std::fs::create_dir_all(run_path.parent().unwrap())
            .map_err(|error| StoreError::Io(error.to_string()))?;
        let journal = Journal {
            schema: "goodtime-spec/txn/v1".into(),
            run_nexus: run.to_string(),
            events_ndjson: event_text.to_string(),
        };
        let journal_text = serde_json::to_vec_pretty(&journal)?;
        maybe_fault("before-journal")?;
        atomic_write(&journal_path, &journal_text)?;
        maybe_crash("after-journal");
        maybe_fault("after-journal")?;
        maybe_fault("before-run")?;
        atomic_write(&run_path, journal.run_nexus.as_bytes())?;
        maybe_crash("after-run");
        maybe_fault("after-run")?;
        maybe_fault("before-events")?;
        atomic_write(&events_path, journal.events_ndjson.as_bytes())?;
        maybe_crash("after-events");
        maybe_fault("after-events")?;
        maybe_fault("before-journal-remove")?;
        if journal_path.exists() {
            std::fs::remove_file(&journal_path)
                .map_err(|error| StoreError::Io(error.to_string()))?;
        }
        maybe_crash("after-journal-remove");
        maybe_fault("after-journal-remove")?;
        maybe_fault("before-dir-sync")?;
        sync_dir(run_path.parent().unwrap())?;
        Ok(())
    }

    fn load_unlocked(&self) -> Result<Snapshot, StoreError> {
        let (run_path, events_path, _) = self.paths();
        if !run_path.exists() {
            return Err(StoreError::NotFound(run_path));
        }
        let graph = gts_nexus::load(&run_path)?;
        let text = std::fs::read_to_string(&events_path)
            .map_err(|error| StoreError::Io(format!("{}: {error}", events_path.display())))?;
        let events = parse_events(&text, &graph.run.id)?;
        events.validate(&graph.run.id)?;
        Ok(Snapshot { graph, events })
    }

    fn recover(&self) -> Result<(), StoreError> {
        let (run_path, events_path, journal_path) = self.paths();
        if !journal_path.exists() {
            return Ok(());
        }
        let bytes = std::fs::read(&journal_path)
            .map_err(|error| StoreError::Io(format!("{}: {error}", journal_path.display())))?;
        let journal: Journal = serde_json::from_slice(&bytes)?;
        if journal.schema != "goodtime-spec/txn/v1" {
            return Err(StoreError::Io("unsupported transaction journal".into()));
        }
        std::fs::create_dir_all(run_path.parent().unwrap())
            .map_err(|error| StoreError::Io(error.to_string()))?;
        atomic_write(&run_path, journal.run_nexus.as_bytes())?;
        atomic_write(&events_path, journal.events_ndjson.as_bytes())?;
        std::fs::remove_file(&journal_path).map_err(|error| StoreError::Io(error.to_string()))?;
        sync_dir(run_path.parent().unwrap())?;
        Ok(())
    }

    fn lock(&self) -> Result<File, StoreError> {
        std::fs::create_dir_all(&self.root).map_err(|error| StoreError::Io(error.to_string()))?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join(LOCK_FILE))
            .map_err(|error| StoreError::Io(format!("lock: {error}")))?;
        file.lock_exclusive()
            .map_err(|error| StoreError::Io(format!("lock: {error}")))?;
        Ok(file)
    }
}

pub fn serialize_events(events: &EventLog) -> Result<String, StoreError> {
    let header = EventHeader {
        schema: events.schema.clone(),
        run_id: events.run_id.clone(),
    };
    let mut text = serde_json::to_string(&header)?;
    text.push('\n');
    for event in &events.events {
        text.push_str(&serde_json::to_string(event)?);
        text.push('\n');
    }
    Ok(text)
}

pub fn parse_events(text: &str, run_id: &str) -> Result<EventLog, StoreError> {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return Err(StoreError::Io(
            "legacy event log has no schema header; run gts migrate".into(),
        ));
    };
    let header: EventHeader = serde_json::from_str(header_line).map_err(|_| {
        StoreError::Io("legacy event log has no schema header; run gts migrate".into())
    })?;
    if header.schema != gts_model::EVENT_SCHEMA {
        return Err(StoreError::Io(format!(
            "event schema must be {}; run gts migrate",
            gts_model::EVENT_SCHEMA
        )));
    }
    if header.run_id != run_id {
        return Err(StoreError::Io(format!("event run id must be {run_id}")));
    }
    let mut events = Vec::new();
    for (index, line) in lines.enumerate() {
        let event: gts_model::Event = serde_json::from_str(line)
            .map_err(|error| StoreError::Io(format!("event line {}: {error}", index + 2)))?;
        events.push(event);
    }
    Ok(EventLog {
        schema: gts_model::EVENT_SCHEMA.into(),
        run_id: run_id.into(),
        events,
    })
}

fn maybe_fault(point: &str) -> Result<(), StoreError> {
    if std::env::var_os("GTS_STORE_FAULT_POINT").as_deref() == Some(std::ffi::OsStr::new(point)) {
        return Err(StoreError::Io(format!("injected store fault at {point}")));
    }
    Ok(())
}

fn maybe_crash(point: &str) {
    if std::env::var_os("GTS_CRASH_POINT").as_deref() == Some(std::ffi::OsStr::new(point)) {
        std::process::exit(99);
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let parent = path
        .parent()
        .ok_or_else(|| StoreError::Io("path has no parent".into()))?;
    std::fs::create_dir_all(parent).map_err(|error| StoreError::Io(error.to_string()))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| StoreError::Io(error.to_string()))?;
    std::io::Write::write_all(&mut temp, bytes)
        .map_err(|error| StoreError::Io(error.to_string()))?;
    temp.as_file()
        .sync_all()
        .map_err(|error| StoreError::Io(error.to_string()))?;
    temp.persist(path)
        .map_err(|error| StoreError::Io(error.error.to_string()))?;
    sync_dir(parent)
}

fn sync_dir(path: &Path) -> Result<(), StoreError> {
    #[cfg(unix)]
    {
        File::open(path)
            .and_then(|file| file.sync_all())
            .map_err(|error| StoreError::Io(format!("fsync {}: {error}", path.display())))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gts_model::{Profile, Run, RunGraph, RunKind, now};

    fn graph() -> RunGraph {
        RunGraph::new(Run {
            id: "001-test".into(),
            name: "Test".into(),
            kind: RunKind::Code,
            profile: Profile::Standard,
            workspace: ".".into(),
            created: now(),
        })
    }

    #[test]
    fn journal_recovery_rolls_forward() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut graph = graph();
        store.init(&graph).unwrap();
        graph.run.name = "Recovered".into();
        let (run_path, events_path, journal_path) = store.paths();
        std::fs::write(
            &journal_path,
            serde_json::to_vec_pretty(&Journal {
                schema: "goodtime-spec/txn/v1".into(),
                run_nexus: gts_nexus::serialize(&graph).unwrap(),
                events_ndjson: serialize_events(&EventLog::empty(&graph.run.id)).unwrap(),
            })
            .unwrap(),
        )
        .unwrap();
        std::fs::write(&run_path, "broken").unwrap();
        std::fs::write(&events_path, "broken").unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.graph.run.name, "Recovered");
        assert!(!journal_path.exists());
    }
}
