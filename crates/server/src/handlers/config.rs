//! Port of `packages/server/src/handlers/config.ts`.

use crate::store::Shared;
use serde_json::{json, Value};

/// TS `config.get` returns discovery documents from lowest to highest
/// priority: the directory entry followed by the config document.
pub fn get(store: &Shared) -> serde_json::Value {
    let store = store.lock().expect("store lock poisoned");
    let directory = std::env::current_dir()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    json!([
        { "type": "directory", "path": directory },
        { "type": "document", "path": Value::Null, "info": {
            "model": store.config.model,
            "theme": store.config.theme,
            "autoupdate": store.config.autoupdate,
            "plugin": store.config.plugin,
        } }
    ])
}

/// TS `config.shells` — available shells for terminal/agent execution.
pub fn shells() -> serde_json::Value {
    json!([
        { "name": "sh", "path": "/bin/sh" },
        { "name": "bash", "path": "/bin/bash" }
    ])
}


pub fn set(store: &Shared, body: &serde_json::Value) -> serde_json::Value {
    {
        let mut guard = store.lock().expect("store lock poisoned");
        if let Some(model) = body.get("model").and_then(serde_json::Value::as_str) {
            guard.config.model = model.to_owned();
        }
        if let Some(theme) = body.get("theme").and_then(serde_json::Value::as_str) {
            guard.config.theme = theme.to_owned();
        }
        if let Some(autoupdate) = body.get("autoupdate").and_then(serde_json::Value::as_bool) {
            guard.config.autoupdate = autoupdate;
        }
    }
    store
        .lock()
        .expect("store lock poisoned")
        .bus
        .publish(opencode_core::event::config_updated());
    get(store)
}
