//! Port of `packages/server/src/handlers/pty-socket.ts` (WebSocket PTY bridge).
//! Uses a real PTY: terminal allocation, resize messages and signal forwarding.

use futures_util::{SinkExt, StreamExt};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::io::Write as _;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::tungstenite::Message;

/// Accept a WebSocket connection and bridge it to a PTY running the user's shell.
pub async fn pty<S>(stream: S, bus: opencode_core::bus::Bus) -> Result<(), Box<dyn std::error::Error + Send + Sync>>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let id = opencode_util::uid("pty");
    bus.publish(opencode_core::event::Event::PtyStarted { id: id.clone() });
    let websocket = tokio_tungstenite::accept_async(stream).await?;
    let (mut sink, mut source) = websocket.split();

    let pty_system = native_pty_system();
    let pair = pty_system.openpty(PtySize {
        rows: 24,
        cols: 80,
        pixel_width: 0,
        pixel_height: 0,
    })?;
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned());
    let mut child = pair.slave.spawn_command(CommandBuilder::new(shell))?;
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader()?;
    let mut writer = pair.master.take_writer()?;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Message>(64);

    tokio::task::spawn_blocking(move || {
        let mut buffer = [0u8; 4096];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(count) => {
                    let text = String::from_utf8_lossy(&buffer[..count]).into_owned();
                    if tx.blocking_send(Message::Binary(text.into_bytes())).is_err() {
                        break;
                    }
                }
            }
        }
    });

    loop {
        tokio::select! {
            incoming = source.next() => {
                match incoming {
                    Some(Ok(Message::Binary(bytes))) => {
                        if writer.write_all(&bytes).is_err() { break; }
                        let _ = writer.flush();
                    }
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                            if value.get("type").and_then(serde_json::Value::as_str) == Some("resize") {
                                let rows = value.get("rows").and_then(serde_json::Value::as_u64).unwrap_or(24) as u16;
                                let cols = value.get("cols").and_then(serde_json::Value::as_u64).unwrap_or(80) as u16;
                                let _ = pair.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
                                continue;
                            }
                        }
                        if writer.write_all(text.as_bytes()).is_err() { break; }
                        let _ = writer.flush();
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            outgoing = rx.recv() => {
                match outgoing {
                    Some(message) => { if sink.send(message).await.is_err() { break; } }
                    None => break,
                }
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    bus.publish(opencode_core::event::Event::PtyStopped { id });
    Ok(())
}
