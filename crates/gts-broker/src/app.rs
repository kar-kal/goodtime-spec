use super::*;
use crate::args::*;

impl Broker {
    pub(crate) fn app_invoke(&mut self, id: u64, params: Value) -> Response {
        if let Err(response) = self.require(id, CAP_APP_COMMANDS) {
            return *response;
        }
        let params: AppInvokeParams = match serde_json::from_value(params) {
            Ok(params) => params,
            Err(error) => {
                return Response::error(id, -32602, format!("invalid app invocation: {error}"));
            }
        };
        if let Err(error) = params.actor.validate() {
            return Self::app_error(id, error.into());
        }
        if let Err(response) = self.authorize_invocation(id, &params) {
            return *response;
        }
        if matches!(params.command.as_str(), "red" | "observe" | "semantic.run") {
            if let Err(response) = self.require(id, CAP_APP_EVIDENCE) {
                return *response;
            }
        }
        if matches!(params.command.as_str(), "worker.enroll" | "worker.revoke") {
            if let Err(response) = self.require(id, CAP_HOST_WORKERS) {
                return *response;
            }
        }
        if matches!(
            params.command.as_str(),
            "worktree.allocate" | "worktree.sync" | "worktree.reconcile"
        ) {
            if let Err(response) = self.require(id, CAP_HOST_WORKTREE) {
                return *response;
            }
        }
        if params.command == "effect.execute"
            && params
                .args
                .get("sandbox_delegated")
                .and_then(Value::as_bool)
                == Some(true)
        {
            if let Err(response) = self.require(id, CAP_HOST_SANDBOX) {
                return *response;
            }
        }
        if params.command == "snapshot"
            && params
                .args
                .get("collector_delegated")
                .and_then(Value::as_bool)
                == Some(true)
        {
            if let Err(response) = self.require(id, CAP_HOST_COLLECTOR) {
                return *response;
            }
        }
        self.app.set_operation_id(params.operation_id.clone());
        let result = self.invoke_app(&params.actor, &params.command, params.args);
        self.app.set_operation_id(None);
        if result.is_ok()
            && matches!(params.actor.role, ActorRole::Object | ActorRole::Review)
            && matches!(params.command.as_str(), "produce" | "review")
        {
            self.sessions.remove(&params.actor.session);
        }
        match result {
            Ok(value) => Response::ok(id, value),
            Err(error) => Self::app_error(id, error),
        }
    }

