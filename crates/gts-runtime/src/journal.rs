//! Durable worker request journal and read-only status reporting.

use crate::worker::WorkerResponse;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const DEFAULT_MAX_ENTRIES: usize = 4096;
pub const DEFAULT_MAX_BYTES: u64 = 256 * 1024 * 1024;
pub const DEFAULT_MAX_EXPIRED: usize = 4096;

#[derive(Debug, Clone)]
pub struct JournalConfig {
    pub dir: PathBuf,
    pub max_entries: usize,
    pub max_bytes: u64,
    pub max_expired: usize,
}

impl JournalConfig {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            max_entries: DEFAULT_MAX_ENTRIES,
            max_bytes: DEFAULT_MAX_BYTES,
            max_expired: DEFAULT_MAX_EXPIRED,
        }
    }

    pub fn with_limits(mut self, max_entries: usize, max_bytes: u64, max_expired: usize) -> Self {
        self.max_entries = max_entries.max(1);
        self.max_bytes = max_bytes.max(1);
        self.max_expired = max_expired.max(1);
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct JournalStatus {
    pub dir: String,
    pub responses: usize,
    pub started: usize,
    pub expired: usize,
    pub temporary: usize,
    pub response_bytes: u64,
    pub started_bytes: u64,
    pub oldest_response_id: Option<u64>,
    pub newest_response_id: Option<u64>,
    pub max_entries: usize,
    pub max_bytes: u64,
    pub max_expired: usize,
}

#[derive(Serialize, Deserialize)]
pub struct JournalEntry {
    pub payload_sha256: String,
    pub response: WorkerResponse,
}

pub struct Journal {
    config: JournalConfig,
}

impl Journal {
    pub fn open(config: JournalConfig) -> Result<Self, String> {
        std::fs::create_dir_all(&config.dir).map_err(|error| format!("journal dir: {error}"))?;
        let journal = Self {
            config: JournalConfig {
                dir: config.dir,
                max_entries: config.max_entries.max(1),
                max_bytes: config.max_bytes.max(1),
                max_expired: config.max_expired.max(1),
            },
        };
        journal.compact()?;
        Ok(journal)
    }

    fn dir(&self) -> &Path {
        &self.config.dir
    }

    fn expired_path(&self, id: u64) -> PathBuf {
        self.dir().join(format!("{id}.expired"))
    }

    fn response_path(&self, id: u64) -> PathBuf {
        self.dir().join(format!("{id}.response.json"))
    }

    fn started_path(&self, id: u64) -> PathBuf {
        self.dir().join(format!("{id}.started"))
    }

    fn sync_dir(&self) -> Result<(), String> {
        sync_directory(self.dir())
    }

    fn temp_path(&self, name: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        self.dir().join(format!(
            ".{name}.{}.{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        io_fault("write")?;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "journal".into());
        let temp = self.temp_path(&name);
        let result = (|| {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|error| format!("journal temp: {error}"))?;
            file.write_all(bytes)
                .map_err(|error| format!("journal write: {error}"))?;
            io_fault("fsync")?;
            journal_fault("before-file-sync");
            file.sync_all()
                .map_err(|error| format!("journal write: {error}"))
        })();
        if let Err(error) = result {
            let _ = std::fs::remove_file(&temp);
            return Err(error);
        }
        journal_fault("after-file-sync");
        io_fault("rename")?;
        std::fs::rename(&temp, path).map_err(|error| format!("journal rename: {error}"))?;
        journal_fault("after-rename");
        self.sync_dir()?;
        journal_fault("after-dir-sync");
        Ok(())
    }

    fn compact(&self) -> Result<(), String> {
        let mut entries: Vec<(u64, PathBuf, u64, bool)> = Vec::new();
        let mut total_bytes = 0_u64;
        for entry in
            std::fs::read_dir(self.dir()).map_err(|error| format!("journal scan: {error}"))?
        {
            let entry = entry.map_err(|error| format!("journal scan: {error}"))?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') && name.ends_with(".tmp") {
                let _ = std::fs::remove_file(entry.path());
                continue;
            }
            let parsed = if let Some(id) = name.strip_suffix(".response.json") {
                id.parse::<u64>().ok().map(|id| (id, true))
            } else {
                name.strip_suffix(".started")
                    .and_then(|id| id.parse::<u64>().ok())
                    .map(|id| (id, false))
            };
            let Some((id, is_response)) = parsed else {
                continue;
            };
            let metadata = entry
                .metadata()
                .map_err(|error| format!("journal metadata: {error}"))?;
            total_bytes += metadata.len();
            entries.push((id, entry.path(), metadata.len(), is_response));
        }
        let mut count = entries.len();
        entries.sort_by_key(|(id, _, _, _)| *id);
        let mut removed = false;
        for (id, path, bytes, is_response) in entries {
            if count <= self.config.max_entries && total_bytes <= self.config.max_bytes {
                break;
            }
            let payload_sha256 = if is_response {
                let data =
                    std::fs::read(&path).map_err(|error| format!("journal read: {error}"))?;
                serde_json::from_slice::<JournalEntry>(&data)
                    .map_err(|error| format!("journal entry: {error}"))?
                    .payload_sha256
            } else {
                let data =
                    std::fs::read(&path).map_err(|error| format!("journal read: {error}"))?;
                String::from_utf8_lossy(&data).trim().to_string()
            };
            self.write_atomic(&self.expired_path(id), payload_sha256.as_bytes())?;
            std::fs::remove_file(&path).map_err(|error| format!("journal remove: {error}"))?;
            removed = true;
            count = count.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(bytes);
        }
        if removed {
            self.sync_dir()?;
        }
        self.compact_expired()
    }

    fn compact_expired(&self) -> Result<(), String> {
        let mut expired = Vec::new();
        for entry in
            std::fs::read_dir(self.dir()).map_err(|error| format!("journal scan: {error}"))?
        {
            let entry = entry.map_err(|error| format!("journal scan: {error}"))?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let Some(id) = name.strip_suffix(".expired") else {
                continue;
            };
            let Ok(id) = id.parse::<u64>() else {
                continue;
            };
            expired.push((id, entry.path()));
        }
        if expired.len() <= self.config.max_expired {
            return Ok(());
        }
        expired.sort_by_key(|(id, _)| *id);
        let remove = expired.len() - self.config.max_expired;
        for (_, path) in expired.into_iter().take(remove) {
            std::fs::remove_file(path).map_err(|error| format!("journal remove: {error}"))?;
        }
        self.sync_dir()
    }

    pub fn lookup(&self, id: u64, payload_sha256: &str) -> Result<Option<WorkerResponse>, String> {
        let response_path = self.response_path(id);
        if let Ok(bytes) = std::fs::read(&response_path) {
            let entry: JournalEntry = serde_json::from_slice(&bytes)
                .map_err(|error| format!("journal response: {error}"))?;
            if entry.payload_sha256 != payload_sha256 {
                return Err("request id reused with a different payload".into());
            }
            return Ok(Some(entry.response));
        }
        let started_path = self.started_path(id);
        if let Ok(bytes) = std::fs::read(&started_path) {
            let started = String::from_utf8_lossy(&bytes);
            if started.trim() != payload_sha256 {
                return Err("request id reused with a different payload".into());
            }
            return Err(
                "request id was started but no response was journaled; refusing replay".into(),
            );
        }
        if let Ok(bytes) = std::fs::read(self.expired_path(id)) {
            let expired = String::from_utf8_lossy(&bytes);
            if expired.trim() != payload_sha256 {
                return Err("request id reused with a different payload".into());
            }
            return Err("journal entry expired; refusing replay".into());
        }
        Ok(None)
    }

    pub fn mark_started(&self, id: u64, payload_sha256: &str) -> Result<(), String> {
        let path = self.started_path(id);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(payload_sha256.as_bytes())
                    .map_err(|error| format!("journal started: {error}"))?;
                journal_fault("before-started-sync");
                file.sync_all()
                    .map_err(|error| format!("journal started: {error}"))?;
                drop(file);
                journal_fault("after-started-sync");
                self.sync_dir()?;
                journal_fault("after-started-dir-sync");
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let bytes =
                    std::fs::read(&path).map_err(|error| format!("journal started: {error}"))?;
                if String::from_utf8_lossy(&bytes).trim() == payload_sha256 {
                    Ok(())
                } else {
                    Err("request id reused with a different payload".into())
                }
            }
            Err(error) => Err(format!("journal started: {error}")),
        }
    }

    pub fn store(
        &self,
        id: u64,
        payload_sha256: &str,
        response: &WorkerResponse,
    ) -> Result<(), String> {
        let entry = JournalEntry {
            payload_sha256: payload_sha256.into(),
            response: response.clone(),
        };
        let bytes =
            serde_json::to_vec(&entry).map_err(|error| format!("journal entry: {error}"))?;
        self.write_atomic(&self.response_path(id), &bytes)?;
        journal_fault("before-started-remove");
        let _ = std::fs::remove_file(self.started_path(id));
        journal_fault("after-started-remove");
        self.sync_dir()?;
        let _ = self.compact();
        Ok(())
    }
}

