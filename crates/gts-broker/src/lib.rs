//! Long-lived broker between the application core and a local host plugin.

use gts_capability::CapabilityKind;
use gts_host_protocol::{
    AppInvokeParams, ApprovalApproveParams, ApprovalChallengeParams, CancelParams,
    CapabilityIssueParams, CapabilityRevokeParams, InitializeParams, NotifyParams,
    PROTOCOL_VERSION, Request, Response, SpawnParams, WaitParams,
};
use gts_kernel::{App, ApprovalChallenge};
use gts_model::ActorRole;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const CAP_HOST_SESSIONS: &str = "host.sessions";
pub const CAP_HOST_NOTIFICATIONS: &str = "host.notifications";
pub const CAP_HOST_APPROVALS: &str = "host.approvals";
pub const CAP_HOST_WORKTREE: &str = "host.worktree";
pub const CAP_HOST_CAPABILITIES: &str = "host.capabilities";
pub const CAP_HOST_WORKERS: &str = "host.workers";
pub const CAP_HOST_SANDBOX: &str = "host.sandbox";
pub const CAP_HOST_COLLECTOR: &str = "host.collector";
pub const CAP_APP_COMMANDS: &str = "app.commands";
pub const CAP_APP_EVIDENCE: &str = "app.evidence";

#[derive(Debug, Clone)]
struct SessionBinding {
    role: ActorRole,
    node: String,
    round: u32,
    parent: String,
}

pub struct Broker {
    app: App,
    initialized: bool,
    capabilities: BTreeSet<String>,
    sessions: BTreeMap<String, SessionBinding>,
    operations: BTreeMap<String, (String, Value, Response)>,
    last_request_id: u64,
}

impl Broker {
    pub fn new(app: App) -> Self {
        Self {
            app,
            initialized: false,
            capabilities: BTreeSet::new(),
            sessions: BTreeMap::new(),
            operations: BTreeMap::new(),
            last_request_id: 0,
        }
    }

    pub fn handle(&mut self, request: Request) -> Response {
        if request.jsonrpc != "2.0" {
            return Response::error(request.id, -32600, "jsonrpc must be 2.0");
        }
        if request.id <= self.last_request_id {
            return Response::error(request.id, -32600, "request id must increase");
        }
        self.last_request_id = request.id;
        if request.method == "initialize" {
            return self.initialize(request);
        }
        if !self.initialized {
            return Response::error(request.id, -32002, "broker is not initialized");
        }
        let operation_id = request
            .params
            .get("operation_id")
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(id) = &operation_id {
            if let Some((method, params, response)) = self.operations.get(id) {
                if method != &request.method || params != &request.params {
                    return Response::error(
                        request.id,
                        -32004,
                        "operation id was used for a different payload",
                    );
                }
                let mut replay = response.clone();
                replay.id = request.id;
                return replay;
            }
        }
        let method = request.method.clone();
        let params = request.params.clone();
        let response = match method.as_str() {
            "spawn" => self.spawn(request.id, params.clone()),
            "wait" => self.wait(request.id, params.clone()),
            "cancel" => self.cancel(request.id, params.clone()),
            "notify" => self.notify(request.id, params.clone()),
            "approval.challenge" => self.approval_challenge(request.id, params.clone()),
            "approval.approve" => self.approval_approve(request.id, params.clone()),
            "capability.issue" => self.capability_issue(request.id, params.clone()),
            "capability.revoke" => self.capability_revoke(request.id, params.clone()),
            "app.invoke" => self.app_invoke(request.id, params.clone()),
            _ => Response::error(request.id, -32601, format!("unsupported method: {method}")),
        };
        if let Some(id) = operation_id {
            if response.error.is_none() {
                self.operations
                    .insert(id, (method, params, response.clone()));
            }
        }
        response
    }

    fn initialize(&mut self, request: Request) -> Response {
        let params: InitializeParams = match serde_json::from_value(request.params) {
            Ok(params) => params,
            Err(error) => {
                return Response::error(
                    request.id,
                    -32602,
                    format!("invalid initialize params: {error}"),
                );
            }
        };
        if params.protocol != PROTOCOL_VERSION {
            return Response::error(
                request.id,
                -32001,
                format!("unsupported protocol: {}", params.protocol),
            );
        }
        self.initialized = true;
        self.capabilities = params.capabilities.into_iter().collect();
        Response::ok(
            request.id,
            json!({
                "protocol": PROTOCOL_VERSION,
                "capabilities": [
                    CAP_HOST_SESSIONS,
                    CAP_HOST_NOTIFICATIONS,
                    CAP_HOST_APPROVALS,
                    CAP_HOST_WORKTREE,
                    CAP_HOST_CAPABILITIES,
                    CAP_HOST_WORKERS,
                    CAP_HOST_SANDBOX,
                    CAP_HOST_COLLECTOR,
                    CAP_APP_COMMANDS,
                    CAP_APP_EVIDENCE
                ],
            }),
        )
    }

