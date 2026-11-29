//! Port of `packages/server/src/api.ts` (routing + HTTP server).
//!
//! Wire contract (verified against `@opencode/client` + the TS server):
//! - reads return `{"data": ...}` (location-scoped reads add `{"location": ...}`)
//! - mutations return `204` with an empty body
//! - `GET /api/info` is unwrapped and protected by Basic auth (`opencode:<password>`)
//! - SSE frames are `data: {json}\n\n`, first frame `server.connected` with a stream id,
//!   heartbeats are `: heartbeat` comments, `types` is repeated query params.

use crate::auth;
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

    /// Programmatic access including status and headers.
    pub async fn route(&self, method: &str, path: &str, body: Option<Value>) -> ApiReply {
        let (path_only, query) = path.split_once('?').unwrap_or((path, ""));
        let params = query_params(query);
        handle_request(&self.store, method, path_only, &params, body, None).await
    }
}

struct Request {
    method: String,
    path: String,
    authorization: Option<String>,
    accept: Option<String>,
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
            let header = |name: &str| {
                head.lines().find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case(name).then(|| value.trim().to_owned())
                })
            };
            let authorization = header("authorization");
            let accept = header("accept");
            let length = header("content-length")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0);
            let body_start = end + 4;
            if buffer.len() >= body_start + length {
                break Request {
                    method,
                    path,
                    authorization,
                    accept,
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

    // Basic auth (opencode:<password>) or a signed pairing token.
    let server_password = store.lock().expect("store lock poisoned").password.clone();
    if let Some(expected) = server_password {
        if !auth::authorized(request.authorization.as_deref(), &expected) {
            let body = json!({ "_tag": "UnauthorizedError", "message": "Unauthorized" }).to_string();
            let response = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nWWW-Authenticate: Basic realm=\"opencode\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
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
        let mut extra = store.lock().expect("store lock poisoned").events.subscribe();
        // Tools (notably background `shell`) have no session Bus, so they
        // publish notifications on the core-wide channel instead.
        let mut notifications = opencode_core::event::subscribe_notifications();
        // TS `EventFeed.subscribe` opens a stream with a random uuid. The id is
        // delivered in the first `server.connected` frame's `data.stream`.
        let stream_id = random_uuid();
        let first = json!({
            "id": opencode_util::uid("evt"),
            "type": "server.connected",
            "data": { "stream": stream_id },
        });
        let first = format!("data: {first}\n\n");
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache, no-transform\r\nX-Accel-Buffering: no\r\nX-Content-Type-Options: nosniff\r\nConnection: keep-alive\r\n\r\n{first}"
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
                    let value = core_event(&event);
                    let name = value["type"].as_str().unwrap_or_default().to_owned();
                    if !types.is_empty() && !types.iter().any(|wanted| wanted == &name) {
                        continue;
                    }
                    let frame = format!("data: {value}\n\n");
                    if stream.write_all(frame.as_bytes()).await.is_err() {
                        break;
                    }
                    stream.flush().await?;
                }
                event = extra.recv() => {
                    let Ok(event) = event else { continue };
                    let name = event["type"].as_str().unwrap_or_default().to_owned();
                    if !types.is_empty() && !types.iter().any(|wanted| wanted == &name) {
                        continue;
                    }
                    let frame = format!("data: {event}\n\n");
                    if stream.write_all(frame.as_bytes()).await.is_err() {
                        break;
                    }
                    stream.flush().await?;
                }
                event = notifications.recv() => {
                    let Ok(event) = event else { continue };
                    let value = event.to_value(&opencode_util::uid("evt"));
                    let name = value["type"].as_str().unwrap_or_default().to_owned();
                    if !types.is_empty() && !types.iter().any(|wanted| wanted == &name) {
                        continue;
                    }
                    let frame = format!("data: {value}\n\n");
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

    let reply = handle_request(
        &store,
        &request.method,
        path_only,
        &query_params(query),
        body,
        request.accept.as_deref(),
    )
    .await;
    let status_line = status_line(reply.status);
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

fn status_line(status: u16) -> String {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Unknown",
    };
    format!("{status} {reason}")
}

/// Map core events onto the TS event vocabulary. The core permission event is
/// shared by `permission.asked` / `permission.replied`; the discriminator is
/// in its payload.
fn core_event(event: &opencode_core::event::Payload) -> Value {
    use opencode_core::event::Event as E;
    let name = match event.r#type {
        E::SessionPermissions => {
            if event.data.get("requestID").is_some() {
                "permission.replied"
            } else {
                "permission.asked"
            }
        }
        other => other.name(),
    };
    let mut frame = event.to_value(&opencode_util::uid("evt"));
    frame["type"] = json!(name);
    frame
}

/// Random UUID v4 (TS `crypto.randomUUID()` for the SSE stream id).
pub fn random_stream_id() -> String { random_uuid() }

fn random_uuid() -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or_default();
    let counter = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut bytes = [0u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        let mix = nanos
            .wrapping_mul(6364136223846793005)
            .wrapping_add(counter.wrapping_mul(1442695040888963407))
            .wrapping_add((index as u64).wrapping_mul(0x9e3779b97f4a7c15));
        *byte = (mix >> 24) as u8;
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]
    )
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
    decode_with_plus(value, true)
}

