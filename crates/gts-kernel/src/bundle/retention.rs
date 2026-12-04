use crate::bundle_support::*;
use crate::*;

impl App {
    pub fn artifact_retention_plan(
        &self,
        bundles: &[BundleTrust],
    ) -> Result<ArtifactRetentionPlan, AppError> {
        let snapshot = self.snapshot()?;
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let archives = self.store.archive_bindings()?;
        let references = references_from_archives(&snapshot.events, &archives);
        let current_run = snapshot.graph.run.id.clone();
        let mut eligible_runs = BTreeSet::new();
        let mut eligible_bindings = BTreeMap::new();
        for trust in bundles {
            let verified =
                self.verify_bundle_with_public_key(&trust.bundle, Some(&trust.public_key))?;
            if !verified.ok {
                return Err(reject(format!(
                    "bundle verification failed: {}",
                    verified.problems.join("; ")
                )));
            }
            let run_id = verified
                .run_id
                .ok_or_else(|| reject("bundle manifest has no run id"))?;
            if run_id == current_run {
                return Err(reject(format!("bundle run {run_id} is not archived")));
            }
            let matching: Vec<_> = archives
                .iter()
                .filter(|binding| binding.run_id == run_id)
                .collect();
            if matching.is_empty() {
                return Err(reject(format!("bundle run {run_id} is not archived")));
            }
            let bundle_artifacts: BTreeSet<_> = verified.artifacts.iter().cloned().collect();
            for binding in matching {
                if verified.graph_sha256.as_deref() != Some(binding.run_sha256.as_str())
                    || verified.events_sha256.as_deref() != Some(binding.events_sha256.as_str())
                {
                    return Err(reject(format!(
                        "bundle does not match archived state for {run_id}"
                    )));
                }
                if !binding
                    .artifacts
                    .iter()
                    .all(|hash| bundle_artifacts.contains(hash))
                {
                    return Err(reject(format!(
                        "bundle does not cover archived artifacts for {run_id}"
                    )));
                }
                eligible_bindings.insert(run_id.clone(), (*binding).clone());
            }
            eligible_runs.insert(run_id);
        }

        let inventory = self.artifacts.inventory()?;
        let mut all_references = BTreeSet::new();
        for hashes in references.values() {
            all_references.extend(hashes.iter().cloned());
        }
        let mut candidates: BTreeSet<String> = inventory
            .hashes
            .iter()
            .filter(|hash| !all_references.contains(*hash))
            .cloned()
            .collect();
        for (run, hashes) in &references {
            if run == &current_run {
                continue;
            }
            for hash in hashes {
                if !inventory.hashes.contains(hash) {
                    continue;
                }
                let all_referencing_runs_eligible = references
                    .iter()
                    .filter(|(_, run_hashes)| run_hashes.contains(hash))
                    .all(|(referencing_run, _)| eligible_runs.contains(referencing_run));
                if all_referencing_runs_eligible {
                    candidates.insert(hash.clone());
                }
            }
        }
        let retained_current = references
            .get(&current_run)
            .into_iter()
            .flatten()
            .filter(|hash| inventory.hashes.contains(*hash))
            .cloned()
            .collect();
        let retained_archived = references
            .iter()
            .filter(|(run, _)| *run != &current_run)
            .flat_map(|(_, hashes)| hashes.iter())
            .filter(|hash| inventory.hashes.contains(*hash) && !candidates.contains(*hash))
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let candidate_bytes = candidates
            .iter()
            .map(|hash| {
                self.artifacts
                    .size(hash)
                    .map_err(|error| AppError::Io(format!("{hash}: {error}")))
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .sum();
        Ok(ArtifactRetentionPlan {
            tree_sha256: tree.tree_sha256,
            eligible_runs: eligible_runs.into_iter().collect(),
            archive_bindings: eligible_bindings.into_values().collect(),
            candidates: candidates.into_iter().collect(),
            retained_current,
            retained_archived,
            invalid_entries: inventory.invalid_entries,
            candidate_bytes,
        })
    }

    pub fn artifact_gc_challenge(
        &self,
        actor: &ActorIdentity,
        bundles: &[BundleTrust],
        reason: &str,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::PruneArtifacts)?;
        if reason.trim().is_empty() {
            return Err(reject("artifact GC requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let plan = self.artifact_retention_plan(bundles)?;
        let details = artifact_gc_details(&snapshot, &plan, reason);
        let request = CapabilityRequest {
            kind: CapabilityKind::ArtifactPrune,
            run: snapshot.graph.run.id.clone(),
            node: None,
            round: None,
            tree_sha256: Some(plan.tree_sha256.clone()),
            subject: Some(snapshot.graph.run.id.clone()),
            operation: "artifact-gc".into(),
            scope: details.clone(),
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details,
            tree_sha256: plan.tree_sha256,
        })
    }

    pub fn artifact_gc_apply(
        &self,
        actor: &ActorIdentity,
        bundles: &[BundleTrust],
        reason: &str,
    ) -> Result<ArtifactGcReport, AppError> {
        let challenge = self.artifact_gc_challenge(actor, bundles, reason)?;
        self.artifact_gc_apply_with_capability(
            actor,
            &challenge.token,
            &challenge.details,
            bundles,
            reason,
        )
    }

    pub fn artifact_gc_apply_with_capability(
        &self,
        actor: &ActorIdentity,
        token: &str,
        details: &str,
        bundles: &[BundleTrust],
        reason: &str,
    ) -> Result<ArtifactGcReport, AppError> {
        authorize(actor, Action::PruneArtifacts)?;
        if reason.trim().is_empty() {
            return Err(reject("artifact GC requires a reason"));
        }
        let snapshot = self.snapshot()?;
        if let Some(operation_id) = self.current_operation_id() {
            if let Some(event) = snapshot
                .events
                .events
                .iter()
                .find(|event| event.operation_id.as_deref() == Some(operation_id.as_str()))
            {
                return artifact_gc_replay_report(event, actor, reason);
            }
        }
        let plan = self.artifact_retention_plan(bundles)?;
        let expected = artifact_gc_details(&snapshot, &plan, reason);
        if details != expected {
            return Err(reject("artifact GC details do not match the current plan"));
        }
        let candidates: BTreeSet<String> = plan.candidates.iter().cloned().collect();
        let reservation = self.reserve_capability(
            actor,
            Some(token),
            CapabilityKind::ArtifactPrune,
            None,
            None,
            Some(&plan.tree_sha256),
            Some(&snapshot.graph.run.id),
            "artifact-gc",
            &expected,
        )?;
        let expected_state = snapshot.fingerprint()?;
        let receipt = self.store.commit_artifact_gc(
            gts_store::ArtifactGcRequest {
                graph: &snapshot.graph,
                expected: &expected_state,
                actor,
                operation_id: self.current_operation_id(),
                reason,
                candidates: &candidates,
            },
            Box::new(|archives, current| {
                for expected in &plan.archive_bindings {
                    let matching: Vec<_> = archives
                        .iter()
                        .filter(|binding| binding.run_id == expected.run_id)
                        .collect();
                    if matching.is_empty()
                        || matching.iter().any(|binding| {
                            binding.run_sha256 != expected.run_sha256
                                || binding.events_sha256 != expected.events_sha256
                                || binding.artifacts != expected.artifacts
                        })
                    {
                        return Err(format!("archive binding changed for {}", expected.run_id));
                    }
                }
                let references = references_from_archives(current, archives);
                Ok(references
                    .into_iter()
                    .filter(|(run, _)| !plan.eligible_runs.contains(run))
                    .flat_map(|(_, hashes)| hashes)
                    .collect())
            }),
        )?;
        reservation.commit();
        let event = receipt.event;
        let pruned = match &event.body {
            EventBody::ArtifactsPruned { hashes, .. } => hashes.clone(),
            _ => Vec::new(),
        };
        let trash_path = match &event.body {
            EventBody::ArtifactsPruned { trash_path, .. } => trash_path.clone(),
            _ => None,
        };
        let mut cleanup_warning = receipt.cleanup_warning;
        for hash in &pruned {
            if let Err(error) = self.artifacts.delete(hash) {
                let warning = format!("artifact {hash} was not physically deleted: {error}");
                cleanup_warning = Some(match cleanup_warning {
                    Some(existing) => format!("{existing}; {warning}"),
                    None => warning,
                });
            }
        }
        Ok(ArtifactGcReport {
            pruned,
            reason: reason.into(),
            event_seq: event.seq,
            trash_path,
            cleanup_warning,
        })
    }

    pub fn cleanup_artifact_trash(
        &self,
        actor: &ActorIdentity,
    ) -> Result<TrashCleanupReport, AppError> {
        authorize(actor, Action::PruneArtifacts)?;
        let _ = self.store.load()?;
        let mut removed = Vec::new();
        for rel in list_artifact_trash(&self.root) {
            let abs = self.root.join(&rel);
            let metadata = std::fs::symlink_metadata(&abs)
                .map_err(|err| AppError::Io(format!("trash metadata {rel}: {err}")))?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(reject(format!("{rel} is not a plain trash directory")));
            }
            std::fs::remove_dir_all(&abs)
                .map_err(|err| AppError::Io(format!("remove trash {rel}: {err}")))?;
            removed.push(rel);
        }
        Ok(TrashCleanupReport { removed })
    }
}

pub(crate) fn artifact_gc_replay_report(
    event: &Event,
    actor: &ActorIdentity,
    reason: &str,
) -> Result<ArtifactGcReport, AppError> {
    let EventBody::ArtifactsPruned {
        hashes,
        reason: recorded,
        trash_path,
    } = &event.body
    else {
        return Err(reject("artifact GC operation payload mismatch"));
    };
    if &event.actor != actor || recorded != reason {
        return Err(reject("artifact GC operation payload mismatch"));
    }
    let cleanup_warning = trash_path
        .as_ref()
        .filter(|path| Path::new(path).exists())
        .map(|path| format!("trash retained: {path}"));
    Ok(ArtifactGcReport {
        pruned: hashes.clone(),
        reason: recorded.clone(),
        event_seq: event.seq,
        trash_path: trash_path.clone(),
        cleanup_warning,
    })
}
