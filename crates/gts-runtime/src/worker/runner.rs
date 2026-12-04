use super::*;
use std::time::Instant;

pub struct RemoteTestRunner {
    pub(crate) command: Vec<String>,
    pub(crate) timeout: Duration,
    pub(crate) max_response_bytes: usize,
    pub(crate) retries: usize,
    pub(crate) auth_token: Option<String>,
    pub(crate) authority_key: Option<SigningKey>,
    pub(crate) worker_keys: Vec<VerifyingKey>,
    pub(crate) worker_grants: Mutex<Vec<WorkerGrant>>,
    pub(crate) grant_source: Option<WorkerGrantSource>,
    pub(crate) workspace_mode: WorkspaceMode,
    pub(crate) control_required: AtomicBool,
    pub(crate) control_connected: AtomicBool,
    pub(crate) control_version: AtomicU64,
    pub(crate) trust_required: AtomicBool,
    pub(crate) pool: WorkerPool,
    pub(crate) signal: Arc<StateSignal>,
    pub(crate) next_id: AtomicU64,
    pub(crate) active: Mutex<HashMap<u64, ActiveRequest>>,
    pub(crate) queued: Mutex<std::collections::HashSet<u64>>,
    pub(crate) cancelled: Mutex<std::collections::HashSet<u64>>,
}

