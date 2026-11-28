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
        ("server.server", "GET", "/api/status"),
        ("server.config", "GET", "/api/config"),
        ("server.config", "PATCH", "/api/config"),
        ("server.project", "GET", "/api/project"),
        ("server.session", "GET", "/api/session"),
        ("server.session", "POST", "/api/session"),
        ("server.session", "GET", "/api/session/:id"),
        ("server.session", "DELETE", "/api/session/:id"),
        ("server.message", "GET", "/api/session/:id/message"),
        ("server.message", "POST", "/api/session/:id/message"),
        ("server.model", "GET", "/api/model"),
        ("server.provider", "GET", "/api/provider"),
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
        ("server.model", "model"),
        ("server.provider", "provider"),
        ("server.plugin", "plugin"),
        ("server.mcp", "mcp"),
        ("server.event", "event"),
    ]
}
