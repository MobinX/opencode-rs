//! Azure OpenAI provider (`packages/ai/src/provider/azure.ts`).

use super::{for_each_sse, json_string, Event, Provider};
use crate::error::Error;
use crate::model::Request;
use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::mpsc;

pub struct Azure {
    resource: String,
    api_version: String,
}

impl Azure {
    pub fn new() -> Self {
        Self {
            resource: std::env::var("AZURE_OPENAI_RESOURCE").unwrap_or_else(|_| "localhost".to_owned()),
            api_version: std::env::var("AZURE_OPENAI_API_VERSION").unwrap_or_else(|_| "2024-10-21".to_owned()),
        }
    }
}

impl Default for Azure {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Provider for Azure {
    fn id(&self) -> &str {
        "azure"
    }

    async fn stream(&self, request: &Request, tx: mpsc::Sender<Event>) -> Result<(), Error> {
        let key = std::env::var("AZURE_OPENAI_API_KEY")
            .map_err(|_| Error::MissingCredentials("AZURE_OPENAI_API_KEY".to_owned()))?;
        let base = std::env::var("AZURE_OPENAI_BASE_URL").unwrap_or_else(|_| {
            format!("https://{}.openai.azure.com", self.resource)
        });
        let mut messages = Vec::new();
        if !request.system.is_empty() {
            messages.push(json!({ "role": "system", "content": request.system }));
        }
        for message in &request.messages {
            messages.push(json!({ "role": message.role, "content": message.content }));
        }
        let mut body = json!({ "messages": messages, "max_tokens": request.max_tokens, "stream": true });
        if !request.tools.is_empty() {
            body["tools"] = json!(request.tools.iter().map(|tool| json!({
                "type": "function",
                "function": { "name": tool.name, "description": tool.description, "parameters": tool.input },
            })).collect::<Vec<_>>());
        }
        let url = format!(
            "{}/openai/deployments/{}/chat/completions?api-version={}",
            base.trim_end_matches('/'), request.model, self.api_version
        );
        let response = opencode_fetch::Client::new()
            .post(url)
            .header("api-key", key)
            .json(&body)
            .send()
            .await?
            .error_for_status()?;

        for_each_sse(response, |data: &str| {
            let value: Value = serde_json::from_str(data)?;
            let Some(choice) = value.get("choices").and_then(|v| v.get(0)) else { return Ok(()) };
            let delta = choice.get("delta").unwrap_or(&Value::Null);
            if let Some(text) = json_string(delta, "content") {
                let _ = tx.try_send(Event::TextDelta(text));
            }
            if let Some(reasoning) = json_string(delta, "reasoning_content") {
                let _ = tx.try_send(Event::ReasoningDelta(reasoning));
            }
            if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                for call in calls {
                    if let Some(function) = call.get("function") {
                        let _ = tx.try_send(Event::ToolCall {
                            id: json_string(call, "id").unwrap_or_default(),
                            name: json_string(function, "name").unwrap_or_default(),
                            arguments: json_string(function, "arguments").unwrap_or_default(),
                        });
                    }
                }
            }
            if choice.get("finish_reason").and_then(Value::as_str).is_some() {
                let _ = tx.try_send(Event::Finish { reason: "stop".to_owned() });
            }
            Ok(())
        })
        .await
    }
}