    fn require(&self, id: u64, capability: &str) -> Result<(), Box<Response>> {
        if self.capabilities.contains(capability) {
            Ok(())
        } else {
            Err(Box::new(Response::error(
                id,
                -32003,
                format!("plugin lacks capability: {capability}"),
            )))
        }
    }

    fn spawn(&mut self, id: u64, params: Value) -> Response {
        if let Err(response) = self.require(id, CAP_HOST_SESSIONS) {
            return *response;
        }
        let params: SpawnParams = match serde_json::from_value(params) {
            Ok(params) => params,
            Err(error) => {
                return Response::error(id, -32602, format!("invalid spawn params: {error}"));
            }
        };
        if params
            .worktree
            .as_deref()
            .is_some_and(|worktree| !worktree.trim().is_empty())
        {
            if let Err(response) = self.require(id, CAP_HOST_WORKTREE) {
                return *response;
            }
        }
        let role = params.role.unwrap_or(ActorRole::Object);
        match self.app.spawn_session_for_role(
            &params.actor,
            role,
            &params.node,
            &params.session,
            &params.parent,
        ) {
            Ok(_) => match self.app.session_wait(&params.session) {
                Ok(state) => {
                    self.sessions.insert(
                        params.session.clone(),
                        SessionBinding {
                            role,
                            node: state.node.clone(),
                            round: state.round,
                            parent: state.parent.clone(),
                        },
                    );
                    Response::ok(
                        id,
                        json!({
                            "session": params.session,
                            "node": state.node,
                            "round": state.round,
                            "parent": state.parent,
                            "status": state.status,
                        }),
                    )
                }
                Err(error) => Self::app_error(id, error),
            },
            Err(error) => Self::app_error(id, error),
        }
    }

    fn wait(&self, id: u64, params: Value) -> Response {
        if let Err(response) = self.require(id, CAP_HOST_SESSIONS) {
            return *response;
        }
        let params: WaitParams = match serde_json::from_value(params) {
            Ok(params) => params,
            Err(error) => {
                return Response::error(id, -32602, format!("invalid wait params: {error}"));
            }
        };
        match self.app.session_wait(&params.session) {
            Ok(state) => Response::ok(
                id,
                json!({
                    "session": params.session,
                    "node": state.node,
                    "round": state.round,
                    "parent": state.parent,
                    "status": state.status,
                }),
            ),
            Err(error) => Self::app_error(id, error),
        }
    }

    fn cancel(&mut self, id: u64, params: Value) -> Response {
        if let Err(response) = self.require(id, CAP_HOST_SESSIONS) {
            return *response;
        }
        let params: CancelParams = match serde_json::from_value(params) {
            Ok(params) => params,
            Err(error) => {
                return Response::error(id, -32602, format!("invalid cancel params: {error}"));
            }
        };
        let Some(binding) = self.sessions.get(&params.session) else {
            return Response::error(id, -32000, "session is not bound to this broker");
        };
        if binding.parent != params.actor.session {
            return Response::error(id, -32000, "only the parent session can cancel this child");
        }
        match self
            .app
            .cancel_session(&params.actor, &params.session, &params.reason)
        {
            Ok(_) => {
                self.sessions.remove(&params.session);
                Response::ok(
                    id,
                    json!({"session": params.session, "status": "cancelled"}),
                )
            }
            Err(error) => Self::app_error(id, error),
        }
    }

    fn notify(&mut self, _id: u64, params: Value) -> Response {
        if let Err(response) = self.require(_id, CAP_HOST_NOTIFICATIONS) {
            return *response;
        }
        let params: NotifyParams = match serde_json::from_value(params) {
            Ok(params) => params,
            Err(error) => {
                return Response::error(_id, -32602, format!("invalid notify params: {error}"));
            }
        };
        if params.message.trim().is_empty() {
            return Response::error(_id, -32602, "message must not be empty");
        }
        Response::ok(_id, json!({"delivered": true}))
    }

    fn approval_challenge(&mut self, id: u64, params: Value) -> Response {
        if let Err(response) = self.require(id, CAP_HOST_APPROVALS) {
            return *response;
        }
        let params: ApprovalChallengeParams = match serde_json::from_value(params) {
            Ok(params) => params,
            Err(error) => {
                return Response::error(id, -32602, format!("invalid approval params: {error}"));
            }
        };
        match self.app.approval_challenge(&params.actor, &params.gate) {
            Ok(challenge) => Response::ok(id, challenge_json(challenge)),
            Err(error) => Self::app_error(id, error),
        }
    }

