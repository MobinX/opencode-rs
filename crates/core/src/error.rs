//! Port of `packages/core/src/error.ts`.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("SessionNotFound: {0}")]
    SessionNotFound(String),
    #[error("PermissionDenied: {0}")]
    PermissionDenied(String),
    #[error("OAuth: {0}")]
    OAuth(String),
    #[error("Database: {0}")]
    Database(String),
    #[error("Provider: {0}")]
    Provider(#[from] opencode_ai::Error),
    #[error("Tool: {0}")]
    Tool(#[from] opencode_plugin_abi::Error),
    #[error("Io: {0}")]
    Io(#[from] std::io::Error),
    #[error("Json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Protocol: {0}")]
    Protocol(#[from] opencode_protocol::Error),
    /// CLI usage/validation error; displayed verbatim.
    #[error("{0}")]
    Usage(String),
    #[error("MaxSteps: the agent exceeded the configured step limit")]
    MaxSteps,
}

pub type Result<T> = std::result::Result<T, Error>;
