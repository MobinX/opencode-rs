//! Port of `packages/server/src/handlers/server.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn status(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "sessions": store.sessions.len(),
        "tools": store.registry.names().len(),
    })
}
