//! Shared typed-entity helpers backed by SQLite (mirrors the TS storage layers).

use crate::store::Shared;
use opencode_util::uid;
use serde_json::{json, Value};

pub fn list(store: &Shared, kind: &str) -> Value {
    let store = store.lock().expect("store lock poisoned");
    match &store.database {
        Some(database) => json!(database.list_entities(kind).unwrap_or_default()),
        None => json!([]),
    }
}

pub fn get(store: &Shared, kind: &str, id: &str) -> Value {
    let store = store.lock().expect("store lock poisoned");
    match &store.database {
        Some(database) => database
            .get_entity(kind, id)
            .ok()
            .flatten()
            .unwrap_or_else(|| json!({ "error": "NotFound", "id": id })),
        None => json!({ "error": "NotFound", "id": id }),
    }
}

pub fn create(store: &Shared, kind: &str, prefix: &str, mut body: Value) -> Value {
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| uid(prefix));
    body["id"] = json!(id);
    let store = store.lock().expect("store lock poisoned");
    if let Some(database) = &store.database {
        if let Err(error) = database.put_entity(kind, &id, &body) {
            return json!({ "error": error.to_string() });
        }
    }
    body
}

pub fn remove(store: &Shared, kind: &str, id: &str) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let removed = match &store.database {
        Some(database) => database.delete_entity(kind, id).unwrap_or(false),
        None => false,
    };
    json!({ "removed": removed })
}
