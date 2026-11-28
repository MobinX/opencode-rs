//! Port of `packages/server/src/handlers/provider.ts`.
use crate::store::Shared;
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let mut ids: BTreeSet<String> = opencode_ai::model::catalog()
        .into_iter()
        .map(|model| model.provider_id)
        .collect();
    for (id, _) in store.credential.list() {
        ids.insert(id);
    }
    json!(ids
        .into_iter()
        .map(|id| json!({ "id": id, "name": id, "env": [format!("{}_API_KEY", id.to_uppercase())], "source": "env" }))
        .collect::<Vec<_>>())
}
