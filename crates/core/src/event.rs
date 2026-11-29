//! Server events matching the TS opencode v2.2.0 wire vocabulary.
//!
//! Each event carries a `data` payload; the SSE wire wraps it as
//! `{ id, created (epoch ms), type, data }` with `data: {...}\n\n` frames.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Name on the wire — the TS server event type enum (40 entries).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Event {
    #[serde(rename = "session.permissions")]
    SessionPermissions,
    /// Current TS permission event vocabulary (`packages/schema/src/permission.ts`).
    #[serde(rename = "permission.asked")]
    PermissionAsked,
    #[serde(rename = "permission.replied")]
    PermissionReplied,
    #[serde(rename = "session.created")]
    SessionCreated,
    #[serde(rename = "session.deleted")]
    SessionDeleted,
    #[serde(rename = "session.renamed")]
    SessionRenamed,
    #[serde(rename = "session.updated")]
    SessionUpdated,

    #[serde(rename = "session.error")]
    SessionError,
    #[serde(rename = "session.inbox.enqueued")]
    SessionInboxEnqueued,
    #[serde(rename = "session.inbox.delivered")]
    SessionInboxDelivered,
    #[serde(rename = "session.execution.started")]
    SessionExecutionStarted,
    #[serde(rename = "session.execution.succeeded")]
    SessionExecutionSucceeded,
    #[serde(rename = "session.execution.failed")]
    SessionExecutionFailed,
    #[serde(rename = "session.execution.interrupted")]
    SessionExecutionInterrupted,
    #[serde(rename = "session.step.started")]
    SessionStepStarted,
    #[serde(rename = "session.step.streamed")]
    SessionStepStreamed,
    #[serde(rename = "session.step.ended")]
    SessionStepEnded,
    #[serde(rename = "session.step.failed")]
    SessionStepFailed,
    #[serde(rename = "session.usage.updated")]
    SessionUsageUpdated,
    #[serde(rename = "session.text.started")]
    SessionTextStarted,
    #[serde(rename = "session.text.delta")]
    SessionTextDelta,
    #[serde(rename = "session.text.ended")]
    SessionTextEnded,
    #[serde(rename = "session.tool.input.started")]
    SessionToolInputStarted,
    #[serde(rename = "session.tool.input.ended")]
    SessionToolInputEnded,
    #[serde(rename = "session.tool.called")]
    SessionToolCalled,
    #[serde(rename = "session.tool.success")]
    SessionToolSuccess,
    #[serde(rename = "session.tool.failed")]
    SessionToolFailed,
    #[serde(rename = "project.updated")]
    ProjectUpdated,
    #[serde(rename = "form.created")]
    FormCreated,
    #[serde(rename = "form.replied")]
    FormReplied,
    #[serde(rename = "form.cancelled")]
    FormCancelled,
    #[serde(rename = "server.connected")]
    ServerConnected,
}

impl Event {
    pub fn name(&self) -> &'static str {
        match self {
            Self::SessionPermissions => "session.permissions",
            Self::PermissionAsked => "permission.asked",
            Self::PermissionReplied => "permission.replied",
            Self::SessionCreated => "session.created",
            Self::SessionDeleted => "session.deleted",
            Self::SessionRenamed => "session.renamed",
            Self::SessionUpdated => "session.updated",
            Self::SessionError => "session.error",
            Self::SessionInboxEnqueued => "session.inbox.enqueued",
            Self::SessionInboxDelivered => "session.inbox.delivered",
            Self::SessionExecutionStarted => "session.execution.started",
            Self::SessionExecutionSucceeded => "session.execution.succeeded",
            Self::SessionExecutionFailed => "session.execution.failed",
            Self::SessionExecutionInterrupted => "session.execution.interrupted",
            Self::SessionStepStarted => "session.step.started",
            Self::SessionStepStreamed => "session.step.streamed",
            Self::SessionStepEnded => "session.step.ended",
            Self::SessionStepFailed => "session.step.failed",
            Self::SessionUsageUpdated => "session.usage.updated",
            Self::SessionTextStarted => "session.text.started",
            Self::SessionTextDelta => "session.text.delta",
            Self::SessionTextEnded => "session.text.ended",
            Self::SessionToolInputStarted => "session.tool.input.started",
            Self::SessionToolInputEnded => "session.tool.input.ended",
            Self::SessionToolCalled => "session.tool.called",
            Self::SessionToolSuccess => "session.tool.success",
            Self::SessionToolFailed => "session.tool.failed",
            Self::ProjectUpdated => "project.updated",
            Self::FormCreated => "form.created",
            Self::FormReplied => "form.replied",
            Self::FormCancelled => "form.cancelled",
            Self::ServerConnected => "server.connected",
        }
    }
}

