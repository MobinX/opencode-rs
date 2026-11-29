//! Structured plugin errors.
//!
//! `promise/tool.ts` exports `Tool.Error` (`{ _tag, message, metadata }`) and
//! `rpc.ts` exports a tagged `{ type, message, data }` failure. The native ABI
//! carries the same information as a tag, a message and a JSON data blob; see
//! [`crate::abi::ErrorAbi`].

use serde_json::{json, Map, Value};
use thiserror::Error;

/// Numeric tag used by the C ABI. The order is stable: old hosts read only the
/// code and the message.
pub const ERROR_OK: u32 = 0;
pub const ERROR_TOOL_NOT_FOUND: u32 = 1;
pub const ERROR_TOOL_FAILURE: u32 = 2;
pub const ERROR_INVALID_INPUT: u32 = 3;
pub const ERROR_PERMISSION_DENIED: u32 = 4;
pub const ERROR_INTERRUPTED: u32 = 5;
pub const ERROR_NOT_FOUND: u32 = 6;
pub const ERROR_STORAGE: u32 = 7;
pub const ERROR_RPC: u32 = 8;
pub const ERROR_UNSUPPORTED: u32 = 9;
pub const ERROR_INTERNAL: u32 = 10;

#[derive(Clone, Debug, Error, PartialEq)]
pub enum Error {
    #[error("ToolNotFound: {0}")]
    ToolNotFound(String),
    #[error("ToolFailure: {0}")]
    ToolFailure(String),
    #[error("InvalidInput: {0}")]
    InvalidInput(String),
    #[error("PermissionDenied: {0}")]
    PermissionDenied(String),
    #[error("Interrupted: {0}")]
    Interrupted(String),
    #[error("NotFound: {0}")]
    NotFound(String),
    #[error("Storage: {0}")]
    Storage(String),
    #[error("Rpc({tag}): {message}")]
    Rpc {
        tag: String,
        message: String,
        data: Option<Value>,
    },
    #[error("Unsupported: {0}")]
    Unsupported(String),
    #[error("Internal: {0}")]
    Internal(String),
}

impl Error {
    /// The TS-style error tag (`Tool.Error`, `PermissionDenied`, ...).
    pub fn tag(&self) -> String {
        match self {
            Error::ToolNotFound(_) => "ToolNotFound".into(),
            Error::ToolFailure(_) => "Tool.Error".into(),
            Error::InvalidInput(_) => "InvalidInput".into(),
            Error::PermissionDenied(_) => "PermissionDenied".into(),
            Error::Interrupted(_) => "Interrupted".into(),
            Error::NotFound(_) => "NotFound".into(),
            Error::Storage(_) => "StorageError".into(),
            Error::Rpc { tag, .. } => tag.clone(),
            Error::Unsupported(_) => "Unsupported".into(),
            Error::Internal(_) => "InternalError".into(),
        }
    }

    /// The C ABI numeric tag.
    pub fn code(&self) -> u32 {
        match self {
            Error::ToolNotFound(_) => ERROR_TOOL_NOT_FOUND,
            Error::ToolFailure(_) => ERROR_TOOL_FAILURE,
            Error::InvalidInput(_) => ERROR_INVALID_INPUT,
            Error::PermissionDenied(_) => ERROR_PERMISSION_DENIED,
            Error::Interrupted(_) => ERROR_INTERRUPTED,
            Error::NotFound(_) => ERROR_NOT_FOUND,
            Error::Storage(_) => ERROR_STORAGE,
            Error::Rpc { .. } => ERROR_RPC,
            Error::Unsupported(_) => ERROR_UNSUPPORTED,
            Error::Internal(_) => ERROR_INTERNAL,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Error::Rpc { message, .. } => message.clone(),
            other => {
                let text = other.to_string();
                text.split_once(": ").map(|(_, rest)| rest.to_owned()).unwrap_or(text)
            }
        }
    }

