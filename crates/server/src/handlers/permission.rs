//! Port of `packages/server/src/handlers/permission.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!(store.permission.rules)
}

/// `GET /api/permission/request` — `{ location: { directory }, data: [...] }`.
pub fn pending_list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let directory = store
        .workspace
        .as_ref()
        .map(|w| w.root.to_string_lossy().into_owned())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned());
    json!({
        "location": { "directory": directory },
        "data": store.permission.pending(),
    })
}

/// `POST /api/session/:id/permission/:requestID/reply` with `{ decision }`.
pub fn reply(store: &Shared, session_id: &str, request_id: &str, response: &str) {
    let reply = match response {
        "always" => opencode_core::permission::Reply::Always,
        "reject" => opencode_core::permission::Reply::Reject,
        _ => opencode_core::permission::Reply::Once,
    };
    let store = store.lock().expect("store lock poisoned");
    store
        .permission
        .respond_request(session_id, request_id, reply);
}

/// Legacy id-only respond (TUI/`--auto` flows).
pub fn respond(store: &Shared, id: &str, approved: bool) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!({ "resolved": store.permission.respond(id, approved) })
}

/// `PATCH /api/permission` with `[{ action, pattern?, policy? }]`.
pub fn set(store: &Shared, rules: Value) -> Value {
    let mut store = store.lock().expect("store lock poisoned");
    let mut map = std::collections::BTreeMap::new();
    if let Some(items) = rules.as_array() {
        for rule in items {
            let action = rule.get("action").and_then(Value::as_str).unwrap_or_default();
            let pattern = rule.get("pattern").and_then(Value::as_str).unwrap_or("*");
            let policy = rule.get("policy").and_then(Value::as_str).unwrap_or("ask");
            map.insert(format!("{action}:{pattern}"), policy.to_owned());
        }
    }
    store.permission.set(map);
    json!({ "ok": true })
}
