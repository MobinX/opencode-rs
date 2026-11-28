//! Port of `packages/server/src/handlers/session.ts`.

use crate::store::Shared;
use opencode_core::session::Session;
use serde_json::{json, Value};
use std::path::Path;

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    if let Some(database) = &store.database {
        if let Ok(sessions) = database.list_sessions() {
            return json!(sessions);
        }
    }
    json!(store.sessions.iter().map(|session| session.get().clone()).collect::<Vec<_>>())
}

pub fn create(store: &Shared, body: Option<Value>) -> Value {
    let directory = body
        .as_ref()
        .and_then(|body| body.get("directory"))
        .and_then(Value::as_str)
        .unwrap_or(".");
    let mut session = Session::create(Path::new(directory));
    let info = session.get().clone();
    let mut store = store.lock().expect("store lock poisoned");
    session.permission = store.permission.clone();
    if let Some(database) = &store.database {
        if let Err(error) = session.persist(database) {
            return json!({ "error": error.to_string() });
        }
    }
    store.sessions.push(session);
    json!(info)
}

pub fn get(store: &Shared, id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    if let Some(database) = &store.database {
        if let Ok(Some(info)) = database.get_session(id) {
            return Some(json!(info));
        }
    }
    store
        .sessions
        .iter()
        .find(|session| session.info.id == id)
        .map(|session| json!(session.get()))
}

pub fn delete(store: &Shared, id: &str) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if let Some(database) = &store.database {
        let _ = database.delete_session(id);
    }
    let before = store.sessions.len();
    store.sessions.retain(|session| session.info.id != id);
    store.sessions.len() != before
}


pub fn revert(store: &Shared, id: &str, index: usize) -> Value {
    let mut store = store.lock().expect("store lock poisoned");
    let Some(session) = store.sessions.iter_mut().find(|session| session.info.id == id) else {
        return json!({ "error": "SessionNotFound" });
    };
    let removed = opencode_core::session::revert::to_message(session, index);
    json!({ "removed": removed })
}
