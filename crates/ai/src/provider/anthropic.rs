//! Port of the Anthropic provider (`packages/ai/src/provider/anthropic.ts`).

use super::{for_each_sse, json_string, Event, Provider};
use crate::error::Error;
use crate::model::Request;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::sync::mpsc;

pub struct Anthropic {
    base_url: String,
}

impl Anthropic {
    pub fn new() -> Self {
        Self {
            base_url: std::env::var("ANTHROPIC_BASE_URL")
                .unwrap_or_else(|_| "https://api.anthropic.com".to_owned()),
        }
    }
}

impl Default for Anthropic {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Provider for Anthropic {
    fn id(&self) -> &str {
        "anthropic"
    }

    async fn stream(&self, request: &Request, tx: mpsc::Sender<Event>) -> Result<(), Error> {
        let key = std::env::var("ANTHROPIC_API_KEY")
            .map_err(|_| Error::MissingCredentials("ANTHROPIC_API_KEY".to_owned()))?;
        let mut tool_indices: BTreeMap<usize, (String, String)> = BTreeMap::new();

        let mut body = json!({
            "model": request.model,
            "max_tokens": request.max_tokens,
            "system": request.system,
            "messages": request.messages.iter().map(|m| {
                json!({ "role": m.role, "content": m.content })
            }).collect::<Vec<_>>(),
            "stream": true,
        });
        if !request.tools.is_empty() {
            body["tools"] = json!(request.tools.iter().map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.input,
                })
            }).collect::<Vec<_>>());
        }

        let response = opencode_fetch::Client::new()
            .post(format!("{}/v1/messages", self.base_url))
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await?;
        let response = response.error_for_status()?;

        for_each_sse(response, |data: &str| {
            let value: Value = serde_json::from_str(data)?;
            match value.get("type").and_then(Value::as_str).unwrap_or_default() {
                "content_block_start" => {
                    if let Some(block) = value.get("content_block") {
                        if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                            let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                            let id = json_string(block, "id").unwrap_or_default();
                            let name = json_string(block, "name").unwrap_or_default();
                            tool_indices.insert(index, (id, name));
                        }
                    }
                }
                "content_block_delta" => {
                    if let Some(delta) = value.get("delta") {
                        match delta.get("type").and_then(Value::as_str).unwrap_or_default() {
                            "text_delta" => {
                                if let Some(text) = json_string(delta, "text") {
                                    let _ = tx.try_send(Event::TextDelta(text));
                                }
                            }
                            "input_json_delta" => {
                                let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                                if let (Some((id, name)), Some(partial)) =
                                    (tool_indices.get(&index).cloned(), json_string(delta, "partial_json"))
                                {
                                    let _ = tx.try_send(Event::ToolCall {
                                        id,
                                        name,
                                        arguments: partial,
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "message_stop" => {
                    let _ = tx.try_send(Event::Finish {
                        reason: "stop".to_owned(),
                    });
                }
                _ => {}
            }
            Ok(())
        })
        .await
    }
}
