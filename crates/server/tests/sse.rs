//! Full SSE event feed test (not just the initial connected frame).

use opencode_config::Config;
use opencode_core::event;
use opencode_plugin::load_builtins;
use opencode_server::Server;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[tokio::test]
async fn sse_stream_forwards_events() {
    // Disable Basic auth so the raw TCP client can connect without credentials.
    std::env::set_var("OPENCODE_SERVER_PASSWORD", "");
    let host = load_builtins();
    let server = Server::new(Config::default(), host.registry());
    let store = server.store.clone();
    let handle = tokio::spawn(async move {
        let _ = server.listen(4146).await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;

    let mut stream = TcpStream::connect("127.0.0.1:4146").await.unwrap();
    stream
        .write_all(b"GET /api/event HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();

    let mut data = Vec::new();
    let mut buffer = [0u8; 1024];
    while !String::from_utf8_lossy(&data).contains("server.connected") {
        let count = stream.read(&mut buffer).await.unwrap();
        if count == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..count]);
    }
    assert!(String::from_utf8_lossy(&data).contains("server.connected"));

    store
        .lock()
        .expect("store lock")
        .bus
        .publish(event::session_updated(serde_json::json!({ "id": "ses-test" })));

    data.clear();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(std::time::Duration::from_millis(200), stream.read(&mut buffer)).await {
            Ok(Ok(0)) | Err(_) => continue,
            Ok(Ok(count)) => data.extend_from_slice(&buffer[..count]),
            _ => break,
        }
        let text = String::from_utf8_lossy(&data);
        if text.contains("\"session.updated\"") {
            assert!(text.contains("ses-test"));
            handle.abort();
            return;
        }
    }
    handle.abort();
    panic!("SSE feed did not forward session.updated: {}", String::from_utf8_lossy(&data));
}

#[tokio::test]
async fn sse_stream_forwards_tool_notifications() {
    std::env::set_var("OPENCODE_SERVER_PASSWORD", "");
    let host = load_builtins();
    let server = Server::new(Config::default(), host.registry());
    let handle = tokio::spawn(async move {
        let _ = server.listen(4147).await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;

    let mut stream = TcpStream::connect("127.0.0.1:4147").await.unwrap();
    stream
        .write_all(b"GET /api/event?types=session.synthetic HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();

    let mut data = Vec::new();
    let mut buffer = [0u8; 1024];
    while !String::from_utf8_lossy(&data).contains("server.connected") {
        let count = stream.read(&mut buffer).await.unwrap();
        if count == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..count]);
    }

    opencode_core::event::publish_notification(opencode_core::event::session_synthetic(
        "ses_shell",
        "background-result",
        Some("sleep 1"),
        Some(serde_json::json!({ "source": "shell", "shellID": "sh_1" })),
    ));

    data.clear();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(std::time::Duration::from_millis(200), stream.read(&mut buffer)).await {
            Ok(Ok(0)) | Err(_) => continue,
            Ok(Ok(count)) => data.extend_from_slice(&buffer[..count]),
            _ => break,
        }
        let text = String::from_utf8_lossy(&data);
        if text.contains("\"session.synthetic\"") {
            assert!(text.contains("sh_1"));
            assert!(text.contains("\"created\""));
            handle.abort();
            return;
        }
    }
    handle.abort();
    panic!("SSE feed did not forward notification: {}", String::from_utf8_lossy(&data));
}
