//! Port of `packages/server/src/handlers/message.ts`.

use crate::store::Shared;
use crate::wire::ApiReply;
use opencode_protocol::types::{Message, MsgTime};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// `GET /api/session/:id/message?limit&order&cursor&type` — TS paginated read.
/// `None` means the session does not exist.
pub fn list_paged(
    store: &Shared,
    session_id: &str,
    params: &BTreeMap<String, String>,
) -> Option<ApiReply> {
    let store = store.lock().expect("store lock poisoned");
    let session = store.sessions.iter().find(|session| session.info.id == session_id)?;
    let messages: Vec<Value> = session.messages().iter().map(|message| json!(message)).collect();

    if params.contains_key("cursor") && params.contains_key("order") {
        return Some(crate::wire::invalid_cursor("Cursor cannot be combined with order"));
    }
    let limit = match params.get("limit") {
        Some(raw) => match raw.parse::<usize>() {
            Ok(limit) if (1..=200).contains(&limit) => limit,
            _ => return Some(crate::wire::invalid_request("Invalid message limit")),
        },
        None => 50,
    };
    let wanted_type = params.get("type").map(String::as_str);
    if let Some(kind) = wanted_type {
        const TYPES: &[&str] = &[
            "agent-switched", "model-switched", "location-switched", "user", "synthetic",
            "system", "skill", "shell", "assistant", "compaction", "idle",
        ];
        if !TYPES.contains(&kind) {
            return Some(crate::wire::invalid_request("Invalid message type"));
        }
    }

    let cursor_raw = params.get("cursor").map(String::as_str);
    let cursor = cursor_raw.map(crate::wire::decode_cursor);
    if cursor_raw.is_some() && cursor.as_ref().and_then(Option::as_ref).is_none() {
        return Some(crate::wire::invalid_cursor("Invalid cursor"));
    }
    let cursor = cursor.flatten();

    let requested_order = cursor
        .as_ref()
        .and_then(|cursor| cursor.order.as_deref())
        .or_else(|| params.get("order").map(String::as_str))
        .unwrap_or("desc");
    if requested_order != "asc" && requested_order != "desc" {
        return Some(crate::wire::invalid_request("Invalid message order"));
    }
    let direction = cursor.as_ref().map(|cursor| cursor.direction.as_str()).unwrap_or("next");
    let effective_order = if direction == "previous" {
        if requested_order == "asc" { "desc" } else { "asc" }
    } else {
        requested_order
    };

    let mut indexed: Vec<(usize, Value)> = messages
        .into_iter()
        .enumerate()
        .filter(|(_, message)| wanted_type.is_none_or(|kind| message["type"].as_str() == Some(kind)))
        .collect();
    if let Some(anchor) = &cursor {
        let anchor_position = indexed
            .iter()
            .position(|(_, message)| message["id"].as_str() == Some(anchor.id.as_str()))
            .map(|position| indexed[position].0);
        match anchor_position {
            Some(position) => indexed.retain(|(position_index, _)| {
                if effective_order == "asc" {
                    *position_index > position
                } else {
                    *position_index < position
                }
            }),
            None => indexed.clear(),
        }
    }
    indexed.sort_by(|(a, _), (b, _)| {
        if effective_order == "asc" { a.cmp(b) } else { b.cmp(a) }
    });
    if direction == "previous" {
        indexed.reverse();
    }
    indexed.truncate(limit);
    let page: Vec<Value> = indexed.into_iter().map(|(_, value)| value).collect();
    Some(page_messages(page, requested_order))
}

