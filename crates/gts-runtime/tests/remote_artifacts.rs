use gts_kernel::ArtifactPort;
use gts_runtime::remote_artifacts::{InMemoryRemoteArtifactBackend, RemoteArtifacts};
use std::io::Read;
use std::sync::Arc;

#[test]
fn remote_artifacts_roundtrip_and_physically_delete() {
    let backend = Arc::new(InMemoryRemoteArtifactBackend::default());
    let artifacts = RemoteArtifacts::new(backend.clone(), "tenant-a").unwrap();
    let hash = artifacts.put_bytes(b"remote evidence").unwrap();
    assert_eq!(artifacts.read(&hash).unwrap(), b"remote evidence");
    assert_eq!(artifacts.size(&hash).unwrap(), 15);
    assert!(artifacts.inventory().unwrap().hashes.contains(&hash));
    let (mut reader, size) = artifacts.open(&hash).unwrap();
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).unwrap();
    assert_eq!(size, 15);
    assert_eq!(bytes, b"remote evidence");
    artifacts.delete(&hash).unwrap();
    assert!(backend.get_object("tenant-a", &hash).is_none());
    assert!(!artifacts.inventory().unwrap().hashes.contains(&hash));
    assert!(artifacts.delete(&hash).is_ok());
}

#[test]
fn remote_artifacts_are_tenant_scoped_and_reject_unsafe_names() {
    let backend = Arc::new(InMemoryRemoteArtifactBackend::default());
    let a = RemoteArtifacts::new(backend.clone(), "tenant-a").unwrap();
    let b = RemoteArtifacts::new(backend, "tenant-b").unwrap();
    let hash = a.put_bytes(b"a").unwrap();
    assert!(b.read(&hash).is_err());
    assert!(
        RemoteArtifacts::new(
            Arc::new(InMemoryRemoteArtifactBackend::default()),
            "../escape"
        )
        .is_err()
    );
}
