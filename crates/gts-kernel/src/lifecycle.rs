//! Escalations, plan revisions, approvals, cycle close, and cycle renewal.

use super::*;

impl App {
    pub fn cycle_renewal_challenge(
        &self,
        actor: &ActorIdentity,
        name: &str,
        kind: RunKind,
        profile: gts_model::Profile,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::RenewCycle)?;
        let (snapshot, graph, archive_binding, tree) =
            self.prepare_cycle_renewal(name, kind, profile)?;
        let request = Self::cycle_renewal_request(&snapshot, &graph, &archive_binding, &tree);
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details: Self::cycle_renewal_details(&snapshot, &graph, &archive_binding, &tree),
            tree_sha256: tree,
        })
    }

    pub fn cycle_renew_with_capability(
        &self,
        actor: &ActorIdentity,
        token: &str,
        details: &str,
        name: &str,
        kind: RunKind,
        profile: gts_model::Profile,
    ) -> Result<RunGraph, AppError> {
        authorize(actor, Action::RenewCycle)?;
        let (snapshot, graph, archive_binding, tree) =
            self.prepare_cycle_renewal(name, kind, profile)?;
        let expected_details =
            Self::cycle_renewal_details(&snapshot, &graph, &archive_binding, &tree);
        if details != expected_details {
            return Err(reject("cycle renewal details do not match the closed run"));
        }
        let archive = snapshot
            .events
            .events
            .last()
            .and_then(|event| match &event.body {
                EventBody::CycleClosed { archive, .. } => Some(archive.as_str()),
                _ => None,
            })
            .ok_or_else(|| reject("closed run has no cycle-close archive"))?;
        let reservation = self.reserve_capability(
            actor,
            Some(token),
            CapabilityKind::CycleRenewal,
            None,
            None,
            Some(&tree),
            Some(&graph.run.id),
            "cycle-renew",
            &Self::cycle_renewal_scope(&snapshot, &graph, &archive_binding),
        )?;
        let events = EventLog::empty(&graph.run.id);
        self.store.commit_expected_checked(
            &graph,
            &events,
            &snapshot.fingerprint()?,
            Box::new(|| {
                let current = self.verify_cycle_archive(&snapshot, archive)?;
                if current != archive_binding {
                    return Err(reject("cycle archive changed during renewal"));
                }
                Ok(())
            }),
        )?;
        reservation.commit();
        Ok(graph)
    }

    fn prepare_cycle_renewal(
        &self,
        name: &str,
        kind: RunKind,
        profile: gts_model::Profile,
    ) -> Result<(Snapshot, RunGraph, CycleArchiveBinding, String), AppError> {
        if name.trim().is_empty() {
            return Err(reject("run name must not be empty"));
        }
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status != RunStatus::Closed {
            return Err(reject("run is not closed"));
        }
        let Some(EventBody::CycleClosed {
            run_id, archive, ..
        }) = snapshot.events.events.last().map(|event| &event.body)
        else {
            return Err(reject("closed run has no terminal cycle-close event"));
        };
        if run_id != &snapshot.graph.run.id {
            return Err(reject("terminal cycle-close run id does not match"));
        }
        let archive_binding = self.verify_cycle_archive(&snapshot, archive)?;
        let cycle = snapshot
            .graph
            .run
            .id
            .split_once('-')
            .and_then(|(cycle, _)| cycle.parse::<u32>().ok())
            .ok_or_else(|| reject("closed run id has no numeric cycle"))?;
        let next = cycle
            .checked_add(1)
            .filter(|value| *value <= 999)
            .ok_or_else(|| reject("run cycle space is exhausted"))?;
        let graph = RunGraph::new(Run {
            id: format!("{next:03}-{}", slug(name)),
            name: name.into(),
            kind,
            profile,
            workspace: ".".into(),
            created: self.clock.now(),
        });
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        Ok((snapshot, graph, archive_binding, tree.tree_sha256))
    }

    fn cycle_renewal_request(
        snapshot: &Snapshot,
        graph: &RunGraph,
        archive: &CycleArchiveBinding,
        tree: &str,
    ) -> CapabilityRequest {
        CapabilityRequest {
            kind: CapabilityKind::CycleRenewal,
            run: snapshot.graph.run.id.clone(),
            node: None,
            round: None,
            tree_sha256: Some(tree.to_string()),
            subject: Some(graph.run.id.clone()),
            operation: "cycle-renew".into(),
            scope: Self::cycle_renewal_scope(snapshot, graph, archive),
        }
    }

    fn cycle_renewal_scope(
        snapshot: &Snapshot,
        graph: &RunGraph,
        archive: &CycleArchiveBinding,
    ) -> String {
        format!(
            "{}->{}:name={}:kind={:?}:profile={:?}:archive={}:{}",
            snapshot.graph.run.id,
            graph.run.id,
            graph.run.name,
            graph.run.kind,
            graph.run.profile,
            archive.run_sha256,
            archive.events_sha256
        )
    }

    fn cycle_renewal_details(
        snapshot: &Snapshot,
        graph: &RunGraph,
        archive: &CycleArchiveBinding,
        tree: &str,
    ) -> String {
        format!(
            "cycle-renew:{}:tree:{}",
            Self::cycle_renewal_scope(snapshot, graph, archive),
            tree
        )
    }

    fn verify_cycle_archive(
        &self,
        snapshot: &Snapshot,
        archive: &str,
    ) -> Result<CycleArchiveBinding, AppError> {
        let state_root = self.root.join(".goodtime");
        let archive_root_path = state_root.join("archive");
        for directory in [&state_root, &archive_root_path] {
            let metadata = std::fs::symlink_metadata(directory)
                .map_err(|error| AppError::Io(format!("cycle archive root: {error}")))?;
            if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
                return Err(reject("cycle archive root must be a non-symlink directory"));
            }
        }
        let archive_root = archive_root_path
            .canonicalize()
            .map_err(|error| AppError::Io(format!("cycle archive root: {error}")))?;
        let candidate = Path::new(archive);
        let path = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            let rooted = self.root.join(candidate);
            if rooted.exists() {
                rooted
            } else {
                candidate.to_path_buf()
            }
        };
        let path = path
            .canonicalize()
            .map_err(|error| AppError::Io(format!("cycle archive: {error}")))?;
        if !path.starts_with(archive_root) {
            return Err(reject("cycle archive is outside .goodtime/archive"));
        }
        let run_bytes = self.read_cycle_archive_file(&path.join("run.nexus"))?;
        let event_bytes = self.read_cycle_archive_file(&path.join("events.ndjson"))?;
        let run_text = std::str::from_utf8(&run_bytes)
            .map_err(|error| AppError::Io(format!("cycle archive run utf8: {error}")))?;
        let event_text = std::str::from_utf8(&event_bytes)
            .map_err(|error| AppError::Io(format!("cycle archive events utf8: {error}")))?;
        let graph = gts_nexus::parse(run_text)?;
        let events = gts_store::parse_events(event_text, &snapshot.graph.run.id)?;
        events.validate(&snapshot.graph.run.id)?;
        if graph != snapshot.graph {
            return Err(reject(
                "cycle archive declaration does not match the closed run",
            ));
        }
        if snapshot.events.events.len() != events.events.len() + 1
            || snapshot.events.events[..events.events.len()] != events.events
        {
            return Err(reject(
                "cycle archive events do not match the closed run prefix",
            ));
        }
        Ok(CycleArchiveBinding {
            run_sha256: gts_model::sha256_hex(&run_bytes),
            events_sha256: gts_model::sha256_hex(&event_bytes),
        })
    }

    fn read_cycle_archive_file(&self, path: &Path) -> Result<Vec<u8>, AppError> {
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|error| AppError::Io(format!("cycle archive file: {error}")))?;
        if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
            return Err(reject("cycle archive files must be regular files"));
        }
        #[cfg(unix)]
        let mut file = {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(path)
                .map_err(|error| AppError::Io(format!("cycle archive file: {error}")))?
        };
        #[cfg(not(unix))]
        let mut file = std::fs::File::open(path)
            .map_err(|error| AppError::Io(format!("cycle archive file: {error}")))?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut bytes)
            .map_err(|error| AppError::Io(format!("cycle archive file: {error}")))?;
        Ok(bytes)
    }

    pub fn escalate(
        &self,
        actor: &ActorIdentity,
        node: &str,
        reason: &str,
        impact: &str,
        options: Vec<String>,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Escalate)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if snapshot.graph.node(node).is_none() {
            return Err(reject(format!("unknown node {node}")));
        }
        if reason.trim().is_empty() || impact.trim().is_empty() || options.is_empty() {
            return Err(reject("escalation needs reason, impact, and options"));
        }
        let id = next_lifecycle_id(
            &snapshot.events,
            "ESC-",
            |body| matches!(body, EventBody::Escalated { id, .. } if id.starts_with("ESC-")),
        )?;
        self.append(
            actor,
            EventBody::Escalated {
                id,
                node: node.into(),
                reason: reason.into(),
                impact: impact.into(),
                options,
            },
            false,
        )
    }

    pub fn escalation_challenge(
        &self,
        actor: &ActorIdentity,
        escalation: &str,
        decision: &str,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::ResolveEscalation)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let state = workflow
            .escalations
            .get(escalation)
            .ok_or_else(|| reject(format!("unknown escalation {escalation}")))?;
        if state.status != "pending" || decision.trim().is_empty() {
            return Err(reject("escalation is not pending or decision is empty"));
        }
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let request = CapabilityRequest {
            kind: CapabilityKind::Escalation,
            run: snapshot.graph.run.id.clone(),
            node: Some(state.node.clone()),
            round: None,
            tree_sha256: Some(tree.tree_sha256.clone()),
            subject: Some(escalation.into()),
            operation: "resolve-escalation".into(),
            scope: decision.into(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details: format!(
                "escalation:{escalation}:{decision}:tree:{}",
                tree.tree_sha256
            ),
            tree_sha256: tree.tree_sha256,
        })
    }

    pub fn resolve_escalation(
        &self,
        actor: &ActorIdentity,
        escalation: &str,
        decision: &str,
    ) -> Result<Event, AppError> {
        self.resolve_escalation_with_capability(actor, None, "", escalation, decision)
    }

    pub fn resolve_escalation_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        details: &str,
        escalation: &str,
        decision: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::ResolveEscalation)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let state = workflow
            .escalations
            .get(escalation)
            .ok_or_else(|| reject(format!("unknown escalation {escalation}")))?;
        if state.status != "pending" || decision.trim().is_empty() {
            return Err(reject("escalation is not pending or decision is empty"));
        }
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let expected = format!(
            "escalation:{escalation}:{decision}:tree:{}",
            tree.tree_sha256
        );
        if token.is_some() && details != expected {
            return Err(reject(
                "escalation details do not match the current decision and tree",
            ));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Escalation,
            Some(&state.node),
            None,
            Some(&tree.tree_sha256),
            Some(escalation),
            "resolve-escalation",
            decision,
        )?;
        let event = self.append(
            actor,
            EventBody::EscalationResolved {
                id: escalation.into(),
                node: state.node.clone(),
                decision: decision.into(),
                approved_by: actor.session.clone(),
            },
            false,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn plan_revision_challenge(
        &self,
        actor: &ActorIdentity,
        reason: &str,
        summary: &str,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::RevisePlan)?;
        if reason.trim().is_empty() || summary.trim().is_empty() {
            return Err(reject("plan revision needs reason and summary"));
        }
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let request = CapabilityRequest {
            kind: CapabilityKind::PlanRevision,
            run: snapshot.graph.run.id.clone(),
            node: None,
            round: None,
            tree_sha256: Some(tree.tree_sha256.clone()),
            subject: Some("plan".into()),
            operation: "revise-plan".into(),
            scope: summary.into(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details: format!("plan-revision:{reason}:{summary}:tree:{}", tree.tree_sha256),
            tree_sha256: tree.tree_sha256,
        })
    }

    pub fn revise_plan(
        &self,
        actor: &ActorIdentity,
        reason: &str,
        summary: &str,
    ) -> Result<Event, AppError> {
        self.revise_plan_with_capability(actor, None, "", reason, summary)
    }

    pub fn revise_plan_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        details: &str,
        reason: &str,
        summary: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::RevisePlan)?;
        if reason.trim().is_empty() || summary.trim().is_empty() {
            return Err(reject("plan revision needs reason and summary"));
        }
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let expected = format!("plan-revision:{reason}:{summary}:tree:{}", tree.tree_sha256);
        if token.is_some() && details != expected {
            return Err(reject(
                "plan revision details do not match the current tree",
            ));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::PlanRevision,
            None,
            None,
            Some(&tree.tree_sha256),
            Some("plan"),
            "revise-plan",
            summary,
        )?;
        let id = next_lifecycle_id(
            &snapshot.events,
            "PLAN-",
            |body| matches!(body, EventBody::PlanRevised { id, .. } if id.starts_with("PLAN-")),
        )?;
        let event = self.append(
            actor,
            EventBody::PlanRevised {
                id,
                reason: reason.into(),
                summary: summary.into(),
            },
            false,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn cycle_close_challenge(
        &self,
        actor: &ActorIdentity,
        reason: &str,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::CloseCycle)?;
        if reason.trim().is_empty() {
            return Err(reject("cycle close requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let request = CapabilityRequest {
            kind: CapabilityKind::CycleClose,
            run: snapshot.graph.run.id.clone(),
            node: None,
            round: None,
            tree_sha256: Some(tree.tree_sha256.clone()),
            subject: Some(snapshot.graph.run.id.clone()),
            operation: "cycle-close".into(),
            scope: reason.into(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details: format!(
                "cycle-close:{}:{reason}:tree:{}",
                snapshot.graph.run.id, tree.tree_sha256
            ),
            tree_sha256: tree.tree_sha256,
        })
    }

    pub fn cycle_close(&self, actor: &ActorIdentity, reason: &str) -> Result<Event, AppError> {
        self.cycle_close_with_capability(actor, None, "", reason)
    }

    pub fn cycle_close_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        details: &str,
        reason: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::CloseCycle)?;
        if reason.trim().is_empty() {
            return Err(reject("cycle close requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status == RunStatus::Closed {
            return Err(reject("run is already closed"));
        }
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let expected = format!(
            "cycle-close:{}:{reason}:tree:{}",
            snapshot.graph.run.id, tree.tree_sha256
        );
        if token.is_some() && details != expected {
            return Err(reject("cycle close details do not match the current tree"));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::CycleClose,
            None,
            None,
            Some(&tree.tree_sha256),
            Some(&snapshot.graph.run.id),
            "cycle-close",
            reason,
        )?;
        let run_text = gts_nexus::serialize(&snapshot.graph)?;
        let events_text = gts_store::serialize_events(&snapshot.events)?;
        let archive = self
            .store
            .archive(&snapshot.graph.run.id, &run_text, &events_text)?;
        let event = self.commit_cycle_close(&snapshot, actor, reason, &archive)?;
        reservation.commit();
        Ok(event)
    }

    pub(super) fn commit_cycle_close(
        &self,
        snapshot: &Snapshot,
        actor: &ActorIdentity,
        reason: &str,
        archive: &Path,
    ) -> Result<Event, AppError> {
        let mut events = snapshot.events.clone();
        let event = events.append_with_operation(
            actor.clone(),
            EventBody::CycleClosed {
                run_id: snapshot.graph.run.id.clone(),
                reason: reason.into(),
                archive: archive.display().to_string(),
            },
            self.current_operation_id(),
        )?;
        if let Err(error) =
            self.store
                .commit_expected(&snapshot.graph, &events, &snapshot.fingerprint()?)
        {
            if matches!(error, StoreError::Conflict) {
                let _ = std::fs::remove_dir_all(archive);
            }
            return Err(error.into());
        }
        Ok(event)
    }

    pub fn approval_challenge(
        &self,
        actor: &ActorIdentity,
        gate: &str,
    ) -> Result<ApprovalChallenge, AppError> {
        authorize(actor, Action::Approve)?;
        let snapshot = self.snapshot()?;
        let declaration = snapshot
            .graph
            .gates
            .iter()
            .find(|item| item.id == gate)
            .ok_or_else(|| reject(format!("unknown gate {gate}")))?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let request = CapabilityRequest {
            kind: CapabilityKind::Approval,
            run: snapshot.graph.run.id.clone(),
            node: Some(declaration.node.clone()),
            round: None,
            tree_sha256: Some(tree.tree_sha256.clone()),
            subject: Some(gate.into()),
            operation: declaration.operation.clone(),
            scope: declaration.scope.clone(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(ApprovalChallenge {
            token,
            details: format!(
                "gate:{gate}:{}:{}:tree:{}",
                declaration.operation, declaration.scope, tree.tree_sha256
            ),
            tree_sha256: tree.tree_sha256,
        })
    }

    pub fn approve(
        &self,
        actor: &ActorIdentity,
        gate: &str,
        approved_by: &str,
    ) -> Result<Event, AppError> {
        self.approve_with_capability(actor, None, "", gate, approved_by)
    }

    pub fn approve_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        details: &str,
        gate: &str,
        approved_by: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Approve)?;
        if actor.session != approved_by {
            return Err(reject("approved-by must match the actor session"));
        }
        let snapshot = self.snapshot()?;
        let declaration = snapshot
            .graph
            .gates
            .iter()
            .find(|item| item.id == gate)
            .ok_or_else(|| reject(format!("unknown gate {gate}")))?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let expected = format!(
            "gate:{gate}:{}:{}:tree:{}",
            declaration.operation, declaration.scope, tree.tree_sha256
        );
        if token.is_some() && details != expected {
            return Err(reject(
                "approval details do not match the current gate and tree",
            ));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Approval,
            Some(&declaration.node),
            None,
            Some(&tree.tree_sha256),
            Some(gate),
            &declaration.operation,
            &declaration.scope,
        )?;
        let event = self.append(
            actor,
            EventBody::Approved {
                gate: gate.into(),
                approved_by: approved_by.into(),
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
    }
}

fn next_lifecycle_id(
    events: &EventLog,
    prefix: &str,
    predicate: impl Fn(&EventBody) -> bool,
) -> Result<String, AppError> {
    let next = events
        .events
        .iter()
        .filter(|event| predicate(&event.body))
        .count() as u32
        + 1;
    if next > 999 {
        return Err(reject(format!("{prefix} id space exhausted")));
    }
    Ok(format!("{prefix}{next:03}"))
}