fn page_messages(page: Vec<Value>, order: &str) -> ApiReply {
    let cursor = |message: &Value, direction: &str| {
        let payload = json!({
            "id": message.get("id").and_then(Value::as_str).unwrap_or_default(),
            "order": order,
            "direction": direction,
        });
        Value::String(crate::wire::base64url_encode(payload.to_string().as_bytes()))
    };
    let (previous, next) = match (page.first(), page.last()) {
        (Some(first), Some(last)) => (cursor(first, "previous"), cursor(last, "next")),
        _ => (Value::Null, Value::Null),
    };
    ApiReply {
        status: 200,
        body: Some(json!({ "data": page, "cursor": { "previous": previous, "next": next } })),
    }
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

/// `POST /api/session/:sessionID/prompt` — enqueue a user inbox item, start the
/// turn unless `resume: false`, and return the queued item like TS.
pub async fn prompt(store: &Shared, session_id: &str, body: Option<Value>) -> ApiReply {
    let body = body.unwrap_or(Value::Null);
    let text = body
        .get("text")
        .and_then(Value::as_str)
        .or_else(|| {
            body.get("parts")
                .and_then(Value::as_array)
                .and_then(|parts| parts.first())
                .and_then(|part| part.get("text"))
                .and_then(Value::as_str)
        })
        .unwrap_or_default()
        .to_owned();
    let requested_id = body.get("id").and_then(Value::as_str).map(str::to_owned);
    let files = body.get("files").cloned().filter(|value| !value.is_null());
    let agents = body.get("agents").cloned().filter(|value| !value.is_null());
    let skills = body.get("skills").cloned().filter(|value| !value.is_null());
    let metadata = body.get("metadata").cloned().filter(|value| !value.is_null());
    let resume = body.get("resume").and_then(Value::as_bool).unwrap_or(true);
    let delivery = match body.get("delivery").and_then(Value::as_str) {
        None => "steer",
        Some("steer") => "steer",
        Some("queue") => "queue",
        Some(_) => return crate::wire::invalid_request_field("Invalid delivery", "delivery"),
    };

    let id = {
        let store = store.lock().expect("store lock poisoned");
        let index = match store.sessions.iter().position(|s| s.info.id == session_id) {
            Some(index) => index,
            None => return crate::wire::session_not_found(session_id),
        };
        if let Some(id) = &requested_id {
            // Retrying the same id in the same session is idempotent.
            if let Some(existing) = store.sessions[index]
                .messages()
                .iter()
                .find(|message| message.id() == id)
            {
                return crate::wire::data(json!(existing));
            }
            if let Some(existing) = store
                .inbox
                .get(session_id)
                .and_then(|items| items.iter().find(|item| item["id"] == json!(id)))
            {
                return crate::wire::data(existing.clone());
            }
            let reused = store.sessions.iter().enumerate().any(|(other, session)| {
                other != index && session.messages().iter().any(|message| message.id() == id)
            }) || store.inbox.iter().any(|(inbox_session_id, items)| {
                inbox_session_id.as_str() != session_id && items.iter().any(|item| item["id"] == json!(id))
            });
            if reused {
                return crate::wire::conflict(
                    &format!("Prompt message ID conflicts with an existing durable record: {id}"),
                    id,
                );
            }
        }
        requested_id.clone().unwrap_or_else(|| opencode_util::uid("msg"))
    };

    let user_message = Message::User {
        id: id.clone(),
        session_id: session_id.to_owned(),
        time: MsgTime {
            created: opencode_util::now_ms(),
            ..MsgTime::default()
        },
        text: text.clone(),
        files: files.as_ref().and_then(Value::as_array).cloned(),
        agents: agents.as_ref().and_then(Value::as_array).cloned(),
        skills: skills.as_ref().and_then(Value::as_array).cloned(),
        metadata: metadata.clone(),
    };
    let mut payload = json!({ "text": text });
    if let Some(files) = &files {
        payload["files"] = files.clone();
    }
    if let Some(agents) = &agents {
        payload["agents"] = agents.clone();
    }
    if let Some(skills) = &skills {
        payload["skills"] = skills.clone();
    }
    if let Some(metadata) = &metadata {
        payload["metadata"] = metadata.clone();
    }
    let queued = json!({
        "id": id,
        "sessionID": session_id,
        "time": { "created": opencode_util::now_ms() },
        "type": "user",
        "payload": payload,
        "delivery": delivery,
    });

    {
        let mut store = store.lock().expect("store lock poisoned");
        let index = store.sessions.iter().position(|s| s.info.id == session_id).unwrap();
        // Pending items created by `resume: false` are promoted when a later
        // prompt resumes the session.
        if resume {
            let pending: Vec<Message> = store
                .inbox
                .remove(session_id)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|item| serde_json::from_value::<Message>(item).ok())
                .collect();
            store.sessions[index].messages.extend(pending);
        }
        let rename_title = {
            let session = &mut store.sessions[index];
            if session.info.title == "New session" && !text.is_empty() {
                let title: String = text.chars().take(48).collect();
                session.info.title = title.clone();
                session.info.title_fixed = Some(true);
                session.info.touch(opencode_util::now_ms() as i64);
                Some(title)
            } else {
                None
            }
        };
        if let Some(title) = rename_title {
            let info = store.sessions[index].info.clone();
            if let Some(database) = &store.database {
                let _ = database.save_session(&info);
            }
            store.bus.publish(opencode_core::event::session_renamed(session_id, &title));
        }
        if delivery == "queue" || !resume {
            store.inbox.entry(session_id.to_owned()).or_default().push(queued.clone());
        } else {
            store.sessions[index].messages.push(user_message);
        }
        store.bus.publish(opencode_core::event::inbox_enqueued(
            &id, session_id, &text, delivery,
        ));
        if resume {
            store.active.insert(session_id.to_owned());
            store.interrupted.remove(session_id);
            store
                .session_meta
                .entry(session_id.to_owned())
                .or_default()
                .busy = Some(opencode_util::now_ms());
            store.bus.publish(opencode_core::event::session_status(
                session_id,
                json!({ "type": "busy" }),
            ));
        }
    }

    if resume {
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
                let mut config = config.clone();
                {
                    let store = store.lock().expect("store lock poisoned");
                    if let Some((provider, model)) = store.session_models.get(&session_id) {
                        config.model = format!("{provider}/{model}");
                    }
                    session.bus = store.bus.clone();
                    session.permission = store.permission.clone();
                }
                {
                    let store = store.lock().expect("store lock poisoned");
                    store.bus.publish(opencode_core::event::inbox_delivered(&session_id, &id));
                }
                // Queued ("queue") items are delivered one at a time.
                let queued_item = {
                    let mut store = store.lock().expect("store lock poisoned");
                    let items = store.inbox.entry(session_id.clone()).or_default();
                    if items.is_empty() {
                        None
                    } else {
                        let item = items.remove(0);
                        serde_json::from_value::<Message>(serde_json::json!({
                            "id": item["id"],
                            "sessionID": session_id,
                            "time": item["time"],
                            "type": "user",
                            "text": item["payload"]["text"],
                        }))
                        .ok()
                    }
                };
                if let Some(message) = queued_item {
                    session.messages.push(message);
                }
                let agent = {
                    let store = store.lock().expect("store lock poisoned");
                    store
                        .session_meta
                        .get(&session_id)
                        .and_then(|meta| meta.agent.clone())
                        .unwrap_or_else(|| "build".to_owned())
                };
                let result = opencode_core::session::prompt::prompt_as(
                    &mut session, &config, &registry, None, &agent,
                )
                .await;
                match &result {
                    Ok(_) => session.info.outcome = Some("succeeded".to_owned()),
                    Err(_)
                        if store
                            .lock()
                            .expect("store lock poisoned")
                            .interrupted
                            .contains(&session_id) =>
                    {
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
            store.session_meta.entry(session_id.clone()).or_default().busy = None;
            store.bus.publish(opencode_core::event::session_status(
                &session_id,
                json!({ "type": "idle" }),
            ));
            store.bus.publish(opencode_core::event::session_idle(&session_id));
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
    }

    ApiReply {
        status: 200,
        body: Some(json!({ "data": queued })),
    }
}
