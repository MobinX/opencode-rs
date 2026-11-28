//! Port of `packages/core/src/session/compaction.ts`.

use super::schema::Message;
use super::history::History;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionResult {
    pub messages: Vec<Message>,
    pub summary: String,
}

/// Replace the oldest messages with a single summary message once the
/// history exceeds `threshold`. Mirrors the TS compaction shape.
pub fn compact(history: &History, threshold: usize) -> CompactionResult {
    if history.messages.len() <= threshold {
        return CompactionResult {
            messages: history.messages.clone(),
            summary: String::new(),
        };
    }
    let split = history.messages.len().saturating_sub(threshold / 2);
    let summary = history.messages[..split]
        .iter()
        .map(|message| message.text())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(4000)
        .collect::<String>();
    let mut messages = vec![super::message::user("__compaction__", &format!("Summary of earlier conversation:\n{summary}"))];
    messages.extend_from_slice(&history.messages[split..]);
    CompactionResult { messages, summary }
}


#[cfg(test)]
mod tests {
    use super::compact;
    use crate::session::history::History;
    use crate::session::message;

    #[test]
    fn compact_summarizes_old_messages() {
        let mut history = History::default();
        for index in 0..8 {
            history.append(message::user("ses-test", &format!("message {index}")));
        }
        let result = compact(&history, 4);
        assert!(result.messages.len() < history.messages.len());
        assert!(result.summary.contains("message"));
    }
}
