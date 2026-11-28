//! Port of `packages/server/src/handlers/message.ts`.

use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(store: &Shared, session_id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    store
        .sessions
        .iter()
        .find(|session| session.info.id == session_id)
        .map(|session| json!(session.messages()))
}

/// `POST /api/session/:id/message` — runs the full Rust agent loop.
pub async fn prompt(store: &Shared, session_id: &str, body: Option<Value>) -> Option<Value> {
    let text = body
        .as_ref()
        .and_then(|body| body.get("parts"))
        .and_then(Value::as_array)
        .and_then(|parts| parts.first())
        .and_then(|part| part.get("text"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();

    let (index, config, registry) = {
        let store = store.lock().expect("store lock poisoned");
        let index = store.sessions.iter().position(|s| s.info.id == session_id)?;
        (index, store.config.clone(), store.registry.clone())
    };

    let mut session = {
        let store = store.lock().expect("store lock poisoned");
        store.sessions[index].clone()
    };
    let result = session.prompt(&text, &config, &registry, None).await;
    {
        let mut store = store.lock().expect("store lock poisoned");
        if let Some(current) = store.sessions.get_mut(index) {
            *current = session;
        }
    }
    match result {
        Ok(message) => Some(json!(message)),
        Err(error) => Some(json!({ "error": error.to_string() })),
    }
}
