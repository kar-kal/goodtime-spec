//! Deterministic Merkle snapshots and bundle manifests.

use gts_model::EventLog;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const SNAPSHOT_SCHEMA: &str = "goodtime-spec/snapshot/v1";
pub const PROJECTION_VERSION: &str = gts_model::PROJECTION_VERSION;

pub fn sha256_text(text: &str) -> String {
    gts_model::sha256_hex(text.as_bytes())
}

pub fn merkle_root(files: &BTreeMap<String, String>) -> String {
    if files.is_empty() {
        return gts_model::sha256_hex(b"");
    }
    let mut level: Vec<String> = files
        .iter()
        .map(|(path, id)| {
            let mut hasher = Sha256::new();
            hasher.update(path.as_bytes());
            hasher.update([0]);
            hasher.update(id.as_bytes());
            hasher.update([0]);
            format!("{:x}", hasher.finalize())
        })
        .collect();
    while level.len() > 1 {
        let mut next = Vec::new();
        for pair in level.chunks(2) {
            let mut hasher = Sha256::new();
            hasher.update(pair[0].as_bytes());
            hasher.update([0]);
            if pair.len() == 2 {
                hasher.update(pair[1].as_bytes());
            } else {
                hasher.update(pair[0].as_bytes());
            }
            next.push(format!("{:x}", hasher.finalize()));
        }
        level = next;
    }
    level.remove(0)
}

pub fn event_head(events: &EventLog) -> Option<String> {
    events.events.last().map(|event| event.hash.clone())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleManifest {
    pub schema: String,
    pub projection_version: String,
    pub run_id: String,
    pub graph_sha256: String,
    pub events_sha256: String,
    pub event_head: Option<String>,
    pub tree_sha256: String,
    pub merkle_root: String,
    pub files: BTreeMap<String, String>,
    pub artifacts: Vec<String>,
}

impl BundleManifest {
    pub fn new(
        run_id: &str,
        run_nexus: &str,
        events_ndjson: &str,
        events: &EventLog,
        tree_sha256: &str,
        files: BTreeMap<String, String>,
        artifacts: Vec<String>,
    ) -> Self {
        Self {
            schema: SNAPSHOT_SCHEMA.into(),
            projection_version: PROJECTION_VERSION.into(),
            run_id: run_id.into(),
            graph_sha256: sha256_text(run_nexus),
            events_sha256: sha256_text(events_ndjson),
            event_head: event_head(events),
            tree_sha256: tree_sha256.into(),
            merkle_root: merkle_root(&files),
            files,
            artifacts,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merkle_root_is_deterministic_and_order_independent() {
        let mut files = BTreeMap::new();
        files.insert("b.py".into(), "2".into());
        files.insert("a.py".into(), "1".into());
        let first = merkle_root(&files);
        let mut reversed = BTreeMap::new();
        reversed.insert("a.py".into(), "1".into());
        reversed.insert("b.py".into(), "2".into());
        assert_eq!(first, merkle_root(&reversed));
        files.insert("a.py".into(), "changed".into());
        assert_ne!(first, merkle_root(&files));
    }
}
