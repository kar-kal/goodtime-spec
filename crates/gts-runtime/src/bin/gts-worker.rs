use ed25519_dalek::{Signature, Signer};
use gts_identity::{
    WorkerReceipt, WorkerReceiptClaim, public_key_pem, sign_worker_receipt, signing_key_from_pem,
    verifying_key_from_pem,
};
use gts_runtime::worker::{
    WORKER_PROTOCOL, WorkerCommandOutput, WorkerRequest, WorkerRequestKind, WorkerResponse,
    WorkspaceFile, WorkspaceLocation, hex_decode, hex_encode, request_payload, response_payload,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const MAX_CACHED_RESPONSES: usize = 1024;
const MAX_CACHED_BYTES: usize = 64 * 1024 * 1024;
const MAX_CACHE_ENTRY_BYTES: usize = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct JournalEntry {
    payload_sha256: String,
    response: WorkerResponse,
}

struct Journal {
    dir: PathBuf,
    max_entries: usize,
    max_bytes: u64,
    max_expired: usize,
}

impl Journal {
    fn open(
        dir: PathBuf,
        max_entries: usize,
        max_bytes: u64,
        max_expired: usize,
    ) -> Result<Self, String> {
        std::fs::create_dir_all(&dir).map_err(|error| format!("journal dir: {error}"))?;
        let journal = Self {
            dir,
            max_entries: max_entries.max(1),
            max_bytes: max_bytes.max(1),
            max_expired: max_expired.max(1),
        };
        journal.compact()?;
        Ok(journal)
    }

    fn expired_path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id}.expired"))
    }

    fn response_path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id}.response.json"))
    }

    fn started_path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id}.started"))
    }

    fn sync_dir(&self) -> Result<(), String> {
        sync_directory(&self.dir)
    }

    fn temp_path(&self, name: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        self.dir.join(format!(
            ".{name}.{}.{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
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
                .and_then(|()| file.sync_all())
                .map_err(|error| format!("journal write: {error}"))
        })();
        if let Err(error) = result {
            let _ = std::fs::remove_file(&temp);
            return Err(error);
        }
        std::fs::rename(&temp, path).map_err(|error| format!("journal rename: {error}"))?;
        self.sync_dir()
    }

    fn compact(&self) -> Result<(), String> {
        let mut entries: Vec<(u64, PathBuf, u64, bool)> = Vec::new();
        let mut total_bytes = 0_u64;
        for entry in
            std::fs::read_dir(&self.dir).map_err(|error| format!("journal scan: {error}"))?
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
            if count <= self.max_entries && total_bytes <= self.max_bytes {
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
            std::fs::read_dir(&self.dir).map_err(|error| format!("journal scan: {error}"))?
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
        if expired.len() <= self.max_expired {
            return Ok(());
        }
        expired.sort_by_key(|(id, _)| *id);
        let remove = expired.len() - self.max_expired;
        for (_, path) in expired.into_iter().take(remove) {
            std::fs::remove_file(path).map_err(|error| format!("journal remove: {error}"))?;
        }
        self.sync_dir()
    }

    fn lookup(&self, id: u64, payload_sha256: &str) -> Result<Option<WorkerResponse>, String> {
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

    fn mark_started(&self, id: u64, payload_sha256: &str) -> Result<(), String> {
        let path = self.started_path(id);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(payload_sha256.as_bytes())
                    .and_then(|()| file.sync_all())
                    .map_err(|error| format!("journal started: {error}"))?;
                drop(file);
                self.sync_dir()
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

    fn store(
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
        let _ = std::fs::remove_file(self.started_path(id));
        self.sync_dir()?;
        let _ = self.compact();
        Ok(())
    }
}

fn sync_directory(path: &Path) -> Result<(), String> {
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

fn workspace_root_from_args() -> Result<Option<PathBuf>, String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--workspace-root" {
            return Ok(Some(PathBuf::from(
                args.next()
                    .ok_or_else(|| "--workspace-root requires a path".to_string())?,
            )));
        }
    }
    Ok(None)
}

struct WorkspaceStore {
    root: PathBuf,
}

