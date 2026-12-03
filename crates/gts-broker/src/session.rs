use super::*;

impl Broker {
    pub(crate) fn spawn(&mut self, id: u64, params: Value) -> Response {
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

    pub(crate) fn wait(&self, id: u64, params: Value) -> Response {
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

    pub(crate) fn cancel(&mut self, id: u64, params: Value) -> Response {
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

    pub(crate) fn notify(&mut self, _id: u64, params: Value) -> Response {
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
}
