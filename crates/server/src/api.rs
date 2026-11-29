//! Port of `packages/server/src/api.ts` (routing + HTTP server).
//!
//! Wire contract (verified against `@opencode/client` + the TS server):
//! - reads return `{"data": ...}` (list routes add a `cursor` object)
//! - mutations return `204` with an empty body
//! - `GET /api/info` is unwrapped and protected by Basic auth (`opencode:<password>`)
//! - SSE frames are `data: {json}\n\n` only, first frame `server.connected`,
//!   heartbeats are `: heartbeat` comments, `types` is repeated query params.

use crate::handlers;
use crate::store::{Shared, Store};
use crate::wire::{self, ApiReply};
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
        let (_, listener) = self.bind(port).await?;
        self.listen_bound(listener).await
    }

    /// Binds 127.0.0.1:{port} (port 0 = OS-assigned) so the caller can learn
    /// the actual port before registering service discovery.
    pub async fn bind(&self, port: u16) -> std::io::Result<(std::net::SocketAddr, TcpListener)> {
        let listener = TcpListener::bind(("127.0.0.1", port)).await?;
        let addr = listener.local_addr()?;
        Ok((addr, listener))
    }

    /// Serves on an already-bound listener (used with OS-assigned ports).
    pub async fn listen_bound(&self, listener: TcpListener) -> std::io::Result<()> {
        let port = listener.local_addr()?.port();
        eprintln!("opencode server listening on http://127.0.0.1:{port}");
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

    /// Programmatic access for tests: returns the unwrapped response body.
    pub async fn handle(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let reply = self.route(method, path, body).await;
        reply.body.unwrap_or(Value::Null)
    }

    pub async fn route(&self, method: &str, path: &str, body: Option<Value>) -> ApiReply {
        let (path_only, query) = path.split_once('?').unwrap_or((path, ""));
        let params = query_params(query);
        handle_request(&self.store, method, path_only, &params, body).await
    }
}

struct Request {
    method: String,
    path: String,
    authorization: Option<String>,
    content_length: usize,
    body_start: usize,
    websocket: bool,
}

async fn handle_stream(mut stream: TcpStream, store: Shared) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let request = loop {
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
            let authorization = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    if name.eq_ignore_ascii_case("authorization") {
                        Some(value.trim().to_owned())
                    } else {
                        None
                    }
                });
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
                break Request {
                    method,
                    path,
                    authorization,
                    content_length: length,
                    body_start,
                    websocket,
                };
            }
        }
    };

    if request.websocket {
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

    // Basic auth (opencode:<password>) when the server has a configured password.
    let server_password = store.lock().expect("store lock poisoned").password.clone();
    if let Some(expected) = server_password {
        let ok = request.authorization.as_deref()
            == Some(format!("Basic {}", basic_token("opencode", &expected)).as_str());
        if !ok {
            let response = "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nWWW-Authenticate: Basic realm=\"opencode\"\r\nContent-Length: 21\r\nConnection: close\r\n\r\n{\"error\":\"unauthorized\"}";
            stream.write_all(response.as_bytes()).await?;
            return stream.flush().await;
        }
    }

    let body_bytes = &buffer[request.body_start..];
    let body = if request.content_length > 0 && !body_bytes.is_empty() {
        serde_json::from_slice::<Value>(&body_bytes[..request.content_length.min(body_bytes.len())]).ok()
    } else {
        None
    };

    let (path_only, query) = request.path.split_once('?').unwrap_or((request.path.as_str(), ""));

    // SSE event stream.
    if path_only == "/api/event" {
        // `types` is repeated in the query string — collect every value, not just the last.
        let types: Vec<String> = query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .filter(|(key, _)| *key == "types")
            .map(|(_, value)| percent_decode(value))
            .collect();
        let mut receiver = handlers::event::subscribe(&store);
        let connected = opencode_core::event::server_connected();
        let first = sse_frame(&connected);
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\n{first}"
                )
                .as_bytes(),
            )
            .await?;
        stream.flush().await?;
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(15));
        loop {
            tokio::select! {
                event = receiver.recv() => {
                    let Ok(event) = event else { break };
                    let name = event.r#type.name();
                    if !types.is_empty() && !types.iter().any(|wanted| wanted == name) {
                        continue;
                    }
                    let frame = sse_frame(&event);
                    if stream.write_all(frame.as_bytes()).await.is_err() {
                        break;
                    }
                    stream.flush().await?;
                }
                _ = tick.tick() => {
                    if stream.write_all(b": heartbeat\n\n").await.is_err() {
                        break;
                    }
                    stream.flush().await?;
                }
            }
        }
        return Ok(());
    }

    let reply = handle_request(&store, &request.method, path_only, &query_params(query), body).await;
    let status_line = match reply.status {
        200 => "200 OK",
        204 => "204 No Content",
        400 => "400 Bad Request",
        401 => "401 Unauthorized",
        404 => "404 Not Found",
        500 => "500 Internal Server Error",
        other => return write_plain_status(&mut stream, other).await,
    };
    if reply.status == 204 || reply.body.is_none() {
        let response = format!(
            "HTTP/1.1 {status_line}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(response.as_bytes()).await?;
        return stream.flush().await;
    }
    let payload = reply.body.unwrap_or(Value::Null).to_string();
    let response = format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await
}