    fn approval_approve(&mut self, id: u64, params: Value) -> Response {
        if let Err(response) = self.require(id, CAP_HOST_APPROVALS) {
            return *response;
        }
        let params: ApprovalApproveParams = match serde_json::from_value(params) {
            Ok(params) => params,
            Err(error) => {
                return Response::error(id, -32602, format!("invalid approval params: {error}"));
            }
        };
        match self.app.approve_with_capability(
            &params.actor,
            Some(&params.token),
            &params.details,
            &params.gate,
            &params.approved_by,
        ) {
            Ok(_) => Response::ok(id, json!({"gate": params.gate, "approved": true})),
            Err(error) => Self::app_error(id, error),
        }
    }

    fn capability_issue(&mut self, id: u64, params: Value) -> Response {
        if let Err(response) = self.require(id, CAP_HOST_CAPABILITIES) {
            return *response;
        }
        let params: CapabilityIssueParams = match serde_json::from_value(params) {
            Ok(params) => params,
            Err(error) => {
                return Response::error(id, -32602, format!("invalid capability params: {error}"));
            }
        };
        let kind: CapabilityKind = match serde_json::from_value(Value::String(params.kind)) {
            Ok(kind) => kind,
            Err(error) => {
                return Response::error(id, -32602, format!("unknown capability kind: {error}"));
            }
        };
        match self.app.issue_capability_with_ttl(
            &params.actor,
            kind,
            params.node.as_deref(),
            params.round,
            params.tree_sha256.as_deref(),
            params.subject.as_deref(),
            &params.operation,
            &params.scope,
            params.ttl_secs,
        ) {
            Ok((token, expires_at_unix)) => Response::ok(
                id,
                json!({"token": token, "expires_at_unix": expires_at_unix}),
            ),
            Err(error) => Self::app_error(id, error),
        }
    }

    fn capability_revoke(&mut self, id: u64, params: Value) -> Response {
        if let Err(response) = self.require(id, CAP_HOST_CAPABILITIES) {
            return *response;
        }
        let params: CapabilityRevokeParams = match serde_json::from_value(params) {
            Ok(params) => params,
            Err(error) => {
                return Response::error(id, -32602, format!("invalid revoke params: {error}"));
            }
        };
        match self.app.revoke_capability(&params.token) {
            Ok(()) => Response::ok(id, json!({"revoked": true})),
            Err(error) => Self::app_error(id, error),
        }
    }

    fn app_invoke(&mut self, id: u64, params: Value) -> Response {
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

    fn authorize_invocation(&self, id: u64, params: &AppInvokeParams) -> Result<(), Box<Response>> {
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

    fn invoke_app(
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

    fn app_error(id: u64, error: gts_kernel::AppError) -> Response {
        Response::error(id, -32000, error.to_string())
    }
}

fn arg_str(args: &Value, key: &str) -> Result<String, gts_kernel::AppError> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| gts_kernel::AppError::Rejected(format!("{key} must be a non-empty string")))
}

fn arg_str_or(args: &Value, key: &str, default: &str) -> Result<String, gts_kernel::AppError> {
    Ok(arg_opt_str(args, key)?.unwrap_or_else(|| default.to_string()))
}

fn arg_opt_str(args: &Value, key: &str) -> Result<Option<String>, gts_kernel::AppError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() => Ok(Some(value.clone())),
        Some(_) => Err(gts_kernel::AppError::Rejected(format!(
            "{key} must be a string or null"
        ))),
    }
}

fn arg_list(args: &Value, key: &str) -> Result<Vec<String>, gts_kernel::AppError> {
    let values = args.get(key).and_then(Value::as_array).ok_or_else(|| {
        gts_kernel::AppError::Rejected(format!("{key} must be an array of strings"))
    })?;
    if !values.iter().all(Value::is_string) {
        return Err(gts_kernel::AppError::Rejected(format!(
            "{key} must be an array of strings"
        )));
    }
    Ok(values
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect())
}

fn arg_list_or_empty(args: &Value, key: &str) -> Result<Vec<String>, gts_kernel::AppError> {
    if args.get(key).is_none() {
        Ok(Vec::new())
    } else {
        arg_list(args, key)
    }
}

fn arg_json<T: serde::de::DeserializeOwned>(
    args: &Value,
    key: &str,
) -> Result<T, gts_kernel::AppError> {
    let value = args
        .get(key)
        .ok_or_else(|| gts_kernel::AppError::Rejected(format!("{key} must be an object")))?;
    serde_json::from_value(value.clone())
        .map_err(|error| gts_kernel::AppError::Rejected(format!("{key}: {error}")))
}

