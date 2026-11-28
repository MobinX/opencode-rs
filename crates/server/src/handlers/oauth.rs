//! Port of `packages/server/src/handlers/**` OAuth routes.

use crate::store::Shared;
use serde_json::{json, Value};

pub fn authorize(store: &Shared, provider: &str) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!(store.oauth.authorize(provider))
}

pub fn poll(store: &Shared, device_code: &str) -> Value {
    let store = store.lock().expect("store lock poisoned");
    match store.oauth.poll(device_code) {
        Ok(Some(token)) => json!(token),
        Ok(None) => json!({ "status": "authorization_pending" }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}


pub async fn authorize_remote(store: &Shared, body: &serde_json::Value) -> Value {
    let get = |key: &str| body.get(key).and_then(Value::as_str).unwrap_or_default();
    match opencode_core::oauth::device::Service::authorize_remote(
        get("provider"), get("clientId"), get("endpoint"), body.get("scope").and_then(Value::as_str),
    ).await {
        Ok(code) => {
            let _ = store;
            serde_json::to_value(code).unwrap_or_default()
        }
        Err(error) => json!({ "error": error.to_string() }),
    }
}

pub async fn poll_remote(body: &serde_json::Value) -> Value {
    let get = |key: &str| body.get(key).and_then(Value::as_str).unwrap_or_default();
    match opencode_core::oauth::device::Service::poll_remote(
        get("deviceCode"), get("clientId"), get("endpoint"),
    ).await {
        Ok(Some(token)) => serde_json::to_value(token).unwrap_or_default(),
        Ok(None) => json!({ "status": "authorization_pending" }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}

pub async fn refresh(body: &serde_json::Value) -> Value {
    let get = |key: &str| body.get(key).and_then(Value::as_str).unwrap_or_default();
    match opencode_core::oauth::device::Service::refresh(
        get("clientId"), get("endpoint"), get("refreshToken"),
    ).await {
        Ok(token) => serde_json::to_value(token).unwrap_or_default(),
        Err(error) => json!({ "error": error.to_string() }),
    }
}