    /// Extra structured data carried to the host (RPC errors carry `data`,
    /// tool errors carry `metadata`).
    pub fn data(&self) -> Option<Value> {
        match self {
            Error::Rpc { data, .. } => data.clone(),
            _ => None,
        }
    }

    pub fn with_data(mut self, data: Value) -> Self {
        if let Error::Rpc { data: slot, .. } = &mut self {
            *slot = Some(data);
        } else {
            self = Error::Internal(format!("{} {}", self.tag(), self.message())).with_data(data);
        }
        self
    }

    /// The JSON shape a TS plugin sees for a tool failure.
    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("_tag".into(), Value::String(self.tag()));
        object.insert("message".into(), Value::String(self.message()));
        if let Some(data) = self.data() {
            object.insert("metadata".into(), data);
        }
        Value::Object(object)
    }

    /// Rebuild an error from a C ABI code, tag and message.
    pub fn from_abi(code: u32, tag: &str, message: &str, data: Option<Value>) -> Self {
        let is_rpc = code == ERROR_RPC;
        let extra_data = data.clone();
        let error = match code {
            ERROR_TOOL_NOT_FOUND => Error::ToolNotFound(message.into()),
            ERROR_TOOL_FAILURE => Error::ToolFailure(message.into()),
            ERROR_INVALID_INPUT => Error::InvalidInput(message.into()),
            ERROR_PERMISSION_DENIED => Error::PermissionDenied(message.into()),
            ERROR_INTERRUPTED => Error::Interrupted(message.into()),
            ERROR_NOT_FOUND => Error::NotFound(message.into()),
            ERROR_STORAGE => Error::Storage(message.into()),
            ERROR_RPC => Error::Rpc {
                tag: if tag.is_empty() { "rpc.internal".into() } else { tag.into() },
                message: message.into(),
                data,
            },
            ERROR_UNSUPPORTED => Error::Unsupported(message.into()),
            ERROR_INTERNAL => Error::Internal(message.into()),
            _ => Error::Internal(message.into()),
        };
        match extra_data {
            Some(data) if !is_rpc => error.with_data(data),
            _ => error,
        }
    }

    /// Build a tagged RPC failure (`Rpc.ErrorFactory` in TS).
    pub fn rpc(tag: impl Into<String>, message: impl Into<String>) -> Self {
        Error::Rpc {
            tag: tag.into(),
            message: message.into(),
            data: None,
        }
    }
}

impl From<String> for Error {
    fn from(value: String) -> Self {
        Error::ToolFailure(value)
    }
}

impl From<&str> for Error {
    fn from(value: &str) -> Self {
        Error::ToolFailure(value.to_owned())
    }
}

impl From<serde_json::Error> for Error {
    fn from(value: serde_json::Error) -> Self {
        Error::InvalidInput(value.to_string())
    }
}

/// Convenience for error-data maps in hooks and results.
pub fn metadata(pairs: impl IntoIterator<Item = (String, Value)>) -> Value {
    Value::Object(pairs.into_iter().collect::<Map<_, _>>())
}

/// A one-field metadata object, mirroring `Tool.Error` metadata.
pub fn single_metadata(key: impl Into<String>, value: impl Into<Value>) -> Value {
    json!({ key.into(): value.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_json_match_the_ts_error_shape() {
        let error = Error::ToolFailure("boom".into());
        assert_eq!(error.tag(), "Tool.Error");
        assert_eq!(error.code(), ERROR_TOOL_FAILURE);
        assert_eq!(error.message(), "boom");
        assert_eq!(error.to_json(), json!({ "_tag": "Tool.Error", "message": "boom" }));
    }

    #[test]
    fn rpc_errors_round_trip_through_codes() {
        let error = Error::rpc("rpc.invalid_input", "bad").with_data(json!({ "field": "x" }));
        let rebuilt = Error::from_abi(error.code(), &error.tag(), &error.message(), error.data());
        assert_eq!(rebuilt, error);
    }
}
