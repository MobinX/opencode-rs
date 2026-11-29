//! Port of `packages/server/src/handlers/provider.ts`.
use crate::store::Shared;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn provider_info(id: &str) -> Value {
    json!({
        "id": id,
        "name": id,
        "activation": "auto",
        "package": "",
        "settings": {},
        "headers": {},
        "body": {},
    })
}

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let mut ids: BTreeSet<String> = opencode_ai::model::catalog()
        .into_iter()
        .map(|model| model.provider_id)
        .collect();
    for (id, _) in store.credential.list() {
        ids.insert(id);
    }
    json!(ids.iter().map(|id| provider_info(id)).collect::<Vec<_>>())
}

pub fn get(store: &Shared, id: &str) -> Option<Value> {
    let ids: BTreeSet<String> = opencode_ai::model::catalog()
        .into_iter()
        .map(|model| model.provider_id)
        .collect();
    let from_credentials = store.lock().expect("store lock poisoned").credential.list()
        .into_iter()
        .map(|(provider, _)| provider)
        .collect::<BTreeSet<_>>();
    if ids.contains(id) || from_credentials.contains(id) {
        Some(provider_info(id))
    } else {
        None
    }
}
