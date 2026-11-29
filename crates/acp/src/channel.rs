//! Shared ACP transport channel.
//!
//! The stdio read loop and in-flight prompts share this channel. It lets a
//! prompt ask the client for permission (or elicitation) and keep reading the
//! client's reply without holding the agent's state lock.

use crate::error::RequestError;
use crate::protocol::{Notification, OutboundMessage, OutboundRequest, Response};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, oneshot};

pub type ReplyReceiver = oneshot::Receiver<Result<Value, RequestError>>;

#[derive(Clone)]
pub struct Channel {
    outbound: mpsc::UnboundedSender<OutboundMessage>,
    pending: Arc<Mutex<BTreeMap<i64, oneshot::Sender<Result<Value, RequestError>>>>>,
    next_id: Arc<AtomicI64>,
}

impl Channel {
    pub fn new() -> (Self, mpsc::UnboundedReceiver<OutboundMessage>) {
        let (outbound, receiver) = mpsc::unbounded_channel();
        (
            Self {
                outbound,
                pending: Arc::new(Mutex::new(BTreeMap::new())),
                next_id: Arc::new(AtomicI64::new(1)),
            },
            receiver,
        )
    }

    pub fn send(&self, message: OutboundMessage) {
        let _ = self.outbound.send(message);
    }

    pub fn respond(&self, response: Response) {
        self.send(OutboundMessage::Response(response));
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.send(OutboundMessage::Notification(Notification {
            jsonrpc: "2.0".to_owned(),
            method: method.to_owned(),
            params: Some(params),
        }));
    }

    /// Send a JSON-RPC request to the client and return a one-shot receiver
    /// for its result. The stdio loop resolves it via `resolve`.
    pub fn request(&self, method: &str, params: Value) -> ReplyReceiver {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.pending
            .lock()
            .expect("acp pending lock")
            .insert(id, sender);
        self.send(OutboundMessage::Request(OutboundRequest {
            jsonrpc: "2.0",
            id,
            method: method.to_owned(),
            params,
        }));
        receiver
    }

    /// Route a client response to the waiting request. Returns false if the
    /// id is unknown (for example a late reply after cancellation).
    pub fn resolve(&self, id: &Value, result: Option<Value>, error: Option<Value>) -> bool {
        let Some(id) = id.as_i64().or_else(|| id.as_str().and_then(|text| text.parse().ok())) else {
            return false;
        };
        let sender = self.pending.lock().expect("acp pending lock").remove(&id);
        let Some(sender) = sender else { return false };
        let reply = match (error, result) {
            (Some(error), _) => Err(RequestError::new(
                error.get("code").and_then(Value::as_i64).unwrap_or(-32603),
                error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("request failed"),
                error.get("data").cloned().or_else(|| Some(json!({}))),
            )),
            (None, Some(result)) => Ok(result),
            (None, None) => Ok(Value::Null),
        };
        sender.send(reply).is_ok()
    }

    pub fn cancel_all(&self) {
        self.pending.lock().expect("acp pending lock").clear();
    }
}

impl Default for Channel {
    fn default() -> Self {
        Self::new().0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn routes_client_reply_to_request() {
        let (channel, mut outbound) = Channel::new();
        let receiver = channel.request("session/request_permission", json!({}));
        let request = outbound.recv().await.unwrap();
        let OutboundMessage::Request(request) = request else { panic!("expected request") };
        assert_eq!(request.method, "session/request_permission");
        assert!(channel.resolve(&json!(request.id), Some(json!({ "outcome": {} })), None));
        let reply = receiver.await.unwrap().unwrap();
        assert_eq!(reply["outcome"], json!({}));
        assert!(!channel.resolve(&json!(request.id), Some(json!({})), None));
    }
}
