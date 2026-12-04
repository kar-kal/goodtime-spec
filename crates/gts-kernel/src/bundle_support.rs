use super::*;

pub(crate) fn artifact_gc_details(
    snapshot: &Snapshot,
    plan: &ArtifactRetentionPlan,
    reason: &str,
) -> String {
    let candidates = serde_json::to_vec(&plan.candidates)
        .map(|bytes| gts_model::sha256_hex(&bytes))
        .unwrap_or_default();
    let bindings = serde_json::to_vec(&plan.archive_bindings)
        .map(|bytes| gts_model::sha256_hex(&bytes))
        .unwrap_or_default();
    format!(
        "artifact-gc:{}:{reason}:tree:{}:candidates:{candidates}:archives:{bindings}",
        snapshot.graph.run.id, plan.tree_sha256
    )
}

pub(crate) fn references_from_archives(
    current: &EventLog,
    archives: &[ArchiveBinding],
) -> BTreeMap<String, BTreeSet<String>> {
    let mut references = BTreeMap::new();
    references.insert(current.run_id.clone(), event_artifact_hashes(current));
    for binding in archives {
        references
            .entry(binding.run_id.clone())
            .or_default()
            .extend(binding.artifacts.iter().cloned());
    }
    references
}

pub fn archive_binding_from_texts(
    run_text: &str,
    events_text: &str,
) -> Result<ArchiveBinding, AppError> {
    let graph = gts_nexus::parse(run_text)?;
    let events = gts_store::parse_events(events_text, &graph.run.id)?;
    events.validate(&graph.run.id)?;
    if project(&graph, &events)?.run_status != RunStatus::Delivered {
        return Err(reject(format!(
            "archive {} is not a complete delivered snapshot",
            graph.run.id
        )));
    }
    Ok(ArchiveBinding {
        run_id: graph.run.id.clone(),
        run_sha256: gts_proof::sha256_text(run_text),
        events_sha256: gts_proof::sha256_text(events_text),
        artifacts: event_artifact_hashes(&events).into_iter().collect(),
    })
}

pub(crate) fn archive_bindings(root: &Path) -> Result<Vec<ArchiveBinding>, AppError> {
    let state = ensure_plain_directory_chain(root, &[".goodtime"])?;
    let archive_root = state.join("archive");
    let metadata = match std::fs::symlink_metadata(&archive_root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(AppError::Io(format!("archive root: {error}"))),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(reject("archive root is not a plain directory"));
    }
    let mut bindings = Vec::new();
    for entry in std::fs::read_dir(&archive_root)
        .map_err(|error| AppError::Io(format!("archive root: {error}")))?
    {
        let entry = entry.map_err(|error| AppError::Io(format!("archive entry: {error}")))?;
        let metadata = std::fs::symlink_metadata(entry.path())
            .map_err(|error| AppError::Io(format!("archive metadata: {error}")))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(reject("archive root contains a non-directory entry"));
        }
        let run_bytes =
            read_regular_file_nofollow(&entry.path().join("run.nexus"), MAX_BUNDLE_MANIFEST_BYTES)
                .map_err(|error| AppError::Io(format!("archived run.nexus: {error}")))?;
        let event_bytes = read_regular_file_nofollow(
            &entry.path().join("events.ndjson"),
            MAX_BUNDLE_MANIFEST_BYTES,
        )
        .map_err(|error| AppError::Io(format!("archived events.ndjson: {error}")))?;
        let run_text = std::str::from_utf8(&run_bytes)
            .map_err(|error| AppError::Io(format!("archived run.nexus: {error}")))?;
        let events_text = std::str::from_utf8(&event_bytes)
            .map_err(|error| AppError::Io(format!("archived events.ndjson: {error}")))?;
        bindings.push(archive_binding_from_texts(run_text, events_text)?);
    }
    bindings.sort_by(|left, right| {
        left.run_id
            .cmp(&right.run_id)
            .then_with(|| left.run_sha256.cmp(&right.run_sha256))
            .then_with(|| left.events_sha256.cmp(&right.events_sha256))
    });
    Ok(bindings)
}

