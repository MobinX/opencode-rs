//! Port of `packages/server/src/api.ts` (routing + HTTP server).

use crate::handlers;
use crate::store::{Shared, Store};
use opencode_config::Config;
use opencode_plugin_abi::Registry;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::ReadBuf;

pub struct Server {
    pub store: Shared,
}

impl Server {
    pub fn new(config: Config, registry: Registry) -> Self {
        Self {
            store: std::sync::Arc::new(std::sync::Mutex::new(Store::new(config, registry))),
        }
    }

    pub async fn listen(&self, port: u16) -> std::io::Result<()> {
        let listener = TcpListener::bind(("127.0.0.1", port)).await?;
        eprintln!("opencode server listening on http://127.0.0.1:{}", port);
        loop {
            let (stream, _) = listener.accept().await?;
            let store = self.store.clone();
            tokio::spawn(async move {
                if let Err(error) = handle_stream(stream, store).await {
                    eprintln!("request error: {error}");
                }
            });
        }
    }

    pub async fn handle(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let (path_only, query) = path.split_once('?').unwrap_or((path, ""));
        let params = query_params(query);
        handle_request(&self.store, method, path_only, &params, body).await
    }
}

async fn handle_stream(mut stream: TcpStream, store: Shared) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let (method, path, content_length, head_end, websocket) = loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..read]);
        let text = String::from_utf8_lossy(&buffer);
        if let Some(end) = text.find("\r\n\r\n") {
            let head = &text[..end];
            let mut lines = head.lines();
            let request_line = lines.next().unwrap_or_default();
            let mut parts = request_line.split_whitespace();
            let method = parts.next().unwrap_or("GET").to_owned();
            let path = parts.next().unwrap_or("/").to_owned();
            let websocket = head
                .lines()
                .any(|line| line.to_ascii_lowercase().starts_with("upgrade: websocket"));
            let length = lines
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    if name.eq_ignore_ascii_case("content-length") {
                        value.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            let body_start = end + 4;
            if buffer.len() >= body_start + length {
                break (method, path, length, body_start, websocket);
            }
        }
    };

    if websocket {
        let std_stream = stream.into_std()?;
        let writable_std = std_stream.try_clone()?;
        let read_stream = TcpStream::from_std(std_stream)?;
        let writable = TcpStream::from_std(writable_std)?;
        let raw = WsStream {
            read: std::io::Cursor::new(buffer).chain(read_stream),
            write: writable,
        };
        let pty_bus = store.lock().expect("store lock poisoned").bus.clone();
        if let Err(error) = crate::ws::pty(raw, pty_bus).await {
            eprintln!("websocket error: {error}");
        }
        return Ok(());
    }

    let body_bytes = &buffer[head_end..];
    let body = if content_length > 0 && !body_bytes.is_empty() {
        serde_json::from_slice::<Value>(&body_bytes[..content_length.min(body_bytes.len())]).ok()
    } else {
        None
    };

    let (path_only, query) = path.split_once('?').unwrap_or((&path, ""));

    // SSE event stream: the first frame is always `server.connected`.
    if path_only == "/api/event" {
        let first = serde_json::to_string(&handlers::event::connected()).unwrap_or_default();
        let frame = format!("event: server.connected\ndata: {first}\n\n");
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\n{frame}"
                )
                .as_bytes(),
            )
            .await?;
        stream.flush().await?;
        let params = query_params(query);
        let types: Vec<&str> = params
            .get("types")
            .map(|value| value.split(',').collect())
            .unwrap_or_default();
        let mut receiver = handlers::event::subscribe(&store);
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(15));
        loop {
            tokio::select! {
                event = receiver.recv() => {
                    let Ok(event) = event else { break };
                    let name = event.sse_type();
                    if !types.is_empty() && !types.iter().any(|wanted| name.contains(wanted)) {
                        continue;
                    }
                    let data = serde_json::to_string(&event).unwrap_or_default();
                    let frame = format!("event: {name}\ndata: {data}\n\n");
                    stream.write_all(frame.as_bytes()).await?;
                    stream.flush().await?;
                }
                _ = tick.tick() => {
                    stream.write_all(b": keepalive\n\n").await?;
                    stream.flush().await?;
                }
            }
        }
        return Ok(());
    }

    let (status, content_type, payload) = route(&store, &method, path_only, query, body).await;
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await
}

