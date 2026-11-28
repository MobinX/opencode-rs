//! Port of `packages/server/src/handlers/debug.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn paths(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!({
        "config": opencode_util::paths::config_file().to_string_lossy(),
        "data": opencode_util::paths::data_dir().to_string_lossy(),
        "state": opencode_util::paths::state_dir().to_string_lossy(),
        "database": store.database.as_ref().map(|db| db.path.to_string_lossy().to_string()),
    })
}


pub fn config(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!({
        "model": store.config.model,
        "theme": store.config.theme,
        "autoupdate": store.config.autoupdate,
        "permissions": store.permission.rules.len(),
        "plugins": store.config.plugin,
    })
}

pub fn agents(_store: &Shared) -> Value {
    json!(["build", "plan", "general"])
}