impl WorkspaceStore {
    fn new(root: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&root).map_err(|error| format!("workspace root: {error}"))?;
        Ok(Self { root })
    }

    fn resolve(&self, location: &WorkspaceLocation) -> Result<PathBuf, String> {
        match location {
            WorkspaceLocation::Local { path } => Ok(PathBuf::from(path)),
            WorkspaceLocation::Remote { handle } => {
                if handle.is_empty()
                    || handle.contains('/')
                    || handle.contains('\\')
                    || handle == "."
                    || handle == ".."
                {
                    return Err("invalid workspace handle".into());
                }
                Ok(self.root.join(handle))
            }
        }
    }

    fn upload(&self, handle: &str, files: &[WorkspaceFile]) -> Result<(), String> {
        let dir = self.resolve(&WorkspaceLocation::Remote {
            handle: handle.into(),
        })?;
        std::fs::create_dir_all(&dir).map_err(|error| format!("workspace dir: {error}"))?;
        for file in files {
            let relative = Path::new(&file.path);
            if relative.is_absolute()
                || relative
                    .components()
                    .any(|part| matches!(part, std::path::Component::ParentDir))
            {
                return Err(format!("unsafe workspace path: {}", file.path));
            }
            let bytes =
                hex_decode(&file.content_hex).map_err(|error| format!("{}: {error}", file.path))?;
            let target = dir.join(relative);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {error}", file.path))?;
            }
            std::fs::write(&target, bytes).map_err(|error| format!("{}: {error}", file.path))?;
        }
        Ok(())
    }

    fn download(&self, handle: &str, paths: &[String]) -> Result<Vec<WorkspaceFile>, String> {
        let dir = self.resolve(&WorkspaceLocation::Remote {
            handle: handle.into(),
        })?;
        let mut files = Vec::new();
        for path in paths {
            let relative = Path::new(path);
            if relative.is_absolute()
                || relative
                    .components()
                    .any(|part| matches!(part, std::path::Component::ParentDir))
            {
                return Err(format!("unsafe workspace path: {path}"));
            }
            let bytes =
                std::fs::read(dir.join(relative)).map_err(|error| format!("{path}: {error}"))?;
            files.push(WorkspaceFile {
                path: path.clone(),
                content_hex: hex_encode(&bytes),
            });
        }
        Ok(files)
    }
}

fn journal_from_args() -> Result<Option<Journal>, String> {
    let mut args = std::env::args().skip(1);
    let mut dir = None;
    let mut max_entries = 4096_usize;
    let mut max_bytes = 256_u64 * 1024 * 1024;
    let mut max_expired = 4096_usize;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--journal-dir" => {
                dir = Some(
                    args.next()
                        .ok_or_else(|| "--journal-dir requires a path".to_string())?,
                );
            }
            "--journal-max-entries" => {
                max_entries = args
                    .next()
                    .ok_or_else(|| "--journal-max-entries requires a number".to_string())?
                    .parse()
                    .map_err(|_| "--journal-max-entries must be an integer".to_string())?;
            }
            "--journal-max-bytes" => {
                max_bytes = args
                    .next()
                    .ok_or_else(|| "--journal-max-bytes requires a number".to_string())?
                    .parse()
                    .map_err(|_| "--journal-max-bytes must be an integer".to_string())?;
            }
            "--journal-max-expired" => {
                max_expired = args
                    .next()
                    .ok_or_else(|| "--journal-max-expired requires a number".to_string())?
                    .parse()
                    .map_err(|_| "--journal-max-expired must be an integer".to_string())?;
            }
            _ => {}
        }
    }
    match dir {
        Some(dir) => Journal::open(
            Path::new(&dir).to_path_buf(),
            max_entries,
            max_bytes,
            max_expired,
        )
        .map(Some),
        None => Ok(None),
    }
}