impl RemoteTestRunner {
    pub fn new(command: Vec<String>) -> Self {
        let signal = Arc::new(StateSignal::new());
        Self {
            command,
            timeout: DEFAULT_TIMEOUT,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            retries: 0,
            auth_token: None,
            authority_key: None,
            worker_keys: Vec::new(),
            worker_grants: Mutex::new(Vec::new()),
            grant_source: None,
            workspace_mode: WorkspaceMode::Local,
            control_required: AtomicBool::new(false),
            control_connected: AtomicBool::new(false),
            control_version: AtomicU64::new(0),
            trust_required: AtomicBool::new(false),
            pool: WorkerPool::new(DEFAULT_POOL_SIZE, signal.clone()),
            signal,
            next_id: AtomicU64::new(1),
            active: Mutex::new(HashMap::new()),
            queued: Mutex::new(std::collections::HashSet::new()),
            cancelled: Mutex::new(std::collections::HashSet::new()),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_pool_size(mut self, size: usize) -> Self {
        self.pool = WorkerPool::new(size, self.signal.clone());
        self
    }

    pub fn with_max_response_bytes(mut self, max: usize) -> Self {
        self.max_response_bytes = max.max(1);
        self
    }

    pub fn with_retries(mut self, retries: usize) -> Self {
        self.retries = retries;
        self
    }

    pub fn with_auth_token(mut self, token: impl Into<String>) -> Self {
        self.auth_token = Some(token.into());
        self
    }

    pub fn with_authority_key(mut self, key: SigningKey) -> Self {
        self.authority_key = Some(key);
        self
    }

    pub fn with_authority_key_pem(mut self, pem: &str) -> Result<Self, IdentityError> {
        self.authority_key = Some(gts_identity::signing_key_from_pem(pem)?);
        Ok(self)
    }

    pub fn with_worker_key(mut self, key: VerifyingKey) -> Self {
        self.worker_keys.push(key);
        self.trust_required.store(true, Ordering::Relaxed);
        self
    }

    pub fn with_worker_key_pem(mut self, pem: &str) -> Result<Self, IdentityError> {
        self.worker_keys.push(verifying_key_from_pem(pem)?);
        self.trust_required.store(true, Ordering::Relaxed);
        Ok(self)
    }

    pub fn with_worker_grant(self, grant: WorkerGrant) -> Result<Self, IdentityError> {
        verify_worker_grant(&grant)?;
        grant.claim.assert_active_at(&gts_model::now())?;
        self.trust_required.store(true, Ordering::Relaxed);
        self.worker_grants
            .lock()
            .map_err(|_| IdentityError::Invalid("worker grants are poisoned".into()))?
            .push(grant);
        Ok(self)
    }

    pub fn apply_grants(&self, grants: Vec<WorkerGrant>) -> Result<usize, IdentityError> {
        self.trust_required.store(true, Ordering::Relaxed);
        for grant in &grants {
            verify_worker_grant(grant)?;
        }
        if let Some(authority) = &self.authority_key {
            let expected = public_key_pem(&authority.verifying_key())?;
            if let Some(grant) = grants
                .iter()
                .find(|grant| grant.issuer_public_key != expected)
            {
                return Err(IdentityError::Invalid(format!(
                    "worker grant {} was not issued by the configured authority",
                    grant.claim.grant_id
                )));
            }
        }
        {
            let mut current = self
                .worker_grants
                .lock()
                .map_err(|_| IdentityError::Invalid("worker grants are poisoned".into()))?;
            *current = grants.clone();
        }
        if !self.worker_keys.is_empty() {
            return Ok(0);
        }
        let mut active = self
            .active
            .lock()
            .map_err(|_| IdentityError::Invalid("worker activity is poisoned".into()))?;
        let cancel_ids = active
            .iter()
            .filter(|(_, request)| {
                !grants.iter().any(|grant| {
                    grant.claim.assert_active_at(&gts_model::now()).is_ok()
                        && grant.claim.assert_action(&request.action).is_ok()
                        && grant
                            .claim
                            .assert_scope(request.run_id.as_deref(), request.node.as_deref())
                            .is_ok()
                })
            })
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        let mut cancelled = 0;
        for id in cancel_ids {
            if let Some(request) = active.remove(&id) {
                if let Ok(mut guard) = request.child.lock() {
                    if let Some(mut child) = guard.take() {
                        let _ = child.kill();
                        cancelled += 1;
                    }
                }
            }
        }
        Ok(cancelled)
    }

    pub fn revoke_grant(&self, grant_id: &str) -> Result<usize, IdentityError> {
        let grants = self
            .worker_grants
            .lock()
            .map_err(|_| IdentityError::Invalid("worker grants are poisoned".into()))?
            .iter()
            .filter(|grant| grant.claim.grant_id != grant_id)
            .cloned()
            .collect();
        self.apply_grants(grants)
    }

    pub fn with_control_channel(self, updates: Receiver<ControlUpdate>) -> Arc<Self> {
        let runner = Arc::new(self);
        runner.control_required.store(true, Ordering::Relaxed);
        runner.control_connected.store(false, Ordering::Relaxed);
        runner.signal.notify();
        let weak = Arc::downgrade(&runner);
        std::thread::spawn(move || {
            for update in updates {
                let Some(runner) = weak.upgrade() else {
                    break;
                };
                if update.disconnect {
                    runner.control_disconnect();
                    let _ = update.ack.send(ControlAck {
                        version: update.version,
                        ok: true,
                        error: None,
                    });
                    continue;
                }
                let current = runner.control_version.load(Ordering::Relaxed);
                if update.version < current || (update.version == current && !update.reconnect) {
                    let _ = update.ack.send(ControlAck {
                        version: update.version,
                        ok: false,
                        error: Some("control version is not newer than the applied version".into()),
                    });
                    continue;
                }
                let result = runner.apply_grants(update.grants);
                let ok = result.is_ok();
                let error = result.err().map(|error| error.to_string());
                if ok {
                    runner
                        .control_version
                        .store(update.version, Ordering::Relaxed);
                    runner.control_connected.store(true, Ordering::Relaxed);
                    runner.signal.notify();
                } else {
                    runner.control_disconnect();
                }
                let _ = update.ack.send(ControlAck {
                    version: update.version,
                    ok,
                    error,
                });
            }
            if let Some(runner) = weak.upgrade() {
                runner.control_disconnect();
            }
        });
        runner
    }

    pub fn control_connected(&self) -> bool {
        self.control_connected.load(Ordering::Relaxed)
    }

    pub fn control_version(&self) -> u64 {
        self.control_version.load(Ordering::Relaxed)
    }

    pub(crate) fn control_disconnect(&self) {
        self.control_connected.store(false, Ordering::Relaxed);
        self.signal.notify();
        let _ = self.cancel_active();
    }

    pub fn with_remote_workspace(mut self, handle: impl Into<String>) -> Self {
        self.workspace_mode = WorkspaceMode::Remote(handle.into());
        self
    }

    pub fn upload_workspace(&self, files: Vec<WorkspaceFile>) -> Result<(), EvidenceError> {
        let WorkspaceMode::Remote(handle) = &self.workspace_mode else {
            return Err(EvidenceError::Runner(
                "workspace upload requires remote workspace mode".into(),
            ));
        };
        let _response = self.call(
            self.allocate_request_id(),
            "command",
            None,
            None,
            WorkerRequestKind::Upload {
                handle: handle.clone(),
                files,
            },
        )?;
        Ok(())
    }

    pub fn download_workspace(
        &self,
        paths: Vec<String>,
    ) -> Result<Vec<WorkspaceFile>, EvidenceError> {
        let WorkspaceMode::Remote(handle) = &self.workspace_mode else {
            return Err(EvidenceError::Runner(
                "workspace download requires remote workspace mode".into(),
            ));
        };
        let response = self.call(
            self.allocate_request_id(),
            "command",
            None,
            None,
            WorkerRequestKind::Download {
                handle: handle.clone(),
                paths,
            },
        )?;
        Ok(response.files)
    }

    pub(crate) fn workspace_location(&self, root: &Path) -> WorkspaceLocation {
        match &self.workspace_mode {
            WorkspaceMode::Local => WorkspaceLocation::Local {
                path: root.display().to_string(),
            },
            WorkspaceMode::Remote(handle) => WorkspaceLocation::Remote {
                handle: handle.clone(),
            },
        }
    }

    pub fn with_grant_source(mut self, source: WorkerGrantSource) -> Self {
        self.grant_source = Some(source);
        self.trust_required.store(true, Ordering::Relaxed);
        self
    }

    pub fn pool_health(&self) -> PoolHealth {
        self.pool.health()
    }

    pub fn health(&self) -> RunnerHealth {
        RunnerHealth {
            pool: self.pool.health(),
            active_requests: self.active.lock().map(|active| active.len()).unwrap_or(0),
            queued_requests: self.queued.lock().map(|queued| queued.len()).unwrap_or(0),
            control_required: self.control_required.load(Ordering::Relaxed),
            control_connected: self.control_connected.load(Ordering::Relaxed),
            control_version: self.control_version.load(Ordering::Relaxed),
        }
    }

    pub fn wait_for_health(
        &self,
        predicate: impl Fn(&RunnerHealth) -> bool,
        timeout: Duration,
    ) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let generation = self.signal.generation();
            if predicate(&self.health()) {
                return true;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            if !self.signal.wait_after(generation, remaining) {
                return false;
            }
        }
    }

    pub fn allocate_request_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn cancel(&self, id: u64) -> bool {
        let request = self
            .active
            .lock()
            .ok()
            .and_then(|mut active| active.remove(&id));
        if request.is_some() {
            self.signal.notify();
        }
        if let Some(request) = request {
            if let Ok(mut guard) = request.child.lock() {
                if let Some(mut child) = guard.take() {
                    terminate_worker(&mut child);
                    return true;
                }
            }
            return false;
        }
        let queued = self
            .queued
            .lock()
            .map(|mut queued| queued.remove(&id))
            .unwrap_or(false);
        if queued {
            if let Ok(mut cancelled) = self.cancelled.lock() {
                cancelled.insert(id);
            }
            self.signal.notify();
            return true;
        }
        false
    }

    pub fn cancel_active(&self) -> usize {
        let mut ids = self
            .active
            .lock()
            .map(|active| active.keys().copied().collect::<Vec<_>>())
            .unwrap_or_default();
        if let Ok(queued) = self.queued.lock() {
            ids.extend(queued.iter().copied());
        }
        ids.into_iter().filter(|id| self.cancel(*id)).count()
    }

    pub(crate) fn receipt(
        &self,
        response: &WorkerResponse,
        run_id: Option<&str>,
        node: Option<&str>,
        action: &str,
        output_sha256: &str,
        tree_sha256: Option<&str>,
    ) -> Result<Option<WorkerReceipt>, EvidenceError> {
        let Some(receipt) = &response.receipt else {
            if self.trust_required.load(Ordering::Relaxed) && run_id.is_some() {
                return Err(EvidenceError::Runner(
                    "worker response is missing a receipt".into(),
                ));
            }
            return Ok(None);
        };
        verify_worker_receipt(receipt).map_err(|error| EvidenceError::Runner(error.to_string()))?;
        receipt
            .claim
            .assert_binding(
                run_id.unwrap_or_default(),
                node,
                action,
                output_sha256,
                tree_sha256,
            )
            .map_err(|error| EvidenceError::Runner(error.to_string()))?;
        if response.worker_public_key.as_deref() != Some(&receipt.claim.worker_public_key) {
            return Err(EvidenceError::Runner(
                "worker receipt key does not match the response key".into(),
            ));
        }
        if let Some(grant_id) = &receipt.claim.grant_id {
            let grants = self.current_grants()?;
            let grant = grants
                .iter()
                .find(|grant| &grant.claim.grant_id == grant_id)
                .ok_or_else(|| {
                    EvidenceError::Runner(format!(
                        "worker receipt references an unknown grant: {grant_id}"
                    ))
                })?;
            grant
                .claim
                .assert_active_at(&gts_model::now())
                .map_err(|error| EvidenceError::Runner(error.to_string()))?;
            grant
                .claim
                .assert_action(action)
                .map_err(|error| EvidenceError::Runner(error.to_string()))?;
            grant
                .claim
                .assert_scope(run_id, node)
                .map_err(|error| EvidenceError::Runner(error.to_string()))?;
            if grant.claim.worker_public_key != receipt.claim.worker_public_key {
                return Err(EvidenceError::Runner(
                    "worker receipt grant does not match the worker key".into(),
                ));
            }
        }
        Ok(Some(receipt.clone()))
    }

    pub(crate) fn current_grants(&self) -> Result<Vec<WorkerGrant>, EvidenceError> {
        match &self.grant_source {
            Some(source) => source().map_err(EvidenceError::Runner),
            None => self
                .worker_grants
                .lock()
                .map(|grants| grants.clone())
                .map_err(|_| EvidenceError::Runner("worker grants are poisoned".into())),
        }
    }

    pub(crate) fn selected_grant(
        &self,
        grants: &[WorkerGrant],
        action: &str,
        run_id: Option<&str>,
        node: Option<&str>,
    ) -> Option<String> {
        let matching = grants
            .iter()
            .filter(|grant| {
                grant.claim.assert_active_at(&gts_model::now()).is_ok()
                    && grant.claim.assert_action(action).is_ok()
                    && grant.claim.assert_scope(run_id, node).is_ok()
            })
            .collect::<Vec<_>>();
        let keys = matching
            .iter()
            .map(|grant| grant.claim.worker_public_key.clone())
            .collect::<std::collections::BTreeSet<_>>();
        if keys.len() != 1 {
            return None;
        }
        let grant = matching.first()?;
        let static_key_matches = self.worker_keys.is_empty()
            || self.worker_keys.iter().any(|key| {
                public_key_pem(key).ok().as_deref() == Some(grant.claim.worker_public_key.as_str())
            });
        static_key_matches.then(|| grant.claim.grant_id.clone())
    }

    pub(crate) fn call(
        &self,
        id: u64,
        action: &str,
        run_id: Option<&str>,
        node: Option<&str>,
        request: WorkerRequestKind,
    ) -> Result<WorkerResponse, EvidenceError> {
        if self.control_required.load(Ordering::Relaxed)
            && !self.control_connected.load(Ordering::Relaxed)
        {
            return Err(EvidenceError::Runner(
                "worker control channel is disconnected".into(),
            ));
        }
        let grants = self.current_grants()?;
        for grant in &grants {
            verify_worker_grant(grant).map_err(|error| EvidenceError::Runner(error.to_string()))?;
        }
        let mut request = WorkerRequest {
            protocol: WORKER_PROTOCOL.into(),
            id,
            auth: self.auth_token.clone(),
            grant_id: self.selected_grant(&grants, action, run_id, node),
            authority_public_key: None,
            signature: None,
            request,
        };
        if let Some(key) = &self.authority_key {
            let payload = request_payload(&request)
                .map_err(|error| EvidenceError::Runner(error.to_string()))?;
            let signature = key.sign(&payload);
            request.authority_public_key = Some(
                public_key_pem(&key.verifying_key())
                    .map_err(|error| EvidenceError::Runner(error.to_string()))?,
            );
            request.signature = Some(hex_encode(&signature.to_bytes()));
        }
        let require_signature = self.trust_required.load(Ordering::Relaxed)
            || self.grant_source.is_some()
            || !self.worker_keys.is_empty()
            || !grants.is_empty();
        let timeout = match &request.request {
            WorkerRequestKind::Command { timeout_secs, .. } => Duration::from_secs(*timeout_secs),
            _ => self.timeout,
        };
        let mut attempt = 0;
        let _registration = RequestRegistration { runner: self, id };
        loop {
            if let Ok(mut queued) = self.queued.lock() {
                queued.insert(id);
            }
            self.signal.notify();
            let mut lease = self.pool.acquire(
                &self.command,
                self.max_response_bytes,
                self.auth_token.as_deref(),
            )?;
            let child = lease.connection().child_handle();
            if let Ok(mut active) = self.active.lock() {
                active.insert(
                    id,
                    ActiveRequest {
                        child,
                        action: action.into(),
                        run_id: run_id.map(str::to_string),
                        node: node.map(str::to_string),
                    },
                );
            }
            self.signal.notify();
            if let Ok(mut queued) = self.queued.lock() {
                queued.remove(&id);
            }
            self.signal.notify();
            let cancelled = self
                .cancelled
                .lock()
                .map(|mut cancelled| cancelled.remove(&id))
                .unwrap_or(false);
            if cancelled {
                if let Ok(mut active) = self.active.lock() {
                    active.remove(&id);
                }
                self.signal.notify();
                lease.discard();
                return Err(EvidenceError::Runner("worker request was cancelled".into()));
            }
            let transport = lease.connection().request(&request, timeout);
            if let Ok(mut active) = self.active.lock() {
                active.remove(&id);
            }
            self.signal.notify();
            let response = match transport {
                Ok(response) => response,
                Err(error) => {
                    lease.discard();
                    if attempt < self.retries {
                        attempt += 1;
                        continue;
                    }
                    return Err(error);
                }
            };
            let signature_ok = if !require_signature {
                Ok(())
            } else {
                verify_worker_response(&response, &self.worker_keys, &grants, action, run_id, node)
            };
            let validated = if let Err(error) = signature_ok {
                Err(EvidenceError::Runner(format!(
                    "worker response signature invalid: {error}"
                )))
            } else if response.protocol != WORKER_PROTOCOL {
                Err(EvidenceError::Runner(format!(
                    "unsupported worker protocol: {}",
                    response.protocol
                )))
            } else if response.id != id {
                Err(EvidenceError::Runner(format!(
                    "worker response id {} does not match request {id}",
                    response.id
                )))
            } else if !response.ok {
                Err(EvidenceError::Runner(
                    response
                        .error
                        .unwrap_or_else(|| "worker reported failure".into()),
                ))
            } else {
                Ok(response)
            };
            if validated.is_err() {
                lease.discard();
            }
            return validated;
        }
    }
}

impl RemoteTestRunner {
    pub fn run_test_with_id(
        &self,
        id: u64,
        root: &Path,
        graph: &RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError> {
        let node = graph.test(test_id).and_then(|test| test.node.as_deref());
        let response = self.call(
            id,
            "test",
            Some(&graph.run.id),
            node,
            WorkerRequestKind::Test {
                run_id: graph.run.id.clone(),
                graph: Box::new(graph.clone()),
                test_id: test_id.into(),
                workspace: self.workspace_location(root),
            },
        )?;
        let mut observation = response
            .observation
            .clone()
            .ok_or_else(|| EvidenceError::Runner("worker returned no observation".into()))?;
        let receipt = self.receipt(
            &response,
            Some(&graph.run.id),
            node,
            "test",
            &observation.output_sha256,
            Some(&observation.tree_sha256),
        )?;
        observation.worker_receipt = receipt;
        Ok(observation)
    }

    pub fn run_command_with_id(
        &self,
        id: u64,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        let response = self.call(
            id,
            "command",
            None,
            None,
            WorkerRequestKind::Command {
                run_id: None,
                node: None,
                argv: argv.to_vec(),
                workspace: self.workspace_location(root),
                timeout_secs: timeout.as_secs(),
            },
        )?;
        let command = response
            .command
            .clone()
            .ok_or_else(|| EvidenceError::Runner("worker returned no command output".into()))?;
        let output = hex_decode(&command.output_hex)?;
        if gts_model::sha256_hex(&output) != command.output_sha256 {
            return Err(EvidenceError::Runner(
                "worker command output hash mismatch".into(),
            ));
        }
        let output_sha256 = command.output_sha256.clone();
        let receipt = self.receipt(&response, None, None, "command", &output_sha256, None)?;
        Ok(CommandOutput {
            exit_code: command.exit_code,
            stdout: output,
            stderr: Vec::new(),
            output_truncated: command.output_truncated,
            output_sha256: Some(output_sha256),
            worker_receipt: receipt,
        })
    }
}

impl TestRunner for RemoteTestRunner {
    fn health(&self) -> Option<gts_kernel::RunnerHealthReport> {
        let health = RemoteTestRunner::health(self);
        Some(gts_kernel::RunnerHealthReport {
            active_workers: health.pool.active,
            idle_workers: health.pool.idle,
            max_workers: health.pool.max,
            active_requests: health.active_requests,
            queued_requests: health.queued_requests,
            control_required: health.control_required,
            control_connected: health.control_connected,
            control_version: health.control_version,
        })
    }

