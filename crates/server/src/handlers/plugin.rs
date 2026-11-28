//! Port of `packages/server/src/handlers/plugin.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!(store.registry.names().into_iter().map(|name| json!({ "name": name, "enabled": true })).collect::<Vec<_>>())
}
