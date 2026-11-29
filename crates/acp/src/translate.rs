//! Port of `packages/cli/src/acp/translate.ts`, `replay.ts` and the update
//! portion of `compaction.ts`.
//!
//! Core publishes a bus event stream while a prompt runs. Translating those
//! events into ACP `session/update` notifications is what gives clients live
//! tool calls, reasoning chunks and usage rather than one final answer.

use crate::tool;
use opencode_core::event::{Event, Payload};
use opencode_core::session::schema::{Message, Part, ToolState};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct TurnState {
    pub tools: BTreeMap<String, (String, Value)>,
    pub usage: Value,
    pub finish: Option<String>,
    pub error: Option<String>,
}

fn assistant_message_id(data: &Value) -> String {
    data.get("assistantMessageID")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn tool_update(session_id: &str, kind: &str, update: Value) -> Value {
    let mut update = update;
    update["sessionUpdate"] = json!(kind);
    session_update(session_id, update)
}

fn tool_input(state: &mut TurnState, id: &str, name: &str, input: Value) {
    state.tools.insert(id.to_owned(), (name.to_owned(), input));
}

pub fn event_updates(event: &Payload, cwd: &str, session_id: &str, state: &mut TurnState) -> Vec<Value> {
    let data = &event.data;
    match event.r#type {
        Event::SessionToolInputStarted => {
            let id = data.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
            let name = data.get("name").and_then(Value::as_str).unwrap_or("tool").to_owned();
            tool_input(state, &id, &name, json!({}));
            let call = tool::pending_tool_call(&name, &id, &json!({}), None, cwd);
            vec![tool_update(session_id, "tool_call", call)]
        }
        Event::SessionToolCalled => {
            let id = data.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
            let input = data.get("input").cloned().unwrap_or_else(|| json!({}));
            let name = state
                .tools
                .get(&id)
                .map(|(name, _)| name.clone())
                .or_else(|| data.get("name").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_else(|| "tool".to_owned());
            tool_input(state, &id, &name, input.clone());
            let update = tool::running_tool_update(&name, &id, &input, cwd);
            vec![tool_update(session_id, "tool_call_update", update)]
        }
        Event::SessionToolSuccess => {
            let id = data.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
            let (name, input) = state
                .tools
                .remove(&id)
                .unwrap_or_else(|| ("tool".to_owned(), json!({})));
            let content: Vec<Value> = data
                .get("content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let metadata = data.get("metadata").filter(|value| !value.is_null());
            let update = tool::completed_tool_update(&name, &id, &input, &content, metadata, cwd);
            vec![tool_update(session_id, "tool_call_update", update)]
        }
        Event::SessionToolFailed => {
            let id = data.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
            let (name, input) = state
                .tools
                .remove(&id)
                .unwrap_or_else(|| ("tool".to_owned(), json!({})));
            let error = data
                .get("error")
                .and_then(|error| error.get("message").or(Some(error)))
                .and_then(Value::as_str)
                .unwrap_or("Tool failed");
            let content: Vec<Value> = data
                .get("content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let update = tool::error_tool_update(&name, &id, &input, &content, None, error, cwd);
            vec![tool_update(session_id, "tool_call_update", update)]
        }
        Event::SessionTextDelta => {
            // Core publishes this before invoking the text sink; using the
            // event keeps the real core message id on every chunk.
            vec![session_update(
                session_id,
                json!({
                    "sessionUpdate": "agent_message_chunk",
                    "messageId": assistant_message_id(data),
                    "content": { "type": "text", "text": data.get("delta").and_then(Value::as_str).unwrap_or_default() },
                }),
            )]
        }
        Event::SessionStepEnded => {
            state.finish = data.get("finish").and_then(Value::as_str).map(str::to_owned);
            state.usage = data.get("tokens").cloned().unwrap_or(Value::Null);
            vec![usage_update(session_id, &state.usage)]
        }
        Event::SessionStepFailed => {
            if let Some(tokens) = data.get("tokens") {
                state.usage = tokens.clone();
            }
            state.error = data
                .get("error")
                .and_then(|error| error.get("message").or(Some(error)))
                .and_then(Value::as_str)
                .map(str::to_owned);
            Vec::new()
        }
        Event::SessionExecutionFailed => {
            state.error = data
                .get("error")
                .and_then(|error| error.get("message").or(Some(error)))
                .and_then(Value::as_str)
                .map(str::to_owned);
            Vec::new()
        }
        Event::SessionRenamed => vec![session_update(
            session_id,
            json!({
                "sessionUpdate": "session_info_update",
                "title": data.get("title").and_then(Value::as_str).unwrap_or_default(),
            }),
        )],
        Event::SessionTextStarted
        | Event::SessionTextEnded
        | Event::SessionStepStarted
        | Event::SessionStepStreamed
        | Event::SessionExecutionStarted
        | Event::SessionExecutionSucceeded
        | Event::SessionExecutionInterrupted
        | Event::SessionUsageUpdated
        | Event::SessionError
        | Event::SessionPermissions
        | Event::SessionCreated
        | Event::SessionDeleted
        | Event::SessionUpdated
        | Event::SessionInboxEnqueued
        | Event::SessionInboxDelivered
        | Event::SessionToolInputEnded
        | Event::PermissionAsked
        | Event::PermissionReplied
        | Event::ProjectUpdated
        | Event::FormCreated
        | Event::FormReplied
        | Event::FormCancelled
        | Event::ServerConnected => Vec::new(),
        // Additional vocabulary events are forwarded over HTTP SSE; ACP has no
        // equivalent session update for them yet.
        _ => Vec::new(),
    }
}

pub fn session_update(session_id: &str, update: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": { "sessionId": session_id, "update": update },
    })
}

fn usage_update(session_id: &str, tokens: &Value) -> Value {
    let used = tokens.get("input").and_then(Value::as_i64).unwrap_or_default()
        + tokens.get("output").and_then(Value::as_i64).unwrap_or_default();
    session_update(
        session_id,
        json!({
            "sessionUpdate": "usage_update",
            "used": used,
            "size": 200_000,
            "cost": { "amount": 0.0, "currency": "USD" },
        }),
    )
}

/// Reasoning parts are not streamed by the core engine, so emit them once the
/// assistant message is available — before the prompt response is written.
pub fn reasoning_updates(session_id: &str, message: &Message) -> Vec<Value> {
    let Message::Assistant { id, parts, .. } = message else {
        return Vec::new();
    };
    let mut ordinal = 0;
    let mut updates = Vec::new();
    for part in parts {
        if let Part::Reasoning { text, .. } = part {
            if !text.is_empty() {
                updates.push(session_update(
                    session_id,
                    json!({
                        "sessionUpdate": "agent_thought_chunk",
                        "messageId": format!("{id}:reasoning:{ordinal}"),
                        "content": { "type": "text", "text": text },
                    }),
                ));
            }
            ordinal += 1;
        }
    }
    updates
}

/// `ACPReplay.updates` — turn stored messages back into ACP chunks for
/// `session/load`.
pub fn replay_updates(session_id: &str, messages: &[Message], cwd: &str) -> Vec<Value> {
    let mut updates = Vec::new();
    for message in messages {
        match message {
            Message::User { id, text, files, .. } => {
                updates.push(session_update(
                    session_id,
                    json!({
                        "sessionUpdate": "user_message_chunk",
                        "messageId": id,
                        "content": { "type": "text", "text": text },
                    }),
                ));
                for content in crate::content::file_content_chunks(files.as_deref().unwrap_or(&[])) {
                    updates.push(session_update(
                        session_id,
                        json!({
                            "sessionUpdate": "user_message_chunk",
                            "messageId": id,
                            "content": content,
                        }),
                    ));
                }
            }
            Message::Assistant { id, parts, .. } => {
                let mut ordinal = 0;
                for part in parts {
                    match part {
                        Part::Text { text, .. } => {
                            if !text.is_empty() {
                                updates.push(session_update(
                                    session_id,
                                    json!({
                                        "sessionUpdate": "agent_message_chunk",
                                        "messageId": id,
                                        "content": { "type": "text", "text": text },
                                    }),
                                ));
                            }
                        }
                        Part::Reasoning { text, .. } => {
                            if !text.is_empty() {
                                updates.push(session_update(
                                    session_id,
                                    json!({
                                        "sessionUpdate": "agent_thought_chunk",
                                        "messageId": format!("{id}:reasoning:{ordinal}"),
                                        "content": { "type": "text", "text": text },
                                    }),
                                ));
                            }
                            ordinal += 1;
                        }
                        Part::Tool { call_id, tool, state, .. } => {
                            let input = match state {
                                ToolState::Pending { input }
                                | ToolState::Running { input, .. }
                                | ToolState::Completed { input, .. }
                                | ToolState::Error { input, .. } => input.clone(),
                            };
                            let call = tool::pending_tool_call(tool, call_id, &input, None, cwd);
                            updates.push(session_update(
                                session_id,
                                tool_update(session_id, "tool_call", call),
                            ));
                            match state {
                                ToolState::Completed {
                                    content, metadata, ..
                                } => {
                                    let content: Vec<Value> = serde_json::to_value(content)
                                        .ok()
                                        .and_then(|value| value.as_array().cloned())
                                        .unwrap_or_default();
                                    let update = tool::completed_tool_update(
                                        tool,
                                        call_id,
                                        &input,
                                        &content,
                                        Some(metadata),
                                        cwd,
                                    );
                                    updates.push(session_update(
                                        session_id,
                                        tool_update(session_id, "tool_call_update", update),
                                    ));
                                }
                                ToolState::Running { .. } => {
                                    let update = tool::running_tool_update(tool, call_id, &input, cwd);
                                    updates.push(session_update(
                                        session_id,
                                        tool_update(session_id, "tool_call_update", update),
                                    ));
                                }
                                ToolState::Error { error, content, .. } => {
                                    let content: Vec<Value> = serde_json::to_value(content)
                                        .ok()
                                        .and_then(|value| value.as_array().cloned())
                                        .unwrap_or_default();
                                    let update = tool::error_tool_update(
                                        tool,
                                        call_id,
                                        &input,
                                        &content,
                                        None,
                                        &error.message,
                                        cwd,
                                    );
                                    updates.push(session_update(
                                        session_id,
                                        tool_update(session_id, "tool_call_update", update),
                                    ));
                                }
                                ToolState::Pending { .. } => {}
                            }
                        }
                    }
                }
            }
            Message::Idle { .. } => {}
        }
    }
    updates
}

/// `ACPTranslate.response` — stop reason, token usage and retry metadata.
pub fn prompt_response(state: &TurnState, terminal: &str, session_id: &str) -> Value {
    let usage = if state.usage.is_null() {
        Value::Null
    } else {
        let input = state.usage.get("input").and_then(Value::as_i64).unwrap_or_default();
        let output = state.usage.get("output").and_then(Value::as_i64).unwrap_or_default();
        let reasoning = state.usage.get("reasoning").and_then(Value::as_i64).unwrap_or_default();
        let read = state
            .usage
            .get("cache")
            .and_then(|cache| cache.get("read"))
            .and_then(Value::as_i64)
            .unwrap_or_default();
        let write = state
            .usage
            .get("cache")
            .and_then(|cache| cache.get("write"))
            .and_then(Value::as_i64)
            .unwrap_or_default();
        json!({
            "inputTokens": input,
            "outputTokens": output,
            "totalTokens": input + output,
            "thoughtTokens": reasoning,
            "cachedReadTokens": read,
            "cachedWriteTokens": write,
        })
    };
    let stop_reason = if terminal == "interrupted" || state.error.as_deref() == Some("aborted") {
        "cancelled"
    } else if state.finish.as_deref() == Some("length") {
        "max_tokens"
    } else if state.finish.as_deref() == Some("content-filter")
        || state.error.as_deref() == Some("provider.content-filter")
    {
        "refusal"
    } else {
        "end_turn"
    };
    let mut result = json!({ "stopReason": stop_reason });
    if !usage.is_null() {
        result["usage"] = usage;
    }
    if let Some(error) = &state.error {
        result["_meta"] = json!({ "opencode/error": error });
    }
    let _ = session_id;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use opencode_core::event;

    #[test]
    fn tool_events_become_acp_updates() {
        let mut state = TurnState::default();
        let started = event::tool_input_started("ses_1", "msg_1", "call_1", "bash");
        let updates = event_updates(&started, "/tmp", "ses_1", &mut state);
        assert_eq!(updates[0]["params"]["update"]["sessionUpdate"], "tool_call");
        assert_eq!(updates[0]["params"]["update"]["status"], "pending");

        let called = event::tool_called("ses_1", "msg_1", "call_1", json!({"command":"ls"}));
        let updates = event_updates(&called, "/tmp", "ses_1", &mut state);
        assert_eq!(updates[0]["params"]["update"]["status"], "in_progress");

        let success = event::tool_success("ses_1", "msg_1", "call_1", json!([{"type":"text","text":"ok"}]), json!({}));
        let updates = event_updates(&success, "/tmp", "ses_1", &mut state);
        assert_eq!(updates[0]["params"]["update"]["status"], "completed");
        assert_eq!(updates[0]["params"]["update"]["content"][0]["content"]["text"], "ok");
    }
}
