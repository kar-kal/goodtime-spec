use super::*;
use crate::args::*;

impl Broker {
    pub(crate) fn approval_challenge(&mut self, id: u64, params: Value) -> Response {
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

    pub(crate) fn approval_approve(&mut self, id: u64, params: Value) -> Response {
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

    pub(crate) fn capability_issue(&mut self, id: u64, params: Value) -> Response {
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

    pub(crate) fn capability_revoke(&mut self, id: u64, params: Value) -> Response {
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
}