fn main() -> ExitCode {
    let journal = match journal_from_args() {
        Ok(journal) => journal,
        Err(error) => {
            eprintln!("worker journal: {error}");
            return ExitCode::from(1);
        }
    };
    let workspace_store = match workspace_root_from_args() {
        Ok(Some(root)) => match WorkspaceStore::new(root) {
            Ok(store) => Some(store),
            Err(error) => {
                eprintln!("worker workspace: {error}");
                return ExitCode::from(1);
            }
        },
        Ok(None) => None,
        Err(error) => {
            eprintln!("worker workspace: {error}");
            return ExitCode::from(1);
        }
    };
    let expected_token = std::env::var("GTS_WORKER_TOKEN").ok();
    let authority_key = std::env::var("GTS_WORKER_AUTHORITY_KEY").ok();
    let worker_private_key = std::env::var("GTS_WORKER_PRIVATE_KEY").ok();
    for secret in [
        "GTS_WORKER_TOKEN",
        "GTS_WORKER_AUTHORITY_KEY",
        "GTS_WORKER_PRIVATE_KEY",
    ] {
        // The worker is single-threaded here; remove secrets before any test or
        // command subprocess can inherit them.
        unsafe { std::env::remove_var(secret) };
    }
    let authority_key = match authority_key {
        Some(pem) => match verifying_key_from_pem(&pem) {
            Ok(key) => Some(key),
            Err(error) => {
                eprintln!("worker authority key: {error}");
                return ExitCode::from(1);
            }
        },
        None => None,
    };
    let worker_key = match worker_private_key {
        Some(pem) => match signing_key_from_pem(&pem) {
            Ok(key) => Some(key),
            Err(error) => {
                eprintln!("worker private key: {error}");
                return ExitCode::from(1);
            }
        },
        None => None,
    };
    let stdin = std::io::stdin();
    let mut reader = stdin.lock();
    let mut line = String::new();
    let mut cache: HashMap<u64, (String, WorkerResponse)> = HashMap::new();
    let mut cache_bytes = 0_usize;
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                eprintln!("worker stdin: {error}");
                return ExitCode::from(1);
            }
        }
        let request: WorkerRequest = match serde_json::from_str(line.trim()) {
            Ok(request) => request,
            Err(error) => {
                let response = WorkerResponse::failure(0, format!("worker request: {error}"));
                if write_response_signed(&response, worker_key.as_ref()).is_err() {
                    return ExitCode::from(1);
                }
                continue;
            }
        };
        if request.protocol != WORKER_PROTOCOL {
            let response = WorkerResponse::failure(
                request.id,
                format!("unsupported worker protocol: {}", request.protocol),
            );
            if write_response_signed(&response, worker_key.as_ref()).is_err() {
                return ExitCode::from(1);
            }
            continue;
        }
        if let Some(authority) = &authority_key {
            let verified = (|| {
                let public_key = request.authority_public_key.as_deref()?;
                let signature = request.signature.as_deref()?;
                let payload = request_payload(&request).ok()?;
                let key = verifying_key_from_pem(public_key).ok()?;
                if &key != authority {
                    return None;
                }
                let bytes = hex_decode(signature).ok()?;
                let array: [u8; 64] = bytes.as_slice().try_into().ok()?;
                key.verify_strict(&payload, &Signature::from_bytes(&array))
                    .ok()
            })()
            .is_some();
            if !verified {
                let response = WorkerResponse::failure(request.id, "unauthorized worker signature");
                if write_response_signed(&response, worker_key.as_ref()).is_err() {
                    return ExitCode::from(1);
                }
                continue;
            }
        }
        if let Some(expected) = &expected_token {
            if request.auth.as_deref() != Some(expected) {
                let response = WorkerResponse::failure(request.id, "unauthorized worker request");
                if write_response_signed(&response, worker_key.as_ref()).is_err() {
                    return ExitCode::from(1);
                }
                continue;
            }
        }
        let id = request.id;
        let grant_id = request.grant_id.clone();
        let payload_hash = gts_model::sha256_hex(line.trim().as_bytes());
        if let Some((seen_hash, cached)) = cache.get(&id) {
            if seen_hash != &payload_hash {
                let response =
                    WorkerResponse::failure(id, "request id reused with a different payload");
                if write_response_signed(&response, worker_key.as_ref()).is_err() {
                    return ExitCode::from(1);
                }
                continue;
            }
            if write_response(cached).is_err() {
                return ExitCode::from(1);
            }
            continue;
        }
        if let Some(journal) = &journal {
            match journal.lookup(id, &payload_hash) {
                Ok(Some(cached)) => {
                    if write_response(&cached).is_err() {
                        return ExitCode::from(1);
                    }
                    continue;
                }
                Ok(None) => {}
                Err(error) => {
                    let response = WorkerResponse::failure(id, error);
                    if write_response_signed(&response, worker_key.as_ref()).is_err() {
                        return ExitCode::from(1);
                    }
                    continue;
                }
            }
            if let Err(error) = journal.mark_started(id, &payload_hash) {
                let response = WorkerResponse::failure(id, error);
                if write_response_signed(&response, worker_key.as_ref()).is_err() {
                    return ExitCode::from(1);
                }
                continue;
            }
            if std::env::var_os("GTS_WORKER_TEST_CRASH_AFTER_START").is_some() {
                std::process::exit(70);
            }
        }
        let response = match request.request {
            WorkerRequestKind::Test {
                graph,
                test_id,
                workspace,
                ..
            } => {
                let workspace = match resolve_workspace(workspace_store.as_ref(), &workspace) {
                    Ok(path) => path,
                    Err(error) => {
                        let response = WorkerResponse::failure(id, error);
                        if write_response_signed(&response, worker_key.as_ref()).is_err() {
                            return ExitCode::from(1);
                        }
                        continue;
                    }
                };
                match gts_evidence::run_test(&workspace, &graph, &test_id) {
                    Ok(observation) => {
                        let node = graph.test(&test_id).and_then(|test| test.node.as_deref());
                        let receipt = make_receipt(
                            worker_key.as_ref(),
                            ReceiptInput {
                                request_id: id,
                                run_id: Some(&graph.run.id),
                                node,
                                action: "test",
                                output_sha256: &observation.output_sha256,
                                tree_sha256: Some(&observation.tree_sha256),
                                grant_id: grant_id.as_deref(),
                            },
                        );
                        let mut response = WorkerResponse::test(id, observation);
                        response.receipt = receipt;
                        response
                    }
                    Err(error) => WorkerResponse::failure(id, error.to_string()),
                }
            }
            WorkerRequestKind::Command {
                run_id,
                node,
                argv,
                workspace,
                timeout_secs,
            } => {
                let workspace = match resolve_workspace(workspace_store.as_ref(), &workspace) {
                    Ok(path) => path,
                    Err(error) => {
                        let response = WorkerResponse::failure(id, error);
                        if write_response_signed(&response, worker_key.as_ref()).is_err() {
                            return ExitCode::from(1);
                        }
                        continue;
                    }
                };
                match gts_evidence::run_command(
                    &argv,
                    &workspace,
                    Duration::from_secs(timeout_secs),
                ) {
                    Ok(output) => {
                        let mut combined = output.stdout;
                        combined.extend_from_slice(&output.stderr);
                        let output_sha256 = gts_model::sha256_hex(&combined);
                        let receipt = make_receipt(
                            worker_key.as_ref(),
                            ReceiptInput {
                                request_id: id,
                                run_id: run_id.as_deref(),
                                node: node.as_deref(),
                                action: "command",
                                output_sha256: &output_sha256,
                                tree_sha256: None,
                                grant_id: grant_id.as_deref(),
                            },
                        );
                        let mut response = WorkerResponse::command(
                            id,
                            WorkerCommandOutput {
                                exit_code: output.exit_code,
                                output_sha256,
                                output_hex: hex_encode(&combined),
                                output_truncated: output.output_truncated,
                            },
                        );
                        response.receipt = receipt;
                        response
                    }
                    Err(error) => WorkerResponse::failure(id, error.to_string()),
                }
            }
            WorkerRequestKind::Upload { handle, files } => match workspace_store.as_ref() {
                Some(store) => match store.upload(&handle, &files) {
                    Ok(()) => {
                        let mut response = WorkerResponse::empty();
                        response.id = id;
                        response
                    }
                    Err(error) => WorkerResponse::failure(id, error),
                },
                None => WorkerResponse::failure(id, "workspace root is not configured"),
            },
            WorkerRequestKind::Download { handle, paths } => match workspace_store.as_ref() {
                Some(store) => match store.download(&handle, &paths) {
                    Ok(files) => {
                        let mut response = WorkerResponse::files(files);
                        response.id = id;
                        response
                    }
                    Err(error) => WorkerResponse::failure(id, error),
                },
                None => WorkerResponse::failure(id, "workspace root is not configured"),
            },
        };
        let response = sign_response(response, worker_key.as_ref());
        if let Some(journal) = &journal {
            if let Err(error) = journal.store(id, &payload_hash, &response) {
                eprintln!("worker journal: {error}");
                return ExitCode::from(1);
            }
        }
        let response_bytes = serde_json::to_vec(&response)
            .map(|bytes| bytes.len())
            .unwrap_or(0);
        if response_bytes <= MAX_CACHE_ENTRY_BYTES {
            if cache.len() >= MAX_CACHED_RESPONSES
                || cache_bytes + response_bytes > MAX_CACHED_BYTES
            {
                cache.clear();
                cache_bytes = 0;
            }
            cache.insert(id, (payload_hash, response.clone()));
            cache_bytes += response_bytes;
        }
        if write_response_signed(&response, worker_key.as_ref()).is_err() {
            return ExitCode::from(1);
        }
    }
    ExitCode::SUCCESS
}