    pub(crate) fn authorize_invocation(
        &self,
        id: u64,
        params: &AppInvokeParams,
    ) -> Result<(), Box<Response>> {
        if matches!(
            params.command.as_str(),
            "init" | "cycle.renew" | "cycle.renewal.challenge"
        ) && !matches!(params.actor.role, ActorRole::Meta | ActorRole::Operator)
        {
            return Err(Box::new(Response::error(
                id,
                -32000,
                "only meta or operator can initialize or renew",
            )));
        }
        let role = params.actor.role;
        if matches!(role, ActorRole::Object | ActorRole::Review) {
            let binding = self.sessions.get(&params.actor.session).ok_or_else(|| {
                Box::new(Response::error(
                    id,
                    -32000,
                    "actor session is not bound to this broker",
                ))
            })?;
            if binding.role != role {
                return Err(Box::new(Response::error(
                    id,
                    -32000,
                    "actor role does not match session binding",
                )));
            }
            let state = self
                .app
                .session_wait(&params.actor.session)
                .map_err(|error| Box::new(Self::app_error(id, error)))?;
            if state.status != gts_workflow::SessionStatus::Active
                || state.node != binding.node
                || state.round != binding.round
                || state.parent != binding.parent
            {
                return Err(Box::new(Response::error(
                    id,
                    -32000,
                    "actor session is not actively bound to this broker",
                )));
            }
            let node_command = matches!(
                params.command.as_str(),
                "start" | "produce" | "retry" | "review"
            );
            if node_command {
                let node = params
                    .args
                    .get("node")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        Box::new(Response::error(
                            id,
                            -32602,
                            "node must be a non-empty string",
                        ))
                    })?;
                if node.is_empty() || node != binding.node {
                    return Err(Box::new(Response::error(
                        id,
                        -32000,
                        "node does not match the actor session binding",
                    )));
                }
                if params.command == "review" && binding.role != ActorRole::Review {
                    return Err(Box::new(Response::error(
                        id,
                        -32000,
                        "only review sessions can review",
                    )));
                }
                if matches!(params.command.as_str(), "start" | "produce" | "retry")
                    && binding.role != ActorRole::Object
                {
                    return Err(Box::new(Response::error(
                        id,
                        -32000,
                        "only object sessions can produce work",
                    )));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn invoke_app(
        &self,
        actor: &gts_model::ActorIdentity,
        command: &str,
        args: Value,
    ) -> Result<Value, gts_kernel::AppError> {
        let value = match command {
            "init" => {
                let graph = self.app.init(
                    &arg_str(&args, "name")?,
                    parse_kind(&arg_str(&args, "kind")?)?,
                    parse_profile(&arg_str(&args, "profile")?)?,
                )?;
                serde_json::to_value(graph)?
            }
            "cycle.renewal.challenge" => {
                let challenge = self.app.cycle_renewal_challenge(
                    actor,
                    &arg_str(&args, "name")?,
                    parse_kind(&arg_str_or(&args, "kind", "code")?)?,
                    parse_profile(&arg_str_or(&args, "profile", "standard")?)?,
                )?;
                serde_json::to_value(challenge)?
            }
            "cycle.renew" => {
                let graph = self.app.cycle_renew_with_capability(
                    actor,
                    &arg_str(&args, "capability")?,
                    &arg_str(&args, "details")?,
                    &arg_str(&args, "name")?,
                    parse_kind(&arg_str_or(&args, "kind", "code")?)?,
                    parse_profile(&arg_str_or(&args, "profile", "standard")?)?,
                )?;
                serde_json::to_value(graph)?
            }
            "requirement.add" => serde_json::to_value(self.app.add_requirement(
                actor,
                &arg_str(&args, "text")?,
                &arg_str_or(&args, "priority", "P1")?,
            )?)?,
            "requirement.clarify" => serde_json::to_value(self.app.clarify_requirement(
                actor,
                &arg_str(&args, "id")?,
                &arg_str(&args, "question")?,
                &arg_str(&args, "answer")?,
            )?)?,
            "scenario.add" => serde_json::to_value(self.app.add_scenario(
                actor,
                &arg_str(&args, "requirement")?,
                &arg_str(&args, "given")?,
                &arg_str(&args, "when")?,
                &arg_str(&args, "then")?,
            )?)?,
            "node.add" => serde_json::to_value(self.app.add_node(
                actor,
                &arg_str(&args, "text")?,
                arg_list(&args, "implements")?,
                arg_opt_str(&args, "artifact")?,
                arg_list_or_empty(&args, "depends_on")?,
            )?)?,
            "test.add" => serde_json::to_value(self.app.add_test(
                actor,
                gts_kernel::NewTest {
                    text: arg_str(&args, "text")?,
                    node: arg_opt_str(&args, "node")?,
                    verifies: arg_list(&args, "verifies")?,
                    scenarios: arg_list_or_empty(&args, "scenarios")?,
                    runner: parse_runner(&arg_str(&args, "runner")?)?,
                    file: arg_opt_str(&args, "file")?,
                    selector: arg_opt_str(&args, "selector")?,
                    external: arg_bool_or(&args, "external", false)?,
                    custom_argv: arg_list_or_empty(&args, "custom_argv")?,
                    timeout_secs: arg_u64_or(
                        &args,
                        "timeout_secs",
                        gts_model::DEFAULT_TEST_TIMEOUT_SECS,
                    )?,
                },
            )?)?,
            "gate.add" => serde_json::to_value(self.app.add_gate(
                actor,
                &arg_str(&args, "node")?,
                &arg_str(&args, "operation")?,
                &arg_str(&args, "scope")?,
            )?)?,
            "delivery.set" => {
                self.app.set_delivery(
                    actor,
                    gts_model::DeliveryDefinition {
                        final_artifacts: arg_list_or_empty(&args, "final_artifacts")?,
                        global_acceptance: arg_list_or_empty(&args, "global_acceptance")?,
                        non_goals: arg_list_or_empty(&args, "non_goals")?,
                        constraints: arg_list_or_empty(&args, "constraints")?,
                        reversibility: arg_list_or_empty(&args, "reversibility")?,
                    },
                )?;
                json!({"delivery": "updated"})
            }
            "lease.rotate" => serde_json::to_value(self.app.rotate_authority_key(actor)?)?,
            "worker.enroll" => {
                let (grant, event) = self.app.enroll_worker(
                    actor,
                    gts_kernel::WorkerGrantRequest {
                        principal: arg_str(&args, "principal")?,
                        worker_public_key: arg_str(&args, "worker_public_key")?,
                        actions: arg_list(&args, "actions")?,
                        run_id: arg_opt_str(&args, "run_id")?,
                        node: arg_opt_str(&args, "node")?,
                        ttl_seconds: arg_u64_or(&args, "ttl_seconds", 3600)? as i64,
                    },
                )?;
                json!({"grant": grant, "event": event})
            }
            "worker.revoke" => serde_json::to_value(self.app.revoke_worker(
                actor,
                &arg_str(&args, "grant_id")?,
                &arg_str(&args, "reason")?,
            )?)?,
            "workers" => serde_json::to_value(self.app.worker_registry()?)?,
            "audit" => serde_json::to_value(self.app.audit_report()?)?,
            "lease.revoke" => serde_json::to_value(self.app.revoke_work_lease(
                actor,
                &arg_json::<gts_kernel::WorkLease>(&args, "lease")?,
                &arg_str(&args, "reason")?,
            )?)?,
            "lease.issue" => serde_json::to_value(self.app.issue_work_lease(
                actor,
                gts_kernel::WorkLeaseRequest {
                    node: arg_str(&args, "node")?,
                    worker: arg_str(&args, "worker")?,
                    worker_session: arg_str(&args, "worker_session")?,
                    worker_public_key: arg_str(&args, "worker_key")?,
                    actions: arg_list_or_empty(&args, "actions")?,
                    ttl_seconds: arg_u64_or(&args, "ttl_seconds", 3600)? as i64,
                },
            )?)?,
            "start" => {
                let node = arg_str(&args, "node")?;
                match (
                    arg_opt_json::<gts_kernel::WorkLease>(&args, "lease")?,
                    arg_opt_json::<gts_kernel::WorkLeaseUse>(&args, "lease_use")?,
                ) {
                    (Some(lease), Some(proof)) => {
                        serde_json::to_value(self.app.start_with_lease(
                            actor,
                            &node,
                            gts_kernel::WorkLeaseExecution { lease, proof },
                        )?)?
                    }
                    (None, None) => serde_json::to_value(self.app.start(actor, &node)?)?,
                    _ => {
                        return Err(gts_kernel::AppError::Rejected(
                            "lease and lease_use must be supplied together".into(),
                        ));
                    }
                }
            }
            "produce" => serde_json::to_value(self.app.produce(actor, &arg_str(&args, "node")?)?)?,
            "retry" => serde_json::to_value(self.app.retry(actor, &arg_str(&args, "node")?)?)?,
            "review" => {
                let node = arg_str(&args, "node")?;
                let verdict = parse_verdict(&arg_str_or(&args, "verdict", "pass")?)?;
                let report = arg_str(&args, "report")?;
                match arg_opt_str(&args, "report_sha256")? {
                    Some(expected) => serde_json::to_value(
                        self.app
                            .review_attested(actor, &node, verdict, &report, &expected)?,
                    )?,
                    None => serde_json::to_value(self.app.review(actor, &node, verdict, &report)?)?,
                }
            }
            "red" => {
                let (event, data) = self.app.red(actor, &arg_str(&args, "test")?)?;
                json!({"event": event, "observation": data})
            }
            "observe" => {
                let (event, data) = self.app.observe(actor, &arg_str(&args, "test")?)?;
                json!({"event": event, "observation": data})
            }
            "semantic.record" => serde_json::to_value(
                self.app
                    .semantic_record(actor, &arg_str(&args, "report")?)?,
            )?,
            "semantic.run" => serde_json::to_value(self.app.semantic_run(
                actor,
                arg_list(&args, "argv")?,
                &arg_str(&args, "report")?,
                std::time::Duration::from_secs(arg_u64_or(&args, "timeout", 600)?),
            )?)?,
            "semantic.review" => serde_json::to_value(self.app.semantic_review(
                actor,
                &arg_str(&args, "provider")?,
                &arg_str(&args, "mutant")?,
                parse_disposition(&arg_str(&args, "disposition")?)?,
                &arg_str(&args, "reason")?,
                &arg_str(&args, "reviewed_by")?,
            )?)?,
            "semantic.exempt" => serde_json::to_value(self.app.semantic_exempt(
                actor,
                arg_list(&args, "frs")?,
                &arg_str(&args, "reason")?,
                &arg_str(&args, "owner")?,
            )?)?,
            "deliver" => serde_json::to_value(self.app.deliver(actor)?)?,
            "status" => serde_json::to_value(self.app.status()?)?,
            "report" => serde_json::to_value(self.app.report()?)?,
            "report.proof" => serde_json::to_value(self.app.proof_report()?)?,
            "next" => serde_json::to_value(self.app.next()?)?,
            "check" => serde_json::to_value(self.app.check()?)?,
            "doctor" => serde_json::to_value(self.app.doctor()?)?,
            "federate" => serde_json::to_value(self.app.federate_bundle(
                actor,
                &arg_str(&args, "node")?,
                std::path::Path::new(&arg_str(&args, "bundle")?),
                std::path::Path::new(&arg_str(&args, "public_key")?),
            )?)?,
            "snapshot" => serde_json::to_value(self.app.attest_snapshot(
                actor,
                &arg_str(&args, "node")?,
                &arg_str(&args, "file")?,
                &arg_str(&args, "summary")?,
            )?)?,
            "effect.prepare" => serde_json::to_value(self.app.prepare_effect(
                actor,
                &arg_str(&args, "node")?,
                arg_list(&args, "argv")?,
                &arg_str(&args, "rollback")?,
                arg_u64_or(
                    &args,
                    "timeout_secs",
                    gts_model::DEFAULT_EFFECT_TIMEOUT_SECS,
                )?,
            )?)?,
            "effect.execute" => serde_json::to_value(self.app.execute_effect(
                actor,
                &arg_str(&args, "id")?,
                &arg_str(&args, "digest")?,
                &arg_str(&args, "gate")?,
            )?)?,
            "worktree.allocate" => serde_json::to_value(self.app.allocate_worktree(
                actor,
                &arg_str(&args, "node")?,
                &arg_str(&args, "session")?,
            )?)?,
            "worktree.sync" => serde_json::to_value(self.app.sync_worktree(
                actor,
                &arg_str(&args, "node")?,
                &arg_str(&args, "session")?,
            )?)?,
            "worktree.reconcile" => {
                let strategy = match args.get("strategy").and_then(Value::as_str) {
                    Some(raw) => gts_kernel::WorktreeConflictStrategy::parse(raw)?,
                    None => gts_kernel::WorktreeConflictStrategy::Manual,
                };
                serde_json::to_value(self.app.reconcile_worktree_with_strategy(
                    actor,
                    &arg_str(&args, "node")?,
                    &arg_str(&args, "session")?,
                    strategy,
                )?)?
            }
            _ => {
                return Err(gts_kernel::AppError::Rejected(format!(
                    "unsupported app command: {command}"
                )));
            }
        };
        Ok(value)
    }

    pub(crate) fn app_error(id: u64, error: gts_kernel::AppError) -> Response {
        Response::error(id, -32000, error.to_string())
    }
}
