//! Port of `packages/protocol/src/errors.ts`.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("LocationNotFoundError: {0}")]
    LocationNotFound(String),
    #[error("InvalidRequestError: {0}")]
    InvalidRequest(String),
    #[error("SessionNotFoundError: {0}")]
    SessionNotFound(String),
    #[error("RequestError: {status} {body}")]
    Request { status: u16, body: String },
    #[error("TransportError: {0}")]
    Transport(#[from] opencode_fetch::Error),
    #[error("JsonError: {0}")]
    Json(#[from] serde_json::Error),
}

impl Error {
    /// Decode the TS typed error envelope (`{ "_tag": ..., message, ... }`)
    /// into a Rust variant. Unknown tags fall back to `Request`.
    pub fn from_response(status: u16, body: &str) -> Self {
        let value: serde_json::Value = match serde_json::from_str(body) {
            Ok(value) => value,
            Err(_) => return Self::Request { status, body: body.to_owned() },
        };
        let tag = value.get("_tag").and_then(serde_json::Value::as_str).unwrap_or_default();
        let message = value
            .get("message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(body)
            .to_owned();
        match tag {
            "LocationNotFoundError" => Self::LocationNotFound(message),
            "InvalidRequestError" => Self::InvalidRequest(message),
            "SessionNotFoundError" => Self::SessionNotFound(message),
            _ => Self::Request { status, body: body.to_owned() },
        }
    }
}
