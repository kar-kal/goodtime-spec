use crate::open_regular_file_nofollow as open_verify_file;
use flate2::Compression;
use flate2::read::MultiGzDecoder;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use tar::{Archive, Builder, EntryType, Header};

fn open_regular_file_nofollow(path: &Path) -> Result<std::fs::File, String> {
    open_verify_file(path).map_err(|error| error.to_string())
}

pub const MAX_ARCHIVE_ENTRIES: usize = 200_000;
pub const MAX_ARCHIVE_FILE_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_ARCHIVE_TOTAL_BYTES: u64 = 8 * 1024 * 1024 * 1024;

pub struct EntryReader {
    inner: Mutex<Box<dyn Read + Send>>,
    size: u64,
}

impl EntryReader {
    pub fn new(inner: Box<dyn Read + Send>, size: u64) -> Self {
        Self {
            inner: Mutex::new(inner),
            size,
        }
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    fn lock(&self) -> Result<MutexGuard<'_, Box<dyn Read + Send>>, String> {
        self.inner
            .lock()
            .map_err(|_| "bundle entry reader is poisoned".to_string())
    }
}

impl fmt::Debug for EntryReader {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EntryReader")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum BundleEntrySource {
    Bytes(Vec<u8>),
    File(PathBuf),
    VerifiedFile(PathBuf, String),
    Reader(EntryReader),
    VerifiedReader(EntryReader, String),
}

impl BundleEntrySource {
    /// Stream an entry into a destination writer, verifying expected hashes.
    ///
    /// Non-local bundle destinations can use this without knowing how readers
    /// or local paths are represented internally.
    pub fn copy_to(&self, writer: &mut dyn Write) -> Result<(), String> {
        match self {
            Self::Bytes(bytes) => writer.write_all(bytes).map_err(|error| error.to_string()),
            Self::File(path) => {
                let mut file = open_regular_file_nofollow(path)?;
                std::io::copy(&mut file, writer)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            }
            Self::VerifiedFile(path, expected) => {
                let file = open_regular_file_nofollow(path)?;
                let mut hashing = HashingReader::new(file, expected.clone());
                std::io::copy(&mut hashing, writer).map_err(|error| error.to_string())?;
                hashing.verify()
            }
            Self::Reader(reader) => {
                let mut source = reader.lock()?;
                std::io::copy(&mut *source, writer)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            }
            Self::VerifiedReader(reader, expected) => {
                let mut source = reader.lock()?;
                let mut hashing = HashingReader::new(&mut *source, expected.clone());
                std::io::copy(&mut hashing, writer).map_err(|error| error.to_string())?;
                hashing.verify()
            }
        }
    }

    pub fn expected_sha256(&self) -> Option<&str> {
        match self {
            Self::VerifiedFile(_, hash) | Self::VerifiedReader(_, hash) => Some(hash),
            _ => None,
        }
    }

    pub fn size_hint(&self) -> Option<u64> {
        match self {
            Self::Bytes(bytes) => Some(bytes.len() as u64),
            Self::File(path) | Self::VerifiedFile(path, _) => {
                std::fs::metadata(path).ok().map(|metadata| metadata.len())
            }
            Self::Reader(reader) | Self::VerifiedReader(reader, _) => Some(reader.size()),
        }
    }
}

#[derive(Debug)]
pub struct BundleEntry {
    pub path: String,
    pub source: BundleEntrySource,
}

struct HashingReader<R> {
    inner: R,
    hasher: Sha256,
    expected: String,
}

impl<R> HashingReader<R> {
    fn new(inner: R, expected: String) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            expected,
        }
    }

    fn verify(self) -> Result<(), String> {
        let actual = format!("{:x}", self.hasher.finalize());
        if actual != self.expected {
            return Err(format!(
                "artifact hash mismatch: expected {}, got {actual}",
                self.expected
            ));
        }
        Ok(())
    }
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.hasher.update(&buffer[..read]);
        Ok(read)
    }
}

pub fn copy_verified_file(path: &Path, expected: &str, output: &Path) -> Result<(), String> {
    let file = open_regular_file_nofollow(path)?;
    let mut reader = HashingReader::new(file, expected.to_string());
    let mut target = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|error| error.to_string())?;
    io::copy(&mut reader, &mut target).map_err(|error| error.to_string())?;
    target.sync_all().map_err(|error| error.to_string())?;
    reader.verify()
}

pub fn copy_reader(reader: &EntryReader, output: &Path) -> Result<(), String> {
    let mut source = reader.lock()?;
    let mut target = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|error| error.to_string())?;
    io::copy(&mut *source, &mut target).map_err(|error| error.to_string())?;
    target.sync_all().map_err(|error| error.to_string())
}