struct ReceiptInput<'a> {
    request_id: u64,
    run_id: Option<&'a str>,
    node: Option<&'a str>,
    action: &'a str,
    output_sha256: &'a str,
    tree_sha256: Option<&'a str>,
    grant_id: Option<&'a str>,
}

fn resolve_workspace(
    store: Option<&WorkspaceStore>,
    location: &WorkspaceLocation,
) -> Result<PathBuf, String> {
    match store {
        Some(store) => store.resolve(location),
        None => match location {
            WorkspaceLocation::Local { path } => Ok(PathBuf::from(path)),
            WorkspaceLocation::Remote { .. } => {
                Err("workspace root is not configured for remote handles".into())
            }
        },
    }
}

fn make_receipt(
    worker_key: Option<&ed25519_dalek::SigningKey>,
    input: ReceiptInput<'_>,
) -> Option<WorkerReceipt> {
    let worker_key = worker_key?;
    let run_id = input.run_id?;
    let claim = WorkerReceiptClaim {
        request_id: input.request_id,
        run_id: run_id.into(),
        node: input.node.map(str::to_string),
        action: input.action.into(),
        output_sha256: input.output_sha256.into(),
        tree_sha256: input.tree_sha256.map(str::to_string),
        grant_id: input.grant_id.map(str::to_string),
        issued_at: gts_model::now(),
        worker_public_key: public_key_pem(&worker_key.verifying_key()).ok()?,
    };
    match sign_worker_receipt(worker_key, claim) {
        Ok(receipt) => Some(receipt),
        Err(error) => {
            eprintln!("worker receipt: {error}");
            None
        }
    }
}

fn sign_response(
    mut response: WorkerResponse,
    worker_key: Option<&ed25519_dalek::SigningKey>,
) -> WorkerResponse {
    if let Some(worker_key) = worker_key {
        if let Ok(payload) = response_payload(&response) {
            let signature = worker_key.sign(&payload);
            response.worker_public_key = public_key_pem(&worker_key.verifying_key()).ok();
            response.signature = Some(hex_encode(&signature.to_bytes()));
        }
    }
    response
}

fn write_response_signed(
    response: &WorkerResponse,
    worker_key: Option<&ed25519_dalek::SigningKey>,
) -> Result<(), ()> {
    let response = sign_response(response.clone(), worker_key);
    write_response(&response)
}

fn write_response(response: &WorkerResponse) -> Result<(), ()> {
    let bytes = serde_json::to_vec(response).map_err(|error| {
        eprintln!("worker response: {error}");
    })?;
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&bytes)
        .and_then(|()| stdout.write_all(b"\n"))
        .and_then(|()| stdout.flush())
        .map_err(|error| eprintln!("worker stdout: {error}"))
}
