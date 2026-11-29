//! Shared wire types matching the TS opencode server (v2.2.0) contract.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type SessionID = String;
pub type MessageID = String;
pub type PartID = String;
pub type ProjectID = String;
pub type ModelID = String;
pub type ProviderID = String;

/// `model: { id, providerID }` on assistant messages and model-switch calls.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Model {
    #[serde(rename = "id")]
    pub model_id: ModelID,
    #[serde(rename = "providerID")]
    pub provider_id: ProviderID,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// `snapshot: { start, end?, files? }` on assistant messages.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub start: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

/// Text entry inside tool state `content`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolContent {
    #[serde(rename = "type")]
    pub kind: String, // "text"
    pub text: String,
}

/// `error: { type, message }` on failed tool state and assistant errors.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StructuredError {
    #[serde(rename = "type")]
    pub kind: String,
    pub message: String,
}

/// `time: { created, ran?, completed? }` on tool parts.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolTime {
    pub created: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed: Option<i64>,
}

/// Assistant message content parts (TS `SessionMessageAssistantContent`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Part {
    #[serde(rename = "text")]
    Text {
        #[serde(skip)]
        id: PartID,
        text: String,
    },
    #[serde(rename = "reasoning")]
    Reasoning {
        #[serde(skip)]
        id: PartID,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time: Option<MsgTime>,
    },
    #[serde(rename = "tool")]
    Tool {
        /// Wire `id` is the tool-call id; the part id is internal only.
        #[serde(skip)]
        id: PartID,
        #[serde(rename = "id")]
        call_id: String,
        #[serde(rename = "name")]
        tool: String,
        #[serde(default)]
        executed: bool,
        state: ToolState,
        #[serde(default)]
        time: ToolTime,
    },
}

/// Tool part state (TS `SessionMessageToolState*`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum ToolState {
    Pending { input: Value },
    Running { input: Value, metadata: Value },
    Completed {
        input: Value,
        content: Vec<ToolContent>,
        #[serde(default, skip_serializing_if = "Value::is_null")]
        metadata: Value,
    },
    Error {
        input: Value,
        error: StructuredError,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<Vec<ToolContent>>,
    },
}

impl ToolState {
    /// Output text of a completed state (first content entry).
    pub fn output(&self) -> String {
        match self {
            ToolState::Completed { content, .. } => content
                .first()
                .map(|entry| entry.text.clone())
                .unwrap_or_default(),
            ToolState::Error { error, .. } => error.message.clone(),
            _ => String::new(),
        }
    }
}

/// TS message union: `user | assistant | idle`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Message {
    #[serde(rename = "user")]
    User {
        id: MessageID,
        #[serde(rename = "sessionID", default, skip_serializing_if = "String::is_empty")]
        session_id: SessionID,
        time: MsgTime,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files: Option<Vec<Value>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agents: Option<Vec<Value>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        skills: Option<Vec<Value>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        metadata: Option<Value>,
    },
    #[serde(rename = "assistant")]
    Assistant {
        id: MessageID,
        #[serde(rename = "sessionID", default, skip_serializing_if = "String::is_empty")]
        session_id: SessionID,
        time: MsgTime,
        agent: String,
        model: Model,
        /// Serialized as `content` (TS shape); internal name kept as `parts`.
        #[serde(rename = "content", default, skip_serializing_if = "Vec::is_empty")]
        parts: Vec<Part>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        snapshot: Option<Snapshot>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finish: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        raw_finish: Option<String>,
        #[serde(default)]
        cost: f64,
        #[serde(default)]
        tokens: TokenUsage,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<StructuredError>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        retry: Option<Value>,
    },
    #[serde(rename = "idle")]
    Idle {
        id: MessageID,
        #[serde(rename = "sessionID", default, skip_serializing_if = "String::is_empty")]
        session_id: SessionID,
        time: MsgTime,
        outcome: String,
    },
}

/// `MessageV2.Time` — created plus optional streaming milestones.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MsgTime {
    pub created: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streamed: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed: Option<i64>,
}

/// `TokenUsage` — input/output/reasoning plus cache read/write counts.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    #[serde(default)]
    pub input: i64,
    #[serde(default)]
    pub output: i64,
    #[serde(default)]
    pub reasoning: i64,
    #[serde(default)]
    pub cache: CacheUsage,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheUsage {
    #[serde(default)]
    pub read: i64,
    #[serde(default)]
    pub write: i64,
}

impl Message {
    pub fn id(&self) -> &str {
        match self {
            Message::User { id, .. }
            | Message::Assistant { id, .. }
            | Message::Idle { id, .. } => id,
        }
    }

    pub fn session(&self) -> &str {
        match self {
            Message::User { session_id, .. }
            | Message::Assistant { session_id, .. }
            | Message::Idle { session_id, .. } => session_id,
        }
    }

    pub fn time(&self) -> MsgTime {
        match self {
            Message::User { time, .. }
            | Message::Assistant { time, .. }
            | Message::Idle { time, .. } => *time,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Message::User { text, .. } => text.clone(),
            Message::Assistant { parts, .. } => parts
                .iter()
                .filter_map(|part| match part {
                    Part::Text { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(""),
            Message::Idle { .. } => String::new(),
        }
    }
}
