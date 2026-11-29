//! Port of `packages/cli/src/acp/**` — Agent Client Protocol agent in Rust.

use opencode_config::Config;
use opencode_plugin_abi::Registry;

pub mod agent;
pub mod channel;
pub mod content;
pub mod elicitation;
pub mod error;
pub mod protocol;
pub mod tool;
pub mod translate;

pub use agent::Agent;

/// The ACP SDK default (32 MiB) — oversized NDJSON frames are rejected
/// instead of exhausting memory.
pub const MAX_MESSAGE_BYTES: u64 = 32 * 1024 * 1024;

/// Serve ACP over stdio (JSON-RPC one message per line).
///
/// Reading and writing run concurrently: a prompt can stream updates and ask
/// the client for permission while the read loop keeps accepting replies and
/// `session/cancel` notifications.
pub async fn run_stdio(config: Config, registry: Registry) -> std::io::Result<()> {
    run_stdio_with(Agent::new(config, registry).with_stdio()).await
}

/// Serve ACP with a preconfigured agent (used by the CLI so its auto-approve
/// flag reaches every session).
pub async fn run_stdio_with(agent: Agent) -> std::io::Result<()> {
    use protocol::OutboundMessage;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    let mut agent = agent.with_stdio();
    let receiver = agent.take_receiver().expect("acp channel");
    let channel = agent.channel.clone();
    let state = std::sync::Arc::new(tokio::sync::Mutex::new(agent));

    let mut stdout = tokio::io::stdout();
    let writer = tokio::spawn(async move {
        let mut receiver = receiver;
        while let Some(message) = receiver.recv().await {
            let line = serde_json::to_string(&message).unwrap_or_default();
            if stdout.write_all(line.as_bytes()).await.is_err() {
                break;
            }
            let _ = stdout.write_all(b"\n").await;
            let _ = stdout.flush().await;
        }
    });

    let stdin = tokio::io::stdin();
    let mut reader = BufReader::new(stdin);
    let mut line = Vec::new();
    loop {
        line.clear();
        // `take` bounds a single frame; without it a malformed client could
        // stream an arbitrarily large line into memory.
        let read = (&mut reader)
            .take(MAX_MESSAGE_BYTES + 1)
            .read_until(b'\n', &mut line)
            .await?;
        if read == 0 {
            break;
        }
        if line.len() as u64 > MAX_MESSAGE_BYTES {
            let response = error::RequestError::new(
                protocol::PARSE_ERROR,
                "incoming message exceeded the 32 MiB limit",
                None,
            )
            .into_response(serde_json::Value::Null);
            channel.send(OutboundMessage::Response(response));
            break;
        }
        let Ok(text) = std::str::from_utf8(&line) else {
            channel.send(OutboundMessage::Response(
                error::RequestError::parse_error().into_response(serde_json::Value::Null),
            ));
            continue;
        };
        let incoming = protocol::parse(text.trim());
        dispatch_incoming(incoming, &state, &channel);
    }
    writer.abort();
    Ok(())
}

fn dispatch_incoming(
    incoming: protocol::Incoming,
    state: &std::sync::Arc<tokio::sync::Mutex<Agent>>,
    channel: &channel::Channel,
) {
    use protocol::{Incoming, OutboundMessage};
    match incoming {
        Incoming::Error(error) => channel.send(OutboundMessage::Response(protocol::Response {
            jsonrpc: "2.0".to_owned(),
            id: serde_json::Value::Null,
            result: None,
            error: Some(error),
            deferred: false,
        })),
        Incoming::Response(response) => {
            channel.resolve(&response.id, response.result, response.error);
        }
        Incoming::Notification(notification) => {
            let state = state.clone();
            tokio::spawn(async move {
                state.lock().await.notify(&notification).await;
            });
        }
        Incoming::Request(request) => {
            let state = state.clone();
            let channel = channel.clone();
            tokio::spawn(async move {
                let response = state.lock().await.handle(&request).await;
                if !response.deferred {
                    channel.respond(response);
                }
            });
        }
        Incoming::Batch(items) => {
            let state = state.clone();
            let channel = channel.clone();
            tokio::spawn(async move {
                let mut responses = Vec::new();
                for item in items {
                    match item {
                        Incoming::Request(request) => {
                            let response = state.lock().await.handle(&request).await;
                            if !response.deferred {
                                responses.push(serde_json::to_value(response).unwrap_or_default());
                            }
                        }
                        Incoming::Notification(notification) => {
                            state.lock().await.notify(&notification).await;
                        }
                        Incoming::Response(response) => {
                            channel.resolve(&response.id, response.result, response.error);
                        }
                        Incoming::Error(error) => responses.push(serde_json::json!({
                            "jsonrpc": "2.0", "id": serde_json::Value::Null, "error": error,
                        })),
                        Incoming::Batch(_) => {}
                    }
                }
                if !responses.is_empty() {
                    channel.send(OutboundMessage::Raw(serde_json::Value::Array(responses)));
                }
            });
        }
    }
}
