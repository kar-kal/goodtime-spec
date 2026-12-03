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
pub(crate) struct SessionBinding {
    pub(crate) role: ActorRole,
    pub(crate) node: String,
    pub(crate) round: u32,
    pub(crate) parent: String,
}

pub struct Broker {
    pub(crate) app: App,
    pub(crate) initialized: bool,
    pub(crate) capabilities: BTreeSet<String>,
    pub(crate) sessions: BTreeMap<String, SessionBinding>,
    pub(crate) operations: BTreeMap<String, (String, Value, Response)>,
    pub(crate) last_request_id: u64,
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
}

mod app;
mod approval;
mod args;
mod session;
#[cfg(test)]
mod tests;
