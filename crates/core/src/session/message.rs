//! Message factories matching TS `Session.MessageV2` shapes.

use opencode_protocol::types::{Message, Model, MsgTime, Part, TokenUsage};
use opencode_util::uid;

pub fn user(session_id: &str, text: &str) -> Message {
    user_with_files(session_id, text, None)
}

/// Like `user`, but records the attachments (TS `Prompt.FileAttachment`-style
/// metadata: `{ type: "file", url, filename, mime }`) on the stored row.
pub fn user_with_files(session_id: &str, text: &str, files: Option<Vec<serde_json::Value>>) -> Message {
    Message::User {
        id: uid("msg"),
        session_id: session_id.to_owned(),
        time: MsgTime {
            created: opencode_util::now_ms() as i64,
            ..MsgTime::default()
        },
        text: text.to_owned(),
        files,
        agents: None,
        skills: None,
        metadata: None,
    }
}

pub fn assistant(session_id: &str, model: Model) -> Message {
    Message::Assistant {
        id: uid("msg"),
        session_id: session_id.to_owned(),
        time: MsgTime {
            created: opencode_util::now_ms() as i64,
            ..MsgTime::default()
        },
        agent: "build".to_owned(),
        model,
        parts: Vec::new(),
        snapshot: None,
        finish: None,
        raw_finish: None,
        tokens: TokenUsage::default(),
        cost: 0.0,
        error: None,
        retry: None,
    }
}

/// The synthetic idle row TS appends after each turn.
pub fn idle(session_id: &str, outcome: &str) -> Message {
    Message::Idle {
        id: uid("msg"),
        session_id: session_id.to_owned(),
        time: MsgTime {
            created: opencode_util::now_ms() as i64,
            ..MsgTime::default()
        },
        outcome: outcome.to_owned(),
    }
}

/// Convenience text part with a fresh part id.
pub fn text_part(text: &str) -> Part {
    Part::Text {
        id: uid("prt"),
        text: text.to_owned(),
    }
}
