//! Port of `packages/core/src/event.ts`, `session/event.ts`, `permission.ts`, `pty.ts`.

use opencode_protocol::types::SessionID;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    SessionCreated { session_id: SessionID },
    SessionUpdated { session_id: SessionID },
    SessionDeleted { session_id: SessionID },
    MessageUpdated { session_id: SessionID, message_id: String },
    MessagePartUpdated {
        session_id: SessionID,
        message_id: String,
        part_id: String,
    },
    ToolUpdated { session_id: SessionID, tool: String, title: String },
    PermissionAsked {
        id: String,
        session_id: SessionID,
        permission: String,
        pattern: String,
    },
    PtyStarted { id: String },
    PtyStopped { id: String },
    Compaction { session_id: SessionID, summary: String },
    SubagentStarted { session_id: SessionID, agent: String },
    SubagentFinished { session_id: SessionID },
}

impl Event {
    /// The SSE event name used by the TypeScript server.
    pub fn sse_type(&self) -> &'static str {
        match self {
            Event::SessionCreated { .. } => "session.created",
            Event::SessionUpdated { .. } => "session.updated",
            Event::SessionDeleted { .. } => "session.deleted",
            Event::MessageUpdated { .. } => "message.updated",
            Event::MessagePartUpdated { .. } => "message.part.updated",
            Event::ToolUpdated { .. } => "tool.updated",
            Event::PermissionAsked { .. } => "permission.asked",
            Event::PtyStarted { .. } => "pty.started",
            Event::PtyStopped { .. } => "pty.stopped",
            Event::Compaction { .. } => "session.compacted",
            Event::SubagentStarted { .. } => "subagent.started",
            Event::SubagentFinished { .. } => "subagent.finished",
        }
    }
}
