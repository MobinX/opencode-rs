//! Port of `packages/server/src/handlers/mcp.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let servers = store
        .config
        .plugin
        .iter()
        .map(|name| json!({ "name": name, "status": "connected" }))
        .collect::<Vec<_>>();
    json!(servers)
}