    fn run_test(
        &self,
        root: &Path,
        graph: &RunGraph,
        test_id: &str,
    ) -> Result<ObservationData, EvidenceError> {
        self.run_test_with_id(self.allocate_request_id(), root, graph, test_id)
    }

    fn run_command(
        &self,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        self.run_command_with_id(self.allocate_request_id(), argv, root, timeout)
    }

    fn run_command_scoped(
        &self,
        run_id: Option<&str>,
        node: Option<&str>,
        argv: &[String],
        root: &Path,
        timeout: Duration,
    ) -> Result<CommandOutput, EvidenceError> {
        let id = self.allocate_request_id();
        let response = self.call(
            id,
            "command",
            run_id,
            node,
            WorkerRequestKind::Command {
                run_id: run_id.map(str::to_string),
                node: node.map(str::to_string),
                argv: argv.to_vec(),
                workspace: self.workspace_location(root),
                timeout_secs: timeout.as_secs(),
            },
        )?;
        let command = response
            .command
            .clone()
            .ok_or_else(|| EvidenceError::Runner("worker returned no command output".into()))?;
        let output = hex_decode(&command.output_hex)?;
        if gts_model::sha256_hex(&output) != command.output_sha256 {
            return Err(EvidenceError::Runner(
                "worker command output hash mismatch".into(),
            ));
        }
        let output_sha256 = command.output_sha256.clone();
        let receipt = self.receipt(&response, run_id, node, "command", &output_sha256, None)?;
        Ok(CommandOutput {
            exit_code: command.exit_code,
            stdout: output,
            stderr: Vec::new(),
            output_truncated: command.output_truncated,
            output_sha256: Some(output_sha256),
            worker_receipt: receipt,
        })
    }
}