/// A published event with its payload (the envelope's `data` value).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Payload {
    #[serde(rename = "type")]
    pub r#type: Event,
    pub data: Value,
}

#[allow(non_snake_case)]
mod shape {
    use serde_json::{json, Value};

    /// Random two-word slug like TS `session.slug` ("neon-lagoon").
    pub fn slug() -> String {
        const A: [&str; 16] = [
            "neon", "amber", "quiet", "swift", "lunar", "brave", "ivory", "crisp",
            "vivid", "noble", "rapid", "solar", "misty", "bold", "frost", "opal",
        ];
        const B: [&str; 16] = [
            "lagoon", "harbor", "meadow", "summit", "canyon", "forest", "reef", "prairie",
            "glacier", "valley", "island", "tundra", "basin", "ridge", "delta", "grove",
        ];
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as usize)
            .unwrap_or(0);
        format!("{}-{}", A[seed % 16], B[(seed / 7 + 3) % 16])
    }

    pub fn session_created(
        id: &str,
        directory: &str,
        project_id: &str,
        title: &str,
    ) -> Value {
        json!({
            "sessionID": id,
            "slug": slug(),
            "version": crate::event::SERVER_VERSION,
            "projectID": project_id,
            "location": { "directory": directory },
            "subpath": "",
            "title": title,
        })
    }

    pub fn project_updated(project_id: &str, directory: &str) -> Value {
        json!({
            "id": project_id,
            "canonical": directory,
            "vcs": "git",
            "time": { "created": opencode_util::now_ms(), "updated": opencode_util::now_ms(), "active": opencode_util::now_ms() },
            "sandboxes": [],
        })
    }

    pub fn session_deleted(id: &str) -> Value {
        json!({ "info": id })
    }

    pub fn session_error(error: Option<Value>) -> Value {
        json!({ "error": error })
    }

    pub fn execution_started(sessionID: &str) -> Value {
        json!({ "sessionID": sessionID })
    }

    pub fn inbox_enqueued(inbox_id: &str, session_id: &str, text: &str, delivery: &str) -> Value {
        json!({
            "inboxID": inbox_id,
            "sessionID": session_id,
            "item": { "type": "user", "payload": { "text": text }, "delivery": delivery },
        })
    }

    pub fn inbox_delivered(session_id: &str, inbox_id: &str) -> Value {
        json!({ "sessionID": session_id, "inboxID": inbox_id })
    }

    pub fn step_started(
        sessionID: &str,
        assistantMessageID: &str,
        agent: &str,
        model: Value,
        snapshot: &str,
    ) -> Value {
        json!({
            "sessionID": sessionID,
            "assistantMessageID": assistantMessageID,
            "agent": agent,
            "model": model,
            "snapshot": snapshot,
            "started": opencode_util::now_ms(),
        })
    }

    pub fn step_streamed(sessionID: &str, assistantMessageID: &str) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID })
    }

    pub fn step_ended(
        sessionID: &str,
        assistantMessageID: &str,
        finish: &str,
        raw_finish: &str,
        tokens: Value,
        cost: f64,
        snapshot: &str,
    ) -> Value {
        json!({
            "sessionID": sessionID,
            "assistantMessageID": assistantMessageID,
            "finish": finish,
            "rawFinish": raw_finish,
            "tokens": tokens,
            "cost": cost,
            "snapshot": snapshot,
            "files": [],
        })
    }

    pub fn usage_updated(sessionID: &str, cost: f64, tokens: Value) -> Value {
        json!({ "sessionID": sessionID, "cost": cost, "tokens": tokens })
    }

    pub fn text_started(sessionID: &str, assistantMessageID: &str, ordinal: usize) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "ordinal": ordinal })
    }

    pub fn text_delta(sessionID: &str, assistantMessageID: &str, ordinal: usize, delta: &str) -> Value {
        json!({
            "sessionID": sessionID,
            "assistantMessageID": assistantMessageID,
            "ordinal": ordinal,
            "delta": delta,
        })
    }

    pub fn text_ended(sessionID: &str, assistantMessageID: &str, ordinal: usize, text: &str) -> Value {
        json!({
            "sessionID": sessionID,
            "assistantMessageID": assistantMessageID,
            "ordinal": ordinal,
            "text": text,
        })
    }

    pub fn tool_input_started(sessionID: &str, assistantMessageID: &str, id: &str, name: &str) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "id": id, "name": name })
    }

    pub fn tool_input_ended(sessionID: &str, assistantMessageID: &str, id: &str, text: &str) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "id": id, "text": text })
    }

    pub fn tool_called(sessionID: &str, assistantMessageID: &str, id: &str, input: Value) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "id": id, "input": input, "executed": false })
    }

    pub fn tool_success(sessionID: &str, assistantMessageID: &str, id: &str, content: Value, metadata: Value) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "id": id, "content": content, "metadata": metadata, "executed": false })
    }

    pub fn tool_failed(sessionID: &str, assistantMessageID: &str, id: &str, error: Value) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "id": id, "error": error })
    }

    pub fn permission_asked(ask: Value) -> Value {
        ask
    }

    pub fn permission_replied(sessionID: &str, requestID: &str, response: &str) -> Value {
        json!({
            "sessionID": sessionID,
            "requestID": requestID,
            "response": response,
        })
    }

    pub fn session_error_event(sessionID: &str, error: Value) -> Value {
        json!({ "sessionID": sessionID, "error": error })
    }

    /// Real `permission.asked` payload: the `Permission.Request` wire shape.
    pub fn permission_asked_wire(request: Value) -> Value {
        request
    }

    /// Real `permission.replied` payload: `{ sessionID, requestID, reply }`.
    pub fn permission_replied_wire(sessionID: &str, requestID: &str, reply: &str) -> Value {
        json!({
            "sessionID": sessionID,
            "requestID": requestID,
            "reply": reply,
        })
    }
}

