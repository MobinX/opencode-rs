//! Port of `packages/ai/src/provider/**`.

pub mod anthropic;
pub mod azure;
pub mod bedrock;
pub mod cache;
pub mod gemini;
pub mod mock;
pub mod openai;
pub mod retry;

use crate::error::Error;
use crate::model::Request;
use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::mpsc;

#[derive(Clone, Debug)]
pub enum Event {
    TextDelta(String),
    ReasoningDelta(String),
    ToolCall { id: String, name: String, arguments: String },
    Usage { input: u64, output: u64 },
    Finish { reason: String },
}

#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> &str;
    async fn stream(&self, request: &Request, tx: mpsc::Sender<Event>) -> Result<(), Error>;
}

/// `Provider.create(id)` — the Rust-only provider factory.
pub fn create(id: &str) -> Arc<dyn Provider> {
    match id {
        "openai" | "openrouter" | "groq" | "github-copilot" | "opencode" => Arc::new(openai::OpenAI::new(id)),
        "azure" => Arc::new(azure::Azure::new()),
        "gemini" | "google-copilot" => Arc::new(gemini::Gemini::new()),
        "bedrock" => Arc::new(bedrock::Bedrock::new()),
        "mock" => Arc::new(mock::Mock::new()),
        _ => Arc::new(anthropic::Anthropic::new()),
    }
}

/// A provider with retries and a response cache, matching the TS wrapper layers.
pub fn create_with_layers(id: &str, retries: usize) -> Arc<dyn Provider> {
    let base = create(id);
    let cached = cache::Cached::new(base, cache::Cache::default());
    retry::Retry::new(Arc::new(cached), retries)
}

/// Non-streaming convenience: collect text, tool calls and usage from the stream.
pub async fn complete(
    provider: &Arc<dyn Provider>,
    request: &Request,
) -> Result<(String, Vec<(String, String, String)>), Error> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    provider.stream(request, tx.clone()).await?;
    drop(tx);
    let mut text = String::new();
    let mut calls = Vec::new();
    while let Some(event) = rx.recv().await {
        match event {
            Event::TextDelta(delta) => text.push_str(&delta),
            Event::ToolCall { id, name, arguments } => calls.push((id, name, arguments)),
            _ => {}
        }
    }
    Ok((text, calls))
}

/// Walk an SSE response and hand each `data:` payload to `f`.
pub(crate) async fn for_each_sse<F>(response: opencode_fetch::Response, mut f: F) -> Result<(), Error>
where
    F: FnMut(&str) -> Result<(), Error>,
{
    let mut stream = response.bytes_stream();
    let mut buffer = String::new();
    while let Some(chunk) = stream.next().await {
        buffer.push_str(&String::from_utf8_lossy(&chunk?));
        while let Some(pos) = buffer.find('\n') {
            let line: String = buffer.drain(..=pos).collect();
            let line = line.trim_end_matches(['\r', '\n']);
            if let Some(data) = line.strip_prefix("data:") {
                let data = data.trim();
                if data != "[DONE]" && !data.is_empty() {
                    f(data)?;
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn json_string(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}
