use super::*;

impl App {
    pub fn open(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let artifacts = Arc::new(LocalArtifacts::new(&root));
        Self {
            store: Arc::new(FileStore::new(&root)),
            root,
            capabilities: Arc::new(CapabilityRegistry::default()),
            operation_id: Mutex::new(None),
            clock: Arc::new(SystemClock),
            test_runner: Arc::new(LocalTestRunner),
            tree: Arc::new(LocalTree),
            artifacts,
            evidence: Arc::new(LocalEvidence),
            workspace: Arc::new(LocalWorkspace),
            bundle_destination: Arc::new(LocalBundleDestination),
            authority_private_path: None,
            authority_public_path: None,
        }
    }

    pub fn with_authority_paths(
        mut self,
        private: impl Into<PathBuf>,
        public: impl Into<PathBuf>,
    ) -> Self {
        self.authority_private_path = Some(private.into());
        self.authority_public_path = Some(public.into());
        self
    }

    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    pub fn with_test_runner(mut self, test_runner: Arc<dyn TestRunner>) -> Self {
        self.test_runner = test_runner;
        self
    }

    pub fn with_store(mut self, store: Arc<dyn StorePort>) -> Self {
        self.store = store;
        self
    }

    pub fn with_tree(mut self, tree: Arc<dyn TreePort>) -> Self {
        self.tree = tree;
        self
    }

    pub fn with_artifacts(mut self, artifacts: Arc<dyn ArtifactPort>) -> Self {
        self.artifacts = artifacts;
        self
    }

    pub fn with_evidence(mut self, evidence: Arc<dyn EvidencePort>) -> Self {
        self.evidence = evidence;
        self
    }

    pub fn with_workspace(mut self, workspace: Arc<dyn WorkspacePort>) -> Self {
        self.workspace = workspace;
        self
    }

    pub fn with_bundle_destination(
        mut self,
        bundle_destination: Arc<dyn BundleDestinationPort>,
    ) -> Self {
        self.bundle_destination = bundle_destination;
        self
    }

    pub fn open_with_durable_grants(root: impl Into<PathBuf>) -> Result<Self, AppError> {
        let root = root.into();
        let registry =
            CapabilityRegistry::open(root.join(gts_store::STATE_DIR).join("grants.json"))?;
        let artifacts = Arc::new(LocalArtifacts::new(&root));
        Ok(Self {
            store: Arc::new(FileStore::new(&root)),
            root,
            capabilities: Arc::new(registry),
            operation_id: Mutex::new(None),
            clock: Arc::new(SystemClock),
            test_runner: Arc::new(LocalTestRunner),
            tree: Arc::new(LocalTree),
            artifacts,
            evidence: Arc::new(LocalEvidence),
            workspace: Arc::new(LocalWorkspace),
            bundle_destination: Arc::new(LocalBundleDestination),
            authority_private_path: None,
            authority_public_path: None,
        })
    }

    pub fn init(
        &self,
        name: &str,
        kind: RunKind,
        profile: gts_model::Profile,
    ) -> Result<RunGraph, AppError> {
        if name.trim().is_empty() {
            return Err(reject("run name must not be empty"));
        }
        let slug = slug(name);
        let graph = RunGraph::new(Run {
            id: format!("001-{slug}"),
            name: name.into(),
            kind,
            profile,
            workspace: ".".into(),
            created: self.clock.now(),
        });
        self.store.init(&graph)?;
        Ok(graph)
    }

    pub fn snapshot(&self) -> Result<Snapshot, AppError> {
        Ok(self.store.load()?)
    }

