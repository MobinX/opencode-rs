//! ACP JSON-RPC wire types.
//!
//! ACP is JSON-RPC 2.0 over newline-delimited JSON. Client ids may be numbers
//! or strings, notifications have no id, and a batch is an array of messages.
//! The TS SDK treats all of these as first-class, so the native port does too.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;
pub const PARSE_ERROR: i64 = -32700;
pub const AUTH_REQUIRED: i64 = -32000;
pub const RESOURCE_NOT_FOUND: i64 = -32002;
pub const REQUEST_CANCELLED: i64 = -32800;
pub const UNSUPPORTED_PROTOCOL_VERSION: i64 = -32022;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    pub jsonrpc: String,
    pub id: Value,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Response {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
    /// Set when the response is written by a background task (streaming
    /// prompt). The stdio driver must not write a second response for it.
    #[serde(skip)]
    pub deferred: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Notification {
    pub jsonrpc: String,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClientResponse {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
}

/// Outbound request to the client (for example `session/request_permission`).
#[derive(Clone, Debug, Serialize)]
pub struct OutboundRequest {
    pub jsonrpc: &'static str,
    pub id: i64,
    pub method: String,
    pub params: Value,
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum OutboundMessage {
    Request(OutboundRequest),
    Response(Response),
    Notification(Notification),
    /// JSON-RPC batch response (an array of responses).
    Raw(Value),
}

/// A fully parsed inbound JSON-RPC message.
#[derive(Clone, Debug)]
pub enum Incoming {
    Request(Request),
    Response(ClientResponse),
    Notification(Notification),
    Batch(Vec<Incoming>),
    /// Invalid JSON or a message that is not a valid JSON-RPC request. The
    /// value is a ready-to-send `{ code, message, data }` error object.
    Error(Value),
}

pub fn rpc_error(code: i64, message: impl Into<String>, data: Option<Value>) -> Value {
    let mut error = json!({ "code": code, "message": message.into() });
    if let Some(data) = data {
        error["data"] = data;
    }
    error
}

fn numeric_id(id: &Value) -> Option<i64> {
    match id {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

/// Parse one newline-delimited message. Unlike `JSON.parse`, trailing data is
/// rejected; like the SDK, a lone parse failure becomes a JSON-RPC error with
/// a null id rather than killing the connection.
pub fn parse(line: &str) -> Incoming {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => return Incoming::Error(rpc_error(PARSE_ERROR, "Parse error", None)),
    };
    parse_value(value)
}

pub fn parse_value(value: Value) -> Incoming {
    if let Value::Array(items) = value {
        if items.is_empty() {
            return Incoming::Error(rpc_error(INVALID_REQUEST, "Invalid request", None));
        }
        return Incoming::Batch(items.into_iter().map(parse_value).collect());
    }
    let Value::Object(ref object) = value else {
        return Incoming::Error(rpc_error(INVALID_REQUEST, "Invalid request", None));
    };
    let id = object.get("id").cloned().unwrap_or(Value::Null);
    let method = object.get("method").and_then(Value::as_str);
    match (method, object.contains_key("id")) {
        (Some(_method), true) if !id.is_null() => match serde_json::from_value::<Request>(value) {
            Ok(request) => Incoming::Request(request),
            Err(_) => Incoming::Error(rpc_error(INVALID_REQUEST, "Invalid request", None)),
        },
        (Some(_method), _) => match serde_json::from_value::<Notification>(value) {
            Ok(notification) => Incoming::Notification(notification),
            Err(_) => Incoming::Error(rpc_error(INVALID_REQUEST, "Invalid request", None)),
        },
        (None, true) if object.contains_key("result") || object.contains_key("error") => {
            match serde_json::from_value::<ClientResponse>(value) {
                Ok(response) => Incoming::Response(response),
                Err(_) => Incoming::Error(rpc_error(INVALID_REQUEST, "Invalid request", None)),
            }
        }
        _ => Incoming::Error(rpc_error(INVALID_REQUEST, "Invalid request", None)),
    }
}

/// Legacy strict request parser kept for callers that only accept requests.
pub fn parse_request(line: &str) -> Option<Request> {
    match parse(line) {
        Incoming::Request(request) => Some(request),
        _ => None,
    }
}

/// A JSON-RPC message without `id` is a client→agent notification (ACP sends
/// `session/cancel` this way). Such messages must not be silently discarded.
pub fn parse_notification(line: &str) -> Option<Notification> {
    match parse(line) {
        Incoming::Notification(notification) => Some(notification),
        _ => None,
    }
}

/// Numeric key used to correlate our outbound requests with client replies.
pub fn request_key(id: &Value) -> Option<i64> {
    numeric_id(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_trailing_json() {
        assert!(parse_request(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#).is_some());
        assert!(parse_request(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"} garbage"#).is_none());
        assert!(parse_request("not json").is_none());
    }

    #[test]
    fn string_ids_and_notifications() {
        let incoming = parse(r#"{"jsonrpc":"2.0","id":"abc","method":"session/new","params":{"cwd":"/tmp"}}"#);
        let Incoming::Request(request) = incoming else { panic!("expected request") };
        assert_eq!(request.id, json!("abc"));

        let incoming = parse(r#"{"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":"ses_1"}}"#);
        assert!(matches!(incoming, Incoming::Notification(_)));
    }

    #[test]
    fn batches_and_client_responses() {
        let incoming = parse(
            r#"[{"jsonrpc":"2.0","id":1,"method":"initialize"},
                {"jsonrpc":"2.0","method":"session/cancel"},
                {"jsonrpc":"2.0","id":2,"result":{}}]"#,
        );
        let Incoming::Batch(items) = incoming else { panic!("expected batch") };
        assert_eq!(items.len(), 3);
        assert!(matches!(items[0], Incoming::Request(_)));
        assert!(matches!(items[1], Incoming::Notification(_)));
        assert!(matches!(items[2], Incoming::Response(_)));

        let Incoming::Error(error) = parse("not json") else { panic!("expected parse error") };
        assert_eq!(error["code"], PARSE_ERROR);
    }

    #[test]
    fn malformed_request_is_invalid_request() {
        let Incoming::Error(error) = parse(r#"{"jsonrpc":"2.0","id":1}"#) else {
            panic!("expected invalid request")
        };
        assert_eq!(error["code"], INVALID_REQUEST);
    }
}
