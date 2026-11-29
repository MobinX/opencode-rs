//! Google Gemini provider (`packages/ai/src/provider/gemini.ts`).

use super::{for_each_sse, Event, Provider};
use crate::error::Error;
use crate::model::Request;
use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::mpsc;

pub struct Gemini {
    base_url: String,
}

impl Gemini {
    pub fn new() -> Self {
        Self {
            base_url: std::env::var("GEMINI_BASE_URL")
                .unwrap_or_else(|_| "https://generativelanguage.googleapis.com".to_owned()),
        }
    }
}

impl Default for Gemini {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Provider for Gemini {
    fn id(&self) -> &str {
        "gemini"
    }

    async fn stream(&self, request: &Request, tx: mpsc::Sender<Event>) -> Result<(), Error> {
        let key = std::env::var("GEMINI_API_KEY")
            .or_else(|_| std::env::var("GOOGLE_API_KEY"))
            .map_err(|_| Error::MissingCredentials("GEMINI_API_KEY".to_owned()))?;
        let contents = request
            .messages
            .iter()
            .map(|message| {
                json!({
                    "role": if message.role == "assistant" { "model" } else { "user" },
                    "parts": [{ "text": message.content }],
                })
            })
            .collect::<Vec<_>>();
        let mut body = json!({
            "contents": contents,
            "systemInstruction": { "parts": [{ "text": request.system }] },
            "generationConfig": { "maxOutputTokens": request.max_tokens },
        });
        if !request.tools.is_empty() {
            body["tools"] = json!([{ "functionDeclarations": request.tools.iter().map(|tool| json!({
                "name": tool.name, "description": tool.description, "parameters": tool.input,
            })).collect::<Vec<_>>() }]);
        }
        let url = format!(
            "{}/v1beta/models/{}:streamGenerateContent?alt=sse&key={}",
            self.base_url, request.model, key
        );
        let response = opencode_fetch::Client::new()
            .post(url)
            .json(&body)
            .send()
            .await?
            .error_for_status()?;

        for_each_sse(response, |data: &str| {
            let value: Value = serde_json::from_str(data)?;
            let Some(candidate) = value.get("candidates").and_then(|v| v.get(0)) else {
                return Ok(());
            };
            if let Some(parts) = candidate.get("content").and_then(|c| c.get("parts")).and_then(Value::as_array) {
                for part in parts {
                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                        let _ = tx.try_send(Event::TextDelta(text.to_owned()));
                    }
                    if let Some(call) = part.get("functionCall") {
                        let name = call.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
                        let arguments = serde_json::to_string(call.get("args").unwrap_or(&Value::Null))?;
                        let _ = tx.try_send(Event::ToolCall {
                            id: format!("gemini-{name}"),
                            name,
                            arguments,
                        });
                    }
                }
            }
            if let Some(reason) = candidate.get("finishReason").and_then(Value::as_str) {
                let _ = tx.try_send(Event::Finish { reason: reason.to_owned() });
            }
            Ok(())
        })
        .await
    }
}