pub(super) fn ensure_plain_directory_chain(
    root: &Path,
    components: &[&str],
) -> Result<PathBuf, AppError> {
    let mut current = root.to_path_buf();
    for component in components {
        current.push(component);
        let metadata = std::fs::symlink_metadata(&current)
            .map_err(|error| AppError::Io(format!("{}: {error}", current.display())))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(reject(format!(
                "{} is not a plain directory",
                current.display()
            )));
        }
    }
    Ok(current)
}

pub(crate) fn event_artifact_hashes(events: &EventLog) -> BTreeSet<String> {
    let mut hashes = BTreeSet::new();
    for event in &events.events {
        match &event.body {
            EventBody::Review { report_sha256, .. } => {
                hashes.insert(report_sha256.clone());
            }
            EventBody::Semantic {
                report_sha256, run, ..
            } => {
                hashes.insert(report_sha256.clone());
                if let Some(run) = run {
                    hashes.insert(run.output_sha256.clone());
                }
            }
            EventBody::SnapshotAttested {
                snapshot_sha256, ..
            } => {
                hashes.insert(snapshot_sha256.clone());
            }
            _ => {}
        }
    }
    hashes
}

pub(super) fn event_report_paths(events: &EventLog) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for event in &events.events {
        match &event.body {
            EventBody::Review {
                report,
                report_sha256,
                ..
            } => {
                out.push((report.clone(), report_sha256.clone()));
            }
            EventBody::Semantic {
                kind: SemanticKind::Mutation,
                report,
                report_sha256,
                ..
            } => {
                out.push((report.clone(), report_sha256.clone()));
            }
            _ => {}
        }
    }
    out
}

pub(crate) const MAX_BUNDLE_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_BUNDLE_SIGNATURE_BYTES: u64 = 64 * 1024;
pub(crate) const MAX_PEM_KEY_BYTES: u64 = 1024 * 1024;

pub(crate) fn read_regular_file_nofollow(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let file = open_regular_file_nofollow(path)?;
    if file.metadata().map_err(|error| error.to_string())?.len() > max_bytes {
        return Err("file exceeds size limit".into());
    }
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > max_bytes {
        return Err("file exceeds size limit".into());
    }
    Ok(bytes)
}

pub(super) fn read_secret_text_nofollow(
    path: &Path,
    max_bytes: u64,
) -> Result<Zeroizing<String>, String> {
    let bytes = Zeroizing::new(read_regular_file_nofollow(path, max_bytes)?);
    let text = std::str::from_utf8(&bytes)
        .map_err(|error| format!("invalid UTF-8: {error}"))?
        .to_string();
    Ok(Zeroizing::new(text))
}

pub(crate) fn open_regular_file_nofollow(path: &Path) -> Result<std::fs::File, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(not(any(unix, windows)))]
    {
        let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("path is not a regular file".into());
        }
    }
    let file = options.open(path).map_err(|error| error.to_string())?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("path is not a regular file".into());
    }
    Ok(file)
}

pub(crate) fn bundle_signature_present(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

pub(crate) fn key_inside_bundle(bundle: &Path, key: &Path) -> bool {
    match (std::fs::canonicalize(bundle), std::fs::canonicalize(key)) {
        (Ok(bundle), Ok(key)) => key.starts_with(bundle),
        _ => false,
    }
}

pub(crate) const REVOKED_KEYS_FILE: &str = "revoked_keys.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct RevokedKeysFile {
    pub(crate) revoked_sha256: BTreeSet<String>,
}

pub(crate) fn revoked_keys_path(root: &Path) -> PathBuf {
    root.join(gts_store::STATE_DIR).join(REVOKED_KEYS_FILE)
}

pub(crate) fn is_public_key_revoked(root: &Path, key_sha256: &str) -> Result<bool, String> {
    let path = revoked_keys_path(root);
    if !path.exists() {
        return Ok(false);
    }
    let text = std::fs::read_to_string(&path).map_err(|err| format!("revoked keys: {err}"))?;
    let parsed: RevokedKeysFile =
        serde_json::from_str(&text).map_err(|err| format!("revoked keys: {err}"))?;
    Ok(parsed.revoked_sha256.contains(key_sha256))
}
