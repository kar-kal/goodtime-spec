//! Test observation, red evidence, and semantic gate workflows.

use super::*;

impl App {
    pub fn observe(
        &self,
        actor: &ActorIdentity,
        test: &str,
    ) -> Result<(Event, ObservationData), AppError> {
        self.observe_with_capability(actor, None, test)
    }

    pub fn observe_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        test: &str,
    ) -> Result<(Event, ObservationData), AppError> {
        authorize(actor, Action::Observe)?;
        let snapshot = self.snapshot()?;
        let data = self
            .test_runner
            .run_test(&self.root, &snapshot.graph, test)?;
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Observe,
            None,
            None,
            Some(&data.tree_sha256),
            Some(test),
            "observe",
            test,
        )?;
        let event = self.append(actor, EventBody::Observation(data.clone()), true)?;
        reservation.commit();
        Ok((event, data))
    }

    pub fn red(
        &self,
        actor: &ActorIdentity,
        test: &str,
    ) -> Result<(Event, ObservationData), AppError> {
        self.red_with_capability(actor, None, test)
    }

    pub fn red_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        test: &str,
    ) -> Result<(Event, ObservationData), AppError> {
        authorize(actor, Action::Observe)?;
        let snapshot = self.snapshot()?;
        let data = self
            .test_runner
            .run_test(&self.root, &snapshot.graph, test)?;
        if data.exit_code == 0 {
            return Err(reject(format!(
                "{test} is green; red evidence requires a failing run"
            )));
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Observe,
            None,
            None,
            Some(&data.tree_sha256),
            Some(test),
            "red",
            test,
        )?;
        let event = self.append(actor, EventBody::RedObservation(data.clone()), true)?;
        reservation.commit();
        Ok((event, data))
    }

    pub fn semantic_record(&self, actor: &ActorIdentity, report: &str) -> Result<Event, AppError> {
        self.semantic_record_with_capability(actor, None, report)
    }

    pub fn semantic_record_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        report: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Semantic)?;
        let snapshot = self.snapshot()?;
        if snapshot.graph.run.kind != RunKind::Code {
            return Err(reject("semantic record requires a code run"));
        }
        if !self
            .evidence
            .evidence_excluded(report, &snapshot.graph.scope)?
        {
            return Err(reject(
                "semantic report must be outside the evidence scope (for example dist/mutation.json)",
            ));
        }
        let bytes = self.workspace.read(&self.root, report)?;
        let parsed: SemanticReport = serde_json::from_slice(&bytes)
            .map_err(|error| reject(format!("invalid semantic report: {error}")))?;
        validate_semantic_report(
            &snapshot.graph,
            &parsed,
            &self.root,
            self.workspace.as_ref(),
        )?;
        self.artifacts.put_bytes(&bytes)?;
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let provider = next_provider(&snapshot.events, "SEM-")?;
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Semantic,
            None,
            None,
            Some(&tree.tree_sha256),
            Some(report),
            "semantic record",
            report,
        )?;
        let event = self.append(
            actor,
            EventBody::Semantic {
                provider,
                kind: SemanticKind::Mutation,
                frs: parsed.frs,
                tree_sha256: tree.tree_sha256,
                report_sha256: gts_model::sha256_hex(&bytes),
                report: report.into(),
                strength: EvidenceStrength::Attested,
                run: None,
                exemption: None,
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn semantic_run(
        &self,
        actor: &ActorIdentity,
        argv: Vec<String>,
        report: &str,
        timeout: Duration,
    ) -> Result<Event, AppError> {
        self.semantic_run_with_capability(actor, None, argv, report, timeout)
    }

    pub fn semantic_run_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        argv: Vec<String>,
        report: &str,
        timeout: Duration,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Semantic)?;
        if argv.is_empty() || argv.iter().any(|part| part.is_empty()) {
            return Err(reject("semantic gate argv must be non-empty strings"));
        }
        if timeout.is_zero() {
            return Err(reject("semantic gate timeout must be positive"));
        }
        let before = self.snapshot()?;
        if before.graph.run.kind != RunKind::Code {
            return Err(reject("semantic run requires a code run"));
        }
        if !self
            .evidence
            .evidence_excluded(report, &before.graph.scope)?
        {
            return Err(reject(
                "semantic report must be outside the evidence scope (for example dist/mutation.json)",
            ));
        }
        if self.workspace.exists(&self.root, report) {
            return Err(reject(format!(
                "report already exists: {report}; the gate must produce it"
            )));
        }
        let before_tree = self.tree.capture(&self.root, &before.graph.scope)?;
        let output = match self.test_runner.run_command_scoped(
            Some(&before.graph.run.id),
            None,
            &argv,
            &self.root,
            timeout,
        ) {
            Ok(output) => output,
            Err(gts_evidence::EvidenceError::TimedOut) => {
                return Err(reject("semantic gate timed out; nothing recorded"));
            }
            Err(error) => return Err(error.into()),
        };
        let after_tree = self.tree.capture(&self.root, &before.graph.scope)?;
        if after_tree.tree_sha256 != before_tree.tree_sha256 {
            return Err(reject(
                "semantic gate changed project files; nothing recorded",
            ));
        }
        let after = self.snapshot()?;
        if after.graph != before.graph {
            return Err(reject(
                "run declarations changed during semantic gate; nothing recorded",
            ));
        }
        if output.exit_code != 0 {
            return Err(reject(format!(
                "semantic gate exited {}; nothing recorded",
                output.exit_code
            )));
        }
        let bytes = self.workspace.read(&self.root, report)?;
        let parsed: SemanticReport = serde_json::from_slice(&bytes)
            .map_err(|error| reject(format!("invalid semantic report: {error}")))?;
        validate_semantic_report(&after.graph, &parsed, &self.root, self.workspace.as_ref())?;
        self.artifacts.put_bytes(&bytes)?;
        let provider = next_provider(&after.events, "SEM-")?;
        let output_sha256 = output.combined_sha256();
        let mut combined = output.stdout.clone();
        combined.extend_from_slice(&output.stderr);
        self.artifacts.put_bytes(&combined)?;
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Semantic,
            None,
            None,
            Some(&before_tree.tree_sha256),
            Some(report),
            "semantic run",
            report,
        )?;
        let event = self.append(
            actor,
            EventBody::Semantic {
                provider,
                kind: SemanticKind::Mutation,
                frs: parsed.frs,
                tree_sha256: before_tree.tree_sha256,
                report_sha256: gts_model::sha256_hex(&bytes),
                report: report.into(),
                strength: EvidenceStrength::Observed,
                run: Some(SemanticRun {
                    argv,
                    exit_code: output.exit_code,
                    output_sha256,
                    output_truncated: output.output_truncated,
                    at: self.clock.now(),
                    worker_receipt: output.worker_receipt.clone(),
                }),
                exemption: None,
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn semantic_review(
        &self,
        actor: &ActorIdentity,
        provider: &str,
        mutant: &str,
        disposition: SemanticDisposition,
        reason: &str,
        reviewed_by: &str,
    ) -> Result<Event, AppError> {
        self.semantic_review_with_capability(
            actor,
            None,
            provider,
            mutant,
            disposition,
            reason,
            reviewed_by,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn semantic_review_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        provider: &str,
        mutant: &str,
        disposition: SemanticDisposition,
        reason: &str,
        reviewed_by: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::SemanticReview)?;
        if reason.trim().is_empty() || reviewed_by.trim().is_empty() {
            return Err(reject("semantic review needs a reason and reviewer"));
        }
        if actor.session != reviewed_by {
            return Err(reject("reviewed-by must match the actor session"));
        }
        let snapshot = self.snapshot()?;
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let event = snapshot.events.events.iter().rev().find(|event| {
            matches!(&event.body, EventBody::Semantic { provider: id, .. } if id == provider)
        }).ok_or_else(|| reject(format!("unknown semantic provider {provider}")))?;
        let EventBody::Semantic {
            kind,
            tree_sha256,
            report_sha256,
            report,
            ..
        } = &event.body
        else {
            return Err(reject("provider is not semantic evidence"));
        };
        if *kind != SemanticKind::Mutation {
            return Err(reject("only mutation evidence can have survivor reviews"));
        }
        if *tree_sha256 != tree.tree_sha256 {
            return Err(reject(
                "semantic measurement is stale; record a new measurement first",
            ));
        }
        let bytes = self.workspace.read(&self.root, report)?;
        if gts_model::sha256_hex(&bytes) != *report_sha256 {
            return Err(reject("semantic report hash drifted"));
        }
        let parsed: SemanticReport = serde_json::from_slice(&bytes)
            .map_err(|error| reject(format!("invalid semantic report: {error}")))?;
        validate_semantic_report(
            &snapshot.graph,
            &parsed,
            &self.root,
            self.workspace.as_ref(),
        )?;
        let target = parsed
            .mutants
            .iter()
            .find(|item| item.mutant == mutant)
            .ok_or_else(|| reject(format!("unknown mutant {mutant} in {provider}")))?;
        match target.status.as_str() {
            "survived" => {}
            "killed" => {
                return Err(reject(format!(
                    "{mutant} was killed; no disposition is needed"
                )));
            }
            "no_tests" | "other" => {
                return Err(reject(format!("{mutant} cannot be reviewed away")));
            }
            _ => return Err(reject("mutant status is invalid")),
        }
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::SemanticReview,
            None,
            None,
            Some(&tree.tree_sha256),
            Some(provider),
            "semantic review",
            mutant,
        )?;
        let event = self.append(
            actor,
            EventBody::SemanticReviewed {
                provider: provider.into(),
                mutant: mutant.into(),
                tree_sha256: tree.tree_sha256,
                disposition,
                reason: reason.into(),
                reviewed_by: reviewed_by.into(),
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn semantic_exempt(
        &self,
        actor: &ActorIdentity,
        frs: Vec<String>,
        reason: &str,
        owner: &str,
    ) -> Result<Event, AppError> {
        self.semantic_exempt_with_capability(actor, None, frs, reason, owner)
    }

    pub fn semantic_exempt_with_capability(
        &self,
        actor: &ActorIdentity,
        token: Option<&str>,
        frs: Vec<String>,
        reason: &str,
        owner: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Semantic)?;
        let snapshot = self.snapshot()?;
        if !matches!(snapshot.graph.run.kind, RunKind::Docs | RunKind::Research) {
            return Err(reject("semantic exempt requires a docs or research run"));
        }
        if reason.trim().is_empty() || owner.trim().is_empty() || frs.is_empty() {
            return Err(reject("exemption needs requirements, reason, and owner"));
        }
        for fr in &frs {
            if snapshot.graph.requirement(fr).is_none() {
                return Err(reject(format!("unknown requirement {fr}")));
            }
        }
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let provider = next_provider(&snapshot.events, "SEM-")?;
        let report = serde_json::json!({ "frs": frs, "reason": reason, "owner": owner });
        let report_bytes = serde_json::to_vec(&report)?;
        self.artifacts.put_bytes(&report_bytes)?;
        let reservation = self.reserve_capability(
            actor,
            token,
            CapabilityKind::Semantic,
            None,
            None,
            Some(&tree.tree_sha256),
            Some(&provider),
            "semantic exempt",
            &provider,
        )?;
        let event = self.append(
            actor,
            EventBody::Semantic {
                provider,
                kind: SemanticKind::Exemption,
                frs: report["frs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|item| item.as_str().unwrap().to_string())
                    .collect(),
                tree_sha256: tree.tree_sha256,
                report_sha256: gts_model::sha256_hex(&report_bytes),
                report: String::new(),
                strength: EvidenceStrength::Attested,
                run: None,
                exemption: Some(gts_model::SemanticExemption {
                    reason: reason.into(),
                    owner: owner.into(),
                }),
            },
            true,
        )?;
        reservation.commit();
        Ok(event)
    }

    pub fn attest_snapshot(
        &self,
        actor: &ActorIdentity,
        node: &str,
        snapshot_path: &str,
        summary: &str,
    ) -> Result<SnapshotAttestationReport, AppError> {
        let challenge = self.attest_snapshot_challenge(actor, node, snapshot_path)?;
        self.attest_snapshot_with_capability(actor, node, snapshot_path, summary, &challenge.token)
    }

    pub fn attest_snapshot_challenge(
        &self,
        actor: &ActorIdentity,
        node: &str,
        snapshot_path: &str,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::AttestSnapshot)?;
        let snapshot = self.store.load()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if snapshot.graph.node(node).is_none() {
            return Err(reject(format!("unknown node {node}")));
        }
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let operation = format!("snapshot:{snapshot_path}");
        let scope = format!("node:{node}");
        let request = CapabilityRequest {
            kind: CapabilityKind::AttestSnapshot,
            run: snapshot.graph.run.id.clone(),
            node: Some(node.into()),
            round: workflow.rounds.get(node).copied(),
            tree_sha256: Some(tree.tree_sha256.clone()),
            subject: Some(node.into()),
            operation,
            scope,
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details: format!("attest external snapshot {snapshot_path} for {node}"),
            tree_sha256: tree.tree_sha256,
        })
    }

    pub fn attest_snapshot_with_capability(
        &self,
        actor: &ActorIdentity,
        node: &str,
        snapshot_path: &str,
        summary: &str,
        capability: &str,
    ) -> Result<SnapshotAttestationReport, AppError> {
        authorize(actor, Action::AttestSnapshot)?;
        if summary.trim().is_empty() {
            return Err(reject("snapshot attestation summary must not be empty"));
        }
        let snapshot = self.store.load()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if snapshot.graph.node(node).is_none() {
            return Err(reject(format!("unknown node {node}")));
        }
        let round = workflow.rounds.get(node).copied().unwrap_or(0);
        let bytes = self.workspace.read(&self.root, snapshot_path)?;
        let snapshot_sha256 = gts_proof::sha256_bytes(&bytes);
        self.artifacts.put_bytes(&bytes)?;
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let operation = format!("snapshot:{snapshot_path}");
        let scope = format!("node:{node}");
        let reservation = self.reserve_capability(
            actor,
            Some(capability),
            CapabilityKind::AttestSnapshot,
            Some(node),
            Some(round),
            Some(&tree.tree_sha256),
            Some(node),
            &operation,
            &scope,
        )?;
        let report = SnapshotAttestationReport {
            node: node.into(),
            round,
            subject_kind: EvidenceSubjectKind::ExternalSnapshot,
            snapshot_path: snapshot_path.into(),
            snapshot_sha256: snapshot_sha256.clone(),
            tree_sha256: tree.tree_sha256.clone(),
            summary: summary.into(),
        };
        self.append(
            actor,
            EventBody::SnapshotAttested {
                node: node.into(),
                round,
                subject_kind: EvidenceSubjectKind::ExternalSnapshot,
                snapshot_path: snapshot_path.into(),
                snapshot_sha256,
                tree_sha256: tree.tree_sha256,
                summary: summary.into(),
            },
            true,
        )?;
        reservation.commit();
        Ok(report)
    }
}

pub(super) fn ensure_red(
    snapshot: &Snapshot,
    test: &TestDecl,
    root: &Path,
    evidence: &dyn EvidencePort,
) -> Result<(), AppError> {
    let argv = argv_for(test)?;
    let current_file = test
        .file
        .as_ref()
        .map(|file| evidence.file_hash(root, file))
        .transpose()?;
    let red = snapshot
        .events
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.body {
            EventBody::RedObservation(data) if data.test == test.id => Some(data),
            _ => None,
        });
    match red {
        Some(data)
            if data.exit_code != 0 && data.argv == argv && data.file_sha256 == current_file =>
        {
            Ok(())
        }
        Some(_) => Err(reject(format!(
            "{} red evidence no longer matches its verifier or file",
            test.id
        ))),
        None => Err(reject(format!("{} has no red evidence", test.id))),
    }
}