async fn write_plain_status(stream: &mut TcpStream, status: u16) -> std::io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await
}

fn sse_frame(event: &opencode_core::event::Payload) -> String {
    // to_sse already emits the full `data: {...}\n\n` frame.
    event.to_sse(&opencode_util::uid("evt"))
}

fn basic_token(username: &str, password: &str) -> String {
    // std-only base64 (the sandbox has no base64 crate wired here).
    let input = format!("{username}:{password}");
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = input.as_bytes();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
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
        // TS URLSearchParams decodes `+` as a space.
        if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
            continue;
        }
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

async fn handle_request(
    store: &Shared,
    method: &str,
    path: &str,
    params: &BTreeMap<String, String>,
    body: Option<Value>,
) -> ApiReply {
    let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (method, segments.as_slice()) {
        ("GET", ["api", "info"]) => ApiReply {
            status: 200,
            body: Some(json!({
                "version": opencode_core::event::SERVER_VERSION,
                "pid": std::process::id(),
                "hostname": hostname(),
                "urls": [],
                "paths": { "tmp": std::env::temp_dir().to_string_lossy() },
                "capabilities": { "persistentPty": true },
            })),
        },
        ("GET", ["api", "status"]) => wire::data(handlers::server::status(store)),
        ("GET", ["api", "event"]) => wire::data(handlers::event::connected()),
        ("GET", ["api", "config"]) => wire::data(handlers::config::get(store)),
        ("GET", ["api", "config", "shell"]) => wire::data(handlers::config::shells()),
        ("PATCH", ["api", "experimental", "config"]) => {
            handlers::config::set(store, body.as_ref().unwrap_or(&Value::Null));
            wire::empty()
        }
        ("PATCH", ["api", "config"]) | ("POST", ["api", "config"]) => {
            handlers::config::set(store, body.as_ref().unwrap_or(&Value::Null));
            wire::empty()
        }
        ("GET", ["api", "project"]) => wire::data(handlers::project::list(store)),
        ("GET", ["api", "agent"]) => wire::data(handlers::agent::list(store)),
        ("GET", ["api", "command"]) => wire::data(handlers::command::list(store)),
        ("GET", ["api", "skill"]) => wire::data(handlers::skill::list(store)),
        ("GET", ["api", "mcp"]) => wire::data(handlers::mcp::list(store)),
        ("GET", ["api", "plugin"]) => wire::data(handlers::plugin::list(store)),
        ("GET", ["api", "provider"]) => wire::data(handlers::provider::list(store)),
        ("GET", ["api", "model"]) => wire::data(handlers::model::list(store)),
        ("GET", ["api", "credential"]) => wire::data(handlers::credential::list(store)),
        ("GET", ["api", "credential", id]) => wire::data(handlers::credential::get(store, id)),
        ("POST", ["api", "credential", id]) => {
            let credential = serde_json::from_value(body.unwrap_or(Value::Null)).unwrap_or_default();
            handlers::credential::set(store, id, credential);
            wire::empty()
        }
        ("DELETE", ["api", "credential", id]) => {
            handlers::credential::remove(store, id);
            wire::empty()
        }
        ("GET", ["api", "permission", "request"]) => {
            wire::raw(handlers::permission::pending_list(store))
        }
        ("POST", ["api", "session", id, "permission", request_id, "reply"]) => {
            let response = body
                .as_ref()
                .and_then(|body| body.get("decision").or_else(|| body.get("response")))
                .and_then(Value::as_str)
                .unwrap_or("reject")
                .to_owned();
            handlers::permission::reply(store, id, request_id, &response);
            wire::empty()
        }
        ("GET", ["api", "permission"]) => wire::data(handlers::permission::list(store)),
        ("PATCH", ["api", "permission"]) | ("POST", ["api", "permission"]) => {
            let rules = serde_json::from_value(body.unwrap_or(Value::Null)).unwrap_or_default();
            handlers::permission::set(store, rules);
            wire::empty()
        }
        ("POST", ["api", "oauth", "remote", "authorize"]) => {
            wire::data(handlers::oauth::authorize_remote(store, body.as_ref().unwrap_or(&Value::Null)).await)
        }
        ("POST", ["api", "oauth", "remote", "poll"]) => {
            wire::data(handlers::oauth::poll_remote(body.as_ref().unwrap_or(&Value::Null)).await)
        }
        ("POST", ["api", "oauth", "refresh"]) => {
            wire::data(handlers::oauth::refresh(body.as_ref().unwrap_or(&Value::Null)).await)
        }
        ("POST", ["api", "oauth", "authorize"]) => wire::data(handlers::oauth::authorize(
            store,
            body.as_ref()
                .and_then(|body| body.get("provider"))
                .and_then(Value::as_str)
                .unwrap_or("anthropic"),
        )),
        ("GET", ["api", "oauth", "poll"]) => wire::data(handlers::oauth::poll(
            store,
            params.get("code").map(String::as_str).unwrap_or_default(),
        )),
        ("GET", ["api", "flag"]) => wire::data(handlers::flag::list(store)),
        ("GET", ["api", "migration"]) => wire::data(handlers::migration::status(store)),
        ("GET", ["api", "usage"]) => wire::data(handlers::usage::get(store)),
        ("GET", ["api", "vcs"]) => wire::data(handlers::vcs::status(store)),
        ("GET", ["api", "worktree"]) => wire::data(handlers::worktree::list(
            store,
            params.get("projectID").map(String::as_str),
        )),
        ("POST", ["api", "worktree"]) => {
            let name = body
                .as_ref()
                .and_then(|body| body.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            match handlers::worktree::create(store, &name) {
                Ok(value) => wire::data(value),
                Err(error) => wire::error(500, &error),
            }
        }
        ("DELETE", ["api", "worktree"]) => {
            // SDK sends { projectID, directory, force } in the body.
            let directory = body
                .as_ref()
                .and_then(|body| body.get("directory"))
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| params.get("directory").cloned())
                .unwrap_or_default();
            let force = body
                .as_ref()
                .and_then(|body| body.get("force"))
                .and_then(Value::as_bool)
                .unwrap_or_else(|| params.get("force").map(String::as_str) == Some("true"));
            match handlers::worktree::remove(store, &directory, force) {
                Ok(()) => wire::empty(),
                Err(error) => wire::error(500, &error),
            }
        }
        ("POST", ["api", "worktree", "refresh"]) => wire::empty(),
        ("GET", ["api", "location"]) => wire::data(handlers::location::list(store)),
        ("GET", ["api", "machine"]) => wire::data(handlers::machine::list(store)),
        ("GET", ["api", "artifact"]) => wire::data(handlers::artifact::list(store)),
        ("GET", ["api", "automation"]) => wire::data(handlers::automation::list(store)),
        ("GET", ["api", "blob", id]) => wire::data(handlers::blob::get(store, id)),
        ("GET", ["api", "debug", "paths"]) => wire::data(handlers::debug::paths(store)),
        ("GET", ["api", "debug", "config"]) => wire::data(handlers::debug::config(store)),
        ("GET", ["api", "debug", "agents"]) => wire::data(handlers::debug::agents(store)),
        ("GET", ["api", "form", id]) => wire::data(handlers::form::get(store, id)),
        ("POST", ["api", "generate"]) => wire::data(
            handlers::generate::text(
                store,
                body.as_ref()
                    .and_then(|body| body.get("prompt"))
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            )
            .await,
        ),
        ("GET", ["api", "integration"]) => wire::data(handlers::integration::list(store)),
        ("GET", ["api", "job"]) => wire::data(handlers::job::list(store)),
        ("GET", ["api", "media"]) => wire::data(handlers::media::list(store)),
        ("GET", ["api", "push"]) => wire::data(handlers::push::list(store)),
        ("GET", ["api", "reference"]) => wire::data(handlers::reference::list(store)),
        ("POST", ["api", "rpc"]) => wire::data(handlers::rpc::call(
            store,
            body.as_ref()
                .and_then(|body| body.get("method"))
                .and_then(Value::as_str)
                .unwrap_or_default(),
        )),
        ("GET", ["api", "space"]) => wire::data(handlers::space::list(store)),
        ("GET", ["api", "voice"]) => wire::data(handlers::voice::voices(store)),
        ("POST", ["api", "websearch"]) => wire::data(handlers::websearch::search(
            store,
            body.as_ref()
                .and_then(|body| body.get("query"))
                .and_then(Value::as_str)
                .unwrap_or_default(),
        )),
        ("GET", ["api", "pty"]) => wire::data(handlers::pty::list(store)),
        ("GET", ["api", "persistent-pty"]) => wire::data(handlers::persistent_pty::list(store)),
        ("GET", ["api", "pty", "socket"]) => wire::data(handlers::pty_socket::status(store)),
        ("GET", ["api", "file"]) => wire::data(handlers::fs::read(
            store,
            params.get("path").map(String::as_str).unwrap_or_default(),
        )),
        ("POST", ["api", "file"]) => {
            handlers::fs::write(
                store,
                params.get("path").map(String::as_str).unwrap_or_default(),
                body.as_ref()
                    .and_then(|body| body.get("content"))
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            );
            wire::empty()
        }
        ("GET", ["api"]) => wire::data(handlers::fs::list(
            store,
            params.get("path").map(String::as_str).unwrap_or("."),
        )),
        ("POST", ["api", "shell"]) => wire::data(handlers::shell::execute(
            store,
            body.as_ref()
                .and_then(|body| body.get("command"))
                .and_then(Value::as_str)
                .unwrap_or_default(),
            body.as_ref()
                .and_then(|body| body.get("workdir"))
                .and_then(Value::as_str),
        )),
        ("POST", ["api", "artifact"]) => wire::data(handlers::artifact::create(store, body.unwrap_or_default())),
        ("GET", ["api", "artifact", id]) => wire::data(handlers::artifact::get(store, id)),
        ("DELETE", ["api", "artifact", id]) => {
            handlers::artifact::remove(store, id);
            wire::empty()
        }
        ("POST", ["api", "automation"]) => wire::data(handlers::automation::create(store, body.unwrap_or_default())),
        ("GET", ["api", "automation", id]) => wire::data(handlers::automation::get(store, id)),
        ("DELETE", ["api", "automation", id]) => {
            handlers::automation::remove(store, id);
            wire::empty()
        }
        ("POST", ["api", "blob"]) => wire::data(handlers::blob::create(store, body.unwrap_or_default())),
        ("DELETE", ["api", "blob", id]) => {
            handlers::blob::remove(store, id);
            wire::empty()
        }
        ("POST", ["api", "command"]) => wire::data(handlers::command::create(store, body.unwrap_or_default())),
        ("GET", ["api", "command", id]) => wire::data(handlers::command::get(store, id)),
        ("DELETE", ["api", "command", id]) => {
            handlers::command::remove(store, id);
            wire::empty()
        }
        ("POST", ["api", "integration"]) => wire::data(handlers::integration::create(store, body.unwrap_or_default())),
        ("GET", ["api", "integration", id]) => wire::data(handlers::integration::get(store, id)),
        ("DELETE", ["api", "integration", id]) => {
            handlers::integration::remove(store, id);
            wire::empty()
        }
        ("POST", ["api", "job"]) => wire::data(handlers::job::create(store, body.unwrap_or_default())),
        ("GET", ["api", "job", id]) => wire::data(handlers::job::get(store, id)),
        ("DELETE", ["api", "job", id]) => {
            handlers::job::remove(store, id);
            wire::empty()
        }
        ("POST", ["api", "machine"]) => wire::data(handlers::machine::create(store, body.unwrap_or_default())),
        ("GET", ["api", "machine", id]) => wire::data(handlers::machine::get(store, id)),
        ("DELETE", ["api", "machine", id]) => {
            handlers::machine::remove(store, id);
            wire::empty()
        }
        ("POST", ["api", "media"]) => wire::data(handlers::media::create(store, body.unwrap_or_default())),
        ("GET", ["api", "media", id]) => wire::data(handlers::media::get(store, id)),
        ("DELETE", ["api", "media", id]) => {
            handlers::media::remove(store, id);
            wire::empty()
        }
        ("POST", ["api", "push"]) => wire::data(handlers::push::create(store, body.unwrap_or_default())),
        ("GET", ["api", "push", id]) => wire::data(handlers::push::get(store, id)),
        ("DELETE", ["api", "push", id]) => {
            handlers::push::remove(store, id);
            wire::empty()
        }
        ("POST", ["api", "space"]) => wire::data(handlers::space::create(store, body.unwrap_or_default())),
        ("GET", ["api", "space", id]) => wire::data(handlers::space::get(store, id)),
        ("DELETE", ["api", "space", id]) => {
            handlers::space::remove(store, id);
            wire::empty()
        }
        ("POST", ["api", "form"]) => wire::data(handlers::form::create(store, body.unwrap_or_default())),
        ("DELETE", ["api", "form", id]) => {
            handlers::form::remove(store, id);
            wire::empty()
        }
        ("GET", ["api", "session"]) => wire::page(handlers::session::list(store)),
        ("GET", ["api", "session", "active"]) => wire::data(handlers::session::active(store)),
        ("POST", ["api", "session"]) => handlers::session::create(store, body).await,
        ("GET", ["api", "session", id]) => match handlers::session::get(store, id) {
            Some(info) => wire::data(info),
            None => wire::not_found("SessionNotFound"),
        },
        ("DELETE", ["api", "session", id]) => {
            handlers::session::delete(store, id);
            wire::empty()
        }
        ("PATCH", ["api", "session", id]) => {
            let title = body
                .as_ref()
                .and_then(|body| body.get("title"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            handlers::session::rename(store, id, &title);
            wire::empty()
        }
        ("POST", ["api", "session", id, "revert"]) => wire::data(handlers::session::revert(
            store,
            id,
            body.as_ref()
                .and_then(|body| body.get("index"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize,
        )),
        ("POST", ["api", "session", id, "model"]) => {
            handlers::session::switch_model(store, id, body.as_ref().unwrap_or(&Value::Null));
            wire::empty()
        }
        ("POST", ["api", "session", id, "interrupt"]) => {
            handlers::session::interrupt(store, id);
            // TS returns this unwrapped, not inside `{ data: ... }`.
            wire::raw(json!({ "interrupted": true }))
        }
        ("GET", ["api", "session", id, "message"]) => {
            match handlers::message::list_paged(store, id, params) {
                Some(reply) => reply,
                None => wire::not_found("SessionNotFound"),
            }
        }
        ("GET", ["api", "session", id, "message", message_id]) => {
            match handlers::message::get(store, id, message_id) {
                Some(message) => wire::data(message),
                None => wire::not_found("MessageNotFound"),
            }
        }
        ("POST", ["api", "session", id, "prompt"]) => handlers::message::prompt(store, id, body)
            .await
            .unwrap_or_else(|| wire::not_found("SessionNotFound")),
        ("POST", ["api", "session", id, "message"]) => handlers::message::prompt(store, id, body)
            .await
            .unwrap_or_else(|| wire::not_found("SessionNotFound")),
        _ => wire::not_found("NotFound"),
    }
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".to_owned())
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
