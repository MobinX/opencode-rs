//! Shared server state (the TS server keeps this in its Effect layers).

use opencode_core::bus::Bus;
use opencode_core::credential;
use opencode_core::database::Database;
use opencode_core::permission;
use opencode_core::session::Session;
use opencode_core::workspace::Workspace;
use opencode_plugin_abi::Registry;
use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;

/// Server-owned session state that the core `Session.Info` wire struct does not
/// carry (the core crate is shared with the CLI/TUI and cannot be extended here).
#[derive(Clone, Debug, Default)]
pub struct SessionMeta {
    pub agent: Option<String>,
    /// TS `Model.Ref`: `{ id, providerID, variant? }`.
    pub model: Option<serde_json::Value>,
    pub metadata: Option<serde_json::Value>,
    /// TS `Permission.Ruleset`: `[{ action, resource, effect }]`.
    pub permissions: Option<serde_json::Value>,
    pub busy: Option<i64>,
    pub viewed: Option<i64>,
    pub archived: Option<i64>,
    pub subpath: Option<String>,
    pub fork: Option<serde_json::Value>,
    pub revert: Option<serde_json::Value>,
}

/// A permission request minted by the HTTP `session.permission.create` route.
#[derive(Clone, Debug)]
pub struct PermissionRequest {
    pub id: String,
    pub session_id: String,
    pub action: String,
    pub resources: Vec<String>,
    pub save: Option<Vec<String>>,
    pub metadata: Option<serde_json::Value>,
    pub source: Option<serde_json::Value>,
    pub message: Option<String>,
    pub created: i64,
}

impl PermissionRequest {
    pub fn to_wire(&self) -> serde_json::Value {
        let mut value = serde_json::json!({
            "id": self.id,
            "sessionID": self.session_id,
            "action": self.action,
            "resources": self.resources,
        });
        if let Some(save) = &self.save {
            value["save"] = serde_json::json!(save);
        }
        if let Some(metadata) = &self.metadata {
            value["metadata"] = metadata.clone();
        }
        if let Some(source) = &self.source {
            value["source"] = source.clone();
        }
        if let Some(message) = &self.message {
            value["message"] = serde_json::json!(message);
        }
        value
    }
}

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
    pub session_models: BTreeMap<String, (String, String)>,
    /// Extra session fields from the TS `Session.Info` schema.
    pub session_meta: BTreeMap<String, SessionMeta>,
    /// Items waiting in the session inbox (created by `resume: false` prompts
    /// and by messages sent while a turn is busy with `delivery: "queue"`).
    pub inbox: BTreeMap<String, Vec<serde_json::Value>>,
    /// Requests minted by `POST /api/session/:sessionID/permission`.
    pub permission_requests: BTreeMap<String, PermissionRequest>,
    /// Saved permission approvals (`/api/permission/saved`).
    pub saved_permissions: BTreeMap<String, serde_json::Value>,
    /// Discovered git worktrees (`/api/worktree`), keyed by directory.
    pub worktrees: Vec<serde_json::Value>,
    /// Single-use pairing codes with an expiry in epoch seconds.
    pub pairing: BTreeMap<String, i64>,
    /// Session forms (`/api/session/:id/form`).
    pub forms: BTreeMap<String, serde_json::Value>,
    /// API-managed instruction entries (`/api/experimental/session/:id/instructions/entries`).
    pub instructions: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
    /// Session-scoped environment variables.
    pub environments: BTreeMap<String, BTreeMap<String, String>>,
    /// Sessions running in the background.
    pub background: HashSet<String>,
    /// Raw TS-shaped events published by server handlers (event types the core
    /// `Event` enum does not carry).
    pub events: tokio::sync::broadcast::Sender<serde_json::Value>,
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
            session_models: BTreeMap::new(),
            session_meta: BTreeMap::new(),
            inbox: BTreeMap::new(),
            permission_requests: BTreeMap::new(),
            saved_permissions: BTreeMap::new(),
            worktrees: Vec::new(),
            pairing: BTreeMap::new(),
            forms: BTreeMap::new(),
            instructions: BTreeMap::new(),
            environments: BTreeMap::new(),
            background: HashSet::new(),
            events: tokio::sync::broadcast::channel(256).0,
        }
    }

    /// Publish a TS-shaped event to HTTP SSE subscribers.
    pub fn publish_event(&self, event_type: &str, data: serde_json::Value) {
        let _ = self.events.send(serde_json::json!({
            "id": opencode_util::uid("evt"),
            "type": event_type,
            "created": opencode_util::now_ms(),
            "data": data,
        }));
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
