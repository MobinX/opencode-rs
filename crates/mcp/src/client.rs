//! MCP client over stdio (`packages/core/src/mcp/client.ts`).

use crate::protocol::{self, Response, ResourceInfo, ToolInfo};
use serde_json::{json, Value};
use std::process::Stdio;
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};

#[derive(Debug, Error)]
pub enum Error {
    #[error("Io: {0}")]
    Io(#[from] std::io::Error),
    #[error("Json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Mcp: {0}")]
    Mcp(String),
    #[error("Process exited with {0}")]
    Exit(std::process::ExitStatus),
}

pub struct Client {
    child: Child,
    stdin: tokio::process::ChildStdin,
    stdout: BufReader<tokio::process::ChildStdout>,
    next_id: u64,
    pub server_name: String,
}

impl Client {
    /// Spawn an MCP server process and initialize the session.
    pub async fn connect(program: &str, args: &[String]) -> Result<Self, Error> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child.stdin.take().ok_or_else(|| Error::Mcp("no stdin".to_owned()))?;
        let stdout = child.stdout.take().ok_or_else(|| Error::Mcp("no stdout".to_owned()))?;
        let mut client = Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 1,
            server_name: program.to_owned(),
        };
        let result = client
            .call(
                "initialize",
                Some(json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": { "name": "opencode", "version": env!("CARGO_PKG_VERSION") },
                })),
            )
            .await?;
        client.server_name = result
            .get("serverInfo")
            .and_then(|v| v.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(program)
            .to_owned();
        client
            .notify("notifications/initialized", None)
            .await?;
        Ok(client)
    }

    async fn call(&mut self, method: &str, params: Option<Value>) -> Result<Value, Error> {
        let id = self.next_id;
        self.next_id += 1;
        let request = protocol::request(id, method, params);
        let line = serde_json::to_string(&request)?;
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.write_all(b"\n").await?;
        self.stdin.flush().await?;
        let mut response = String::new();
        self.stdout.read_line(&mut response).await?;
        if response.is_empty() {
            return Err(Error::Exit(self.child.try_wait()?.map(|s| s).unwrap_or_else(|| std::process::ExitStatus::default())));
        }
        let decoded: Response = serde_json::from_str(&response)?;
        if let Some(error) = decoded.error {
            return Err(Error::Mcp(error.to_string()));
        }
        Ok(decoded.result.unwrap_or(Value::Null))
    }

    async fn notify(&mut self, method: &str, params: Option<Value>) -> Result<(), Error> {
        let notification = protocol::notification(method, params);
        let line = serde_json::to_string(&notification)?;
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.write_all(b"\n").await?;
        self.stdin.flush().await?;
        Ok(())
    }

    pub async fn list_tools(&mut self) -> Result<Vec<ToolInfo>, Error> {
        let value = self.call("tools/list", None).await?;
        Ok(serde_json::from_value(
            value.get("tools").cloned().unwrap_or_else(|| json!([])),
        )?)
    }

    pub async fn call_tool(&mut self, name: &str, arguments: Value) -> Result<String, Error> {
        let value = self
            .call("tools/call", Some(json!({ "name": name, "arguments": arguments })))
            .await?;
        let content = value.get("content").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut text = Vec::new();
        for item in content {
            if item.get("type").and_then(Value::as_str) == Some("text") {
                if let Some(value) = item.get("text").and_then(Value::as_str) {
                    text.push(value.to_owned());
                }
            }
        }
        Ok(text.join("\n"))
    }

    pub async fn list_resources(&mut self) -> Result<Vec<ResourceInfo>, Error> {
        let value = self.call("resources/list", None).await?;
        Ok(serde_json::from_value(
            value.get("resources").cloned().unwrap_or_else(|| json!([])),
        )?)
    }

    pub async fn read_resource(&mut self, uri: &str) -> Result<String, Error> {
        let value = self.call("resources/read", Some(json!({ "uri": uri }))).await?;
        let contents = value.get("contents").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(contents
            .iter()
            .filter_map(|item| item.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"))
    }

    pub async fn list_prompts(&mut self) -> Result<Vec<Value>, Error> {
        let value = self.call("prompts/list", None).await?;
        Ok(value.get("prompts").and_then(Value::as_array).cloned().unwrap_or_default())
    }

    pub async fn get_prompt(&mut self, name: &str, arguments: Value) -> Result<String, Error> {
        let value = self
            .call("prompts/get", Some(json!({ "name": name, "arguments": arguments })))
            .await?;
        Ok(value
            .get("messages")
            .and_then(Value::as_array)
            .and_then(|messages| messages.first())
            .and_then(|message| message.get("content"))
            .and_then(|content| content.get("text"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned())
    }

    pub async fn shutdown(&mut self) -> Result<(), Error> {
        let _ = self.notify("notifications/exit", None).await;
        let _ = self.stdin.shutdown().await;
        let _ = self.child.kill().await;
        Ok(())
    }
}