pub use shape::slug;

pub fn permission_asked(ask: Value) -> Payload { p(Event::SessionPermissions, shape::permission_asked(ask)) }
pub fn permission_replied(session_id: &str, request_id: &str, response: &str) -> Payload { p(Event::SessionPermissions, shape::permission_replied(session_id, request_id, response)) }
/// Current TS event: `permission.asked` with a `Permission.Request` payload.
pub fn permission_asked_event(request: Value) -> Payload { p(Event::PermissionAsked, shape::permission_asked_wire(request)) }
/// Current TS event: `permission.replied` with `{ sessionID, requestID, reply }`.
pub fn permission_replied_event(session_id: &str, request_id: &str, reply: &str) -> Payload { p(Event::PermissionReplied, shape::permission_replied_wire(session_id, request_id, reply)) }
pub fn session_created(id: &str, directory: &str, project_id: &str, title: &str) -> Payload { p(Event::SessionCreated, shape::session_created(id, directory, project_id, title)) }
pub fn project_updated(project_id: &str, directory: &str) -> Payload { p(Event::ProjectUpdated, shape::project_updated(project_id, directory)) }
pub fn session_deleted(id: &str) -> Payload { p(Event::SessionDeleted, shape::session_deleted(id)) }
pub fn session_updated(info: Value) -> Payload { p(Event::SessionUpdated, serde_json::json!({ "info": info })) }
pub fn session_renamed(session_id: &str, title: &str) -> Payload { p(Event::SessionRenamed, serde_json::json!({ "sessionID": session_id, "title": title })) }
pub fn session_error(error: Option<Value>) -> Payload { p(Event::SessionError, shape::session_error(error)) }
pub fn execution_started(session_id: &str) -> Payload { p(Event::SessionExecutionStarted, shape::execution_started(session_id)) }
pub fn execution_succeeded(session_id: &str) -> Payload { p(Event::SessionExecutionSucceeded, shape::execution_started(session_id)) }
pub fn execution_failed(session_id: &str, error: Value) -> Payload { p(Event::SessionExecutionFailed, shape::session_error_event(session_id, error)) }
pub fn execution_interrupted(session_id: &str) -> Payload { p(Event::SessionExecutionInterrupted, shape::execution_started(session_id)) }
pub fn inbox_enqueued(inbox_id: &str, session_id: &str, text: &str, delivery: &str) -> Payload { p(Event::SessionInboxEnqueued, shape::inbox_enqueued(inbox_id, session_id, text, delivery)) }
pub fn inbox_delivered(session_id: &str, inbox_id: &str) -> Payload { p(Event::SessionInboxDelivered, shape::inbox_delivered(session_id, inbox_id)) }
pub fn step_started(session_id: &str, assistant_message_id: &str, agent: &str, model: Value, snapshot: &str) -> Payload { p(Event::SessionStepStarted, shape::step_started(session_id, assistant_message_id, agent, model, snapshot)) }
pub fn step_streamed(session_id: &str, assistant_message_id: &str) -> Payload { p(Event::SessionStepStreamed, shape::step_streamed(session_id, assistant_message_id)) }
pub fn step_ended(session_id: &str, assistant_message_id: &str, finish: &str, raw_finish: &str, tokens: Value, cost: f64, snapshot: &str) -> Payload { p(Event::SessionStepEnded, shape::step_ended(session_id, assistant_message_id, finish, raw_finish, tokens, cost, snapshot)) }
pub fn usage_updated(session_id: &str, cost: f64, tokens: Value) -> Payload { p(Event::SessionUsageUpdated, shape::usage_updated(session_id, cost, tokens)) }
pub fn text_started(session_id: &str, assistant_message_id: &str, ordinal: usize) -> Payload { p(Event::SessionTextStarted, shape::text_started(session_id, assistant_message_id, ordinal)) }
pub fn text_delta(session_id: &str, assistant_message_id: &str, ordinal: usize, delta: &str) -> Payload { p(Event::SessionTextDelta, shape::text_delta(session_id, assistant_message_id, ordinal, delta)) }
pub fn text_ended(session_id: &str, assistant_message_id: &str, ordinal: usize, text: &str) -> Payload { p(Event::SessionTextEnded, shape::text_ended(session_id, assistant_message_id, ordinal, text)) }
pub fn tool_input_started(session_id: &str, assistant_message_id: &str, id: &str, name: &str) -> Payload { p(Event::SessionToolInputStarted, shape::tool_input_started(session_id, assistant_message_id, id, name)) }
pub fn tool_input_ended(session_id: &str, assistant_message_id: &str, id: &str, text: &str) -> Payload { p(Event::SessionToolInputEnded, shape::tool_input_ended(session_id, assistant_message_id, id, text)) }
pub fn tool_called(session_id: &str, assistant_message_id: &str, id: &str, input: Value) -> Payload { p(Event::SessionToolCalled, shape::tool_called(session_id, assistant_message_id, id, input)) }
pub fn tool_success(session_id: &str, assistant_message_id: &str, id: &str, content: Value, metadata: Value) -> Payload { p(Event::SessionToolSuccess, shape::tool_success(session_id, assistant_message_id, id, content, metadata)) }
pub fn tool_failed(session_id: &str, assistant_message_id: &str, id: &str, error: Value) -> Payload { p(Event::SessionToolFailed, shape::tool_failed(session_id, assistant_message_id, id, error)) }
pub fn form_created(form: Value) -> Payload { p(Event::FormCreated, json!({ "form": form })) }
pub fn form_replied(id: &str, session_id: &str, answer: Value) -> Payload { p(Event::FormReplied, json!({ "id": id, "sessionID": session_id, "answer": answer })) }
pub fn form_cancelled(id: &str, session_id: &str) -> Payload { p(Event::FormCancelled, json!({ "id": id, "sessionID": session_id })) }
pub fn server_connected() -> Payload { p(Event::ServerConnected, serde_json::json!({})) }
pub fn pty_started(id: &str) -> Payload { p(Event::SessionToolCalled, serde_json::json!({ "pty": id, "status": "started" })) }
pub fn pty_stopped(id: &str) -> Payload { p(Event::SessionToolCalled, serde_json::json!({ "pty": id, "status": "stopped" })) }