/// Path segments are percent-decoded but `+` is a literal plus (URL rules).
fn percent_decode_path(value: &str) -> String {
    decode_with_plus(value, false)
}

fn decode_with_plus(value: &str, plus_as_space: bool) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if plus_as_space && bytes[index] == b'+' {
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

fn body_string(body: &Option<Value>, key: &str) -> String {
    body.as_ref()
        .and_then(|body| body.get(key))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn location(store: &Shared) -> String {
    let store = store.lock().expect("store lock poisoned");
    store
        .workspace
        .as_ref()
        .map(|w| w.root.to_string_lossy().into_owned())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned())
}

#[allow(clippy::too_many_arguments)]
async fn handle_request(
    store: &Shared,
    method: &str,
    path: &str,
    params: &BTreeMap<String, String>,
    body: Option<Value>,
    accept: Option<&str>,
) -> ApiReply {
    let decoded: Vec<String> = path
        .trim_matches('/')
        .split('/')
        .map(percent_decode_path)
        .collect();
    let segments: Vec<&str> = decoded.iter().map(String::as_str).collect();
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
        ("POST", ["api", "pair"]) => {
            let code = random_uuid().replace('-', "");
            let expires = opencode_util::now_ms() / 1000 + 300;
            store.lock().expect("store lock poisoned").pairing.insert(code.clone(), expires);
            wire::raw(json!({ "code": code, "expires_in": 300 }))
        }
        ("GET", ["auth", "connect", code]) => {
            let password = store.lock().expect("store lock poisoned").password.clone();
            let consumed = {
                let mut store = store.lock().expect("store lock poisoned");
                match store.pairing.get(*code) {
                    Some(expires) if *expires >= opencode_util::now_ms() / 1000 => {
                        store.pairing.remove(*code);
                        true
                    }
                    _ => false,
                }
            };
            match (consumed, password) {
                (true, Some(password)) => {
                    wire::raw(json!({ "token": auth::issue_session(&password, opencode_util::now_ms()) }))
                }
                _ => {
                    let _ = accept;
                    wire::unauthorized("Pairing link expired or already used")
                }
            }
        }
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
        ("GET", ["api", "project"]) => wire::raw(handlers::project::list(store)),
        ("PATCH", ["api", "project", id]) => {
            let project = handlers::project::update(store, id, body.as_ref().unwrap_or(&Value::Null));
            match project {
                Some(project) => wire::raw(project),
                None => wire::not_found(
                    "ProjectNotFoundError",
                    json!({ "projectID": id, "message": format!("Project not found: {id}") }),
                ),
            }
        }
        ("GET", ["api", "agent"]) => wire::location_data(&location(store), handlers::agent::list(store)),
        ("GET", ["api", "agent", id]) => match handlers::agent::get(store, id) {
            Some(agent) => wire::location_data(&location(store), agent),
            None => wire::not_found(
                "AgentNotFoundError",
                json!({ "agentID": id, "message": format!("Agent not found: {id}") }),
            ),
        },
        ("GET", ["api", "provider"]) => wire::location_data(&location(store), handlers::provider::list(store)),
        ("GET", ["api", "provider", id]) => match handlers::provider::get(store, id) {
            Some(provider) => wire::location_data(&location(store), provider),
            None => wire::service_unavailable(&format!("Provider not found: {id}"), "provider"),
        },
        ("GET", ["api", "model"]) => wire::location_data(&location(store), handlers::model::list(store)),
        ("GET", ["api", "model", "default"]) => {
            wire::location_data(&location(store), handlers::model::default(store))
        }
        ("GET", ["api", "command"]) => wire::data(handlers::command::list(store)),
        ("GET", ["api", "skill"]) => wire::data(handlers::skill::list(store)),
        ("GET", ["api", "mcp"]) => wire::data(handlers::mcp::list(store)),
        ("GET", ["api", "plugin"]) => wire::data(handlers::plugin::list(store)),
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
        ("GET", ["api", "permission", "saved"]) => {
            wire::data(handlers::permission::saved_list(store, params.get("projectID").map(String::as_str)))
        }
        ("PATCH", ["api", "permission", "saved", id]) => {
            match handlers::permission::saved_update(store, id, body.as_ref().unwrap_or(&Value::Null)) {
                Some(saved) => wire::data(saved),
                None => wire::not_found(
                    "PermissionSavedNotFoundError",
                    json!({ "id": id, "message": format!("Saved permission not found: {id}") }),
                ),
            }
        }
        ("DELETE", ["api", "permission", "saved", id]) => {
            if handlers::permission::saved_remove(store, id) {
                wire::empty()
            } else {
                wire::not_found(
                    "PermissionSavedNotFoundError",
                    json!({ "id": id, "message": format!("Saved permission not found: {id}") }),
                )
            }
        }
        ("GET", ["api", "session", id, "permission"]) => {
            handlers::permission::session_pending(store, id, None)
        }
        ("POST", ["api", "session", id, "permission"]) => {
            handlers::permission::ask(store, id, body.as_ref().unwrap_or(&Value::Null))
        }
        ("GET", ["api", "session", id, "permission", request_id]) => {
            handlers::permission::session_pending(store, id, Some(request_id))
        }
        ("POST", ["api", "session", id, "permission", request_id, "reply"]) => {
            handlers::permission::reply(store, id, request_id, body.as_ref().unwrap_or(&Value::Null))
        }
        ("GET", ["api", "permission"]) => wire::data(handlers::permission::list(store)),
        ("PATCH", ["api", "permission"]) | ("POST", ["api", "permission"]) => {
            wire::data(handlers::permission::set(store, body.unwrap_or(Value::Null)))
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
        ("GET", ["api", "experimental", "usage", "limits"]) => {
            wire::location_data(&location(store), json!(handlers::usage::limits(store)))
        }
        ("GET", ["api", "vcs"]) => wire::data(handlers::vcs::status(store)),
        ("GET", ["api", "worktree"]) => wire::raw(handlers::worktree::list(store)),
        ("POST", ["api", "worktree"]) => {
            match handlers::worktree::create(store, body.as_ref().unwrap_or(&Value::Null)) {
                Ok(value) => wire::raw(value),
                Err(error) => wire::worktree_error(&error.message, error.force_required),
            }
        }
        ("DELETE", ["api", "worktree"]) => {
            match handlers::worktree::remove(store, body.as_ref().unwrap_or(&Value::Null)) {
                Ok(()) => wire::empty(),
                Err(error) => wire::worktree_error(&error.message, error.force_required),
            }
        }
        ("POST", ["api", "worktree", "refresh"]) => {
            handlers::worktree::refresh(store);
            wire::empty()
        }
        ("GET", ["api", "location"]) => wire::data(handlers::location::list(store)),
        ("POST", ["api", "location", "reload"]) => wire::empty(),
        ("GET", ["api", "machine"]) => wire::data(handlers::machine::list(store)),
        ("GET", ["api", "artifact"]) => wire::data(handlers::artifact::list(store)),
        ("GET", ["api", "automation"]) => wire::data(handlers::automation::list(store)),
        ("GET", ["api", "blob", id]) => wire::data(handlers::blob::get(store, id)),
        ("GET", ["api", "debug", "paths"]) => wire::data(handlers::debug::paths(store)),
        ("GET", ["api", "debug", "config"]) => wire::data(handlers::debug::config(store)),
        ("GET", ["api", "debug", "agents"]) => wire::data(handlers::debug::agents(store)),
        ("GET", ["api", "form", id]) => wire::data(handlers::form::get(store, id)),
        ("POST", ["api", "generate"]) => wire::data(
            handlers::generate::text(store, &body_string(&body, "prompt")).await,
        ),
        ("GET", ["api", "integration"]) => wire::data(handlers::integration::list(store)),
        ("GET", ["api", "job"]) => wire::data(handlers::job::list(store)),
        ("GET", ["api", "media"]) => wire::data(handlers::media::list(store)),
        ("GET", ["api", "push"]) => wire::data(handlers::push::list(store)),
        ("GET", ["api", "reference"]) => wire::data(handlers::reference::list(store)),
        ("POST", ["api", "rpc"]) => wire::data(handlers::rpc::call(
            store,
            &body_string(&body, "method"),
        )),
        ("GET", ["api", "space"]) => wire::data(handlers::space::list(store)),
        ("GET", ["api", "voice"]) => wire::data(handlers::voice::voices(store)),
        ("POST", ["api", "websearch"]) => wire::data(handlers::websearch::search(
            store,
            &body_string(&body, "query"),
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
                &body_string(&body, "content"),
            );
            wire::empty()
        }
        ("GET", ["api"]) => wire::data(handlers::fs::list(
            store,
            params.get("path").map(String::as_str).unwrap_or("."),
        )),
        ("POST", ["api", "shell"]) => wire::data(handlers::shell::execute(
            store,
            &body_string(&body, "command"),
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

        // Experimental session endpoints.
        ("GET", ["api", "experimental", "session", "stats"]) => {
            wire::data(handlers::session::stats(store, params))
        }
        ("POST", ["api", "experimental", "session", "import"]) => {
            match handlers::session::import(store, body.as_ref().unwrap_or(&Value::Null)) {
                Some(reply) => reply,
                None => wire::conflict("Session already exists", ""),
            }
        }
        ("GET", ["api", "experimental", "session", id, "export"]) => {
            match handlers::session::export(store, id) {
                Some(value) => wire::data(value),
                None => wire::session_not_found(id),
            }
        }
        ("POST", ["api", "experimental", "session", id, "wait"]) => {
            handlers::session::wait(store, id).await.unwrap_or_else(|| wire::session_not_found(id))
        }
        ("POST", ["api", "experimental", "session", id, "skill"]) => {
            if handlers::session::get(store, id).is_none() {
                wire::session_not_found(id)
            } else {
                wire::empty()
            }
        }
        ("GET", ["api", "experimental", "session", id, "log"]) => match handlers::session::get(store, id) {
            Some(_) => wire::data(json!([])),
            None => wire::session_not_found(id),
        },
        ("GET", ["api", "experimental", "session", id, "instructions", "entries"]) => {
            handlers::session::instruction_list(store, id)
                .map(wire::data)
                .unwrap_or_else(|| wire::session_not_found(id))
        }
        ("PUT", ["api", "experimental", "session", id, "instructions", "entries", key]) => {
            if handlers::session::instruction_put(store, id, key, body.as_ref().unwrap_or(&Value::Null)) {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("DELETE", ["api", "experimental", "session", id, "instructions", "entries", key]) => {
            if handlers::session::instruction_remove(store, id, key) {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }

        // Session routes.
        ("GET", ["api", "session"]) => handlers::session::list(store, params),
        ("GET", ["api", "session", "active"]) => wire::data(handlers::session::active(store)),
        ("POST", ["api", "session"]) => handlers::session::create(store, body).await,
        ("GET", ["api", "session", id]) => match handlers::session::get(store, id) {
            Some(info) => wire::data(info),
            None => wire::session_not_found(id),
        },
        ("DELETE", ["api", "session", id]) => {
            if handlers::session::delete(store, id) {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("PATCH", ["api", "session", id]) => {
            if handlers::session::update(store, id, body.as_ref().unwrap_or(&Value::Null)) {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("POST", ["api", "session", id, "view"]) => {
            let idle = body
                .as_ref()
                .and_then(|body| body.get("idle").and_then(Value::as_i64))
                .unwrap_or_else(opencode_util::now_ms);
            if handlers::session::view(store, id, idle) {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("POST", ["api", "session", id, "environment"]) => {
            if handlers::session::environment(store, id, body.as_ref().unwrap_or(&Value::Null)) {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("POST", ["api", "session", id, "fork"]) => {
            match handlers::session::fork(store, id, body.as_ref().and_then(|body| body.get("before")).and_then(Value::as_str)) {
                Some(reply) => reply,
                None => wire::invalid_request("Cannot fork an empty session"),
            }
        }
        ("POST", ["api", "session", id, "agent"]) => {
            if handlers::session::switch_agent(store, id, &body_string(&body, "agent")) {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("POST", ["api", "session", id, "model"]) => {
            if handlers::session::switch_model(store, id, body.as_ref().unwrap_or(&Value::Null)) {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("POST", ["api", "session", id, "move"]) => {
            let directory = body_string(&body, "directory");
            if handlers::session::move_session(store, id, &directory, body.as_ref().and_then(|b| b.get("delivery")).and_then(Value::as_str)) {
                wire::empty()
            } else {
                wire::invalid_request(&format!("Directory does not exist: {directory}"))
            }
        }
        ("POST", ["api", "session", id, "command"]) => {
            let name = body_string(&body, "name");
            let commands = handlers::command::list(store);
            let known = commands
                .as_array()
                .map(|items| items.iter().any(|item| item["name"] == json!(name) || item["id"] == json!(name)))
                .unwrap_or(false);
            if handlers::session::get(store, id).is_none() {
                wire::session_not_found(id)
            } else if !known {
                wire::not_found(
                    "CommandNotFoundError",
                    json!({ "command": name, "message": format!("Command not found: {name}") }),
                )
            } else {
                wire::empty()
            }
        }
        ("POST", ["api", "session", id, "synthetic"]) => {
            match handlers::session::get(store, id) {
                None => wire::session_not_found(id),
                Some(_) => wire::data(json!({
                    "id": body.as_ref().and_then(|b| b.get("id")).and_then(Value::as_str).unwrap_or(""),
                    "sessionID": id,
                    "type": "synthetic",
                    "payload": body.as_ref().unwrap_or(&Value::Null).clone(),
                    "delivery": body_string(&body, "delivery"),
                })),
            }
        }
        ("POST", ["api", "session", id, "shell"]) => {
            if handlers::session::get(store, id).is_none() {
                wire::session_not_found(id)
            } else {
                wire::empty()
            }
        }
        ("POST", ["api", "session", id, "compact"]) => {
            match handlers::session::get(store, id) {
                None => wire::session_not_found(id),
                Some(_) => wire::data(json!({
                    "id": opencode_util::uid("msg"),
                    "sessionID": id,
                    "type": "compaction",
                    "payload": {},
                    "delivery": body_string(&body, "delivery"),
                })),
            }
        }
        ("POST", ["api", "session", id, "interrupt"]) => {
            let resume = params.get("resume").map(String::as_str) == Some("true")
                || body.as_ref().and_then(|b| b.get("resume")).and_then(Value::as_bool) == Some(true);
            if handlers::session::interrupt(store, id, resume) {
                wire::raw(json!({ "interrupted": true }))
            } else {
                wire::session_not_found(id)
            }
        }
        ("POST", ["api", "session", id, "background"]) => {
            if handlers::session::set_background(store, id) {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("POST", ["api", "session", id, "generate"]) => {
            if handlers::session::get(store, id).is_none() {
                wire::session_not_found(id)
            } else {
                wire::data(handlers::generate::text(store, &body_string(&body, "prompt")).await)
            }
        }
        ("POST", ["api", "session", id, "revert", "stage"]) => {
            let message_id = body_string(&body, "messageID");
            let files = body.as_ref().and_then(|b| b.get("files")).and_then(Value::as_bool).unwrap_or(false);
            match handlers::session::revert_stage(store, id, &message_id, files) {
                Some(value) => wire::data(value),
                None => wire::message_not_found(id, &message_id),
            }
        }
        ("DELETE", ["api", "session", id, "revert"]) => {
            if handlers::session::revert_clear(store, id) {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("POST", ["api", "session", id, "revert", "commit"]) => {
            if handlers::session::revert_commit(store, id) {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("POST", ["api", "session", id, "revert"]) => match handlers::session::revert(
            store,
            id,
            body.as_ref()
                .and_then(|body| body.get("index"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize,
        ) {
            Ok(value) => wire::data(value),
            Err(reply) => reply,
        },
        ("GET", ["api", "session", id, "context"]) => match handlers::session::context(store, id) {
            Some(value) => wire::data(value),
            None => wire::session_not_found(id),
        },
        ("GET", ["api", "session", id, "diff"]) => match handlers::session::diff(store, id) {
            Some(value) => wire::data(value),
            None => wire::session_not_found(id),
        },
        ("GET", ["api", "session", id, "inbox"]) => match handlers::session::inbox_list(store, id) {
            Some(value) => wire::data(value),
            None => wire::session_not_found(id),
        },
        ("DELETE", ["api", "session", id, "inbox", inbox_id]) => {
            if handlers::session::inbox_cancel(store, id, inbox_id) || handlers::session::get(store, id).is_some() {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("PATCH", ["api", "session", id, "inbox", inbox_id]) => {
            let delivery = body_string(&body, "delivery");
            if handlers::session::inbox_update(store, id, inbox_id, &delivery) || handlers::session::get(store, id).is_some() {
                wire::empty()
            } else {
                wire::session_not_found(id)
            }
        }
        ("GET", ["api", "session", id, "form"]) => match handlers::form::session_list(store, id) {
            Some(value) => wire::data(value),
            None => wire::session_not_found(id),
        },
        ("POST", ["api", "session", id, "form"]) => {
            match handlers::form::session_create(store, id, body.as_ref().unwrap_or(&Value::Null)) {
                Some(form) => wire::data(form),
                None => wire::session_not_found(id),
            }
        }
        ("GET", ["api", "session", id, "form", form_id]) => {
            match handlers::form::session_get(store, id, form_id) {
                Some(form) => wire::data(form),
                None => wire::form_not_found(form_id),
            }
        }
        ("POST", ["api", "session", id, "form", form_id, "reply"]) => {
            match handlers::form::session_reply(store, id, form_id, body.as_ref().unwrap_or(&Value::Null)) {
                Some(true) => wire::empty(),
                Some(false) => wire::conflict("Form already settled", form_id),
                None => wire::form_not_found(form_id),
            }
        }
        ("DELETE", ["api", "session", id, "form", form_id]) => {
            let message = body.as_ref().and_then(|b| b.get("message")).and_then(Value::as_str);
            match handlers::form::session_cancel(store, id, form_id, message) {
                Some(true) => wire::empty(),
                Some(false) => wire::conflict("Form already settled", form_id),
                None => wire::form_not_found(form_id),
            }
        }
        ("GET", ["api", "session", id, "message"]) => {
            match handlers::message::list_paged(store, id, params) {
                Some(reply) => reply,
                None => wire::session_not_found(id),
            }
        }
        ("GET", ["api", "session", id, "message", message_id]) => {
            match handlers::message::get(store, id, message_id) {
                Some(message) => wire::data(message),
                None => wire::message_not_found(id, message_id),
            }
        }
        ("POST", ["api", "session", id, "prompt"]) => {
            handlers::message::prompt(store, id, body).await
        }
        _ => wire::not_found(
            "UnknownError",
            json!({ "message": "Not Found", "ref": Value::Null }),
        ),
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
