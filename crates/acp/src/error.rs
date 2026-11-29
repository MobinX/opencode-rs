//! Typed ACP errors — port of `packages/cli/src/acp/error.ts`.
//!
//! Every failure carries a JSON-RPC code and a `data` object, so clients can
//! distinguish "session not found" from "auth required" instead of showing a
//! generic internal error.

use crate::protocol::{
    rpc_error, AUTH_REQUIRED, INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST, METHOD_NOT_FOUND,
    RESOURCE_NOT_FOUND, Response,
};
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct RequestError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl RequestError {
    pub fn new(code: i64, message: impl Into<String>, data: Option<Value>) -> Self {
        Self {
            code,
            message: message.into(),
            data,
        }
    }

    pub fn to_value(&self) -> Value {
        rpc_error(self.code, self.message.clone(), self.data.clone())
    }

    pub fn into_response(self, id: Value) -> Response {
        Response {
            jsonrpc: "2.0".to_owned(),
            id,
            result: None,
            error: Some(self.to_value()),
            deferred: false,
        }
    }

    pub fn session_not_found(session_id: &str) -> Self {
        Self::new(
            INVALID_PARAMS,
            format!("session not found: {session_id}"),
            Some(json!({ "sessionId": session_id })),
        )
    }

    pub fn session_directory_mismatch(session_id: &str, cwd: &str, directory: &str) -> Self {
        Self::new(
            INVALID_PARAMS,
            format!("session {session_id} does not belong to cwd: {cwd}"),
            Some(json!({ "sessionId": session_id, "cwd": cwd, "directory": directory })),
        )
    }

    pub fn invalid_config_option(config_id: &str) -> Self {
        Self::new(
            INVALID_PARAMS,
            format!("unknown config option: {config_id}"),
            Some(json!({ "configId": config_id })),
        )
    }

    pub fn invalid_model(model_id: &str, provider_id: Option<&str>) -> Self {
        Self::new(
            INVALID_PARAMS,
            format!("model not found: {model_id}"),
            Some(json!({ "modelId": model_id, "providerId": provider_id })),
        )
    }

    pub fn invalid_effort(effort: &str) -> Self {
        Self::new(
            INVALID_PARAMS,
            format!("effort not found: {effort}"),
            Some(json!({ "effort": effort })),
        )
    }

    pub fn invalid_mode(mode: &str) -> Self {
        Self::new(
            INVALID_PARAMS,
            format!("mode not found: {mode}"),
            Some(json!({ "mode": mode })),
        )
    }

    pub fn invalid_additional_directory(directory: &str) -> Self {
        Self::new(
            INVALID_PARAMS,
            format!("additional directory must be an absolute path without glob characters: {directory}"),
            Some(json!({ "additionalDirectory": directory })),
        )
    }

    pub fn invalid_request(message: impl Into<String>, field: Option<&str>) -> Self {
        let data = match field {
            Some(field) => json!({ "field": field }),
            None => json!({}),
        };
        Self::new(INVALID_PARAMS, message, Some(data))
    }

    pub fn auth_required() -> Self {
        Self::new(AUTH_REQUIRED, "provider authentication required", Some(json!({})))
    }

    pub fn unknown_auth_method(method_id: &str) -> Self {
        Self::new(
            INVALID_PARAMS,
            format!("unknown auth method: {method_id}"),
            Some(json!({ "methodId": method_id })),
        )
    }

    pub fn method_not_found(method: &str) -> Self {
        Self::new(
            METHOD_NOT_FOUND,
            format!("\"Method not found\": {method}"),
            Some(json!({ "method": method })),
        )
    }

    pub fn resource_not_found(uri: &str) -> Self {
        Self::new(
            RESOURCE_NOT_FOUND,
            format!("Resource not found: {uri}"),
            Some(json!({ "uri": uri })),
        )
    }

    pub fn service_failure(message: impl Into<String>, error_name: Option<&str>) -> Self {
        Self::new(
            INTERNAL_ERROR,
            message,
            Some(json!({ "service": "session", "errorName": error_name })),
        )
    }

    pub fn server_unavailable() -> Self {
        Self::new(
            INTERNAL_ERROR,
            "OpenCode server is unavailable",
            Some(json!({ "errorName": "ServerUnavailable" })),
        )
    }

    pub fn parse_error() -> Self {
        Self::new(crate::protocol::PARSE_ERROR, "Parse error", None)
    }

    pub fn invalid_jsonrpc() -> Self {
        Self::new(INVALID_REQUEST, "Invalid request", None)
    }
}

impl std::fmt::Display for RequestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RequestError {}