fn p(r#type: Event, data: Value) -> Payload {
    Payload { r#type, data }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_events_use_ts_names_and_payloads() {
        assert_eq!(Event::PermissionAsked.name(), "permission.asked");
        assert_eq!(Event::PermissionReplied.name(), "permission.replied");
        assert_eq!(Event::SessionPermissions.name(), "session.permissions");
        let asked = permission_asked_event(json!({ "id": "per_1", "sessionID": "ses_1" }));
        assert_eq!(asked.r#type, Event::PermissionAsked);
        assert_eq!(asked.data["id"], "per_1");
        let replied = permission_replied_event("ses_1", "per_1", "reject");
        assert_eq!(replied.r#type, Event::PermissionReplied);
        assert_eq!(replied.data["reply"], "reject");
        assert_eq!(replied.data["requestID"], "per_1");
    }
}

/// Version the TS server reports on the wire.
pub const SERVER_VERSION: &str = "2.2.0";

impl Payload {
    pub fn to_sse(&self, id: &str) -> String {
        // server.connected carries no `created` on the TS wire.
        let mut frame = json!({
            "id": id,
            "type": self.r#type.name(),
            "data": self.data,
        });
        if self.r#type != Event::ServerConnected {
            frame["created"] = json!(opencode_util::now_ms());
        }
        format!("data: {frame}\n\n")
    }
}
