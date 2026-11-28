//! Port of `packages/server/src/handlers/flag.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!({ "autoupdate": store.config.autoupdate, "share": false })
}
