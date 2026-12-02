//! Content-addressed evidence storage.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ArtifactError {
    #[error("{0}")]
    Io(String),
    #[error("artifact hash mismatch: expected {expected}, got {actual}")]
    HashMismatch { expected: String, actual: String },
}

#[derive(Debug, Clone)]
pub struct ArtifactStore {
    root: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtifactInventory {
    pub hashes: BTreeSet<String>,
    pub invalid_entries: Vec<String>,
}

impl ArtifactStore {
    pub fn new(workspace: impl Into<PathBuf>) -> Self {
        Self {
            root: workspace.into(),
        }
    }

    pub fn path(&self, hash: &str) -> PathBuf {
        self.root.join(".goodtime/artifacts/sha256").join(hash)
    }

    pub fn put_bytes(&self, bytes: &[u8]) -> Result<String, ArtifactError> {
        let hash = gts_model::sha256_hex(bytes);
        let path = self.path(&hash);
        if path.is_file() {
            let current =
                std::fs::read(&path).map_err(|error| ArtifactError::Io(error.to_string()))?;
            if gts_model::sha256_hex(&current) == hash {
                return Ok(hash);
            }
            return Err(ArtifactError::HashMismatch {
                expected: hash,
                actual: gts_model::sha256_hex(&current),
            });
        }
        let parent = path
            .parent()
            .ok_or_else(|| ArtifactError::Io("artifact path has no parent".into()))?;
        std::fs::create_dir_all(parent).map_err(|error| ArtifactError::Io(error.to_string()))?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)
            .map_err(|error| ArtifactError::Io(error.to_string()))?;
        std::io::Write::write_all(&mut temp, bytes)
            .map_err(|error| ArtifactError::Io(error.to_string()))?;
        temp.as_file()
            .sync_all()
            .map_err(|error| ArtifactError::Io(error.to_string()))?;
        match temp.persist(&path) {
            Ok(_) => Ok(hash),
            Err(error) => {
                // On Windows a concurrent writer can win the rename; the
                // content-addressed path makes the winner equivalent.
                let current =
                    std::fs::read(&path).map_err(|_| ArtifactError::Io(error.error.to_string()))?;
                if gts_model::sha256_hex(&current) == hash {
                    Ok(hash)
                } else {
                    Err(ArtifactError::HashMismatch {
                        expected: hash,
                        actual: gts_model::sha256_hex(&current),
                    })
                }
            }
        }
    }

    pub fn put_file(&self, path: &Path) -> Result<String, ArtifactError> {
        let bytes = std::fs::read(path)
            .map_err(|error| ArtifactError::Io(format!("{}: {error}", path.display())))?;
        self.put_bytes(&bytes)
    }

    pub fn get(&self, hash: &str) -> Result<Option<Vec<u8>>, ArtifactError> {
        let path = self.path(hash);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = std::fs::read(path).map_err(|error| ArtifactError::Io(error.to_string()))?;
        let actual = gts_model::sha256_hex(&bytes);
        if actual != hash {
            return Err(ArtifactError::HashMismatch {
                expected: hash.into(),
                actual,
            });
        }
        Ok(Some(bytes))
    }

    pub fn verify(&self, hash: &str) -> Result<bool, ArtifactError> {
        Ok(self.get(hash)?.is_some())
    }

    pub fn inventory(&self) -> Result<ArtifactInventory, ArtifactError> {
        let mut root = self.root.clone();
        for component in [".goodtime", "artifacts", "sha256"] {
            root.push(component);
            let metadata = match std::fs::symlink_metadata(&root) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(ArtifactInventory::default());
                }
                Err(error) => return Err(ArtifactError::Io(error.to_string())),
            };
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(ArtifactError::Io(format!(
                    "{} is not a plain directory",
                    root.display()
                )));
            }
        }
        let mut inventory = ArtifactInventory::default();
        for entry in
            std::fs::read_dir(&root).map_err(|error| ArtifactError::Io(error.to_string()))?
        {
            let entry = entry.map_err(|error| ArtifactError::Io(error.to_string()))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let metadata = std::fs::symlink_metadata(entry.path())
                .map_err(|error| ArtifactError::Io(format!("{name}: {error}")))?;
            if metadata.file_type().is_file() && is_sha256_hex(&name) {
                inventory.hashes.insert(name);
            } else {
                inventory.invalid_entries.push(name);
            }
        }
        inventory.invalid_entries.sort();
        Ok(inventory)
    }
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artifact_roundtrip_and_corruption_detection() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path());
        let hash = store.put_bytes(b"evidence").unwrap();
        assert_eq!(store.get(&hash).unwrap().unwrap(), b"evidence");
        std::fs::write(store.path(&hash), b"tampered").unwrap();
        assert!(matches!(
            store.get(&hash),
            Err(ArtifactError::HashMismatch { .. })
        ));
    }

    #[test]
    fn concurrent_writes_of_same_bytes_are_safe() {
        let dir = tempfile::tempdir().unwrap();
        let store = std::sync::Arc::new(ArtifactStore::new(dir.path()));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let store = store.clone();
                std::thread::spawn(move || store.put_bytes(b"same").unwrap())
            })
            .collect();
        let hashes: std::collections::BTreeSet<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        assert_eq!(hashes.len(), 1);
    }
}