pub fn status(config: &JournalConfig) -> Result<JournalStatus, String> {
    let mut responses = 0_usize;
    let mut started = 0_usize;
    let mut expired = 0_usize;
    let mut temporary = 0_usize;
    let mut response_bytes = 0_u64;
    let mut started_bytes = 0_u64;
    let mut oldest_response_id: Option<u64> = None;
    let mut newest_response_id: Option<u64> = None;
    match std::fs::read_dir(&config.dir) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|error| format!("journal scan: {error}"))?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.starts_with('.') && name.ends_with(".tmp") {
                    temporary += 1;
                    continue;
                }
                let metadata = entry
                    .metadata()
                    .map_err(|error| format!("journal metadata: {error}"))?;
                if let Some(id) = name.strip_suffix(".response.json") {
                    if let Ok(id) = id.parse::<u64>() {
                        responses += 1;
                        response_bytes += metadata.len();
                        oldest_response_id =
                            Some(oldest_response_id.map_or(id, |oldest| oldest.min(id)));
                        newest_response_id =
                            Some(newest_response_id.map_or(id, |newest| newest.max(id)));
                    }
                } else if name.ends_with(".started") {
                    started += 1;
                    started_bytes += metadata.len();
                } else if name.ends_with(".expired") {
                    expired += 1;
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("journal scan: {error}")),
    }
    Ok(JournalStatus {
        dir: config.dir.display().to_string(),
        responses,
        started,
        expired,
        temporary,
        response_bytes,
        started_bytes,
        oldest_response_id,
        newest_response_id,
        max_entries: config.max_entries,
        max_bytes: config.max_bytes,
        max_expired: config.max_expired,
    })
}

fn journal_fault(point: &str) {
    if std::env::var_os("GTS_JOURNAL_FAULT_POINT").as_deref() == Some(std::ffi::OsStr::new(point)) {
        std::process::exit(2);
    }
}

fn io_fault(stage: &str) -> Result<(), String> {
    #[cfg(not(debug_assertions))]
    {
        let _ = stage;
        Ok(())
    }
    #[cfg(debug_assertions)]
    {
        let mode = std::env::var("GTS_JOURNAL_IO_FAULT").ok();
        let injected = matches!(
            (mode.as_deref(), stage),
            (Some("disk-full"), "write")
                | (Some("read-only"), "write")
                | (Some("fsync"), "fsync")
                | (Some("rename"), "rename")
                | (Some("dir-sync"), "dir-sync")
        );
        if injected {
            Err(format!("injected {mode:?} fault at {stage}"))
        } else {
            Ok(())
        }
    }
}

fn sync_directory(path: &Path) -> Result<(), String> {
    io_fault("dir-sync")?;
    #[cfg(unix)]
    {
        std::fs::File::open(path)
            .and_then(|dir| dir.sync_all())
            .map_err(|error| format!("journal dir sync: {error}"))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}
