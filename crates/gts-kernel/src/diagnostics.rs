//! Read-only assessments, next-action guidance, and doctor diagnostics.

use super::*;

#[derive(Debug, Clone, Serialize)]
pub struct ProofRequirementEntry {
    pub id: String,
    pub priority: String,
    pub scenarios: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProofExemptionEntry {
    pub provider: String,
    pub frs: Vec<String>,
    pub reason: String,
    pub owner: String,
    pub tree_sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProofNodeEntry {
    pub id: String,
    pub effective_profile: gts_model::Profile,
    pub escalated: bool,
    pub escalation_reason: Option<String>,
    pub current_reviewers: Vec<String>,
    pub federated_bundles: Vec<String>,
    pub external_snapshots: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProofEffectEntry {
    pub id: String,
    pub node: String,
    pub effect_sha256: String,
    pub executed_gate: Option<String>,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProofReport {
    pub projection_version: String,
    pub run_id: String,
    pub kind: RunKind,
    pub baseline_profile: gts_model::Profile,
    pub tree_sha256: String,
    pub event_head: Option<String>,
    pub delivery_ok: bool,
    pub requirements: Vec<ProofRequirementEntry>,
    pub nodes: Vec<ProofNodeEntry>,
    pub exemptions: Vec<ProofExemptionEntry>,
    pub effects: Vec<ProofEffectEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEventEntry {
    pub seq: u64,
    pub at: String,
    pub actor_role: String,
    pub actor_session: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditReport {
    pub run: String,
    pub status: String,
    pub event_head: Option<String>,
    pub tree_sha256: String,
    pub check_ok: bool,
    pub events: Vec<AuditEventEntry>,
    pub operation_ids: Vec<String>,
    pub actors: BTreeMap<String, usize>,
    pub artifacts: Vec<String>,
    pub invalid_artifacts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker: Option<RunnerHealthReport>,
    pub warnings: Vec<String>,
}

impl App {
    pub fn audit_report(&self) -> Result<AuditReport, AppError> {
        let snapshot = self.snapshot()?;
        let check = self.check()?;
        let inventory = self.artifacts.inventory()?;
        let mut events = Vec::with_capacity(snapshot.events.events.len());
        let mut operation_ids = BTreeSet::new();
        let mut actors: BTreeMap<String, usize> = BTreeMap::new();
        for event in &snapshot.events.events {
            let kind = serde_json::to_value(&event.body)
                .ok()
                .and_then(|value| {
                    value
                        .get("type")
                        .and_then(|kind| kind.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "unknown".into());
            let role = format!("{:?}", event.actor.role).to_ascii_lowercase();
            *actors
                .entry(format!("{role}:{}", event.actor.session))
                .or_default() += 1;
            if let Some(operation_id) = &event.operation_id {
                operation_ids.insert(operation_id.clone());
            }
            events.push(AuditEventEntry {
                seq: event.seq,
                at: event.at.clone(),
                actor_role: role,
                actor_session: event.actor.session.clone(),
                kind,
                operation_id: event.operation_id.clone(),
            });
        }
        Ok(AuditReport {
            run: snapshot.graph.run.id,
            status: check.run_status.clone(),
            event_head: snapshot
                .events
                .events
                .last()
                .map(|event| event.hash.clone()),
            tree_sha256: check.tree_sha256.clone(),
            check_ok: check.ok,
            events,
            operation_ids: operation_ids.into_iter().collect(),
            actors,
            artifacts: inventory.hashes.into_iter().collect(),
            invalid_artifacts: inventory.invalid_entries,
            worker: self.test_runner.health(),
            warnings: check
                .warnings
                .into_iter()
                .map(|warning| warning.detail)
                .collect(),
        })
    }

    pub(super) fn assessment(&self) -> Result<(Snapshot, CheckReport), AppError> {
        let snapshot = self.snapshot()?;
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let report = self
            .evidence
            .assess(&snapshot.graph, &snapshot.events, &self.root, tree)?;
        Ok((snapshot, report))
    }

    pub fn check(&self) -> Result<CheckReport, AppError> {
        Ok(self.assessment()?.1)
    }

    pub fn report(&self) -> Result<CheckReport, AppError> {
        self.check()
    }

    pub fn proof_report(&self) -> Result<ProofReport, AppError> {
        let (snapshot, report) = self.assessment()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let mut fragile = BTreeSet::new();
        let mut current_reviewers: BTreeMap<(String, u32), BTreeSet<String>> = BTreeMap::new();
        let mut federated: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut snapshots: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut effects: BTreeMap<String, ProofEffectEntry> = BTreeMap::new();
        let mut exemptions = Vec::new();

        for event in &snapshot.events.events {
            match &event.body {
                EventBody::Review {
                    node,
                    round,
                    verdict,
                    tree_sha256,
                    attestation,
                    ..
                } => {
                    if *verdict == Verdict::Fail {
                        fragile.insert(node.clone());
                    } else if *verdict == Verdict::Pass && *tree_sha256 == report.tree_sha256 {
                        let reviewer = attestation
                            .as_ref()
                            .map(|attestation| attestation.claim.principal.clone())
                            .unwrap_or_else(|| event.actor.session.clone());
                        current_reviewers
                            .entry((node.clone(), *round))
                            .or_default()
                            .insert(reviewer);
                    }
                }
                EventBody::FederatedAttested {
                    node,
                    subject_run_id,
                    bundle_sha256,
                    ..
                } => {
                    federated
                        .entry(node.clone())
                        .or_default()
                        .push(format!("{subject_run_id}:{bundle_sha256}"));
                }
                EventBody::SnapshotAttested {
                    node,
                    snapshot_path,
                    ..
                } => {
                    snapshots
                        .entry(node.clone())
                        .or_default()
                        .push(snapshot_path.clone());
                }
                EventBody::EffectPrepared {
                    id,
                    node,
                    effect_sha256,
                    ..
                } => {
                    effects.insert(
                        id.clone(),
                        ProofEffectEntry {
                            id: id.clone(),
                            node: node.clone(),
                            effect_sha256: effect_sha256.clone(),
                            executed_gate: None,
                            exit_code: None,
                        },
                    );
                }
                EventBody::EffectExecuted {
                    id,
                    gate,
                    exit_code,
                    ..
                } => {
                    if let Some(entry) = effects.get_mut(id) {
                        entry.executed_gate = Some(gate.clone());
                        entry.exit_code = Some(*exit_code);
                    }
                }
                EventBody::Semantic {
                    provider,
                    kind: SemanticKind::Exemption,
                    frs,
                    tree_sha256,
                    exemption: Some(details),
                    ..
                } => {
                    exemptions.push(ProofExemptionEntry {
                        provider: provider.clone(),
                        frs: frs.clone(),
                        reason: details.reason.clone(),
                        owner: details.owner.clone(),
                        tree_sha256: tree_sha256.clone(),
                    });
                }
                _ => {}
            }
        }

        let requirements = snapshot
            .graph
            .requirements
            .iter()
            .map(|req| ProofRequirementEntry {
                id: req.id.clone(),
                priority: req.priority.clone(),
                scenarios: req.scenarios.len(),
            })
            .collect();

        let nodes = snapshot
            .graph
            .nodes
            .iter()
            .map(|node| {
                let round = workflow.rounds.get(&node.id).copied().unwrap_or(0);
                let escalated = fragile.contains(&node.id)
                    && snapshot.graph.run.profile != gts_model::Profile::Strict;
                let effective_profile = if escalated {
                    gts_model::Profile::Strict
                } else {
                    snapshot.graph.run.profile
                };
                ProofNodeEntry {
                    id: node.id.clone(),
                    effective_profile,
                    escalated,
                    escalation_reason: escalated
                        .then(|| "prior review failure requires dual distinct reviewers".into()),
                    current_reviewers: current_reviewers
                        .get(&(node.id.clone(), round))
                        .map(|set| set.iter().cloned().collect())
                        .unwrap_or_default(),
                    federated_bundles: federated.remove(&node.id).unwrap_or_default(),
                    external_snapshots: snapshots.remove(&node.id).unwrap_or_default(),
                }
            })
            .collect();

        Ok(ProofReport {
            projection_version: gts_model::PROJECTION_VERSION.into(),
            run_id: snapshot.graph.run.id,
            kind: snapshot.graph.run.kind,
            baseline_profile: snapshot.graph.run.profile,
            tree_sha256: report.tree_sha256,
            event_head: gts_proof::event_head(&snapshot.events),
            delivery_ok: report.ok,
            requirements,
            nodes,
            exemptions,
            effects: effects.into_values().collect(),
        })
    }

    pub fn next(&self) -> Result<NextReport, AppError> {
        let (snapshot, report) = self.assessment()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status == RunStatus::Closed {
            return Ok(NextReport {
                run_status: RunStatus::Closed,
                delivery_ok: false,
                actions: vec![NextAction {
                    command: "none: run is closed".into(),
                    reason: "cycle is closed".into(),
                }],
            });
        }
        let mut actions = Vec::new();
        let mut seen = BTreeSet::new();
        let actor = "--actor meta --actor-session meta-1";

        for requirement in &snapshot.graph.requirements {
            if !requirement.clarified {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts req clarify {} --question ... --answer ... {actor}",
                        requirement.id
                    ),
                    format!("{} is not clarified", requirement.id),
                );
            }
            if requirement.scenarios.is_empty() {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts scenario add --requirement {} --given ... --when ... --then ... {actor}",
                        requirement.id
                    ),
                    format!("{} has no scenarios", requirement.id),
                );
            }
            if !snapshot
                .graph
                .nodes
                .iter()
                .any(|node| node.implements.contains(&requirement.id))
            {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts node add --text ... --implements {} {actor}",
                        requirement.id
                    ),
                    format!("{} has no implementing node", requirement.id),
                );
            }
            for scenario in &requirement.scenarios {
                if snapshot.graph.run.kind == RunKind::Code
                    && !snapshot
                        .graph
                        .tests
                        .iter()
                        .any(|test| test.scenarios.contains(&scenario.id))
                {
                    push_action(
                        &mut actions,
                        &mut seen,
                        format!("gts test add --text ... --scenario {} {actor}", scenario.id),
                        format!("{} has no covering test", scenario.id),
                    );
                }
            }
        }

        for test in &report.tests {
            match test.state {
                gts_evidence::TestState::Current => {}
                gts_evidence::TestState::Stale | gts_evidence::TestState::Failing => {
                    push_action(
                        &mut actions,
                        &mut seen,
                        format!(
                            "gts observe {} --actor review --actor-session review-1",
                            test.test
                        ),
                        format!("{} is {:?}", test.test, test.state),
                    );
                }
                gts_evidence::TestState::Untested => {
                    if test.red_current {
                        push_action(
                            &mut actions,
                            &mut seen,
                            format!(
                                "gts observe {} --actor review --actor-session review-1",
                                test.test
                            ),
                            format!("{} has no green observation", test.test),
                        );
                    } else {
                        push_action(
                            &mut actions,
                            &mut seen,
                            format!(
                                "gts red {} --actor review --actor-session review-1",
                                test.test
                            ),
                            format!("{} needs red evidence", test.test),
                        );
                    }
                }
            }
        }

        for (id, state) in &workflow.escalations {
            if state.status == "pending" {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts escalation challenge {id} --decision ... --actor operator --actor-session operator-1"
                    ),
                    format!("{id} is pending"),
                );
            }
        }
        if report
            .failures
            .iter()
            .any(|item| item.detail.contains("plan revision"))
        {
            push_action(
                &mut actions,
                &mut seen,
                "gts plan revise --reason ... --summary ... --actor meta --actor-session meta-1"
                    .into(),
                "resolved escalation requires a plan revision",
            );
        }

        for node in &snapshot.graph.nodes {
            match workflow.status(&node.id) {
                Some(gts_workflow::NodeStatus::Todo) => push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts start {} --actor object --actor-session object-1",
                        node.id
                    ),
                    format!("{} is todo", node.id),
                ),
                Some(gts_workflow::NodeStatus::Producing) => push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts produce {} --actor object --actor-session object-1",
                        node.id
                    ),
                    format!("{} needs production", node.id),
                ),
                Some(gts_workflow::NodeStatus::Reviewing) => push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts review {} --verdict pass --report reviews/{}.md --actor review --actor-session review-1",
                        node.id, node.id
                    ),
                    format!("{} needs review", node.id),
                ),
                Some(gts_workflow::NodeStatus::Blocked | gts_workflow::NodeStatus::Unmet) => {
                    push_action(
                        &mut actions,
                        &mut seen,
                        format!(
                            "gts retry {} --actor object --actor-session object-1",
                            node.id
                        ),
                        format!("{} is blocked or unmet", node.id),
                    )
                }
                Some(gts_workflow::NodeStatus::Passed) => {
                    let review_failure = report
                        .failures
                        .iter()
                        .any(|item| item.rule == "R8" && item.detail.starts_with(&node.id));
                    if review_failure {
                        push_action(
                            &mut actions,
                            &mut seen,
                            format!(
                                "gts review {} --verdict pass --report reviews/{}.md --actor review --actor-session review-1",
                                node.id, node.id
                            ),
                            format!("{} has no passing review", node.id),
                        );
                    }
                }
                None => {}
            }
        }

        for semantic in &report.semantics {
            if semantic.current {
                continue;
            }
            if semantic.unresolved > 0 {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts semantic review {} --mutant ... --as equivalent --reason ... --reviewed-by review-1 --actor review --actor-session review-1",
                        semantic.provider
                    ),
                    format!("{} has unresolved semantic findings", semantic.provider),
                );
            } else if snapshot.graph.run.kind == RunKind::Code {
                push_action(
                    &mut actions,
                    &mut seen,
                    "gts semantic run --argv ... --report dist/mutation.json --actor review --actor-session review-1".into(),
                    format!("{} is not current", semantic.provider),
                );
            }
        }
        for requirement in &snapshot.graph.requirements {
            let covered = report
                .semantics
                .iter()
                .any(|semantic| semantic.current && semantic.frs.contains(&requirement.id));
            if !covered {
                let command = match snapshot.graph.run.kind {
                    RunKind::Code => "gts semantic run --argv ... --report dist/mutation.json --actor review --actor-session review-1".to_string(),
                    RunKind::Docs => format!("gts semantic exempt --frs {} --reason ... --owner ... --actor review --actor-session review-1", requirement.id),
                    RunKind::Research | RunKind::Operation => "gts snapshot N-001 --file <SNAPSHOT> --summary ... --actor review --actor-session review-1".to_string(),
                };
                push_action(
                    &mut actions,
                    &mut seen,
                    command,
                    format!("{} has no current semantic evidence", requirement.id),
                );
            }
        }

        let approved: BTreeSet<_> = snapshot
            .events
            .events
            .iter()
            .filter_map(|event| match &event.body {
                EventBody::Approved { gate, .. } => Some(gate.as_str()),
                _ => None,
            })
            .collect();
        for gate in &snapshot.graph.gates {
            if !approved.contains(gate.id.as_str()) {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts approve {} --approved-by operator-1 --actor operator --actor-session operator-1",
                        gate.id
                    ),
                    format!("{} is not approved", gate.id),
                );
            }
        }
        for artifact in &snapshot.graph.delivery.final_artifacts {
            if !self.workspace.exists(&self.root, artifact) {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!("create {artifact}"),
                    "final artifact is missing",
                );
            }
        }

        if actions.is_empty() && report.ok {
            let command = match workflow.run_status {
                RunStatus::Delivered => "none: delivery is current".into(),
                RunStatus::Active | RunStatus::Reopened => {
                    "gts deliver --actor operator --actor-session operator-1".into()
                }
                RunStatus::Closed => "none: run is closed".into(),
            };
            push_action(&mut actions, &mut seen, command, "all gates are green");
        }
        if actions.is_empty() {
            push_action(
                &mut actions,
                &mut seen,
                "gts check".into(),
                "inspect remaining gate failures",
            );
        }
        Ok(NextReport {
            run_status: workflow.run_status,
            delivery_ok: report.ok,
            actions,
        })
    }

    pub fn doctor(&self) -> Result<DoctorReport, AppError> {
        let mut problems = Vec::new();
        let mut warnings = Vec::new();
        let snapshot = match self.snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => {
                problems.push(error.to_string());
                return Ok(DoctorReport {
                    ok: false,
                    problems,
                    warnings,
                    info: serde_json::json!({}),
                });
            }
        };
        let tree = match self.tree.capture(&self.root, &snapshot.graph.scope) {
            Ok(tree) => tree,
            Err(error) => {
                problems.push(error.to_string());
                return Ok(DoctorReport {
                    ok: false,
                    problems,
                    warnings,
                    info: serde_json::json!({}),
                });
            }
        };
        let report = match self
            .evidence
            .assess(&snapshot.graph, &snapshot.events, &self.root, tree)
        {
            Ok(report) => report,
            Err(error) => {
                problems.push(error.to_string());
                return Ok(DoctorReport {
                    ok: false,
                    problems,
                    warnings,
                    info: serde_json::json!({}),
                });
            }
        };
        if !report.ok {
            warnings.push(format!(
                "{} gate failure(s); run gts check",
                report.failures.len()
            ));
        }
        let mut reviews = BTreeMap::new();
        let mut semantics = BTreeMap::new();
        for event in &snapshot.events.events {
            match &event.body {
                EventBody::Review {
                    node,
                    report,
                    report_sha256,
                    ..
                } => {
                    reviews.insert(node.clone(), (report, report_sha256));
                }
                EventBody::Semantic {
                    provider,
                    kind: SemanticKind::Mutation,
                    report,
                    report_sha256,
                    ..
                } => {
                    semantics.insert(provider.clone(), (report, report_sha256));
                }
                _ => {}
            }
        }
        for (node, (report, hash)) in reviews {
            if let Err(error) = self.evidence.read_artifact(&self.root, report, hash) {
                problems.push(format!(
                    "{node}: review artifact unreadable or corrupt: {error}"
                ));
            }
        }
        for (provider, (report, hash)) in semantics {
            if let Err(error) = self.evidence.read_artifact(&self.root, report, hash) {
                problems.push(format!(
                    "{provider}: semantic artifact unreadable or corrupt: {error}"
                ));
            }
        }
        for artifact in &snapshot.graph.delivery.final_artifacts {
            if !self.workspace.exists(&self.root, artifact) {
                warnings.push(format!("final artifact missing: {artifact}"));
            }
        }
        for warning in broad_reinclude_warnings(&snapshot.graph.scope.reinclude) {
            warnings.push(warning);
        }
        for trash in list_artifact_trash(&self.root) {
            warnings.push(format!("crash-left artifact trash: {trash}"));
        }
        for (label, path) in [
            ("authority private key", self.authority_private_key_path()),
            ("authority public key", self.authority_public_key_path()),
        ] {
            match std::fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                    problems.push(format!("{label} is not a regular file: {}", path.display()));
                }
                Ok(metadata) => {
                    #[cfg(unix)]
                    if label == "authority private key" {
                        use std::os::unix::fs::PermissionsExt;
                        if metadata.permissions().mode() & 0o077 != 0 {
                            warnings.push(format!(
                                "authority private key is group/world accessible: {}",
                                path.display()
                            ));
                        }
                    }
                    let _ = metadata;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    problems.push(format!("{label}: {error}"));
                }
            }
        }
        let worker = self.test_runner.health();
        if let Some(health) = &worker {
            if health.control_required && !health.control_connected {
                warnings.push("worker control channel is disconnected".into());
            }
        }
        Ok(DoctorReport {
            ok: problems.is_empty(),
            problems,
            warnings,
            info: serde_json::json!({
                "run": snapshot.graph.run.id,
                "events": snapshot.events.events.len(),
                "tree_sha256": report.tree_sha256,
                "policy": snapshot.graph.policy,
                "scope": snapshot.graph.scope,
                "worker": worker,
            }),
        })
    }
}

fn push_action(
    actions: &mut Vec<NextAction>,
    seen: &mut BTreeSet<String>,
    command: String,
    reason: impl Into<String>,
) {
    if seen.insert(command.clone()) {
        actions.push(NextAction {
            command,
            reason: reason.into(),
        });
    }
}