fn query_params(query: &str) -> BTreeMap<String, String> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            Some((key.to_owned(), percent_decode(value)))
        })
        .collect()
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&value[index + 1..index + 3], 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn route(
    store: &Shared,
    method: &str,
    path: &str,
    query: &str,
    body: Option<Value>,
) -> (u16, &'static str, String) {
    let params = query_params(query);
    let response = handle_request(store, method, path, &params, body).await;
    let status = if response.get("error").and_then(Value::as_str) == Some("NotFound") {
        404
    } else {
        200
    };
    (status, "application/json", response.to_string())
}

async fn handle_request(
    store: &Shared,
    method: &str,
    path: &str,
    params: &BTreeMap<String, String>,
    body: Option<Value>,
) -> Value {
    let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (method, segments.as_slice()) {
        ("GET", ["api", "status"]) => handlers::server::status(store),
        ("GET", ["api", "event"]) => handlers::event::connected(),
        ("GET", ["api", "config"]) => handlers::config::get(store),
        ("PATCH", ["api", "config"]) | ("POST", ["api", "config"]) => {
            handlers::config::set(store, body.as_ref().unwrap_or(&Value::Null))
        }
        ("GET", ["api", "project"]) => handlers::project::list(store),
        ("GET", ["api", "agent"]) => handlers::agent::list(store),
        ("GET", ["api", "command"]) => handlers::command::list(store),
        ("GET", ["api", "skill"]) => handlers::skill::list(store),
        ("GET", ["api", "mcp"]) => handlers::mcp::list(store),
        ("GET", ["api", "plugin"]) => handlers::plugin::list(store),
        ("GET", ["api", "provider"]) => handlers::provider::list(store),
        ("GET", ["api", "model"]) => handlers::model::list(store),
        ("GET", ["api", "credential"]) => handlers::credential::list(store),
        ("GET", ["api", "credential", id]) => handlers::credential::get(store, id),
        ("POST", ["api", "credential", id]) => {
            let credential = serde_json::from_value(body.unwrap_or(Value::Null)).unwrap_or_default();
            handlers::credential::set(store, id, credential)
        }
        ("DELETE", ["api", "credential", id]) => handlers::credential::remove(store, id),
        ("GET", ["api", "permission"]) => handlers::permission::list(store),
        ("POST", ["api", "permission", id]) => handlers::permission::respond(
            store,
            id,
            body.as_ref()
                .and_then(|body| body.get("approved"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ),
        ("PATCH", ["api", "permission"]) | ("POST", ["api", "permission"]) => {
            let rules = serde_json::from_value(body.unwrap_or(Value::Null)).unwrap_or_default();
            handlers::permission::set(store, rules)
        }
        ("POST", ["api", "oauth", "remote", "authorize"]) => {
            handlers::oauth::authorize_remote(store, body.as_ref().unwrap_or(&Value::Null)).await
        }
        ("POST", ["api", "oauth", "remote", "poll"]) => {
            handlers::oauth::poll_remote(body.as_ref().unwrap_or(&Value::Null)).await
        }
        ("POST", ["api", "oauth", "refresh"]) => {
            handlers::oauth::refresh(body.as_ref().unwrap_or(&Value::Null)).await
        }
        ("POST", ["api", "oauth", "authorize"]) => handlers::oauth::authorize(
            store,
            body.as_ref()
                .and_then(|body| body.get("provider"))
                .and_then(Value::as_str)
                .unwrap_or("anthropic"),
        ),
        ("GET", ["api", "oauth", "poll"]) => handlers::oauth::poll(
            store,
            params.get("code").map(String::as_str).unwrap_or_default(),
        ),
        ("GET", ["api", "flag"]) => handlers::flag::list(store),
        ("GET", ["api", "migration"]) => handlers::migration::status(store),
        ("GET", ["api", "usage"]) => handlers::usage::get(store),
        ("GET", ["api", "vcs"]) => handlers::vcs::status(store),
        ("GET", ["api", "worktree"]) => handlers::worktree::list(store),
        ("GET", ["api", "location"]) => handlers::location::list(store),
        ("GET", ["api", "machine"]) => handlers::machine::list(store),
        ("GET", ["api", "artifact"]) => handlers::artifact::list(store),
        ("GET", ["api", "automation"]) => handlers::automation::list(store),
        ("GET", ["api", "blob", id]) => handlers::blob::get(store, id),
        ("GET", ["api", "debug", "paths"]) => handlers::debug::paths(store),
        ("GET", ["api", "debug", "config"]) => handlers::debug::config(store),
        ("GET", ["api", "debug", "agents"]) => handlers::debug::agents(store),
        ("GET", ["api", "form", id]) => handlers::form::get(store, id),
        ("POST", ["api", "generate"]) => handlers::generate::text(
            store,
            body.as_ref()
                .and_then(|body| body.get("prompt"))
                .and_then(Value::as_str)
                .unwrap_or_default(),
        )
        .await,
        ("GET", ["api", "integration"]) => handlers::integration::list(store),
        ("GET", ["api", "job"]) => handlers::job::list(store),
        ("GET", ["api", "media"]) => handlers::media::list(store),
        ("GET", ["api", "push"]) => handlers::push::list(store),
        ("GET", ["api", "reference"]) => handlers::reference::list(store),
        ("POST", ["api", "rpc"]) => handlers::rpc::call(
            store,
            body.as_ref()
                .and_then(|body| body.get("method"))
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ),
        ("GET", ["api", "space"]) => handlers::space::list(store),
        ("GET", ["api", "voice"]) => handlers::voice::voices(store),
        ("POST", ["api", "websearch"]) => handlers::websearch::search(
            store,
            body.as_ref()
                .and_then(|body| body.get("query"))
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ),
        ("GET", ["api", "pty"]) => handlers::pty::list(store),
        ("GET", ["api", "persistent-pty"]) => handlers::persistent_pty::list(store),
        ("GET", ["api", "pty", "socket"]) => handlers::pty_socket::status(store),
        ("GET", ["api", "file"]) => handlers::fs::read(
            store,
            params.get("path").map(String::as_str).unwrap_or_default(),
        ),
        ("POST", ["api", "file"]) => handlers::fs::write(
            store,
            params.get("path").map(String::as_str).unwrap_or_default(),
            body.as_ref()
                .and_then(|body| body.get("content"))
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ),
        ("GET", ["api"]) => handlers::fs::list(
            store,
            params.get("path").map(String::as_str).unwrap_or("."),
        ),
        ("POST", ["api", "shell"]) => handlers::shell::execute(
            store,
            body.as_ref()
                .and_then(|body| body.get("command"))
                .and_then(Value::as_str)
                .unwrap_or_default(),
            body.as_ref()
                .and_then(|body| body.get("workdir"))
                .and_then(Value::as_str),
        ),
        ("POST", ["api", "artifact"]) => handlers::artifact::create(store, body.unwrap_or_default()),
        ("GET", ["api", "artifact", id]) => handlers::artifact::get(store, id),
        ("DELETE", ["api", "artifact", id]) => handlers::artifact::remove(store, id),
        ("POST", ["api", "automation"]) => handlers::automation::create(store, body.unwrap_or_default()),
        ("GET", ["api", "automation", id]) => handlers::automation::get(store, id),
        ("DELETE", ["api", "automation", id]) => handlers::automation::remove(store, id),
        ("POST", ["api", "blob"]) => handlers::blob::create(store, body.unwrap_or_default()),
        ("DELETE", ["api", "blob", id]) => handlers::blob::remove(store, id),
        ("POST", ["api", "command"]) => handlers::command::create(store, body.unwrap_or_default()),
        ("GET", ["api", "command", id]) => handlers::command::get(store, id),
        ("DELETE", ["api", "command", id]) => handlers::command::remove(store, id),
        ("POST", ["api", "integration"]) => handlers::integration::create(store, body.unwrap_or_default()),
        ("GET", ["api", "integration", id]) => handlers::integration::get(store, id),
        ("DELETE", ["api", "integration", id]) => handlers::integration::remove(store, id),
        ("POST", ["api", "job"]) => handlers::job::create(store, body.unwrap_or_default()),
        ("GET", ["api", "job", id]) => handlers::job::get(store, id),
        ("DELETE", ["api", "job", id]) => handlers::job::remove(store, id),
        ("POST", ["api", "machine"]) => handlers::machine::create(store, body.unwrap_or_default()),
        ("GET", ["api", "machine", id]) => handlers::machine::get(store, id),
        ("DELETE", ["api", "machine", id]) => handlers::machine::remove(store, id),
        ("POST", ["api", "media"]) => handlers::media::create(store, body.unwrap_or_default()),
        ("GET", ["api", "media", id]) => handlers::media::get(store, id),
        ("DELETE", ["api", "media", id]) => handlers::media::remove(store, id),
        ("POST", ["api", "push"]) => handlers::push::create(store, body.unwrap_or_default()),
        ("GET", ["api", "push", id]) => handlers::push::get(store, id),
        ("DELETE", ["api", "push", id]) => handlers::push::remove(store, id),
        ("POST", ["api", "space"]) => handlers::space::create(store, body.unwrap_or_default()),
        ("GET", ["api", "space", id]) => handlers::space::get(store, id),
        ("DELETE", ["api", "space", id]) => handlers::space::remove(store, id),
        ("POST", ["api", "form"]) => handlers::form::create(store, body.unwrap_or_default()),
        ("DELETE", ["api", "form", id]) => handlers::form::remove(store, id),
        ("GET", ["api", "session"]) => handlers::session::list(store),
        ("POST", ["api", "session"]) => handlers::session::create(store, body),
        ("GET", ["api", "session", id]) => handlers::session::get(store, id)
            .unwrap_or_else(|| json!({ "error": "SessionNotFound" })),
        ("DELETE", ["api", "session", id]) => json!({ "deleted": handlers::session::delete(store, id) }),
        ("POST", ["api", "session", id, "revert"]) => handlers::session::revert(
            store,
            id,
            body.as_ref()
                .and_then(|body| body.get("index"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize,
        ),
        ("GET", ["api", "session", id, "message"]) => handlers::message::list(store, id)
            .unwrap_or_else(|| json!({ "error": "SessionNotFound" })),
        ("POST", ["api", "session", id, "message"]) => {
            handlers::message::prompt(store, id, body)
                .await
                .unwrap_or_else(|| json!({ "error": "SessionNotFound" }))
        }
        _ => json!({ "error": "NotFound", "method": method, "path": path }),
    }
}

/// Resolve the default directory with the same precedence as the TS server.
pub fn default_directory() -> std::path::PathBuf {
    std::env::current_dir().unwrap_or_default()
}


/// A stream that replays the already-buffered handshake bytes for reading while
/// writing to the underlying socket (tokio's `Chain` is read-only).
struct WsStream {
    read: tokio::io::Chain<std::io::Cursor<Vec<u8>>, TcpStream>,
    write: TcpStream,
}

impl AsyncRead for WsStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.read).poll_read(cx, buf)
    }
}

impl AsyncWrite for WsStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.write).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.write).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.write).poll_shutdown(cx)
    }
}
