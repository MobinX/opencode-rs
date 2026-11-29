//! Port of `packages/ai/src/effect/error.ts` (`ToolFailure`, provider errors).

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("MissingCredentials: {0}")]
    MissingCredentials(String),
    #[error("ProviderError: {0}")]
    Provider(String),
    #[error("HttpError: {0}")]
    Http(#[from] opencode_fetch::Error),
    #[error("JsonError: {0}")]
    Json(#[from] serde_json::Error),
    #[error("StreamClosed")]
    StreamClosed,
}
