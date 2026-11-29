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
