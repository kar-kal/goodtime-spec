//! Two-phase Effect Proxy: prepare immutable effect plans and execute only after exact gate approval.

use super::*;

impl App {
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_effect(
        &self,
        actor: &ActorIdentity,
        node: &str,
        command: Vec<String>,
        rollback_hint: &str,
        timeout_secs: u64,
    ) -> Result<EffectPlanReport, AppError> {
        authorize(actor, Action::PrepareEffect)?;
        if command.is_empty() || command[0].trim().is_empty() {
            return Err(reject("effect command must not be empty"));
        }
        if rollback_hint.trim().is_empty() {
            return Err(reject("effect rollback hint must not be empty"));
        }
        if timeout_secs == 0 {
            return Err(reject("effect timeout_secs must be positive"));
        }
        let snapshot = self.store.load()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if snapshot.graph.node(node).is_none() {
            return Err(reject(format!("unknown node {node}")));
        }
        let count = snapshot
            .events
            .events
            .iter()
            .filter(|event| matches!(&event.body, EventBody::EffectPrepared { .. }))
            .count();
        let id = format!("EFF-{:03}", count + 1);
        let effect_sha256 = effect_digest(node, &command, rollback_hint, timeout_secs)?;
        self.append(
            actor,
            EventBody::EffectPrepared {
                id: id.clone(),
                node: node.into(),
                command: command.clone(),
                effect_sha256: effect_sha256.clone(),
                rollback_hint: rollback_hint.into(),
                timeout_secs: Some(timeout_secs),
            },
            true,
        )?;
        Ok(EffectPlanReport {
            id,
            node: node.into(),
            command,
            effect_sha256,
            rollback_hint: rollback_hint.into(),
            timeout_secs,
        })
    }

    pub fn execute_effect(
        &self,
        actor: &ActorIdentity,
        effect_id: &str,
        expected_effect_sha256: &str,
        gate: &str,
    ) -> Result<EffectExecutionReport, AppError> {
        let challenge =
            self.execute_effect_challenge(actor, effect_id, expected_effect_sha256, gate)?;
        self.execute_effect_with_capability(
            actor,
            effect_id,
            expected_effect_sha256,
            gate,
            &challenge.token,
        )
    }

    pub fn execute_effect_challenge(
        &self,
        actor: &ActorIdentity,
        effect_id: &str,
        expected_effect_sha256: &str,
        gate: &str,
    ) -> Result<LifecycleChallenge, AppError> {
        authorize(actor, Action::ExecuteEffect)?;
        let snapshot = self.store.load()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let (node, _, _, _) =
            validate_effect_execution(&snapshot, effect_id, expected_effect_sha256, gate)?;

        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let operation = format!("effect:{effect_id}:{expected_effect_sha256}:{gate}");
        let scope = format!("node:{node}");
        let request = CapabilityRequest {
            kind: CapabilityKind::ExecuteEffect,
            run: snapshot.graph.run.id.clone(),
            node: Some(node.clone()),
            round: workflow.rounds.get(&node).copied(),
            tree_sha256: Some(tree.tree_sha256.clone()),
            subject: Some(effect_id.into()),
            operation,
            scope,
        };
        let token = self.capabilities.issue(actor.clone(), request)?;
        Ok(LifecycleChallenge {
            token,
            details: format!("execute prepared effect {effect_id} under gate {gate}"),
            tree_sha256: tree.tree_sha256,
        })
    }

    pub fn execute_effect_with_capability(
        &self,
        actor: &ActorIdentity,
        effect_id: &str,
        expected_effect_sha256: &str,
        gate: &str,
        capability: &str,
    ) -> Result<EffectExecutionReport, AppError> {
        authorize(actor, Action::ExecuteEffect)?;
        let snapshot = self.store.load()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let (node, command, effect_sha256, timeout_secs) =
            validate_effect_execution(&snapshot, effect_id, expected_effect_sha256, gate)?;
        let tree = self.tree.capture(&self.root, &snapshot.graph.scope)?;
        let operation = format!("effect:{effect_id}:{expected_effect_sha256}:{gate}");
        let scope = format!("node:{node}");
        let reservation = self.reserve_capability(
            actor,
            Some(capability),
            CapabilityKind::ExecuteEffect,
            Some(&node),
            workflow.rounds.get(&node).copied(),
            Some(&tree.tree_sha256),
            Some(effect_id),
            &operation,
            &scope,
        )?;
        let output = self.test_runner.run_command_scoped(
            Some(&snapshot.graph.run.id),
            Some(&node),
            &command,
            &self.root,
            std::time::Duration::from_secs(timeout_secs),
        )?;
        let exit_code = output.exit_code;
        let output_sha256 = output.combined_sha256();
        let report = EffectExecutionReport {
            id: effect_id.into(),
            node: node.clone(),
            effect_sha256: effect_sha256.clone(),
            gate: gate.into(),
            exit_code,
            output_sha256: output_sha256.clone(),
        };
        self.append(
            actor,
            EventBody::EffectExecuted {
                id: effect_id.into(),
                node,
                effect_sha256,
                gate: gate.into(),
                exit_code,
                output_sha256,
                worker_receipt: output.worker_receipt,
            },
            true,
        )?;
        reservation.commit();
        Ok(report)
    }
}

fn validate_effect_execution(
    snapshot: &Snapshot,
    effect_id: &str,
    expected_effect_sha256: &str,
    gate: &str,
) -> Result<(String, Vec<String>, String, u64), AppError> {
    let prepared = snapshot
        .events
        .events
        .iter()
        .find_map(|event| match &event.body {
            EventBody::EffectPrepared {
                id,
                node,
                command,
                effect_sha256,
                timeout_secs,
                ..
            } if id == effect_id => Some((
                node.clone(),
                command.clone(),
                effect_sha256.clone(),
                (*timeout_secs).unwrap_or(gts_model::DEFAULT_EFFECT_TIMEOUT_SECS),
            )),
            _ => None,
        })
        .ok_or_else(|| reject(format!("unknown prepared effect {effect_id}")))?;
    if prepared.2 != expected_effect_sha256 {
        return Err(reject(format!(
            "effect digest mismatch for {effect_id}; refusing modified plan"
        )));
    }
    let already_executed = snapshot.events.events.iter().any(
        |event| matches!(&event.body, EventBody::EffectExecuted { id, .. } if id == effect_id),
    );
    if already_executed {
        return Err(reject(format!(
            "effect {effect_id} has already been executed"
        )));
    }
    let gate_declaration = snapshot
        .graph
        .gates
        .iter()
        .find(|g| g.id == gate)
        .ok_or_else(|| reject(format!("unknown gate {gate}")))?;
    if gate_declaration.node != prepared.0 {
        return Err(reject(format!(
            "gate {gate} is bound to node {} but effect {effect_id} targets node {}",
            gate_declaration.node, prepared.0
        )));
    }
    let gate_approved = snapshot.events.events.iter().any(|event| {
        matches!(&event.body, EventBody::Approved { gate: approved, .. } if approved == gate)
    });
    if !gate_approved {
        return Err(reject(format!("gate {gate} is not approved")));
    }
    Ok(prepared)
}

fn effect_digest(
    node: &str,
    command: &[String],
    rollback_hint: &str,
    timeout_secs: u64,
) -> Result<String, AppError> {
    let bytes = serde_json::to_vec(&(node, command, rollback_hint, timeout_secs))?;
    Ok(gts_proof::sha256_bytes(&bytes))
}
