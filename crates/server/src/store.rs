//! Shared server state (the TS server keeps this in its Effect layers).

use opencode_core::bus::Bus;
use opencode_core::credential;
use opencode_core::database::Database;
use opencode_core::permission;
use opencode_core::session::Session;
use opencode_core::workspace::Workspace;
use opencode_plugin_abi::Registry;
use std::sync::Mutex;

pub struct Store {
    pub sessions: Vec<Session>,
    pub config: opencode_config::Config,
    pub registry: Registry,
    pub database: Option<Database>,
    pub permission: permission::Service,
    pub credential: credential::Service,
    pub oauth: std::sync::Arc<opencode_core::oauth::device::Service>,
    pub workspace: Option<Workspace>,
    pub bus: Bus,
    /// Basic-auth password (opencode:<password>); None disables auth.
    pub password: Option<String>,
    /// Sessions with a turn currently running (for /api/session/active).
    pub active: std::collections::HashSet<String>,
    /// Sessions flagged for interruption (consumed by the running turn).
    pub interrupted: std::collections::HashSet<String>,
    /// Per-session model overrides set via /api/session/:id/model.
    pub session_models: std::collections::BTreeMap<String, (String, String)>,
}

impl Store {
    pub fn new(config: opencode_config::Config, registry: Registry) -> Self {
        let bus = Bus::new();
        let mut permission = permission::Service::new(&config, false);
        permission.bus = Some(bus.clone());
        let credential = credential::Service::default();
        let oauth = std::sync::Arc::new(opencode_core::oauth::device::Service::new(
            std::sync::Arc::new(credential.chain()),
        ));
        let database = Database::open(&Database::default_path()).ok();
        // TS opencode reloads persisted sessions on boot; do the same so a
        // server restart keeps every session (and its history) addressable.
        let mut sessions = Vec::new();
        if let Some(database) = &database {
            if let Ok(infos) = database.list_sessions() {
                for info in infos {
                    if let Ok(session) = Session::restore(database, &info.id) {
                        sessions.push(session);
                    }
                }
            }
        }
        let workspace = Some(Workspace::discover(
            &std::env::current_dir().unwrap_or_default(),
        ));
        Self {
            sessions,
            config,
            registry,
            database,
            permission,
            credential,
            oauth,
            workspace,
            bus,
            password: server_password(),
            active: std::collections::HashSet::new(),
            interrupted: std::collections::HashSet::new(),
            session_models: std::collections::BTreeMap::new(),
        }
    }
}

pub type Shared = std::sync::Arc<Mutex<Store>>;

/// The server password: explicit env override, else the service.json password.
fn server_password() -> Option<String> {
    // An explicitly empty value disables auth (tests, local dev).
    if let Ok(password) = std::env::var("OPENCODE_SERVER_PASSWORD") {
        return if password.is_empty() { None } else { Some(password) };
    }
    let path = opencode_util::paths::state_dir().join("service.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|service| service.get("password").and_then(|p| p.as_str()).map(str::to_owned))
}


impl Store {
    /// Serializable snapshot of the core store (D01a).
    pub fn snapshot(&self) -> serde_json::Value {
        serde_json::json!({
            "sessions": self.sessions.len(),
            "tools": self.registry.names(),
            "permissions": self.permission.rules.len(),
            "database": self.database.as_ref().map(|db| db.path.to_string_lossy().to_string()),
        })
    }
}
