//! Port of `packages/server/src/handlers/form.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::{json, Value};

pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "form", id) }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "form", "form", body) }

pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "form", id) }

fn session_exists(store: &crate::store::Store, session_id: &str) -> bool {
    store.sessions.iter().any(|session| session.info.id == session_id)
}

/// `GET /api/session/:sessionID/form`.
pub fn session_list(store: &Shared, session_id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    if !session_exists(&store, session_id) {
        return None;
    }
    Some(json!(store
        .forms
        .values()
        .filter(|form| form["sessionID"] == json!(session_id))
        .collect::<Vec<_>>()))
}

/// `POST /api/session/:sessionID/form`.
pub fn session_create(store: &Shared, session_id: &str, body: &Value) -> Option<Value> {
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| opencode_util::uid("frm"));
    let mut form = body.clone();
    form["id"] = json!(id);
    form["sessionID"] = json!(session_id);
    form["title"] = body.get("title").cloned().unwrap_or_else(|| json!("Form"));
    form["metadata"] = body.get("metadata").cloned().unwrap_or_else(|| json!({}));
    form["fields"] = body.get("fields").cloned().unwrap_or_else(|| json!([]));
    let mut store = store.lock().expect("store lock poisoned");
    if !session_exists(&store, session_id) {
        return None;
    }
    store.forms.insert(id, form.clone());
    let bus = store.bus.clone();
    drop(store);
    bus.publish(opencode_core::event::form_created(form.clone()));
    Some(form)
}

/// `GET /api/session/:sessionID/form/:formID` — adds the live state.
pub fn session_get(store: &Shared, session_id: &str, form_id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    if !session_exists(&store, session_id) {
        return None;
    }
    let mut form = store.forms.get(form_id)?.clone();
    if form["sessionID"] != json!(session_id) {
        return None;
    }
    form["state"] = form.get("state").cloned().unwrap_or_else(|| json!({ "status": "pending" }));
    Some(form)
}

/// `POST /api/session/:sessionID/form/:formID/reply`.
pub fn session_reply(store: &Shared, session_id: &str, form_id: &str, answer: &Value) -> Option<bool> {
    let mut store = store.lock().expect("store lock poisoned");
    if !session_exists(&store, session_id) {
        return None;
    }
    let form = store.forms.get_mut(form_id)?;
    if form["sessionID"] != json!(session_id) {
        return None;
    }
    let settled = form["state"]["status"].as_str() == Some("replied")
        || form["state"]["status"].as_str() == Some("cancelled");
    if settled {
        return Some(false);
    }
    form["state"] = json!({ "status": "replied", "answer": answer });
    store.bus.publish(opencode_core::event::form_replied(form_id, session_id, answer.clone()));
    Some(true)
}

/// `DELETE /api/session/:sessionID/form/:formID`.
pub fn session_cancel(store: &Shared, session_id: &str, form_id: &str, message: Option<&str>) -> Option<bool> {
    let mut store = store.lock().expect("store lock poisoned");
    if !session_exists(&store, session_id) {
        return None;
    }
    let form = store.forms.get_mut(form_id)?;
    if form["sessionID"] != json!(session_id) {
        return None;
    }
    let mut state = json!({ "status": "cancelled" });
    if let Some(message) = message {
        state["message"] = json!(message);
    }
    form["state"] = state;
    store.bus.publish(opencode_core::event::form_cancelled(form_id, session_id));
    Some(true)
}
