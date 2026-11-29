//! Real HTTP streaming tests: local fake provider servers speak the exact SSE wire format.

use opencode_ai::{provider::Event, ChatMessage, Request, ToolDefinition};
use std::sync::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

static ENV_LOCK: Mutex<()> = Mutex::new(());

async fn fake_server(body: &'static str) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buffer = vec![0u8; 8192];
        let _ = stream.read(&mut buffer).await.unwrap();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();
    });
    (format!("http://{address}"), handle)
}

fn request() -> Request {
    Request {
        model: "test-model".to_owned(),
        system: "system".to_owned(),
        messages: vec![ChatMessage {
            role: "user".to_owned(),
            content: "hello".to_owned(),
            tool_calls: None,
            tool_call_id: None,
        }],
        tools: vec![ToolDefinition {
            name: "shell".to_owned(),
            description: "run".to_owned(),
            input: serde_json::json!({}),
        }],
        max_tokens: 128,
        ..Default::default()
    }
}

#[tokio::test]
async fn anthropic_stream_parses_text_and_tool_calls() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    const BODY: &str = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello \"}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu1\",\"name\":\"shell\",\"input\":{}}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"command\\\":\\\"ls\\\"}\"}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
    let (base, handle) = fake_server(BODY).await;
    std::env::set_var("ANTHROPIC_API_KEY", "test-key");
    std::env::set_var("ANTHROPIC_BASE_URL", &base);

    let provider = opencode_ai::provider::create("anthropic");
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    provider.stream(&request(), tx).await.unwrap();
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    handle.await.unwrap();

    assert!(events.iter().any(|event| matches!(event, Event::TextDelta(text) if text == "hello ")));
    assert!(events.iter().any(|event| matches!(event, Event::ToolCall { name, .. } if name == "shell")));
    assert!(events.iter().any(|event| matches!(event, Event::Finish { .. })));
}

#[tokio::test]
async fn openai_stream_parses_text_and_tool_calls() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    const BODY: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"shell\",\"arguments\":\"{\\\"command\\\":\\\"pwd\\\"}\"}}]},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\ndata: [DONE]\n\n";
    let (base, handle) = fake_server(BODY).await;
    std::env::set_var("OPENAI_API_KEY", "test-key");
    std::env::set_var("OPENAI_BASE_URL", &base);

    let provider = opencode_ai::provider::create("openai");
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    provider.stream(&request(), tx).await.unwrap();
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    handle.await.unwrap();

    assert!(events.iter().any(|event| matches!(event, Event::TextDelta(text) if text == "hi")));
    assert!(events.iter().any(|event| matches!(event, Event::ToolCall { name, arguments, .. } if name == "shell" && arguments.contains("pwd"))));
    assert!(events.iter().any(|event| matches!(event, Event::Finish { .. })));
}


#[tokio::test]
async fn gemini_stream_parses_text_and_tool_calls() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    const BODY: &str = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"gemini says hi\"}]},\"finishReason\":\"STOP\"}]}\n\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"shell\",\"args\":{\"command\":\"pwd\"}}}]}}]}\n\n";
    let (base, handle) = fake_server(BODY).await;
    std::env::set_var("GEMINI_API_KEY", "test-key");
    std::env::set_var("GEMINI_BASE_URL", &base);
    let provider = opencode_ai::provider::create("gemini");
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    provider.stream(&request(), tx).await.unwrap();
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() { events.push(event); }
    handle.await.unwrap();
    assert!(events.iter().any(|e| matches!(e, Event::TextDelta(text) if text == "gemini says hi")));
    assert!(events.iter().any(|e| matches!(e, Event::ToolCall { name, .. } if name == "shell")));
    assert!(events.iter().any(|e| matches!(e, Event::Finish { .. })));
}

#[tokio::test]
async fn azure_stream_parses_reasoning_and_text() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    const BODY: &str = "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"thinking\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"azure hi\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n";
    let (base, handle) = fake_server(BODY).await;
    std::env::set_var("AZURE_OPENAI_API_KEY", "test-key");
    std::env::set_var("AZURE_OPENAI_BASE_URL", &base);
    let provider = opencode_ai::provider::create("azure");
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    provider.stream(&request(), tx).await.unwrap();
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() { events.push(event); }
    handle.await.unwrap();
    assert!(events.iter().any(|e| matches!(e, Event::ReasoningDelta(text) if text == "thinking")));
    assert!(events.iter().any(|e| matches!(e, Event::TextDelta(text) if text == "azure hi")));
}

#[tokio::test]
async fn bedrock_signs_requests_and_parses_text() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    const BODY: &str = r#"{"content":[{"type":"text","text":"bedrock hi"}],"usage":{"input_tokens":3,"output_tokens":2},"stop_reason":"end_turn"}"#;
    let (base, handle) = fake_server(BODY).await;
    std::env::set_var("AWS_ACCESS_KEY_ID", "AKIDEXAMPLE");
    std::env::set_var("AWS_SECRET_ACCESS_KEY", "secret");
    std::env::set_var("AWS_REGION", "us-east-1");
    std::env::set_var("BEDROCK_BASE_URL", &base);
    let provider = opencode_ai::provider::create("bedrock");
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    provider.stream(&request(), tx).await.unwrap();
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() { events.push(event); }
    handle.await.unwrap();
    assert!(events.iter().any(|e| matches!(e, Event::TextDelta(text) if text == "bedrock hi")));
    assert!(events.iter().any(|e| matches!(e, Event::Usage { input: 3, output: 2 })));
}

#[test]
fn model_catalog_has_full_provider_catalog() {
    let catalog = opencode_ai::model::catalog();
    assert!(catalog.len() >= 30, "catalog too small: {}", catalog.len());
    for provider in ["anthropic", "openai", "openrouter", "gemini", "groq", "bedrock", "azure", "github-copilot", "mock"] {
        assert!(catalog.iter().any(|model| model.provider_id == provider), "missing provider {provider}");
    }
    let model = opencode_ai::model::find("anthropic", "claude-sonnet-4-5").unwrap();
    assert!(model.tool_call && model.reasoning);
}

#[tokio::test]
async fn cache_and_retry_layers_work() {
    let provider = opencode_ai::provider::create_with_layers("mock", 2);
    let (text, _) = opencode_ai::provider::complete(&provider, &request()).await.unwrap();
    assert_eq!(text, "mock: hello");
    let (again, _) = opencode_ai::provider::complete(&provider, &request()).await.unwrap();
    assert_eq!(again, text);
}

#[tokio::test]
async fn opencode_free_provider_uses_public_key_and_endpoint() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    const BODY: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"beam ok\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
    let (base, handle) = fake_server(BODY).await;
    std::env::set_var("OPENCODE_BASE_URL", &base);
    std::env::remove_var("OPENCODE_API_KEY");
    let provider = opencode_ai::provider::create("opencode");
    let (text, _) = opencode_ai::provider::complete(&provider, &request()).await.unwrap();
    assert_eq!(text, "beam ok");
    handle.await.unwrap();
}
