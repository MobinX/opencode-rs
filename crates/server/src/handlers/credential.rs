//! Port of `packages/server/src/handlers/credential.ts`.
use crate::store::Shared;
use opencode_core::credential::Credential;
use serde_json::{json, Value};

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!(store.credential.list().into_iter().map(|(id, c)| json!({ "id": id, "type": c.r#type })).collect::<Vec<_>>())
}

pub fn get(store: &Shared, id: &str) -> Value {
    let store = store.lock().expect("store lock poisoned");
    match store.credential.get(id) {
        Some(credential) => json!({ "id": id, "type": credential.r#type, "key": credential.key }),
        None => json!({ "error": "CredentialNotFound" }),
    }
}

pub fn set(store: &Shared, id: &str, credential: Credential) -> Value {
    let mut store = store.lock().expect("store lock poisoned");
    match store.credential.set(id, credential) {
        Ok(()) => json!({ "id": id }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}

pub fn remove(store: &Shared, id: &str) -> Value {
    let mut store = store.lock().expect("store lock poisoned");
    json!({ "removed": store.credential.remove(id).unwrap_or(false) })
}
