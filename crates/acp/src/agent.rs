//! ACP agent backed by the Rust session engine.

use crate::protocol::{Notification, Request, Response};
use opencode_config::Config;
use opencode_core::session::Session;
use opencode_plugin_abi::Registry;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::path::Path;

pub struct Agent {
    pub config: Config,
    pub registry: Registry,
    pub sessions: BTreeMap<String, Session>,
    pub notifications: Vec<Notification>,
}

impl Agent {
    pub fn new(config: Config, registry: Registry) -> Self {
        Self {
            config,
            registry,
            sessions: BTreeMap::new(),
            notifications: Vec::new(),
        }
    }

    fn notification(method: &str, params: Value) -> Notification {
        Notification {
            jsonrpc: "2.0".to_owned(),
            method: method.to_owned(),
            params: Some(params),
        }
    }

    pub async fn handle(&mut self, request: &Request) -> Response {
        let params = request.params.clone().unwrap_or(Value::Null);
        let result = match request.method.as_str() {
            "initialize" => Some(json!({
                "protocolVersion": 1,
                "agentInfo": { "name": "opencode-rust", "version": env!("CARGO_PKG_VERSION") },
                "agentCapabilities": { "loadSession": true, "promptCapabilities": { "image": true } },
            })),
            "session/new" => {
                let directory = params.get("cwd").and_then(Value::as_str).unwrap_or(".");
                let session = Session::create_with(Path::new(directory), &self.config, false);
                let id = session.info.id.clone();
                self.sessions.insert(id.clone(), session);
                self.notifications.push(Self::notification(
                    "session/update",
                    json!({ "sessionId": id, "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "" } } }),
                ));
                Some(json!({ "sessionId": id }))
            }
            "session/load" => {
                let id = params.get("sessionId").and_then(Value::as_str).unwrap_or_default();
                if self.sessions.contains_key(id) {
                    Some(json!({ "sessionId": id }))
                } else {
                    return Response {
                        jsonrpc: "2.0".to_owned(),
                        id: request.id,
                        result: None,
                        error: Some(json!({ "code": -32602, "message": "session not found" })),
                    };
                }
            }
            "session/list" => Some(json!({
                "sessions": self.sessions.values().map(|session| json!({
                    "sessionId": session.info.id, "title": session.info.title
                })).collect::<Vec<_>>()
            })),
            "session/prompt" => {
                let id = params.get("sessionId").and_then(Value::as_str).unwrap_or_default();
                let text = params
                    .get("prompt")
                    .and_then(|prompt| prompt.as_array())
                    .and_then(|parts| parts.first())
                    .and_then(|part| part.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let Some(session) = self.sessions.get_mut(id) else {
                    return Response {
                        jsonrpc: "2.0".to_owned(),
                        id: request.id,
                        result: None,
                        error: Some(json!({ "code": -32602, "message": "session not found" })),
                    };
                };
                let config = self.config.clone();
                let registry = self.registry.clone();
                let session_id = id.to_owned();
                let streamed: Arc<Mutex<Vec<Notification>>> = Arc::new(Mutex::new(Vec::new()));
                let sink_streamed = streamed.clone();
                let sink: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(move |delta| {
                    sink_streamed.lock().expect("acp stream lock").push(Self::notification(
                        "session/update",
                        json!({
                            "sessionId": session_id,
                            "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": delta } },
                        }),
                    ));
                });
                match session.prompt(text, &config, &registry, Some(sink)).await {
                    Ok(message) => {
                        let answer = message.text();
                        self.notifications.extend(streamed.lock().expect("acp stream lock").drain(..));
                        self.notifications.push(Self::notification(
                            "session/update",
                            json!({ "sessionId": id, "update": {
                                "sessionUpdate": "agent_message_chunk",
                                "content": { "type": "text", "text": answer },
                            }}),
                        ));
                        Some(json!({ "stopReason": "end_turn" }))
                    }
                    Err(error) => {
                        return Response {
                            jsonrpc: "2.0".to_owned(),
                            id: request.id,
                            result: None,
                            error: Some(json!({ "code": -32000, "message": error.to_string() })),
                        }
                    }
                }
            }
            "session/cancel" => Some(json!({ "cancelled": true })),
            _ => {
                return Response {
                    jsonrpc: "2.0".to_owned(),
                    id: request.id,
                    result: None,
                    error: Some(json!({ "code": -32601, "message": "method not found" })),
                }
            }
        };
        Response {
            jsonrpc: "2.0".to_owned(),
            id: request.id,
            result,
            error: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Agent;
    use crate::protocol::Request;
    use opencode_config::Config;
    use opencode_plugin::load_builtins;
    use serde_json::json;

    fn request(id: u64, method: &str, params: Option<serde_json::Value>) -> Request {
        Request {
            jsonrpc: "2.0".to_owned(),
            id,
            method: method.to_owned(),
            params,
        }
    }

    #[tokio::test]
    async fn full_acp_flow() {
        let mut config = Config::default();
        config.model = "mock/mock".to_owned();
        let host = load_builtins();
        let mut agent = Agent::new(config, host.registry());

        let init = agent.handle(&request(1, "initialize", None)).await;
        assert_eq!(init.result.unwrap()["protocolVersion"], 1);

        let created = agent
            .handle(&request(2, "session/new", Some(json!({ "cwd": "/tmp" }))))
            .await;
        let id = created.result.unwrap()["sessionId"].as_str().unwrap().to_owned();

        let prompt = agent
            .handle(&request(3, "session/prompt", Some(json!({
                "sessionId": id,
                "prompt": [{ "type": "text", "text": "hello acp" }],
            }))))
            .await;
        assert_eq!(prompt.result.unwrap()["stopReason"], "end_turn");
        let updates = agent
            .notifications
            .iter()
            .filter(|notification| notification.method == "session/update")
            .count();
        assert!(updates >= 2, "expected streamed ACP updates, got {updates}");
        assert!(agent.notifications.iter().any(|notification| {
            notification.method == "session/update"
                && serde_json::to_string(&notification.params)
                    .unwrap()
                    .contains("mock: hello acp")
        }));

        let listed = agent.handle(&request(4, "session/list", None)).await;
        assert_eq!(listed.result.unwrap()["sessions"].as_array().unwrap().len(), 1);
    }
}