    pub fn status(&self) -> Result<serde_json::Value, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let report = self
            .evidence
            .assess(&snapshot.graph, &snapshot.events, &self.root, tree)?;
        let semantic: Vec<_> = snapshot
            .events
            .events
            .iter()
            .filter_map(|event| match &event.body {
                EventBody::Semantic {
                    provider,
                    kind,
                    strength,
                    tree_sha256,
                    run,
                    ..
                } => Some(serde_json::json!({
                    "provider": provider,
                    "kind": kind,
                    "strength": strength,
                    "observed": run.is_some(),
                    "tree_sha256": tree_sha256,
                })),
                _ => None,
            })
            .collect();
        Ok(serde_json::json!({
            "run": snapshot.graph.run.id,
            "kind": snapshot.graph.run.kind,
            "profile": snapshot.graph.run.profile,
            "policy": snapshot.graph.policy,
            "scope": snapshot.graph.scope,
            "run_status": workflow.run_status,
            "nodes": workflow.statuses,
            "rounds": workflow.rounds,
            "sessions": workflow.sessions,
            "escalations": workflow.escalations,
            "semantic": semantic,
            "delivery_ok": report.ok,
            "tree_sha256": report.tree_sha256,
            "failures": report.failures,
        }))
    }

    pub fn set_operation_id(&self, operation_id: Option<String>) {
        *self.operation_id.lock().expect("operation id poisoned") = operation_id;
    }

    pub(crate) fn current_operation_id(&self) -> Option<String> {
        self.operation_id
            .lock()
            .expect("operation id poisoned")
            .clone()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn issue_capability(
        &self,
        actor: &ActorIdentity,
        kind: CapabilityKind,
        node: Option<&str>,
        round: Option<u32>,
        tree: Option<&str>,
        subject: Option<&str>,
        operation: &str,
        scope: &str,
    ) -> Result<String, AppError> {
        let snapshot = self.snapshot()?;
        Ok(self.capabilities.issue(
            actor.clone(),
            CapabilityRequest {
                kind,
                run: snapshot.graph.run.id.clone(),
                node: node.map(str::to_string),
                round,
                tree_sha256: tree.map(str::to_string),
                subject: subject.map(str::to_string),
                operation: operation.into(),
                scope: scope.into(),
            },
        )?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn issue_capability_with_ttl(
        &self,
        actor: &ActorIdentity,
        kind: CapabilityKind,
        node: Option<&str>,
        round: Option<u32>,
        tree: Option<&str>,
        subject: Option<&str>,
        operation: &str,
        scope: &str,
        ttl_secs: u64,
    ) -> Result<(String, u64), AppError> {
        let snapshot = self.snapshot()?;
        Ok(self.capabilities.issue_with_ttl(
            actor.clone(),
            CapabilityRequest {
                kind,
                run: snapshot.graph.run.id.clone(),
                node: node.map(str::to_string),
                round,
                tree_sha256: tree.map(str::to_string),
                subject: subject.map(str::to_string),
                operation: operation.into(),
                scope: scope.into(),
            },
            ttl_secs,
        )?)
    }

    pub fn revoke_capability(&self, token: &str) -> Result<(), AppError> {
        Ok(self.capabilities.revoke(token)?)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn reserve_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        kind: CapabilityKind,
        node: Option<&str>,
        round: Option<u32>,
        tree: Option<&str>,
        subject: Option<&str>,
        operation: &str,
        scope: &str,
    ) -> Result<CapabilityReservation, AppError> {
        let snapshot = self.snapshot()?;
        self.capabilities
            .reserve(
                token,
                actor,
                CapabilityRequest {
                    kind,
                    run: snapshot.graph.run.id.clone(),
                    node: node.map(str::to_string),
                    round,
                    tree_sha256: tree.map(str::to_string),
                    subject: subject.map(str::to_string),
                    operation: operation.into(),
                    scope: scope.into(),
                },
            )
            .map_err(AppError::Capability)
    }

    pub(crate) fn mutate_graph<T>(
        &self,
        actor: &ActorIdentity,
        mutation: impl FnOnce(&mut RunGraph) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if let Some(id) = self.current_operation_id() {
            if snapshot
                .events
                .events
                .iter()
                .any(|event| event.operation_id.as_deref() == Some(&id))
            {
                return Err(reject(format!("operation id {id} was already applied")));
            }
        }
        let expected = snapshot.fingerprint()?;
        let mut graph = snapshot.graph.clone();
        let result = mutation(&mut graph)?;
        graph.validate()?;
        let mut events = snapshot.events.clone();
        events.append_with_operation(
            actor.clone(),
            EventBody::DeclarationMutated {
                summary: "run declaration changed".into(),
            },
            self.current_operation_id(),
        )?;
        project(&graph, &events)?;
        self.store.commit_expected(&graph, &events, &expected)?;
        Ok(result)
    }

    pub(crate) fn append(
        &self,
        actor: &ActorIdentity,
        body: EventBody,
        allow_delivered: bool,
    ) -> Result<Event, AppError> {
        Ok(self
            .append_many(actor, vec![body], allow_delivered)?
            .remove(0))
    }

    pub(crate) fn append_many(
        &self,
        actor: &ActorIdentity,
        bodies: Vec<EventBody>,
        allow_delivered: bool,
    ) -> Result<Vec<Event>, AppError> {
        self.append_many_with_tree(actor, bodies, allow_delivered, None)
    }

    pub(crate) fn append_many_with_tree(
        &self,
        actor: &ActorIdentity,
        bodies: Vec<EventBody>,
        allow_delivered: bool,
        expected_tree: Option<&str>,
    ) -> Result<Vec<Event>, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status == RunStatus::Closed {
            return Err(reject("run is closed"));
        }
        if !allow_delivered && workflow.run_status == RunStatus::Delivered {
            return Err(reject(
                "run is delivered; reopen before changing workflow claims",
            ));
        }
        let operation_id = self.current_operation_id();
        if let Some(id) = &operation_id {
            let existing: Vec<Event> = snapshot
                .events
                .events
                .iter()
                .filter(|event| event.operation_id.as_ref() == Some(id))
                .cloned()
                .collect();
            if !existing.is_empty() {
                if existing.len() == bodies.len()
                    && existing
                        .iter()
                        .zip(&bodies)
                        .all(|(event, body)| event.actor == *actor && event.body == *body)
                {
                    return Ok(existing);
                }
                return Err(reject(format!(
                    "operation id {id} was already used for a different mutation"
                )));
            }
        }
        let expected = snapshot.fingerprint()?;
        let mut events = snapshot.events.clone();
        let mut added = Vec::new();
        for body in bodies {
            added.push(events.append_with_operation(actor.clone(), body, operation_id.clone())?);
        }
        project(&snapshot.graph, &events)?;
        if let Some(expected_tree) = expected_tree {
            self.store.commit_expected_checked(
                &snapshot.graph,
                &events,
                &expected,
                Box::new(|| -> Result<(), AppError> {
                    let current = self.tree.capture(&self.root, &snapshot.graph.scope)?;
                    if current.tree_sha256 != expected_tree {
                        return Err(reject("workspace changed during operation; retry"));
                    }
                    Ok(())
                }),
            )?;
        } else {
            self.store
                .commit_expected(&snapshot.graph, &events, &expected)?;
        }
        Ok(added)
    }
}
