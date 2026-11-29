//! Long-lived broker between the application core and a local host plugin.

use gts_app::{App, ApprovalChallenge};
use gts_host_protocol::{
    ApprovalApproveParams, ApprovalChallengeParams, CancelParams, InitializeParams, NotifyParams,
    PROTOCOL_VERSION, Request, Response, SpawnParams, WaitParams,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const CAP_HOST_SESSIONS: &str = "host.sessions";
pub const CAP_HOST_NOTIFICATIONS: &str = "host.notifications";
pub const CAP_HOST_APPROVALS: &str = "host.approvals";

pub struct Broker {
    app: App,
    initialized: bool,
    capabilities: BTreeSet<String>,
    operations: BTreeMap<String, (String, Value, Response)>,
    last_request_id: u64,
}

impl Broker {
    pub fn new(app: App) -> Self {
        Self {
            app,
            initialized: false,
            capabilities: BTreeSet::new(),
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
                "capabilities": [CAP_HOST_SESSIONS, CAP_HOST_NOTIFICATIONS, CAP_HOST_APPROVALS],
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
        match self
            .app
            .spawn_session(&params.actor, &params.node, &params.session, &params.parent)
        {
            Ok(_) => match self.app.session_wait(&params.session) {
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
        match self
            .app
            .cancel_session(&params.actor, &params.session, &params.reason)
        {
            Ok(_) => Response::ok(
                id,
                json!({"session": params.session, "status": "cancelled"}),
            ),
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

    fn app_error(id: u64, error: gts_app::AppError) -> Response {
        Response::error(id, -32000, error.to_string())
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
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path());
        app.init("demo", RunKind::Docs, Profile::Standard).unwrap();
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
}
