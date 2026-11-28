//! Port of `packages/server/src/handlers/voice.ts` (provider-backed voices).
use crate::store::Shared;
use serde_json::{json, Value};

pub fn voices(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let mut voices = vec![json!({ "id": "default", "name": "System default" })];
    for (id, _) in store.credential.list() {
        voices.push(json!({ "id": id, "name": format!("{id} voice") }));
    }
    json!(voices)
}