pub fn copy_verified_reader(
    reader: &EntryReader,
    expected: &str,
    output: &Path,
) -> Result<(), String> {
    let mut source = reader.lock()?;
    let mut hashing = HashingReader::new(&mut *source, expected.to_string());
    let mut target = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|error| error.to_string())?;
    io::copy(&mut hashing, &mut target).map_err(|error| error.to_string())?;
    target.sync_all().map_err(|error| error.to_string())?;
    hashing.verify()
}

pub fn write_archive(output: &Path, entries: &[BundleEntry], replace: bool) -> Result<u64, String> {
    let mut seen = BTreeSet::new();
    for (index, entry) in entries.iter().enumerate() {
        if !seen.insert(&entry.path) {
            return Err(format!("duplicate bundle entry {}", entry.path));
        }
        if entry.path == "manifest.json" && index + 1 != entries.len() {
            return Err("bundle manifest.json must be the final entry".into());
        }
    }
    if entries.last().map(|entry| entry.path.as_str()) != Some("manifest.json") {
        return Err("bundle manifest.json must be the final entry".into());
    }
    let parent = output
        .parent()
        .ok_or_else(|| "archive output has no parent".to_string())?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    if !replace && std::fs::symlink_metadata(output).is_ok() {
        return Err(format!(
            "bundle destination already exists: {}",
            output.display()
        ));
    }
    let temp = tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    let encoder = GzEncoder::new(temp, Compression::default());
    let mut tar = Builder::new(encoder);
    let mut workspace = Header::new_gnu();
    workspace.set_entry_type(EntryType::Directory);
    workspace.set_mode(0o755);
    workspace.set_uid(0);
    workspace.set_gid(0);
    workspace.set_mtime(0);
    workspace.set_size(0);
    tar.append_data(&mut workspace, "workspace/", io::empty())
        .map_err(|error| error.to_string())?;
    for entry in entries {
        match &entry.source {
            BundleEntrySource::Bytes(bytes) => {
                let mut header = regular_header(bytes.len() as u64);
                tar.append_data(&mut header, &entry.path, bytes.as_slice())
                    .map_err(|error| error.to_string())?;
            }
            BundleEntrySource::File(path) => {
                let file = open_regular_file_nofollow(path)?;
                let size = file.metadata().map_err(|error| error.to_string())?.len();
                let mut header = regular_header(size);
                tar.append_data(&mut header, &entry.path, file)
                    .map_err(|error| error.to_string())?;
            }
            BundleEntrySource::VerifiedFile(path, expected) => {
                let file = open_regular_file_nofollow(path)?;
                let size = file.metadata().map_err(|error| error.to_string())?.len();
                let mut reader = HashingReader::new(file, expected.clone());
                let mut header = regular_header(size);
                tar.append_data(&mut header, &entry.path, &mut reader)
                    .map_err(|error| error.to_string())?;
                reader.verify()?;
            }
            BundleEntrySource::Reader(reader) => {
                let mut source = reader.lock()?;
                let mut header = regular_header(reader.size());
                tar.append_data(&mut header, &entry.path, &mut *source)
                    .map_err(|error| error.to_string())?;
            }
            BundleEntrySource::VerifiedReader(reader, expected) => {
                let mut source = reader.lock()?;
                let mut hashing = HashingReader::new(&mut *source, expected.clone());
                let mut header = regular_header(reader.size());
                tar.append_data(&mut header, &entry.path, &mut hashing)
                    .map_err(|error| error.to_string())?;
                hashing.verify()?;
            }
        }
    }
    tar.finish().map_err(|error| error.to_string())?;
    let encoder = tar.into_inner().map_err(|error| error.to_string())?;
    let temp = encoder.finish().map_err(|error| error.to_string())?;
    temp.as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    let persisted = if replace {
        temp.persist(output)
            .map_err(|error| error.error.to_string())?
    } else {
        temp.persist_noclobber(output)
            .map_err(|error| error.error.to_string())?
    };
    persisted
        .metadata()
        .map(|metadata| metadata.len())
        .map_err(|error| error.to_string())
}

