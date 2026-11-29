//! Port of `packages/protocol/src/client.ts` (`ClientApi`, `groupNames`).

use crate::errors::Error;
use crate::groups::{config::Config, session::Info};
use futures_util::{stream::BoxStream, StreamExt};
use serde_json::{json, Value};

/// `ClientApi` is the generated client shape in TypeScript; here it is the Rust client.
pub type ClientApi = Client;

#[derive(Clone, Debug)]
pub struct Client {
    pub base_url: String,
    http: opencode_fetch::Client,
    auth: Option<(String, String)>,
}

impl Client {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            http: opencode_fetch::Client::new(),
            auth: None,
        }
    }

    /// Servers started by the CLI use Basic auth (`opencode:<password>`).
    pub fn with_basic_auth(mut self, username: impl Into<String>, password: impl Into<String>) -> Self {
        self.auth = Some((username.into(), password.into()));
        self
    }

    fn request(&self, method: &str, url: String) -> opencode_fetch::RequestBuilder {
        let request = self
            .http
            .request(method.parse().unwrap_or(opencode_fetch::Method::GET), url);
        match &self.auth {
            Some((username, password)) => request.basic_auth(username, Some(password)),
            None => request,
        }
    }

    pub async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, Error> {
        let url = format!("{}{}", self.base_url, path);
        let mut request = self.request(method, url);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await?;
        let status = response.status().as_u16();
        let text = response.text().await?;
        if status >= 400 {
            return Err(Error::from_response(status, &text));
        }
        if text.is_empty() {
            return Ok(Value::Null);
        }
        Ok(serde_json::from_str(&text)?)
    }

    /// Unwrap the TS `{ data: ... }` read envelope.
    pub async fn data(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, Error> {
        let value = self.call(method, path, body).await?;
        if let Some(data) = value.get("data") {
            return Ok(data.clone());
        }
        Ok(value)
    }

    pub async fn session_list(&self) -> Result<Vec<Info>, Error> {
        let value = self.data("GET", "/api/session", None).await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn session_get(&self, id: &str) -> Result<Info, Error> {
        let value = self.data("GET", &format!("/api/session/{id}"), None).await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn session_create(&self, body: Value) -> Result<Info, Error> {
        let value = self.data("POST", "/api/session", Some(body)).await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn message_list(&self, session_id: &str) -> Result<Vec<Value>, Error> {
        let value = self.data("GET", &format!("/api/session/{session_id}/message"), None).await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn message_prompt(&self, session_id: &str, parts: Vec<Value>) -> Result<Value, Error> {
        self.data(
            "POST",
            &format!("/api/session/{session_id}/prompt"),
            Some(json!({ "parts": parts })),
        )
        .await
    }

    pub async fn config_get(&self) -> Result<Vec<Config>, Error> {
        let value = self.data("GET", "/api/config", None).await?;
        Ok(serde_json::from_value(value)?)
    }

    /// `PATCH /api/session/:id` — title, metadata, permissions, archived.
    pub async fn session_update(&self, id: &str, body: Value) -> Result<(), Error> {
        self.call("PATCH", &format!("/api/session/{id}"), Some(body)).await?;
        Ok(())
    }

    /// `DELETE /api/session/:id` (the server also removes child sessions).
    pub async fn session_delete(&self, id: &str) -> Result<(), Error> {
        self.call("DELETE", &format!("/api/session/{id}"), None).await?;
        Ok(())
    }

    /// `POST /api/session/:id/model` — accepts `provider/model` or a model object.
    pub async fn session_model(&self, id: &str, model: Value) -> Result<(), Error> {
        self.call("POST", &format!("/api/session/{id}/model"), Some(json!({ "model": model })))
            .await?;
        Ok(())
    }

    /// `POST /api/session/:id/agent`.
    pub async fn session_agent(&self, id: &str, agent: &str) -> Result<(), Error> {
        self.call(
            "POST",
            &format!("/api/session/{id}/agent"),
            Some(json!({ "agent": agent })),
        )
        .await?;
        Ok(())
    }

    /// `POST /api/session/:id/fork`.
    pub async fn session_fork(&self, id: &str) -> Result<Info, Error> {
        let value = self.data("POST", &format!("/api/session/{id}/fork"), Some(json!({}))).await?;
        Ok(serde_json::from_value(value)?)
    }

    /// `POST /api/session/:id/interrupt`.
    pub async fn session_interrupt(&self, id: &str) -> Result<(), Error> {
        self.call("POST", &format!("/api/session/{id}/interrupt"), Some(json!({}))).await?;
        Ok(())
    }

    /// `POST /api/session/:id/permission/:requestID/reply`.
    pub async fn permission_reply(
        &self,
        session_id: &str,
        request_id: &str,
        decision: &str,
        message: Option<&str>,
    ) -> Result<(), Error> {
        self.call(
            "POST",
            &format!("/api/session/{session_id}/permission/{request_id}/reply"),
            Some(json!({ "decision": decision, "message": message })),
        )
        .await?;
        Ok(())
    }

    /// `PATCH /api/project/:id` — `server.project.update`.
    pub async fn project_update(&self, id: &str, body: Value) -> Result<Value, Error> {
        self.call("PATCH", &format!("/api/project/{id}"), Some(body)).await
    }

    /// Subscribe to `GET /api/event`. The first frame is `server.connected`;
    /// subsequent frames are the TS-shaped `{ id, type, data }` events.
    pub async fn event_stream(&self) -> Result<EventStream, Error> {
        let response = self
            .request("GET", format!("{}/api/event", self.base_url))
            .header("accept", "text/event-stream")
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(Error::Request {
                status: response.status().as_u16(),
                body: String::new(),
            });
        }
        let state = SseState {
            stream: response.bytes_stream(),
            buffer: String::new(),
        };
        Ok(EventStream {
            inner: Box::pin(futures_util::stream::unfold(state, |mut state| async move {
                loop {
                    if let Some(end) = state.buffer.find("\n\n") {
                        let frame: String = state.buffer.drain(..end + 2).collect();
                        if let Some(event) = parse_frame(&frame) {
                            return Some((event, state));
                        }
                        continue;
                    }
                    match state.stream.next().await {
                        Some(Ok(chunk)) => state.buffer.push_str(&String::from_utf8_lossy(&chunk)),
                        Some(Err(error)) => return Some((Err(Error::Transport(error)), state)),
                        None => return None,
                    }
                }
            })),
        })
    }
}

/// A stream of decoded SSE event envelopes from `Client::event_stream`.
pub struct EventStream {
    inner: BoxStream<'static, Result<Value, Error>>,
}

impl EventStream {
    pub async fn next(&mut self) -> Option<Result<Value, Error>> {
        self.inner.next().await
    }
}

struct SseState {
    stream: opencode_fetch::ByteStream,
    buffer: String,
}

/// Decode one SSE frame; comment-only heartbeats produce no event.
fn parse_frame(frame: &str) -> Option<Result<Value, Error>> {
    let mut data = String::new();
    for line in frame.lines() {
        if let Some(value) = line.strip_prefix("data:") {
            data.push_str(value.trim_start());
        }
    }
    if data.is_empty() {
        return None;
    }
    Some(serde_json::from_str(&data).map_err(Error::Json))
}

#[cfg(test)]
mod tests {
    use super::parse_frame;

    #[test]
    fn decodes_sse_frames() {
        assert!(parse_frame(": heartbeat\n\n").is_none());
        assert!(parse_frame("data: {\"type\":\"server.connected\"}\n\n")
            .unwrap()
            .unwrap()["type"]
            == "server.connected");
    }
}
