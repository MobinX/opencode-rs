//! ACP JSON-RPC wire types.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Response {
    pub jsonrpc: String,
    pub id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Notification {
    pub jsonrpc: String,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}


/// A JSON-RPC message without `id` is a client→agent notification (ACP sends
/// `session/cancel` this way). Such messages must not be silently discarded.
pub fn parse_notification(line: &str) -> Option<Notification> {
    let value: Value = serde_json::from_str(line).ok()?;
    if value.get("id").is_some() {
        return None;
    }
    serde_json::from_value(value).ok()
}

/// Strict JSON parsing: unlike `JSON.parse`, trailing data is rejected.
pub fn parse_request(line: &str) -> Option<Request> {
    let mut deserializer = serde_json::Deserializer::from_str(line);
    let request = Request::deserialize(&mut deserializer).ok()?;
    deserializer.end().ok()?;
    Some(request)
}

#[cfg(test)]
mod tests {
    use super::parse_request;

    #[test]
    fn rejects_trailing_json() {
        assert!(parse_request(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#).is_some());
        assert!(parse_request(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"} garbage"#).is_none());
        assert!(parse_request("not json").is_none());
    }
}
