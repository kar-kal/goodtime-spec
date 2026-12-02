//! Remote content-addressed artifacts with physical deletion support.

use gts_artifact::{ArtifactError, ArtifactInventory};
use gts_kernel::ArtifactPort;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub trait RemoteArtifactBackend: Send + Sync {
    fn get(&self, tenant: &str, hash: &str) -> Result<Option<Vec<u8>>, ArtifactError>;
    fn put(&self, tenant: &str, hash: &str, bytes: &[u8]) -> Result<(), ArtifactError>;
    fn list(&self, tenant: &str) -> Result<Vec<String>, ArtifactError>;
    fn delete(&self, tenant: &str, hash: &str) -> Result<(), ArtifactError>;
}

#[derive(Default)]
pub struct InMemoryRemoteArtifactBackend {
    objects: Mutex<BTreeMap<(String, String), Vec<u8>>>,
}

impl InMemoryRemoteArtifactBackend {
    pub fn get_object(&self, tenant: &str, hash: &str) -> Option<Vec<u8>> {
        self.objects
            .lock()
            .ok()
            .and_then(|objects| objects.get(&(tenant.into(), hash.into())).cloned())
    }
}

impl RemoteArtifactBackend for InMemoryRemoteArtifactBackend {
    fn get(&self, tenant: &str, hash: &str) -> Result<Option<Vec<u8>>, ArtifactError> {
        Ok(self
            .objects
            .lock()
            .map_err(|_| ArtifactError::Io("remote artifact backend is poisoned".into()))?
            .get(&(tenant.into(), hash.into()))
            .cloned())
    }

    fn put(&self, tenant: &str, hash: &str, bytes: &[u8]) -> Result<(), ArtifactError> {
        self.objects
            .lock()
            .map_err(|_| ArtifactError::Io("remote artifact backend is poisoned".into()))?
            .insert((tenant.into(), hash.into()), bytes.to_vec());
        Ok(())
    }

    fn list(&self, tenant: &str) -> Result<Vec<String>, ArtifactError> {
        let objects = self
            .objects
            .lock()
            .map_err(|_| ArtifactError::Io("remote artifact backend is poisoned".into()))?;
        Ok(objects
            .keys()
            .filter(|(owner, _)| owner == tenant)
            .map(|(_, hash)| hash.clone())
            .collect())
    }

    fn delete(&self, tenant: &str, hash: &str) -> Result<(), ArtifactError> {
        self.objects
            .lock()
            .map_err(|_| ArtifactError::Io("remote artifact backend is poisoned".into()))?
            .remove(&(tenant.into(), hash.into()));
        Ok(())
    }
}

#[derive(Clone)]
pub struct RemoteArtifacts {
    backend: Arc<dyn RemoteArtifactBackend>,
    tenant: String,
}

impl RemoteArtifacts {
    pub fn new(
        backend: Arc<dyn RemoteArtifactBackend>,
        tenant: impl Into<String>,
    ) -> Result<Self, ArtifactError> {
        let tenant = tenant.into();
        if tenant.is_empty()
            || tenant == "."
            || tenant == ".."
            || tenant.contains('/')
            || tenant.contains('\\')
        {
            return Err(ArtifactError::Io(format!(
                "invalid remote artifact tenant: {tenant}"
            )));
        }
        Ok(Self { backend, tenant })
    }

    pub fn tenant(&self) -> &str {
        &self.tenant
    }
}

impl ArtifactPort for RemoteArtifacts {
    fn put_bytes(&self, bytes: &[u8]) -> Result<String, ArtifactError> {
        let hash = gts_model::sha256_hex(bytes);
        self.backend.put(&self.tenant, &hash, bytes)?;
        Ok(hash)
    }

    fn read(&self, hash: &str) -> Result<Vec<u8>, ArtifactError> {
        self.backend
            .get(&self.tenant, hash)?
            .ok_or_else(|| ArtifactError::Io(format!("missing remote artifact {hash}")))
    }

    fn inventory(&self) -> Result<ArtifactInventory, ArtifactError> {
        let mut inventory = ArtifactInventory::default();
        for hash in self.backend.list(&self.tenant)? {
            if is_sha256_hex(&hash) {
                inventory.hashes.insert(hash);
            } else {
                inventory.invalid_entries.push(hash);
            }
        }
        inventory.invalid_entries.sort();
        Ok(inventory)
    }

    fn path(&self, hash: &str) -> PathBuf {
        PathBuf::from(format!("remote://{}/artifacts/sha256/{hash}", self.tenant))
    }

    fn size(&self, hash: &str) -> Result<u64, ArtifactError> {
        self.read(hash).map(|bytes| bytes.len() as u64)
    }

    fn open(&self, hash: &str) -> Result<(Box<dyn Read + Send>, u64), ArtifactError> {
        let bytes = self.read(hash)?;
        let size = bytes.len() as u64;
        Ok((Box::new(Cursor::new(bytes)), size))
    }

    fn delete(&self, hash: &str) -> Result<(), ArtifactError> {
        self.backend.delete(&self.tenant, hash)
    }
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
