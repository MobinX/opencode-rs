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
        let workspace = Some(Workspace::discover(
            &std::env::current_dir().unwrap_or_default(),
        ));
        Self {
            sessions: Vec::new(),
            config,
            registry,
            database,
            permission,
            credential,
            oauth,
            workspace,
            bus,
        }
    }
}

pub type Shared = std::sync::Arc<Mutex<Store>>;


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
