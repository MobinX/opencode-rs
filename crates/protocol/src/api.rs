//! Port of `packages/protocol/src/api.ts` — the route table.
//! Kept as a static table so the CLI's `api` command can mirror `groupNames`.

#[derive(Clone, Debug)]
pub struct Route {
    pub group: &'static str,
    pub method: &'static str,
    pub path: &'static str,
}

#[derive(Clone, Debug)]
pub struct Api {
    pub routes: Vec<Route>,
}

impl Api {
    pub fn find(&self, group: &str) -> Option<&Route> {
        self.routes.iter().find(|route| route.group == group)
    }
}

/// `makeDefaultApi` keeps the TypeScript name.
#[allow(non_snake_case)]
pub fn makeDefaultApi() -> Api {
    const ROUTES: &[(&str, &str, &str)] = &[
        ("server.server", "GET", "/api/info"),
        ("server.server", "POST", "/api/pair"),
        ("server.server", "GET", "/auth/connect/:code"),
        ("server.server", "GET", "/api/status"),
        ("server.config", "GET", "/api/config"),
        ("server.config", "PATCH", "/api/config"),
        ("server.project", "GET", "/api/project"),
        ("server.project", "PATCH", "/api/project/:projectID"),
        ("server.session", "GET", "/api/session"),
        ("server.session", "POST", "/api/session"),
        ("server.session", "GET", "/api/session/:sessionID"),
        ("server.session", "PATCH", "/api/session/:sessionID"),
        ("server.session", "DELETE", "/api/session/:sessionID"),
        ("server.session", "POST", "/api/session/:sessionID/fork"),
        ("server.session", "POST", "/api/session/:sessionID/agent"),
        ("server.session", "POST", "/api/session/:sessionID/model"),
        ("server.session", "POST", "/api/session/:sessionID/prompt"),
        ("server.session", "POST", "/api/session/:sessionID/interrupt"),
        ("server.session", "POST", "/api/session/:sessionID/revert/stage"),
        ("server.session", "DELETE", "/api/session/:sessionID/revert"),
        ("server.session", "POST", "/api/session/:sessionID/revert/commit"),
        ("server.session", "GET", "/api/session/:sessionID/context"),
        ("server.session", "GET", "/api/session/:sessionID/diff"),
        ("server.session", "GET", "/api/session/:sessionID/inbox"),
        ("server.session", "POST", "/api/session/:sessionID/form/:formID/reply"),
        ("server.message", "GET", "/api/session/:sessionID/message"),
        ("server.message", "GET", "/api/session/:sessionID/message/:messageID"),
        ("server.permission", "GET", "/api/permission/request"),
        ("server.permission", "POST", "/api/session/:sessionID/permission"),
        ("server.permission", "GET", "/api/session/:sessionID/permission"),
        ("server.permission", "POST", "/api/session/:sessionID/permission/:requestID/reply"),
        ("server.permission", "GET", "/api/permission/saved"),
        ("server.worktree", "GET", "/api/worktree"),
        ("server.worktree", "POST", "/api/worktree"),
        ("server.worktree", "DELETE", "/api/worktree"),
        ("server.worktree", "POST", "/api/worktree/refresh"),
        ("server.provider", "GET", "/api/provider"),
        ("server.provider", "GET", "/api/provider/:providerID"),
        ("server.model", "GET", "/api/model"),
        ("server.model", "GET", "/api/model/default"),
        ("server.agent", "GET", "/api/agent"),
        ("server.agent", "GET", "/api/agent/:agentID"),
        ("server.usage", "GET", "/api/experimental/usage/limits"),
        ("server.plugin", "GET", "/api/plugin"),
        ("server.mcp", "GET", "/api/mcp"),
        ("server.event", "GET", "/api/event"),
    ];
    Api {
        routes: ROUTES
            .iter()
            .map(|(group, method, path)| Route {
                group,
                method,
                path,
            })
            .collect(),
    }
}

/// `groupNames` from `packages/protocol/src/client.ts`.
pub fn group_names() -> &'static [(&'static str, &'static str)] {
    &[
        ("server.server", "server"),
        ("server.config", "config"),
        ("server.project", "project"),
        ("server.session", "session"),
        ("server.message", "message"),
        ("server.permission", "permission"),
        ("server.worktree", "worktree"),
        ("server.model", "model"),
        ("server.provider", "provider"),
        ("server.usage", "usage"),
        ("server.plugin", "plugin"),
        ("server.mcp", "mcp"),
        ("server.event", "event"),
    ]
}
