//! Live WebSocket PTY bridge test.

use futures_util::{SinkExt, StreamExt};
use opencode_config::Config;
use opencode_plugin::load_builtins;
use opencode_server::Server;
use tokio_tungstenite::tungstenite::Message;

#[tokio::test]
async fn websocket_pty_echoes_shell_output() {
    let host = load_builtins();
    let server = Server::new(Config::default(), host.registry());
    let handle = tokio::spawn(async move {
        let _ = server.listen(4145).await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;

    let (mut socket, _) = tokio_tungstenite::connect_async("ws://127.0.0.1:4145/api/pty/socket")
        .await
        .expect("websocket handshake");
    socket
        .send(Message::Text("printf ws-ok\r".to_owned()))
        .await
        .unwrap();

    let mut output = String::new();
    for _ in 0..40 {
        match tokio::time::timeout(std::time::Duration::from_millis(200), socket.next()).await {
            Ok(Some(Ok(Message::Text(text)))) => output.push_str(&text),
            Ok(Some(Ok(Message::Binary(bytes)))) => output.push_str(&String::from_utf8_lossy(&bytes)),
            Ok(Some(Ok(Message::Close(_)))) | Ok(None) => break,
            _ => {}
        }
        if output.contains("ws-ok") {
            break;
        }
    }
    handle.abort();
    assert!(output.contains("ws-ok"), "unexpected PTY output: {output}");
}
