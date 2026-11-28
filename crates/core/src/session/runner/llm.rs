//! Port of `packages/core/src/session/runner/to-llm-message.ts`.

use opencode_ai::ChatMessage;

/// Convert stored parts to a single provider message.
pub fn text_of(parts: &[crate::session::schema::Part]) -> String {
    parts
        .iter()
        .filter_map(|part| match part {
            crate::session::schema::Part::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("")
}

pub fn to_chat(role: &str, content: String) -> Option<ChatMessage> {
    if content.is_empty() {
        return None;
    }
    Some(ChatMessage {
        role: role.to_owned(),
        content,
        tool_calls: None,
        tool_call_id: None,
    })
}
