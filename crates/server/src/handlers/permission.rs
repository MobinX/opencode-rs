//! Port of `packages/server/src/handlers/permission.ts`.
use crate::store::Shared;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!(store.permission.rules)
}

pub fn set(store: &Shared, rules: BTreeMap<String, String>) -> Value {
    let mut store = store.lock().expect("store lock poisoned");
    store.permission.set(rules);
    json!({ "ok": true })
}


pub fn respond(store: &Shared, id: &str, approved: bool) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!({ "resolved": store.permission.respond(id, approved) })
}
