//! MCP HTTP/SSE transport (`2024-11-05` SSE client transport).

use crate::protocol::{self, Response};
use futures_util::StreamExt;
use opencode_fetch::Client;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

pub struct SseClient {
    endpoint: String,
    http: Client,
    next_id: u64,
    pending: Arc<Mutex<BTreeMap<u64, oneshot::Sender<Value>>>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl SseClient {
    /// Connect to an MCP server's `/sse` endpoint and read its event stream.
    pub async fn connect(base_url: &str) -> Result<Self, String> {
        let http = Client::new();
        let url = format!("{}/sse", base_url.trim_end_matches('/'));
        let response = http.get(&url).send().await.map_err(|e| e.to_string())?;
        let pending: Arc<Mutex<BTreeMap<u64, oneshot::Sender<Value>>>> = Arc::new(Mutex::new(BTreeMap::new()));
        let reader_pending = pending.clone();
        let reader_http = http.clone();
        let task = tokio::spawn(async move {
            let mut stream = response.bytes_stream();
            let mut buffer = String::new();
            let mut endpoint = String::new();
            while let Some(chunk) = stream.next().await {
                let Ok(chunk) = chunk else { break };
                buffer.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(index) = buffer.find("\n\n") {
                    let frame: String = buffer.drain(..index + 2).collect();
                    let mut event = "message".to_owned();
                    let mut data = String::new();
                    for line in frame.lines() {
                        if let Some(value) = line.strip_prefix("event:") {
                            event = value.trim().to_owned();
                        } else if let Some(value) = line.strip_prefix("data:") {
                            data.push_str(value.trim());
                        }
                    }
                    if event == "endpoint" {
                        endpoint = data;
                    } else if event == "message" {
                        if let Ok(decoded) = serde_json::from_str::<Response>(&data) {
                            if let Some(sender) = reader_pending
                                .lock()
                                .expect("mcp sse lock")
                                .remove(&decoded.id)
                            {
                                let _ = sender.send(decoded.result.unwrap_or(Value::Null));
                            }
                        }
                    }
                }
            }
            let _ = reader_http;
            let _ = endpoint;
        });
        Ok(Self {
            endpoint: url,
            http,
            next_id: 1,
            pending,
            task: Some(task),
        })
    }

    pub async fn call(&mut self, method: &str, params: Option<Value>) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let request = protocol::request(id, method, params);
        let (sender, receiver) = oneshot::channel();
        self.pending
            .lock()
            .expect("mcp sse lock")
            .insert(id, sender);
        let message_url = format!("{}/messages", self.endpoint.trim_end_matches("/sse"));
        self.http
            .post(message_url)
            .json(&request)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .error_for_status()
            .map_err(|e| e.to_string())?;
        tokio::time::timeout(std::time::Duration::from_secs(10), receiver)
            .await
            .map_err(|_| "mcp sse timeout".to_owned())?
            .map_err(|_| "mcp sse closed".to_owned())
    }

    pub async fn list_tools(&mut self) -> Result<Vec<String>, String> {
        let value = self.call("tools/list", None).await?;
        Ok(value
            .get("tools")
            .and_then(Value::as_array)
            .map(|tools| tools.iter().filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_owned)).collect())
            .unwrap_or_default())
    }

    pub async fn call_tool(&mut self, name: &str, args: Value) -> Result<String, String> {
        let value = self
            .call("tools/call", Some(json!({ "name": name, "arguments": args })))
            .await?;
        Ok(value
            .get("content")
            .and_then(Value::as_array)
            .and_then(|content| content.first())
            .and_then(|item| item.get("text"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned())
    }

    pub fn shutdown(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}