pub fn entries_from_directory(root: &Path) -> Result<Vec<BundleEntry>, String> {
    fn visit(root: &Path, current: &Path, entries: &mut Vec<BundleEntry>) -> Result<(), String> {
        let mut children = std::fs::read_dir(current)
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        children.sort_by_key(|entry| entry.file_name());
        for child in children {
            let path = child.path();
            let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
            let relative = path
                .strip_prefix(root)
                .map_err(|error| error.to_string())?
                .to_string_lossy()
                .into_owned();
            if metadata.file_type().is_dir() {
                visit(root, &path, entries)?;
            } else if metadata.file_type().is_file() {
                entries.push(BundleEntry {
                    path: relative,
                    source: BundleEntrySource::File(path),
                });
            } else {
                return Err(format!("bundle contains non-regular entry {relative}"));
            }
        }
        Ok(())
    }

    let mut entries = Vec::new();
    visit(root, root, &mut entries)?;
    entries.sort_by(|left, right| {
        let left_manifest = left.path == "manifest.json";
        let right_manifest = right.path == "manifest.json";
        left_manifest
            .cmp(&right_manifest)
            .then_with(|| left.path.cmp(&right.path))
    });
    Ok(entries)
}

fn regular_header(size: u64) -> Header {
    let mut header = Header::new_gnu();
    header.set_entry_type(EntryType::Regular);
    header.set_mode(0o644);
    header.set_uid(0);
    header.set_gid(0);
    header.set_mtime(0);
    header.set_size(size);
    header
}

pub fn extract_archive(path: &Path, destination: &Path) -> Result<(), String> {
    let file = open_regular_file_nofollow(path)?;
    let decoder = MultiGzDecoder::new(file);
    let mut archive = Archive::new(decoder);
    let mut seen = BTreeSet::new();
    let mut total = 0_u64;
    let mut count = 0_usize;
    let mut last = None;
    for entry in archive.entries().map_err(|error| error.to_string())? {
        count += 1;
        validate_limits(count, 0, total)?;
        let entry = entry.map_err(|error| error.to_string())?;
        let entry_path = entry.path().map_err(|error| error.to_string())?;
        validate_relative_path(&entry_path)?;
        let name = entry_path.to_string_lossy().into_owned();
        if !seen.insert(name.clone()) {
            return Err(format!("duplicate archive entry {name}"));
        }
        let entry_type = entry.header().entry_type();
        if !entry_type.is_dir() && !entry_type.is_file() {
            return Err(format!(
                "archive entry {name} is not a directory or regular file"
            ));
        }
        let size = entry.header().size().map_err(|error| error.to_string())?;
        validate_limits(count, size, total)?;
        total = total
            .checked_add(size)
            .ok_or_else(|| "archive total size overflow".to_string())?;
        if total > MAX_ARCHIVE_TOTAL_BYTES {
            return Err("archive total size limit exceeded".into());
        }
        let target = destination.join(&entry_path);
        if entry_type.is_dir() {
            std::fs::create_dir_all(&target).map_err(|error| error.to_string())?;
        } else {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .map_err(|error| format!("{name}: {error}"))?;
            let copied = io::copy(&mut entry.take(size.saturating_add(1)), &mut output)
                .map_err(|error| format!("{name}: {error}"))?;
            if copied != size {
                return Err(format!("archive entry {name} is truncated"));
            }
            output.sync_all().map_err(|error| error.to_string())?;
        }
        last = Some(name);
    }
    if last.as_deref() != Some("manifest.json") {
        return Err("archive manifest.json must be the final entry".into());
    }
    let mut decoder = archive.into_inner();
    io::copy(&mut decoder, &mut ZeroOnly).map_err(|error| error.to_string())?;
    Ok(())
}

#[derive(Debug, Default)]
pub struct StreamedBundle {
    pub manifest_bytes: Option<Vec<u8>>,
    pub signature_bytes: Option<Vec<u8>>,
    pub run_bytes: Option<Vec<u8>>,
    pub events_bytes: Option<Vec<u8>>,
    pub workspace_hashes: BTreeMap<String, String>,
    pub artifact_hashes: BTreeMap<String, String>,
    pub workspace_artifacts: BTreeMap<String, Vec<u8>>,
}

fn read_bounded<R: Read>(
    reader: R,
    size: u64,
    limit: usize,
    name: &str,
) -> Result<Vec<u8>, String> {
    if size > limit as u64 {
        return Err(format!("archive entry {name} exceeds {limit} bytes"));
    }
    let mut buf = Vec::with_capacity(size as usize);
    let read = reader
        .take(size.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|error| format!("{name}: {error}"))?;
    if read as u64 != size {
        return Err(format!("archive entry {name} is truncated"));
    }
    Ok(buf)
}

