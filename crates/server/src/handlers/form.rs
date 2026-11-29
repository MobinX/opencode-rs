//! Port of `packages/server/src/handlers/form.ts`.
//!
//! The HTTP routes are backed by the process-global core form service, so a
//! reply arriving over HTTP wakes a `question` tool waiting in the session
//! runner (and vice versa). The store mirror keeps the legacy HTTP shape and
//! covers forms that never went through core.
use crate::handlers::entity;
use crate::store::{Shared, Store};
use opencode_core::form::{self as core_form, FormError};
use serde_json::{json, Value};

pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "form", id) }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "form", "form", body) }

pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "form", id) }

fn session_exists(store: &Store, session_id: &str) -> bool {
    store.sessions.iter().any(|session| session.info.id == session_id)
}

fn answer_value(body: &Value) -> Value {
    body.get("answer").cloned().unwrap_or_else(|| body.clone())
}

fn remember(store: &Shared, form: Value) {
    if let Some(id) = form.get("id").and_then(Value::as_str) {
        store
            .lock()
            .expect("store lock poisoned")
            .forms
            .insert(id.to_owned(), form);
    }
}

/// `GET /api/session/:sessionID/form`.
pub fn session_list(store: &Shared, session_id: &str) -> Option<Value> {
    let mut forms: Vec<Value> = {
        let store = store.lock().expect("store lock poisoned");
        if !session_exists(&store, session_id) {
            return None;
        }
        store
            .forms
            .values()
            .filter(|form| form["sessionID"] == json!(session_id))
            .cloned()
            .collect::<Vec<_>>()
    };
    for form in core_form::global().list(Some(session_id)) {
        if !forms.iter().any(|existing| existing["id"] == form["id"]) {
            forms.push(form);
        }
    }
    Some(json!(forms))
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
    {
        let mut store = store.lock().expect("store lock poisoned");
        if !session_exists(&store, session_id) {
            return None;
        }
        // Form events must reach this store's bus (and therefore HTTP SSE).
        core_form::global().bind(session_id, store.bus.clone());
        store.forms.insert(id, form.clone());
    }
    match core_form::global().create(&form) {
        Ok(created) => {
            remember(store, created.clone());
            Some(created)
        }
        // An invalid/stored-only form still has the legacy HTTP behaviour.
        Err(_) => Some(form),
    }
}

/// `GET /api/session/:sessionID/form/:formID` — adds the live state.
pub fn session_get(store: &Shared, session_id: &str, form_id: &str) -> Option<Value> {
    let from_store = {
        let store = store.lock().expect("store lock poisoned");
        if !session_exists(&store, session_id) {
            return None;
        }
        store.forms.get(form_id).cloned()
    };
    let mut form = match from_store {
        Some(form) if form["sessionID"] == json!(session_id) => form,
        _ => core_form::global().detail(form_id).ok()?,
    };
    if form["sessionID"] != json!(session_id) {
        return None;
    }
    form["state"] = form
        .get("state")
        .filter(|state| state.get("status").is_some())
        .cloned()
        .unwrap_or_else(|| json!({ "status": "pending" }));
    Some(form)
}

/// `POST /api/session/:sessionID/form/:formID/reply`.
pub fn session_reply(store: &Shared, session_id: &str, form_id: &str, body: &Value) -> Option<bool> {
    {
        let store = store.lock().expect("store lock poisoned");
        if !session_exists(&store, session_id) {
            return None;
        }
    }
    let answer = answer_value(body);
    match core_form::global().reply(form_id, &answer) {
        Ok(()) => {
            let state = json!({ "status": "answered", "answer": answer });
            update_state(store, form_id, state);
            Some(true)
        }
        Err(FormError::NotFound(_)) => reply_stored_only(store, session_id, form_id, &answer),
        Err(_) => Some(false),
    }
}

fn reply_stored_only(store: &Shared, session_id: &str, form_id: &str, answer: &Value) -> Option<bool> {
    let mut store = store.lock().expect("store lock poisoned");
    let form = store.forms.get_mut(form_id)?;
    if form["sessionID"] != json!(session_id) {
        return None;
    }
    if form["state"]["status"].as_str() == Some("replied")
        || form["state"]["status"].as_str() == Some("cancelled")
    {
        return Some(false);
    }
    form["state"] = json!({ "status": "replied", "answer": answer });
    store.bus.publish(opencode_core::event::form_replied(form_id, session_id, answer.clone()));
    Some(true)
}

fn update_state(store: &Shared, form_id: &str, state: Value) {
    let mut store = store.lock().expect("store lock poisoned");
    if let Some(form) = store.forms.get_mut(form_id) {
        form["state"] = state;
    }
}

/// `DELETE /api/session/:sessionID/form/:formID`.
pub fn session_cancel(store: &Shared, session_id: &str, form_id: &str, message: Option<&str>) -> Option<bool> {
    {
        let store = store.lock().expect("store lock poisoned");
        if !session_exists(&store, session_id) {
            return None;
        }
    }
    match core_form::global().cancel(form_id, message) {
        Ok(()) => {
            let mut state = json!({ "status": "cancelled" });
            if let Some(message) = message {
                state["message"] = json!(message);
            }
            update_state(store, form_id, state);
            Some(true)
        }
        Err(FormError::NotFound(_)) => cancel_stored_only(store, session_id, form_id, message),
        Err(_) => Some(false),
    }
}

fn cancel_stored_only(store: &Shared, session_id: &str, form_id: &str, message: Option<&str>) -> Option<bool> {
    let mut store = store.lock().expect("store lock poisoned");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_shape_is_validated_before_settling() {
        let fields = json!([{ "key": "a", "type": "string", "required": true }]);
        assert!(core_form::validate_answer(fields.as_array().unwrap(), &json!({ "a": "yes" })).is_none());
        assert!(core_form::validate_answer(fields.as_array().unwrap(), &json!({})).is_some());
        assert_eq!(answer_value(&json!({ "answer": { "a": "yes" } })), json!({ "a": "yes" }));
    }
}
