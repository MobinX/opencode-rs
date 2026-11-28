//! Embedded MCP server exposing OpenCode tools/resources (`packages/core/src/mcp/server.ts`).

use crate::protocol::{Request, Response};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Server {
    pub name: String,
    pub tools: BTreeMap<String, Value>,
    pub resources: BTreeMap<String, String>,
    pub prompts: BTreeMap<String, String>,
}

impl Default for Server {
    fn default() -> Self {
        Self {
            name: "opencode".to_owned(),
            tools: BTreeMap::new(),
            resources: BTreeMap::new(),
            prompts: BTreeMap::new(),
        }
    }
}

impl Server {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    pub fn tool(&mut self, name: &str, description: &str, input: Value) {
        self.tools.insert(
            name.to_owned(),
            json!({ "name": name, "description": description, "inputSchema": input }),
        );
    }

    pub fn resource(&mut self, uri: &str, text: &str) {
        self.resources.insert(uri.to_owned(), text.to_owned());
    }

    pub fn prompt(&mut self, name: &str, text: &str) {
        self.prompts.insert(name.to_owned(), text.to_owned());
    }

    pub fn handle(&self, request: &Request) -> Response {
        let result = match request.method.as_str() {
            "initialize" => Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {}, "resources": {}, "prompts": {} },
                "serverInfo": { "name": self.name, "version": env!("CARGO_PKG_VERSION") },
            })),
            "tools/list" => Some(json!({ "tools": self.tools.values().collect::<Vec<_>>() })),
            "tools/call" => {
                let name = request
                    .params
                    .as_ref()
                    .and_then(|p| p.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if self.tools.contains_key(name) {
                    Some(json!({ "content": [{ "type": "text", "text": format!("called {name}") }] }))
                } else {
                    return Response {
                        jsonrpc: "2.0".to_owned(),
                        id: request.id,
                        result: None,
                        error: Some(json!({ "code": -32602, "message": "unknown tool" })),
                    };
                }
            }
            "resources/list" => Some(json!({
                "resources": self.resources.keys().map(|uri| json!({ "uri": uri })).collect::<Vec<_>>()
            })),
            "resources/read" => {
                let uri = request
                    .params
                    .as_ref()
                    .and_then(|p| p.get("uri"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                Some(json!({ "contents": [{ "uri": uri, "text": self.resources.get(uri).cloned().unwrap_or_default() }] }))
            }
            "prompts/list" => Some(json!({
                "prompts": self.prompts.keys().map(|name| json!({ "name": name })).collect::<Vec<_>>()
            })),
            "prompts/get" => {
                let name = request
                    .params
                    .as_ref()
                    .and_then(|p| p.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let text = self.prompts.get(name).cloned().unwrap_or_default();
                Some(json!({ "messages": [{ "role": "user", "content": { "type": "text", "text": text } }] }))
            }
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
    use super::Server;
    use crate::protocol::request;
    use serde_json::json;

    #[test]
    fn handles_all_methods() {
        let mut server = Server::new("test");
        server.tool("echo", "echo text", json!({"type":"object"}));
        server.resource("file:///test", "hello");
        server.prompt("greet", "hello");
        for method in [
            "initialize",
            "tools/list",
            "tools/call",
            "resources/list",
            "resources/read",
            "prompts/list",
            "prompts/get",
        ] {
            let response = server.handle(&request(1, method, Some(json!({ "name": "echo", "uri": "file:///test" }))));
            assert!(response.error.is_none(), "{method}: {:?}", response.error);
        }
    }
}
