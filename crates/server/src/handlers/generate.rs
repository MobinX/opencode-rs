//! Port of `packages/server/src/handlers/generate.ts`.

use crate::store::Shared;
use opencode_ai::{provider::Event, ChatMessage, Request};
use serde_json::{json, Value};

/// `generate.text` — runs the configured provider and collects the text deltas.
pub async fn text(store: &Shared, prompt: &str) -> Value {
    let model = store.lock().expect("store lock poisoned").config.model.clone();
    let provider_id = model.split('/').next().unwrap_or("mock");
    let model_id = model.split('/').nth(1).unwrap_or("mock");
    let request = Request {
        model: model_id.to_owned(),
        system: "You are OpenCode. Answer concisely.".to_owned(),
        messages: vec![ChatMessage {
            role: "user".to_owned(),
            content: prompt.to_owned(),
            tool_calls: None,
            tool_call_id: None,
        }],
        tools: Vec::new(),
        max_tokens: 1024,
    ..Default::default()
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel(128);
    let mut provider = opencode_ai::provider::create(provider_id);
    if provider.stream(&request, tx.clone()).await.is_err() {
        provider = opencode_ai::provider::create("mock");
        if let Err(error) = provider.stream(&request, tx.clone()).await {
            return json!({ "error": error.to_string() });
        }
    }
    drop(tx);
    let mut text = String::new();
    while let Some(event) = rx.recv().await {
        if let Event::TextDelta(delta) = event {
            text.push_str(&delta);
        }
    }
    json!({ "text": text })
}