fn stream_sha256<R: Read>(mut reader: R, size: u64, name: &str) -> Result<String, String> {
    let mut limited = reader.by_ref().take(size.saturating_add(1));
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total_read = 0_u64;
    loop {
        let n = limited
            .read(&mut buf)
            .map_err(|error| format!("{name}: {error}"))?;
        if n == 0 {
            break;
        }
        total_read = total_read.saturating_add(n as u64);
        hasher.update(&buf[..n]);
    }
    if total_read != size {
        return Err(format!("archive entry {name} is truncated"));
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn stream_verify_archive(path: &Path) -> Result<StreamedBundle, String> {
    let file = open_regular_file_nofollow(path)?;
    stream_verify_archive_reader(file)
}

pub fn stream_verify_archive_reader(reader: impl Read) -> Result<StreamedBundle, String> {
    const MAX_STREAM_MANIFEST_BYTES: usize = 64 * 1024 * 1024;
    const MAX_STREAM_SIGNATURE_BYTES: usize = 64 * 1024;
    const MAX_STATE_BYTES: usize = 64 * 1024 * 1024;
    const MAX_EVENTS_BYTES: usize = 128 * 1024 * 1024;

    let decoder = MultiGzDecoder::new(reader);
    let mut archive = Archive::new(decoder);
    let mut seen = BTreeSet::new();
    let mut total = 0_u64;
    let mut count = 0_usize;
    let mut last = None;
    let mut streamed = StreamedBundle::default();

    for entry in archive.entries().map_err(|error| error.to_string())? {
        count += 1;
        validate_limits(count, 0, total)?;
        let entry = entry.map_err(|error| error.to_string())?;
        let entry_path = entry.path().map_err(|error| error.to_string())?;
        validate_relative_path(&entry_path)?;
        let name = entry_path.to_string_lossy().replace('\\', "/");
        if !seen.insert(name.clone()) {
            return Err(format!("duplicate archive entry {name}"));
        }
        let entry_type = entry.header().entry_type();
        if !entry_type.is_dir() && !entry_type.is_file() {
            return Err(format!(
                "archive entry {name} is not a directory or regular file"
            ));
        }
        let size = entry.header().size().map_err(|error| error.to_string())?;
        validate_limits(count, size, total)?;
        total = total
            .checked_add(size)
            .ok_or_else(|| "archive total size overflow".to_string())?;
        if total > MAX_ARCHIVE_TOTAL_BYTES {
            return Err("archive total size limit exceeded".into());
        }
        if entry_type.is_file() {
            match name.as_str() {
                "manifest.json" => {
                    streamed.manifest_bytes =
                        Some(read_bounded(entry, size, MAX_STREAM_MANIFEST_BYTES, &name)?);
                }
                gts_proof::BUNDLE_SIGNATURE_FILE => {
                    streamed.signature_bytes = Some(read_bounded(
                        entry,
                        size,
                        MAX_STREAM_SIGNATURE_BYTES,
                        &name,
                    )?);
                }
                "state/run.nexus" => {
                    streamed.run_bytes = Some(read_bounded(entry, size, MAX_STATE_BYTES, &name)?);
                }
                "state/events.ndjson" => {
                    streamed.events_bytes =
                        Some(read_bounded(entry, size, MAX_EVENTS_BYTES, &name)?);
                }
                _ if name.starts_with("artifacts/sha256/") => {
                    let hash_name = name.trim_start_matches("artifacts/sha256/").to_string();
                    let actual = stream_sha256(entry, size, &name)?;
                    streamed.artifact_hashes.insert(hash_name, actual);
                }
                _ if name.starts_with("workspace/.goodtime/artifacts/") => {
                    let rel = name.trim_start_matches("workspace/").to_string();
                    let bytes = read_bounded(entry, size, MAX_STATE_BYTES, &name)?;
                    streamed.workspace_artifacts.insert(rel, bytes);
                }
                _ if name.starts_with("workspace/") => {
                    let rel = name.trim_start_matches("workspace/").to_string();
                    let actual = stream_sha256(entry, size, &name)?;
                    streamed.workspace_hashes.insert(rel, actual);
                }
                _ => {
                    let _ = stream_sha256(entry, size, &name)?;
                }
            }
        }
        last = Some(name);
    }
    if last.as_deref() != Some("manifest.json") {
        return Err("archive manifest.json must be the final entry".into());
    }
    let mut decoder = archive.into_inner();
    io::copy(&mut decoder, &mut ZeroOnly).map_err(|error| error.to_string())?;
    Ok(streamed)
}

fn validate_relative_path(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!("unsafe archive path: {}", path.display()));
    }
    Ok(())
}

