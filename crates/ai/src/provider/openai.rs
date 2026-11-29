//! Port of the OpenAI-compatible provider (`packages/ai/src/provider/openai.ts`).

use super::{for_each_sse, json_string, Event, Provider};
use crate::error::Error;
use crate::model::Request;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::sync::mpsc;

pub struct OpenAI {
    id: String,
}

impl OpenAI {
    pub fn new(id: impl Into<String>) -> Self {
        Self { id: id.into() }
    }

    fn base_url(&self) -> String {
        let var = match self.id.as_str() {
            "openrouter" => "OPENROUTER_BASE_URL",
            "groq" => "GROQ_BASE_URL",
            "github-copilot" => "GITHUB_COPILOT_BASE_URL",
            "opencode" => "OPENCODE_BASE_URL",
            _ => "OPENAI_BASE_URL",
        };
        std::env::var(var).unwrap_or_else(|_| match self.id.as_str() {
            "openrouter" => "https://openrouter.ai/api/v1".to_owned(),
            "groq" => "https://api.groq.com/openai/v1".to_owned(),
            "github-copilot" => "https://api.githubcopilot.com".to_owned(),
            "opencode" => "https://opencode.ai/inference/openai/v1".to_owned(),
            _ => "https://api.openai.com/v1".to_owned(),
        })
    }

    fn key_var(&self) -> &'static str {
        match self.id.as_str() {
            "openrouter" => "OPENROUTER_API_KEY",
            "groq" => "GROQ_API_KEY",
            "github-copilot" => "GITHUB_COPILOT_TOKEN",
            "opencode" => "OPENCODE_API_KEY",
            _ => "OPENAI_API_KEY",
        }
    }
}

#[async_trait]
impl Provider for OpenAI {
    fn id(&self) -> &str {
        &self.id
    }

    async fn stream(&self, request: &Request, tx: mpsc::Sender<Event>) -> Result<(), Error> {
        let key = std::env::var(self.key_var()).unwrap_or_else(|_| {
            if self.id == "opencode" { "public".to_owned() } else { String::new() }
        });
        if key.is_empty() {
            return Err(Error::MissingCredentials(self.key_var().to_owned()));
        }

        let mut messages = Vec::new();
        if !request.system.is_empty() {
            messages.push(json!({ "role": "system", "content": request.system }));
        }
        for message in &request.messages {
            let mut wire = json!({ "role": message.role, "content": message.content });
            // Tool-call turns and their `role:"tool"` results must carry the
            // call ids; dropping them makes the API reject the request (400).
            if let Some(tool_calls) = &message.tool_calls {
                wire["tool_calls"] = json!(tool_calls);
            }
            if let Some(tool_call_id) = &message.tool_call_id {
                wire["tool_call_id"] = json!(tool_call_id);
            }
            messages.push(wire);
        }
        let mut body = json!({
            "model": request.model,
            "messages": messages,
            "stream": true,
            "stream_options": { "include_usage": true },
        });
        if request.max_tokens > 0 {
            body["max_completion_tokens"] = json!(request.max_tokens);
        }
        let oc_session = if self.id == "opencode" {
            if request.session_id.is_empty() {
                std::env::var("OPENCODE_SESSION_ID").unwrap_or_default()
            } else {
                request.session_id.clone()
            }
        } else {
            String::new()
        };
        let oc_project = if self.id == "opencode" {
            if request.project_id.is_empty() {
                std::env::var("OPENCODE_PROJECT_ID").unwrap_or_default()
            } else {
                request.project_id.clone()
            }
        } else {
            String::new()
        };
        if !request.tools.is_empty() {
            body["tools"] = json!(request.tools.iter().map(|t| json!({
                "type": "function",
                "function": { "name": t.name, "description": t.description, "parameters": t.input },
            })).collect::<Vec<_>>());
        }

        let base_url = if request.base_url.is_empty() {
            self.base_url()
        } else {
            request.base_url.clone()
        };
        let mut request = opencode_fetch::Client::new()
            .post(format!("{}/chat/completions", base_url))
            .bearer_auth(key)
            .header("content-type", "application/json");
        if self.id == "opencode" {
            let session = &oc_session;
            let project = &oc_project;
            if !session.is_empty() {
                request = request
                    .header("x-opencode-session", session)
                    .header("x-opencode-session-id", session)
                    .header("x-session-affinity", session)
                    .header("x-session-id", session);
            }
            if !project.is_empty() {
                request = request.header("x-opencode-project", project);
            }
            request = request
                .header("x-opencode-client", "cli")
                .header("accept", "*/*")
                .header("User-Agent", "opencode/latest/2.2.0/cli");
        }
        let response = request
            .json(&body)
            .send()
            .await?;
        let response = response.error_for_status()?;

        let mut calls: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
        // TS errors with "OpenAI Chat stream ended without finish_reason" and
        // retries when the SSE stream closes without a terminal chunk; mirror
        // that so silent empty streams don't produce empty assistant messages.
        let finished = std::sync::atomic::AtomicBool::new(false);
        let for_each_result = for_each_sse(response, |data: &str| {
            let value: Value = serde_json::from_str(data)?;
            let choice = value.get("choices").and_then(|v| v.get(0));
            let Some(choice) = choice else { return Ok(()) };
            let delta = choice.get("delta").unwrap_or(&Value::Null);
            if let Some(text) = json_string(delta, "content") {
                let _ = tx.try_send(Event::TextDelta(text));
            }
            if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
                for call in tool_calls {
                    let index = call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let entry = calls
                        .entry(index)
                        .or_insert_with(|| (String::new(), String::new(), String::new()));
                    if let Some(id) = json_string(call, "id") {
                        entry.0 = id;
                    }
                    if let Some(name) = call.get("function").and_then(|f| json_string(f, "name")) {
                        entry.1 = name;
                    }
                    if let Some(args) = call.get("function").and_then(|f| json_string(f, "arguments")) {
                        entry.2.push_str(&args);
                    }
                }
            }
            if choice.get("finish_reason").and_then(Value::as_str).is_some() {
                // Flush complete tool calls before Finish — the consumer breaks
                // on Finish, so calls emitted after it would be dropped.
                for (_, (id, name, arguments)) in &calls {
                    let _ = tx.try_send(Event::ToolCall {
                        id: id.clone(),
                        name: name.clone(),
                        arguments: arguments.clone(),
                    });
                }
                finished.store(true, std::sync::atomic::Ordering::Relaxed);
                let _ = tx.try_send(Event::Finish {
                    reason: choice
                        .get("finish_reason")
                        .and_then(Value::as_str)
                        .unwrap_or("stop")
                        .to_owned(),
                });
            }
            Ok(())
        })
        .await;
        if for_each_result.is_err() {
            return for_each_result.map(|_| ());
        }
        if !finished.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Error::Provider("OpenAI Chat stream ended without finish_reason".to_owned()));
        }
        Ok(())
    }
}