fn arg_opt_json<T: serde::de::DeserializeOwned>(
    args: &Value,
    key: &str,
) -> Result<Option<T>, gts_kernel::AppError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|error| gts_kernel::AppError::Rejected(format!("{key}: {error}"))),
    }
}

fn arg_bool_or(args: &Value, key: &str, default: bool) -> Result<bool, gts_kernel::AppError> {
    match args.get(key) {
        None => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(gts_kernel::AppError::Rejected(format!(
            "{key} must be a boolean"
        ))),
    }
}

fn arg_u64_or(args: &Value, key: &str, default: u64) -> Result<u64, gts_kernel::AppError> {
    match args.get(key) {
        None => Ok(default),
        Some(Value::Number(value)) => value.as_u64().ok_or_else(|| {
            gts_kernel::AppError::Rejected(format!("{key} must be a non-negative integer"))
        }),
        Some(_) => Err(gts_kernel::AppError::Rejected(format!(
            "{key} must be a non-negative integer"
        ))),
    }
}

fn parse_kind(value: &str) -> Result<gts_model::RunKind, gts_kernel::AppError> {
    match value {
        "code" => Ok(gts_model::RunKind::Code),
        "docs" => Ok(gts_model::RunKind::Docs),
        "research" => Ok(gts_model::RunKind::Research),
        "operation" => Ok(gts_model::RunKind::Operation),
        _ => Err(gts_kernel::AppError::Rejected(
            "kind must be code or docs".into(),
        )),
    }
}

fn parse_profile(value: &str) -> Result<gts_model::Profile, gts_kernel::AppError> {
    match value {
        "light" => Ok(gts_model::Profile::Light),
        "standard" => Ok(gts_model::Profile::Standard),
        "strict" => Ok(gts_model::Profile::Strict),
        _ => Err(gts_kernel::AppError::Rejected(
            "profile must be light, standard, or strict".into(),
        )),
    }
}

fn parse_runner(value: &str) -> Result<gts_model::RunnerKind, gts_kernel::AppError> {
    match value {
        "unittest" => Ok(gts_model::RunnerKind::Unittest),
        "pytest" => Ok(gts_model::RunnerKind::Pytest),
        "go" => Ok(gts_model::RunnerKind::Go),
        "node" => Ok(gts_model::RunnerKind::Node),
        "custom" => Ok(gts_model::RunnerKind::Custom),
        _ => Err(gts_kernel::AppError::Rejected("unknown runner".into())),
    }
}

fn parse_verdict(value: &str) -> Result<gts_model::Verdict, gts_kernel::AppError> {
    match value {
        "pass" | "PASS" => Ok(gts_model::Verdict::Pass),
        "fail" | "FAIL" => Ok(gts_model::Verdict::Fail),
        _ => Err(gts_kernel::AppError::Rejected(
            "verdict must be pass or fail".into(),
        )),
    }
}

fn parse_disposition(value: &str) -> Result<gts_model::SemanticDisposition, gts_kernel::AppError> {
    match value {
        "equivalent" => Ok(gts_model::SemanticDisposition::Equivalent),
        "accepted" => Ok(gts_model::SemanticDisposition::Accepted),
        "test_gap" => Ok(gts_model::SemanticDisposition::TestGap),
        "unknown" => Ok(gts_model::SemanticDisposition::Unknown),
        _ => Err(gts_kernel::AppError::Rejected(
            "unknown semantic disposition".into(),
        )),
    }
}

fn challenge_json(challenge: ApprovalChallenge) -> Value {
    json!({"token": challenge.token, "details": challenge.details, "tree_sha256": challenge.tree_sha256})
}

#[cfg(test)]
mod tests {
    use super::*;
    use gts_model::{ActorIdentity, ActorRole, Profile, RunKind};
    use std::fs;

    fn actor(role: ActorRole, session: &str) -> ActorIdentity {
        ActorIdentity {
            role,
            session: session.into(),
        }
    }

    fn setup() -> (tempfile::TempDir, Broker) {
        setup_profile(Profile::Standard)
    }