fn next_provider(events: &EventLog, prefix: &str) -> Result<String, AppError> {
    let existing = events.events.iter().filter_map(|event| match &event.body {
        EventBody::Semantic { provider, .. } => Some(provider.clone()),
        _ => None,
    });
    Ok(gts_model::next_numeric_id(prefix, existing)?)
}

fn validate_semantic_report(
    graph: &RunGraph,
    report: &SemanticReport,
    root: &Path,
    workspace: &dyn WorkspacePort,
) -> Result<(), AppError> {
    if report.frs.is_empty() || report.mutants.is_empty() {
        return Err(reject("semantic report needs requirements and mutants"));
    }
    let known: BTreeSet<_> = graph
        .requirements
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    for fr in &report.frs {
        if !known.contains(fr.as_str()) {
            return Err(reject(format!("unknown requirement {fr}")));
        }
    }
    let mut mutant_ids = BTreeSet::new();
    for mutant in &report.mutants {
        if mutant.mutant.trim().is_empty() || !mutant_ids.insert(mutant.mutant.clone()) {
            return Err(reject("mutant ids must be non-empty and unique"));
        }
        if mutant.line == 0
            || !matches!(
                mutant.status.as_str(),
                "killed" | "survived" | "no_tests" | "other"
            )
        {
            return Err(reject("mutant line/status is invalid"));
        }
        let bytes = workspace.read(root, &mutant.file)?;
        let lines = String::from_utf8_lossy(&bytes).lines().count();
        if mutant.line > lines {
            return Err(reject(format!(
                "{}:{} does not exist",
                mutant.file, mutant.line
            )));
        }
    }
    Ok(())
}
