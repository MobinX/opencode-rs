//! Shared wire types matching `@opencode/schema/**` (Zod -> serde).

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type SessionID = String;
pub type MessageID = String;
pub type PartID = String;
pub type ProjectID = String;
pub type ModelID = String;
pub type ProviderID = String;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    #[serde(rename = "providerID")]
    pub provider_id: ProviderID,
    #[serde(rename = "modelID")]
    pub model_id: ModelID,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Part {
    #[serde(rename = "text")]
    Text { id: PartID, text: String },
    #[serde(rename = "reasoning")]
    Reasoning { id: PartID, text: String },
    #[serde(rename = "tool")]
    Tool { id: PartID, call_id: String, tool: String, state: ToolState },
    #[serde(rename = "step-start")]
    StepStart { id: PartID },
    #[serde(rename = "step-finish")]
    StepFinish { id: PartID, reason: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum ToolState {
    Pending { input: Value },
    Running { input: Value, title: String },
    Completed { input: Value, output: String, title: String, metadata: Value },
    Error { input: Value, error: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Message {
    #[serde(rename = "user")]
    User {
        id: MessageID,
        session_id: SessionID,
        parts: Vec<Part>,
        agent: String,
        model: Model,
        created_at: i64,
    },
    #[serde(rename = "assistant")]
    Assistant {
        id: MessageID,
        session_id: SessionID,
        parts: Vec<Part>,
        model: Model,
        provider_id: ProviderID,
        tokens: i64,
        cost: f64,
        finish_reason: String,
        created_at: i64,
    },
}

impl Message {
    pub fn id(&self) -> &str {
        match self {
            Message::User { id, .. } | Message::Assistant { id, .. } => id,
        }
    }

    pub fn text(&self) -> String {
        let parts = match self {
            Message::User { parts, .. } | Message::Assistant { parts, .. } => parts,
        };
        parts
            .iter()
            .filter_map(|part| match part {
                Part::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }
}
