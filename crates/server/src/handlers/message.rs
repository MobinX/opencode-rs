//! Port of `packages/server/src/handlers/message.ts`.

use crate::store::Shared;
use crate::wire::ApiReply;
use serde_json::{json, Value};

/// `GET /api/session/:id/message?limit&order&cursor` — TS paginated read.
pub fn list_paged(
    store: &Shared,
    session_id: &str,
    params: &std::collections::BTreeMap<String, String>,
) -> Option<ApiReply> {
    let store = store.lock().expect("store lock poisoned");
    let session = store
        .sessions
        .iter()
        .find(|session| session.info.id == session_id)?;
    let mut messages: Vec<serde_json::Value> = session
        .messages()
        .iter()
        .map(|message| json!(message))
        .collect();
    // Messages are stored chronologically; `order` (default desc) flips them.
    let order = params.get("order").map(String::as_str).unwrap_or("desc");
    if order != "asc" {
        messages.reverse();
    }
    let limit = params
        .get("limit")
        .and_then(|limit| limit.parse::<usize>().ok());
    let cursor = params.get("cursor").map(String::as_str);
    let mut page = crate::wire::page_cursors(json!(messages), cursor);
    if let (Some(limit), Some(body)) = (limit, page.body.as_mut()) {
        if let Some(data) = body.get_mut("data").and_then(Value::as_array_mut) {
            data.truncate(limit);
        }
    }
    Some(page)
}

pub fn list(store: &Shared, session_id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    store
        .sessions
        .iter()
        .find(|session| session.info.id == session_id)
        .map(|session| json!(session.messages()))
}

pub fn get(store: &Shared, session_id: &str, message_id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    store
        .sessions
        .iter()
        .find(|session| session.info.id == session_id)?
        .messages()
        .iter()
        .find(|message| message.id() == message_id)
        .map(|message| json!(message))
}

/// `POST /api/session/:id/prompt` — enqueue the user message, run the agent
/// loop in the background, and return the queued user (inbox) message like TS.
pub async fn prompt(store: &Shared, session_id: &str, body: Option<Value>) -> Option<ApiReply> {
    let text = body
        .as_ref()
        .and_then(|body| body.get("text"))
        .and_then(Value::as_str)
        .or_else(|| {
            // Legacy shape: { parts: [{ text }] }
            body.as_ref()
                .and_then(|body| body.get("parts"))
                .and_then(Value::as_array)
                .and_then(|parts| parts.first())
                .and_then(|part| part.get("text"))
                .and_then(Value::as_str)
        })
        .unwrap_or_default()
        .to_owned();
    let (index, config, registry) = {
        let store = store.lock().expect("store lock poisoned");
        let index = store.sessions.iter().position(|s| s.info.id == session_id)?;
        (index, store.config.clone(), store.registry.clone())
    };

    // Build the queued user message and the inbox envelope TS returns.
    // delivery is "steer" when the session is idle, "queued" when busy.
    let user_message = opencode_core::session::message::user(session_id, &text);
    let inbox_id = user_message.id().to_owned();
    let delivery;
    {
        let store = store.lock().expect("store lock poisoned");
        delivery = if store.active.contains(session_id) { "queued" } else { "steer" };
    }
    let queued = json!({
        "id": user_message.id(),
        "sessionID": session_id,
        "time": { "created": user_message.time().created },
        "type": "user",
        "payload": { "text": text },
        "delivery": delivery,
    });

    {
        let mut store = store.lock().expect("store lock poisoned");
        // TS titles the session from the first prompt text.
        let mut renamed: Option<(String, serde_json::Value)> = None;
        {
            let session = &mut store.sessions[index];
            if session.info.title == "New session" && !text.is_empty() {
                let title: String = text.chars().take(48).collect();
                session.info.title = title.clone();
                session.info.title_fixed = Some(true);
                session.info.touch(opencode_util::now_ms() as i64);
                let info = json!(session.get());
                renamed = Some((title, info));
            }
            session.messages.push(user_message);
        }
        if let Some((title, info)) = renamed {
            let session_id = store.sessions[index].info.id.clone();
            if let Some(database) = &store.database {
                let _ = database.save_session(&store.sessions[index].info);
            }
            store
                .bus
                .publish(opencode_core::event::session_renamed(&session_id, &title));
            drop(info);
        }
        store
            .bus
            .publish(opencode_core::event::inbox_enqueued(
                &inbox_id,
                session_id,
                &text,
                delivery,
            ));
        store.active.insert(session_id.to_owned());
        store.interrupted.remove(session_id);
    }

    let store = store.clone();
    let session_id = session_id.to_owned();
    tokio::spawn(async move {
        let result = {
            let (mut session, config, registry) = {
                let store = store.lock().expect("store lock poisoned");
                let Some(index) = store.sessions.iter().position(|s| s.info.id == session_id) else {
                    return;
                };
                (store.sessions[index].clone(), store.config.clone(), store.registry.clone())
            };
            // Honor a per-session model override (POST /api/session/:id/model).
            let mut config = config.clone();
            {
                let store = store.lock().expect("store lock poisoned");
                if let Some((provider, model)) = store.session_models.get(&session_id) {
                    config.model = format!("{provider}/{model}");
                }
            }
            // Restored/created sessions must share the store bus and permission
            // service so SSE subscribers and HTTP permission replies reach the turn.
            {
                let store = store.lock().expect("store lock poisoned");
                session.bus = store.bus.clone();
                session.permission = store.permission.clone();
            }
            {
                let store = store.lock().expect("store lock poisoned");
                store
                    .bus
                    .publish(opencode_core::event::inbox_delivered(&session_id, &inbox_id));
            }
            let result = opencode_core::session::prompt::prompt(&mut session, &config, &registry, None).await;
            // TS records the turn outcome on the session info.
            match &result {
                Ok(_) => session.info.outcome = Some("succeeded".to_owned()),
                Err(_) if store.lock().expect("store lock poisoned").interrupted.contains(&session_id) => {
                    session.info.outcome = Some("interrupted".to_owned())
                }
                Err(_) => session.info.outcome = Some("failed".to_owned()),
            }
            session.info.touch(opencode_util::now_ms() as i64);
            let updated_info = session.info.clone();
            let mut store = store.lock().expect("store lock poisoned");
            if let Some(current) = store.sessions.iter_mut().find(|s| s.info.id == session_id) {
                *current = session;
            }
            if let Some(database) = &store.database {
                let _ = database.save_session(&updated_info);
            }
            if let (Some(current), Some(database)) = (
                store.sessions.iter().find(|s| s.info.id == session_id),
                store.database.as_ref(),
            ) {
                if let Some(last) = current.messages.last() {
                    let _ = database.save_message(&session_id, last);
                }
            }
            result
        };
        let mut store = store.lock().expect("store lock poisoned");
        store.active.remove(&session_id);
        if let Err(error) = result {
            if store.interrupted.remove(&session_id) {
                store
                    .bus
                    .publish(opencode_core::event::execution_interrupted(&session_id));
            } else {
                store.bus.publish(opencode_core::event::execution_failed(
                    &session_id,
                    json!({
                        "name": "unknown",
                        "message": error.to_string(),
                        "data": { "message": error.to_string() },
                    }),
                ));
            }
        }
    });

    Some(ApiReply {
        status: 200,
        body: Some(json!({ "data": queued })),
    })
}
