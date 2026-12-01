//! Remote-capable authority store adapter over a versioned backend.

use gts_kernel::{ArchiveBinding, CheckFn, ReferenceFn, StorePort};
use gts_model::{EventBody, EventLog};
use gts_store::{ArtifactGcReceipt, ArtifactGcRequest, Snapshot, StoreError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteObject {
    pub bytes: Vec<u8>,
    pub version: u64,
}

pub trait RemoteStoreBackend: Send + Sync {
    fn get(&self, tenant: &str, key: &str) -> Result<Option<RemoteObject>, StoreError>;
    fn put(
        &self,
        tenant: &str,
        key: &str,
        bytes: &[u8],
        expected: Option<u64>,
    ) -> Result<u64, StoreError>;
    fn list(&self, tenant: &str, prefix: &str) -> Result<Vec<String>, StoreError>;
}

#[derive(Default)]
pub struct InMemoryRemoteBackend {
    objects: Mutex<BTreeMap<(String, String), RemoteObject>>,
}

impl InMemoryRemoteBackend {
    pub fn get_object(&self, tenant: &str, key: &str) -> Option<RemoteObject> {
        self.objects
            .lock()
            .ok()
            .and_then(|objects| objects.get(&(tenant.into(), key.into())).cloned())
    }
}

impl RemoteStoreBackend for InMemoryRemoteBackend {
    fn get(&self, tenant: &str, key: &str) -> Result<Option<RemoteObject>, StoreError> {
        Ok(self
            .objects
            .lock()
            .map_err(|_| StoreError::Io("remote backend is poisoned".into()))?
            .get(&(tenant.into(), key.into()))
            .cloned())
    }

    fn put(
        &self,
        tenant: &str,
        key: &str,
        bytes: &[u8],
        expected: Option<u64>,
    ) -> Result<u64, StoreError> {
        let mut objects = self
            .objects
            .lock()
            .map_err(|_| StoreError::Io("remote backend is poisoned".into()))?;
        let entry = (tenant.into(), key.into());
        match (objects.get(&entry), expected) {
            (None, None) => {
                objects.insert(
                    entry,
                    RemoteObject {
                        bytes: bytes.to_vec(),
                        version: 1,
                    },
                );
                Ok(1)
            }
            (Some(_), None) => Err(StoreError::Conflict),
            (Some(current), Some(version)) if current.version == version => {
                let version = version + 1;
                objects.insert(
                    entry,
                    RemoteObject {
                        bytes: bytes.to_vec(),
                        version,
                    },
                );
                Ok(version)
            }
            _ => Err(StoreError::Conflict),
        }
    }

    fn list(&self, tenant: &str, prefix: &str) -> Result<Vec<String>, StoreError> {
        let objects = self
            .objects
            .lock()
            .map_err(|_| StoreError::Io("remote backend is poisoned".into()))?;
        Ok(objects
            .keys()
            .filter(|(owner, key)| owner == tenant && key.starts_with(prefix))
            .map(|(_, key)| key.clone())
            .collect())
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct StoredState {
    run: String,
    events: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct ArchivedState {
    run: String,
    events: String,
}

#[derive(Clone)]
pub struct RemoteStore {
    backend: Arc<dyn RemoteStoreBackend>,
    tenant: String,
}

impl RemoteStore {
    pub fn new(
        backend: Arc<dyn RemoteStoreBackend>,
        tenant: impl Into<String>,
    ) -> Result<Self, StoreError> {
        let tenant = tenant.into();
        validate_name(&tenant, "tenant")?;
        Ok(Self { backend, tenant })
    }

    pub fn tenant(&self) -> &str {
        &self.tenant
    }

    fn state_key(&self) -> &'static str {
        "state.json"
    }

    fn read_state(&self) -> Result<(Snapshot, u64), StoreError> {
        let object = self
            .backend
            .get(&self.tenant, self.state_key())?
            .ok_or_else(|| StoreError::NotFound(PathBuf::from(&self.tenant)))?;
        let state: StoredState = serde_json::from_slice(&object.bytes)
            .map_err(|error| StoreError::Io(format!("remote state: {error}")))?;
        let snapshot = parse_state(&state.run, &state.events)?;
        Ok((snapshot, object.version))
    }

    fn write_state(&self, snapshot: &Snapshot, expected: u64) -> Result<(), StoreError> {
        let state = StoredState {
            run: gts_nexus::serialize(&snapshot.graph)
                .map_err(|error| StoreError::Io(error.to_string()))?,
            events: gts_store::serialize_events(&snapshot.events)?,
        };
        let bytes = serde_json::to_vec(&state)
            .map_err(|error| StoreError::Io(format!("remote state: {error}")))?;
        self.backend
            .put(&self.tenant, self.state_key(), &bytes, Some(expected))?;
        Ok(())
    }

    fn archive_key(&self, run_id: &str, run: &str, events: &str) -> String {
        let digest = gts_model::sha256_hex(format!("{run}{events}{}", gts_model::now()).as_bytes());
        format!("archives/{run_id}-{}.json", &digest[..16])
    }
}

impl StorePort for RemoteStore {
    fn load(&self) -> Result<Snapshot, StoreError> {
        Ok(self.read_state()?.0)
    }

    fn init(&self, graph: &gts_model::RunGraph) -> Result<(), StoreError> {
        let snapshot = Snapshot {
            graph: graph.clone(),
            events: EventLog::empty(&graph.run.id),
        };
        let state = StoredState {
            run: gts_nexus::serialize(graph).map_err(|error| StoreError::Io(error.to_string()))?,
            events: gts_store::serialize_events(&snapshot.events)?,
        };
        let bytes = serde_json::to_vec(&state)
            .map_err(|error| StoreError::Io(format!("remote state: {error}")))?;
        self.backend
            .put(&self.tenant, self.state_key(), &bytes, None)?;
        Ok(())
    }

    fn commit_expected(
        &self,
        graph: &gts_model::RunGraph,
        events: &EventLog,
        expected: &str,
    ) -> Result<(), StoreError> {
        let (snapshot, version) = self.read_state()?;
        if snapshot.fingerprint()? != expected {
            return Err(StoreError::Conflict);
        }
        self.write_state(
            &Snapshot {
                graph: graph.clone(),
                events: events.clone(),
            },
            version,
        )
    }

    fn commit_expected_checked(
        &self,
        graph: &gts_model::RunGraph,
        events: &EventLog,
        expected: &str,
        check: CheckFn<'_>,
    ) -> Result<(), gts_kernel::AppError> {
        let (snapshot, version) = self.read_state()?;
        if snapshot.fingerprint()? != expected {
            return Err(StoreError::Conflict.into());
        }
        check()?;
        self.write_state(
            &Snapshot {
                graph: graph.clone(),
                events: events.clone(),
            },
            version,
        )?;
        Ok(())
    }

    fn commit_artifact_gc(
        &self,
        request: ArtifactGcRequest<'_>,
        referenced: ReferenceFn<'_>,
    ) -> Result<ArtifactGcReceipt, StoreError> {
        let (snapshot, version) = self.read_state()?;
        if snapshot.fingerprint()? != request.expected {
            return Err(StoreError::Conflict);
        }
        let archives = self.archive_bindings()?;
        let references = referenced(&archives, &snapshot.events)
            .map_err(|error| StoreError::Io(format!("artifact references: {error}")))?;
        if request
            .candidates
            .iter()
            .any(|hash| references.contains(hash))
        {
            return Err(StoreError::Conflict);
        }
        let mut events = snapshot.events.clone();
        let trash_path = if request.candidates.is_empty() {
            None
        } else {
            Some(format!(
                "remote://{}/trash/{}",
                self.tenant,
                gts_model::now()
            ))
        };
        let event = events
            .append_with_operation(
                request.actor.clone(),
                EventBody::ArtifactsPruned {
                    hashes: request.candidates.iter().cloned().collect(),
                    reason: request.reason.into(),
                    trash_path,
                },
                request.operation_id,
            )
            .map_err(|error| StoreError::Io(error.to_string()))?;
        self.write_state(
            &Snapshot {
                graph: request.graph.clone(),
                events,
            },
            version,
        )?;
        Ok(ArtifactGcReceipt {
            event,
            cleanup_warning: None,
        })
    }

    fn archive(&self, run_id: &str, run: &str, events: &str) -> Result<PathBuf, StoreError> {
        gts_kernel::archive_binding_from_texts(run, events)
            .map_err(|error| StoreError::Io(error.to_string()))?;
        let key = self.archive_key(run_id, run, events);
        let blob = ArchivedState {
            run: run.into(),
            events: events.into(),
        };
        let bytes = serde_json::to_vec(&blob)
            .map_err(|error| StoreError::Io(format!("remote archive: {error}")))?;
        self.backend.put(&self.tenant, &key, &bytes, None)?;
        Ok(PathBuf::from(format!("remote://{}/{key}", self.tenant)))
    }

    fn archive_bindings(&self) -> Result<Vec<ArchiveBinding>, StoreError> {
        let mut bindings = Vec::new();
        let mut keys = self.backend.list(&self.tenant, "archives/")?;
        keys.sort();
        for key in keys {
            let object = self
                .backend
                .get(&self.tenant, &key)?
                .ok_or_else(|| StoreError::Io(format!("missing archive {key}")))?;
            let blob: ArchivedState = serde_json::from_slice(&object.bytes)
                .map_err(|error| StoreError::Io(format!("remote archive {key}: {error}")))?;
            let binding = gts_kernel::archive_binding_from_texts(&blob.run, &blob.events)
                .map_err(|error| StoreError::Io(format!("remote archive {key}: {error}")))?;
            bindings.push(binding);
        }
        bindings.sort_by(|left, right| {
            left.run_id
                .cmp(&right.run_id)
                .then_with(|| left.run_sha256.cmp(&right.run_sha256))
                .then_with(|| left.events_sha256.cmp(&right.events_sha256))
        });
        Ok(bindings)
    }

    fn read_run(&self) -> Result<String, StoreError> {
        let object = self
            .backend
            .get(&self.tenant, self.state_key())?
            .ok_or_else(|| StoreError::NotFound(PathBuf::from(&self.tenant)))?;
        let state: StoredState = serde_json::from_slice(&object.bytes)
            .map_err(|error| StoreError::Io(format!("remote state: {error}")))?;
        Ok(state.run)
    }

    fn read_events(&self) -> Result<String, StoreError> {
        let object = self
            .backend
            .get(&self.tenant, self.state_key())?
            .ok_or_else(|| StoreError::NotFound(PathBuf::from(&self.tenant)))?;
        let state: StoredState = serde_json::from_slice(&object.bytes)
            .map_err(|error| StoreError::Io(format!("remote state: {error}")))?;
        Ok(state.events)
    }
}

fn parse_state(run: &str, events: &str) -> Result<Snapshot, StoreError> {
    let graph = gts_nexus::parse(run).map_err(|error| StoreError::Io(error.to_string()))?;
    graph
        .validate()
        .map_err(|error| StoreError::Io(error.to_string()))?;
    let events = gts_store::parse_events(events, &graph.run.id)?;
    events
        .validate(&graph.run.id)
        .map_err(|error| StoreError::Io(format!("remote event chain: {error}")))?;
    Ok(Snapshot { graph, events })
}

fn validate_name(value: &str, label: &str) -> Result<(), StoreError> {
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.contains('/')
        || value.contains('\\')
    {
        return Err(StoreError::Io(format!("invalid remote {label}: {value}")));
    }
    Ok(())
}