    fn setup_profile(profile: Profile) -> (tempfile::TempDir, Broker) {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path());
        app.init("demo", RunKind::Docs, profile).unwrap();
        let meta = actor(ActorRole::Meta, "meta-1");
        app.add_requirement(&meta, "The docs SHALL exist", "P1")
            .unwrap();
        app.add_node(
            &meta,
            "Write docs",
            vec!["FR-001".into()],
            Some("GUIDE.md".into()),
            vec![],
        )
        .unwrap();
        fs::write(dir.path().join("GUIDE.md"), "# Guide\n").unwrap();
        (dir, Broker::new(app))
    }

    fn request(id: u64, method: &str, params: Value) -> Request {
        Request {
            jsonrpc: "2.0".into(),
            id,
            method: method.into(),
            params,
        }
    }

    fn init(broker: &mut Broker, caps: &[&str]) -> Response {
        broker.handle(request(
            1,
            "initialize",
            json!({"protocol": PROTOCOL_VERSION, "capabilities": caps}),
        ))
    }

    #[test]
    fn session_lifecycle_requires_negotiated_capability() {
        let (_dir, mut broker) = setup();
        assert!(init(&mut broker, &[]).error.is_none());
        let response = broker.handle(request(
            2,
            "spawn",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "session":"worker-1","node":"N-001","parent":"meta-1"
            }),
        ));
        assert_eq!(response.error.unwrap().code, -32003);
        broker.handle(request(
            3,
            "initialize",
            json!({"protocol": PROTOCOL_VERSION, "capabilities": [CAP_HOST_SESSIONS]}),
        ));
        let spawned = broker.handle(request(
            4,
            "spawn",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "session":"worker-1","node":"N-001","parent":"meta-1"
            }),
        ));
        assert!(spawned.error.is_none(), "{spawned:?}");
        assert_eq!(spawned.result.unwrap()["status"], "active");
    }

    #[test]
    fn wrong_actor_and_operation_replay_are_enforced() {
        let (_dir, mut broker) = setup();
        init(&mut broker, &[CAP_HOST_SESSIONS]);
        let wrong = broker.handle(request(
            2,
            "spawn",
            json!({
                "actor": {"role":"object","session":"object-1"},
                "session":"worker-1","node":"N-001","parent":"meta-1","operation_id":"op-1"
            }),
        ));
        assert!(wrong.error.is_some());
        let params = json!({
            "actor": {"role":"meta","session":"meta-1"},
            "session":"worker-1","node":"N-001","parent":"meta-1","operation_id":"op-1"
        });
        let first = broker.handle(request(3, "spawn", params.clone()));
        let second = broker.handle(request(4, "spawn", params));
        assert_eq!(first.result, second.result);
        assert_eq!(second.id, 4);
    }

    #[test]
    fn app_commands_delegate_policy_and_enforce_actor() {
        let (_dir, mut broker) = setup();
        broker.handle(request(
            1,
            "initialize",
            json!({"protocol": PROTOCOL_VERSION, "capabilities": [CAP_APP_COMMANDS]}),
        ));
        let invoked = broker.handle(request(
            2,
            "app.invoke",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "command": "requirement.add",
                "args": {"text":"System SHALL second", "priority":"P2"},
                "operation_id": "req-2"
            }),
        ));
        assert_eq!(invoked.result.unwrap()["id"], "FR-002");
        let wrong = broker.handle(request(
            3,
            "app.invoke",
            json!({
                "actor": {"role":"object","session":"object-1"},
                "command": "requirement.add",
                "args": {"text":"System SHALL forbidden"}
            }),
        ));
        assert!(wrong.error.is_some());
        let bounded = broker.handle(request(
            4,
            "app.invoke",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "command": "test.add",
                "args": {
                    "text":"bounded test",
                    "verifies":["FR-001"],
                    "runner":"unittest",
                    "file":"tests/test_demo.py",
                    "timeout_secs":17
                }
            }),
        ));
        assert_eq!(bounded.result.unwrap()["timeout_secs"], 17);
    }

    #[test]
    fn external_role_binding_and_evidence_capability_fail_closed() {
        let (_dir, mut broker) = setup();
        init(
            &mut broker,
            &[CAP_HOST_SESSIONS, CAP_APP_COMMANDS, CAP_APP_EVIDENCE],
        );
        let spawned = broker.handle(request(
            2,
            "spawn",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "role":"object",
                "session":"worker-1","node":"N-001","parent":"meta-1"
            }),
        ));
        assert!(spawned.error.is_none(), "{spawned:?}");
        let wrong_node = broker.handle(request(
            3,
            "app.invoke",
            json!({
                "actor":{"role":"object","session":"worker-1"},
                "command":"start","args":{"node":"N-999"}
            }),
        ));
        assert!(wrong_node.error.is_some());
        let self_review = broker.handle(request(
            4,
            "app.invoke",
            json!({
                "actor":{"role":"review","session":"worker-1"},
                "command":"review","args":{"node":"N-001","report":"reviews/N-001.md"}
            }),
        ));
        assert!(self_review.error.is_some());

        broker.handle(request(
            5,
            "initialize",
            json!({"protocol":PROTOCOL_VERSION,"capabilities":[CAP_HOST_SESSIONS,CAP_APP_COMMANDS]}),
        ));
        let evidence = broker.handle(request(
            6,
            "app.invoke",
            json!({
                "actor":{"role":"meta","session":"meta-1"},
                "command":"observe","args":{"test":"TEST-001"}
            }),
        ));
        assert_eq!(evidence.error.unwrap().code, -32003);
    }

    #[test]
    fn completed_external_sessions_cannot_mutate_but_operation_replay_survives() {
        let (dir, mut broker) = setup();
        init(
            &mut broker,
            &[CAP_HOST_SESSIONS, CAP_APP_COMMANDS, CAP_APP_EVIDENCE],
        );
        broker.handle(request(
            2,
            "spawn",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "role":"object",
                "session":"worker-1","node":"N-001","parent":"meta-1"
            }),
        ));
        broker.handle(request(
            3,
            "app.invoke",
            json!({
                "actor":{"role":"object","session":"worker-1"},
                "command":"start","args":{"node":"N-001"},"operation_id":"start-1"
            }),
        ));
        let produce = json!({
            "actor":{"role":"object","session":"worker-1"},
            "command":"produce","args":{"node":"N-001"},"operation_id":"produce-1"
        });
        let produced = broker.handle(request(4, "app.invoke", produce.clone()));
        assert!(produced.error.is_none(), "{produced:?}");
        let replay = broker.handle(request(5, "app.invoke", produce));
        assert_eq!(produced.result, replay.result);
        let post_object = broker.handle(request(
            6,
            "app.invoke",
            json!({
                "actor":{"role":"object","session":"worker-1"},
                "command":"status",
                "args":{},
                "operation_id":"post-object-1"
            }),
        ));
        assert!(post_object.error.is_some());

        fs::create_dir_all(dir.path().join("reviews")).unwrap();
        fs::write(
            dir.path().join("reviews/N-001.md"),
            "节点: N-001\n结论: PASS\n",
        )
        .unwrap();
        broker.handle(request(
            7,
            "spawn",
            json!({
                "actor":{"role":"meta","session":"meta-1"},
                "role":"review",
                "session":"review-1","node":"N-001","parent":"meta-1"
            }),
        ));
        let review = json!({
            "actor":{"role":"review","session":"review-1"},
            "command":"review",
            "args":{"node":"N-001","verdict":"pass","report":"reviews/N-001.md"},
            "operation_id":"review-1"
        });
        let reviewed = broker.handle(request(8, "app.invoke", review.clone()));
        assert!(reviewed.error.is_none(), "{reviewed:?}");
        let replay = broker.handle(request(9, "app.invoke", review));
        assert_eq!(reviewed.result, replay.result);
        let post_review = broker.handle(request(
            10,
            "app.invoke",
            json!({
                "actor":{"role":"review","session":"review-1"},
                "command":"semantic.exempt",
                "args":{"frs":["FR-001"],"reason":"forbidden","owner":"review-1"},
                "operation_id":"post-review-1"
            }),
        ));
        assert!(post_review.error.is_some());
    }

    #[test]
    fn cycle_renew_requires_operator_or_meta_and_a_closed_run() {
        let (_dir, mut broker) = setup();
        init(&mut broker, &[CAP_APP_COMMANDS]);
        let active = broker.handle(request(
            2,
            "app.invoke",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "command":"cycle.renewal.challenge",
                "args":{"name":"next","kind":"docs","profile":"standard"}
            }),
        ));
        assert!(active.error.is_some());
        broker
            .app
            .cycle_close(&actor(ActorRole::Operator, "operator-1"), "complete")
            .unwrap();
        let wrong = broker.handle(request(
            3,
            "app.invoke",
            json!({
                "actor": {"role":"object","session":"object-1"},
                "command":"cycle.renewal.challenge",
                "args":{"name":"next","kind":"docs","profile":"standard"}
            }),
        ));
        assert!(wrong.error.is_some());
        let challenge = broker.handle(request(
            4,
            "app.invoke",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "command":"cycle.renewal.challenge",
                "args":{"name":"next","kind":"docs","profile":"standard"}
            }),
        ));
        assert!(challenge.error.is_none(), "{challenge:?}");
        let challenge = challenge.result.unwrap();
        let renewed = broker.handle(request(
            5,
            "app.invoke",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "command":"cycle.renew",
                "args":{
                    "name":"next","kind":"docs","profile":"standard",
                    "capability":challenge["token"],"details":challenge["details"]
                }
            }),
        ));
        assert_eq!(renewed.result.unwrap()["run"]["id"], "002-next");
    }

    #[test]
    fn protocol_mismatch_and_unknown_method_fail_closed() {
        let (_dir, mut broker) = setup();
        let mismatch = broker.handle(request(
            1,
            "initialize",
            json!({"protocol":"bad","capabilities":[]}),
        ));
        assert_eq!(mismatch.error.unwrap().code, -32001);
        broker.handle(request(
            2,
            "initialize",
            json!({"protocol": PROTOCOL_VERSION, "capabilities": []}),
        ));
        let unknown = broker.handle(request(3, "unknown", json!({})));
        assert_eq!(unknown.error.unwrap().code, -32601);
    }

    #[test]
    fn worktree_spawn_fails_closed_without_negotiated_capability() {
        let (_dir, mut broker) = setup();
        init(&mut broker, &[CAP_HOST_SESSIONS]);
        let denied = broker.handle(request(
            2,
            "spawn",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "session": "object-1",
                "node": "N-001",
                "parent": "meta-1",
                "worktree": "/tmp/wt-n1"
            }),
        ));
        assert_eq!(denied.error.unwrap().code, -32003);
    }

    #[test]
    fn broker_capability_issue_and_revoke_enforce_negotiation_and_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open_with_durable_grants(dir.path()).unwrap();
        let meta = actor(ActorRole::Meta, "meta-1");
        app.init("demo", RunKind::Docs, Profile::Standard).unwrap();
        app.add_requirement(&meta, "Guide SHALL exist", "P1")
            .unwrap();
        app.clarify_requirement(&meta, "FR-001", "Format?", "Markdown")
            .unwrap();
        app.add_scenario(&meta, "FR-001", "written", "reviewed", "ok")
            .unwrap();
        app.add_node(&meta, "Write", vec!["FR-001".into()], None, vec![])
            .unwrap();

        let mut broker = Broker::new(app);
        init(&mut broker, &[CAP_HOST_SESSIONS]);
        let denied = broker.handle(request(
            2,
            "capability.issue",
            json!({
                "actor": {"role":"review","session":"review-1"},
                "kind": "review",
                "node": "N-001",
                "round": 1,
                "operation": "review",
                "scope": "node:N-001",
                "ttl_secs": 60
            }),
        ));
        assert_eq!(denied.error.unwrap().code, -32003);

        // Re-initialize with CAP_HOST_CAPABILITIES.
        let mut broker = Broker::new(App::open_with_durable_grants(dir.path()).unwrap());
        init(&mut broker, &[CAP_HOST_CAPABILITIES]);
        let issued = broker.handle(request(
            2,
            "capability.issue",
            json!({
                "actor": {"role":"review","session":"review-1"},
                "kind": "review",
                "node": "N-001",
                "round": 1,
                "operation": "review",
                "scope": "node:N-001",
                "ttl_secs": 60
            }),
        ));
        assert!(issued.error.is_none(), "{issued:?}");
        let token = issued.result.unwrap()["token"]
            .as_str()
            .unwrap()
            .to_string();

        let revoked = broker.handle(request(3, "capability.revoke", json!({ "token": token })));
        assert!(revoked.error.is_none(), "{revoked:?}");
    }

    #[test]
    fn sandbox_and_collector_delegation_fail_closed_and_routes_succeed() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path());
        let meta = actor(ActorRole::Meta, "meta-1");
        let operator = actor(ActorRole::Operator, "operator-1");
        app.init("op", RunKind::Operation, Profile::Standard)
            .unwrap();
        app.add_requirement(&meta, "Op SHALL be gated", "P1")
            .unwrap();
        app.clarify_requirement(&meta, "FR-001", "What?", "Marker")
            .unwrap();
        app.add_scenario(&meta, "FR-001", "prepared", "approved", "executed")
            .unwrap();
        app.add_node(&meta, "Run op", vec!["FR-001".into()], None, vec![])
            .unwrap();
        app.add_gate(&meta, "N-001", "approval", "Approve op")
            .unwrap();
        app.approve(&operator, "G-001", "operator-1").unwrap();
        std::fs::write(dir.path().join("preflight.json"), r#"{"ok":true}"#).unwrap();

        let mut broker = Broker::new(app);
        init(&mut broker, &[CAP_APP_COMMANDS]);

        // Delegated collector fails closed without CAP_HOST_COLLECTOR.
        let denied_collect = broker.handle(request(
            2,
            "app.invoke",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "command": "snapshot",
                "args": {"node":"N-001","file":"preflight.json","summary":"preflight","collector_delegated":true}
            }),
        ));
        assert_eq!(denied_collect.error.unwrap().code, -32003);

        // Prepare effect works with CAP_APP_COMMANDS.
        let prep = broker.handle(request(
            3,
            "app.invoke",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "command": "effect.prepare",
                "args": {"node":"N-001","argv":["sh","-c","true"],"rollback":"noop"}
            }),
        ));
        assert!(prep.error.is_none(), "{prep:?}");
        let prep_res = prep.result.unwrap();
        let eff_id = prep_res["id"].as_str().unwrap().to_string();
        let digest = prep_res["effect_sha256"].as_str().unwrap().to_string();

        // Delegated sandbox fails closed without CAP_HOST_SANDBOX.
        let denied_sandbox = broker.handle(request(
            4,
            "app.invoke",
            json!({
                "actor": {"role":"operator","session":"operator-1"},
                "command": "effect.execute",
                "args": {"id": eff_id, "digest": digest, "gate":"G-001", "sandbox_delegated":true}
            }),
        ));
        assert_eq!(denied_sandbox.error.unwrap().code, -32003);

        // With CAP_HOST_SANDBOX + CAP_HOST_COLLECTOR negotiated, both succeed.
        let mut broker = Broker::new(App::open(dir.path()));
        init(
            &mut broker,
            &[CAP_APP_COMMANDS, CAP_HOST_SANDBOX, CAP_HOST_COLLECTOR],
        );
        let snap = broker.handle(request(
            2,
            "app.invoke",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "command": "snapshot",
                "args": {"node":"N-001","file":"preflight.json","summary":"preflight","collector_delegated":true}
            }),
        ));
        assert!(snap.error.is_none(), "{snap:?}");
        let exec = broker.handle(request(
            3,
            "app.invoke",
            json!({
                "actor": {"role":"operator","session":"operator-1"},
                "command": "effect.execute",
                "args": {"id": eff_id, "digest": digest, "gate":"G-001", "sandbox_delegated":true}
            }),
        ));
        assert!(exec.error.is_none(), "{exec:?}");
        let proof = broker.handle(request(
            4,
            "app.invoke",
            json!({
                "actor": {"role":"meta","session":"meta-1"},
                "command": "report.proof",
                "args": {}
            }),
        ));
        assert!(proof.error.is_none(), "{proof:?}");
        assert_eq!(proof.result.unwrap()["effects"][0]["id"], "EFF-001");
    }

    #[test]
    fn strict_broker_start_requires_a_signed_work_lease() {
        let (_dir, mut broker) = setup_profile(Profile::Strict);
        init(&mut broker, &[CAP_HOST_SESSIONS, CAP_APP_COMMANDS]);
        let worker = gts_identity::generate_keys().unwrap();
        let issued = broker.handle(request(
            2,
            "app.invoke",
            json!({
                "actor": {"role": "meta", "session": "meta-1"},
                "command": "lease.issue",
                "args": {
                    "node": "N-001",
                    "worker": "worker@example",
                    "worker_session": "worker-1",
                    "worker_key": worker.public_pem,
                    "actions": ["start", "produce"],
                    "ttl_seconds": 3600
                }
            }),
        ));
        assert!(issued.error.is_none(), "{issued:?}");
        let lease: gts_kernel::WorkLease = serde_json::from_value(issued.result.unwrap()).unwrap();

        let spawned = broker.handle(request(
            3,
            "spawn",
            json!({
                "actor": {"role": "meta", "session": "meta-1"},
                "role": "object",
                "session": "worker-1",
                "node": "N-001",
                "parent": "meta-1"
            }),
        ));
        assert!(spawned.error.is_none(), "{spawned:?}");

        let unsigned = broker.handle(request(
            4,
            "app.invoke",
            json!({
                "actor": {"role": "object", "session": "worker-1"},
                "command": "start",
                "args": {"node": "N-001"}
            }),
        ));
        assert!(
            unsigned
                .error
                .unwrap()
                .message
                .contains("strict start requires a signed work lease")
        );

        let signing = gts_identity::signing_key_from_pem(&worker.private_pem).unwrap();
        let proof = gts_identity::sign_work_lease_use(&signing, &lease, &gts_model::now()).unwrap();
        let started = broker.handle(request(
            5,
            "app.invoke",
            json!({
                "actor": {"role": "object", "session": "worker-1"},
                "command": "start",
                "args": {
                    "node": "N-001",
                    "lease": lease,
                    "lease_use": proof
                }
            }),
        ));
        assert!(started.error.is_none(), "{started:?}");
        let produced = broker.handle(request(
            6,
            "app.invoke",
            json!({
                "actor": {"role": "object", "session": "worker-1"},
                "command": "produce",
                "args": {"node": "N-001"}
            }),
        ));
        assert!(produced.error.is_none(), "{produced:?}");

        let rotated = broker.handle(request(
            7,
            "app.invoke",
            json!({
                "actor": {"role": "meta", "session": "meta-1"},
                "command": "lease.rotate",
                "args": {}
            }),
        ));
        assert!(rotated.error.is_none(), "{rotated:?}");

        let revoked = broker.handle(request(
            8,
            "app.invoke",
            json!({
                "actor": {"role": "meta", "session": "meta-1"},
                "command": "lease.revoke",
                "args": {"lease": lease, "reason": "work complete"}
            }),
        ));
        assert!(revoked.error.is_none(), "{revoked:?}");
    }
}
