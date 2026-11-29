//! Port of `packages/server/src/handlers/session.ts`.

use crate::store::Shared;
use crate::wire::ApiReply;
use opencode_core::event;
use opencode_core::session::Session;
use serde_json::{json, Value};
use std::path::Path;

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    // Live info first (authoritative outcome/cost/tokens); include persisted
    // sessions that were not restored, newest-updated first like TS.
    let mut infos: Vec<_> = store
        .sessions
        .iter()
        .map(|session| session.get().clone())
        .collect();
    if let Some(database) = &store.database {
        if let Ok(persisted) = database.list_sessions() {
            for info in persisted {
                if !infos.iter().any(|live| live.id == info.id) {
                    infos.push(info);
                }
            }
        }
    }
    infos.sort_by(|a, b| b.updated().cmp(&a.updated()));
    json!(infos)
}

/// `POST /api/session` — body `{ location: { directory }, parentID?, title? }`.
pub async fn create(store: &Shared, body: Option<Value>) -> ApiReply {
    let directory = body
        .as_ref()
        .and_then(|body| body.get("location"))
        .and_then(|location| location.get("directory"))
        .and_then(Value::as_str)
        .or_else(|| {
            body.as_ref()
                .and_then(|body| body.get("directory"))
                .and_then(Value::as_str)
        })
        .unwrap_or(".")
        .to_owned();
    let parent_id = body
        .as_ref()
        .and_then(|body| body.get("parentID"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let title = body
        .as_ref()
        .and_then(|body| body.get("title"))
        .and_then(Value::as_str)
        .map(str::to_owned);

    let mut session = Session::create(Path::new(&directory));
    if let Some(parent) = &parent_id {
        session.info.parent_id = Some(parent.clone());
    }
    if let Some(title) = &title {
        session.info.title = title.clone();
    }
    let info_value = json!(session.get());
    let session_id = session.info.id.clone();
    let session_title = session.info.title.clone();
    {
        let mut store = store.lock().expect("store lock poisoned");
        session.permission = store.permission.clone();
        // Events must reach the server-wide stream (SSE) — share the store bus.
        session.bus = store.bus.clone();
        if let Some(database) = &store.database {
            if let Err(error) = session.persist(database) {
                return crate::wire::error(500, &error.to_string());
            }
        }
        let project_id = session.info.project_id.clone();
        store.sessions.push(session);
        store
            .bus
            .publish(event::session_created(
                &session_id,
                &directory,
                &project_id,
                &session_title,
            ));
        store
            .bus
            .publish(event::project_updated(&project_id, &directory));
    }
    crate::wire::data(info_value)
}

pub fn get(store: &Shared, id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    // Live in-memory info is authoritative (outcome, cost, tokens update per turn);
    // the database only backs sessions that were persisted but not restored.
    if let Some(session) = store.sessions.iter().find(|session| session.info.id == id) {
        return Some(json!(session.get()));
    }
    if let Some(database) = &store.database {
        if let Ok(Some(info)) = database.get_session(id) {
            return Some(json!(info));
        }
    }
    None
}

pub fn delete(store: &Shared, id: &str) {
    let mut store = store.lock().expect("store lock poisoned");
    if let Some(database) = &store.database {
        let _ = database.delete_session(id);
    }
    let before = store.sessions.len();
    store.sessions.retain(|session| session.info.id != id);
    if store.sessions.len() != before {
        store.bus.publish(event::session_deleted(id));
    }
}

pub fn rename(store: &Shared, id: &str, title: &str) {
    let mut store = store.lock().expect("store lock poisoned");
    if let Some(session) = store.sessions.iter_mut().find(|s| s.info.id == id) {
        session.info.title = title.to_owned();
        session.info.title_fixed = Some(true);
        session.info.touch(opencode_util::now_ms() as i64);
        let info = json!(session.get());
        store.bus.publish(event::session_updated(info));
    }
}

pub fn switch_model(store: &Shared, id: &str, body: &Value) {
    let provider = body
        .get("providerID")
        .and_then(Value::as_str)
        .or_else(|| body.get("model").and_then(|m| m.get("providerID")).and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned();
    let model = body
        .get("modelID")
        .and_then(Value::as_str)
        .or_else(|| body.get("model").and_then(|m| m.get("modelID")).and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned();
    if provider.is_empty() || model.is_empty() {
        return;
    }
    let mut store = store.lock().expect("store lock poisoned");
    store
        .session_models
        .insert(id.to_owned(), (provider, model));
}

/// `POST /api/session/:id/interrupt` — mark the session interrupted; the running
/// turn checks the flag between steps and publishes `session.execution.interrupted`.
pub fn interrupt(store: &Shared, id: &str) {
    let mut store = store.lock().expect("store lock poisoned");
    store.interrupted.insert(id.to_owned());
}

/// `GET /api/session/active` — `{}` when idle, else a map of running sessions.
pub fn active(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    Value::Object(
        store
            .active
            .iter()
            .map(|id| (id.clone(), json!({ "type": "running" })))
            .collect(),
    )
}

pub fn revert(store: &Shared, id: &str, index: usize) -> Value {
    let mut store = store.lock().expect("store lock poisoned");
    let Some(session) = store.sessions.iter_mut().find(|session| session.info.id == id) else {
        return json!({ "error": "SessionNotFound" });
    };
    let removed = opencode_core::session::revert::to_message(session, index);
    json!({ "removed": removed })
}
