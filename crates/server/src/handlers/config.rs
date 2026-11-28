//! Port of `packages/server/src/handlers/config.ts`.

use crate::store::Shared;
use serde_json::json;

pub fn get(store: &Shared) -> serde_json::Value {
    let store = store.lock().expect("store lock poisoned");
    json!({
        "model": store.config.model,
        "theme": store.config.theme,
        "autoupdate": store.config.autoupdate,
        "plugin": store.config.plugin,
    })
}


pub fn set(store: &Shared, body: &serde_json::Value) -> serde_json::Value {
    {
        let mut guard = store.lock().expect("store lock poisoned");
        if let Some(model) = body.get("model").and_then(serde_json::Value::as_str) {
            guard.config.model = model.to_owned();
        }
        if let Some(theme) = body.get("theme").and_then(serde_json::Value::as_str) {
            guard.config.theme = theme.to_owned();
        }
        if let Some(autoupdate) = body.get("autoupdate").and_then(serde_json::Value::as_bool) {
            guard.config.autoupdate = autoupdate;
        }
    }
    get(store)
}
