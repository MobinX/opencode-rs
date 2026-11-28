//! Port of `packages/core/src/session/message.ts` (`SessionMessage`).

use opencode_util::uid;
use opencode_protocol::types::{Message, Model, Part};

pub fn user(session_id: &str, text: &str) -> Message {
    Message::User {
        id: uid("msg"),
        session_id: session_id.to_owned(),
        parts: vec![Part::Text {
            id: uid("prt"),
            text: text.to_owned(),
        }],
        agent: "build".to_owned(),
        model: Model::default(),
        created_at: opencode_util::now_ms(),
    }
}

pub fn assistant(session_id: &str, text: &str, model: Model, provider_id: String) -> Message {
    Message::Assistant {
        id: uid("msg"),
        session_id: session_id.to_owned(),
        parts: vec![Part::Text {
            id: uid("prt"),
            text: text.to_owned(),
        }],
        model,
        provider_id,
        tokens: 0,
        cost: 0.0,
        finish_reason: "stop".to_owned(),
        created_at: opencode_util::now_ms(),
    }
}