fn validate_limits(count: usize, file_size: u64, total: u64) -> Result<(), String> {
    if count > MAX_ARCHIVE_ENTRIES {
        return Err("archive entry count limit exceeded".into());
    }
    if file_size > MAX_ARCHIVE_FILE_BYTES {
        return Err("archive file size limit exceeded".into());
    }
    if total > MAX_ARCHIVE_TOTAL_BYTES {
        return Err("archive total size limit exceeded".into());
    }
    Ok(())
}

struct ZeroOnly;

impl Write for ZeroOnly {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.iter().any(|byte| *byte != 0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "non-zero trailing archive data",
            ));
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn hashing_reader_verifies_streamed_bytes() {
        use std::io::Cursor;

        let expected = gts_model::sha256_hex(b"artifact");
        let mut reader = HashingReader::new(Cursor::new(b"artifact"), expected);
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut reader, &mut bytes).unwrap();
        assert_eq!(bytes, b"artifact");
        reader.verify().unwrap();

        let mut wrong = HashingReader::new(Cursor::new(b"artifact"), "0".repeat(64));
        std::io::copy(&mut wrong, &mut std::io::sink()).unwrap();
        assert!(wrong.verify().is_err());
    }

    #[test]
    #[cfg_attr(miri, ignore = "archive writer uses open flags Miri does not support")]
    fn streamed_entries_preserve_bytes_and_verified_hashes() {
        use std::io::Cursor;

        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("bundle.tar.gz");
        let data = b"streamed workspace bytes";
        let expected = gts_model::sha256_hex(data);
        let entries = vec![
            BundleEntry {
                path: "workspace/a.txt".into(),
                source: BundleEntrySource::Reader(EntryReader::new(
                    Box::new(Cursor::new(data.to_vec())),
                    data.len() as u64,
                )),
            },
            BundleEntry {
                path: "workspace/b.txt".into(),
                source: BundleEntrySource::VerifiedReader(
                    EntryReader::new(Box::new(Cursor::new(data.to_vec())), data.len() as u64),
                    expected.clone(),
                ),
            },
            BundleEntry {
                path: "manifest.json".into(),
                source: BundleEntrySource::Bytes(b"{}".to_vec()),
            },
        ];
        write_archive(&output, &entries, false).unwrap();
        let extracted = dir.path().join("extracted");
        std::fs::create_dir_all(&extracted).unwrap();
        extract_archive(&output, &extracted).unwrap();
        assert_eq!(
            std::fs::read(extracted.join("workspace/a.txt")).unwrap(),
            data
        );
        assert_eq!(
            std::fs::read(extracted.join("workspace/b.txt")).unwrap(),
            data
        );

        let wrong = vec![
            BundleEntry {
                path: "workspace/b.txt".into(),
                source: BundleEntrySource::VerifiedReader(
                    EntryReader::new(Box::new(Cursor::new(data.to_vec())), data.len() as u64),
                    "0".repeat(64),
                ),
            },
            BundleEntry {
                path: "manifest.json".into(),
                source: BundleEntrySource::Bytes(b"{}".to_vec()),
            },
        ];
        assert!(write_archive(&dir.path().join("wrong.tar.gz"), &wrong, false).is_err());
    }

    #[test]
    fn archive_limits_fail_closed() {
        assert!(validate_limits(MAX_ARCHIVE_ENTRIES, 0, 0).is_ok());
        assert!(validate_limits(MAX_ARCHIVE_ENTRIES + 1, 0, 0).is_err());
        assert!(validate_limits(1, MAX_ARCHIVE_FILE_BYTES, 0).is_ok());
        assert!(validate_limits(1, MAX_ARCHIVE_FILE_BYTES + 1, 0).is_err());
        assert!(validate_limits(1, 0, MAX_ARCHIVE_TOTAL_BYTES).is_ok());
        assert!(validate_limits(1, 0, MAX_ARCHIVE_TOTAL_BYTES + 1).is_err());
    }

    #[test]
    fn archive_paths_require_normal_relative_components() {
        assert!(validate_relative_path(Path::new("state/run.nexus")).is_ok());
        assert!(validate_relative_path(Path::new("../escape")).is_err());
        assert!(validate_relative_path(Path::new("/absolute")).is_err());
    }

    proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(256))]
        #[test]
        fn arbitrary_paths_are_accepted_only_when_all_components_are_normal(
            value in "([A-Za-z0-9_.-]{0,12}/?){0,6}"
        ) {
            let path = Path::new(&value);
            let safe = !value.is_empty()
                && path.components().all(|component| matches!(component, std::path::Component::Normal(_)));
            prop_assert_eq!(validate_relative_path(path).is_ok(), safe);
        }
    }
}
