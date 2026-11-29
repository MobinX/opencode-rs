//! Client-side glue for `--server` / `--standalone`.
//!
//! The TUI talks to the HTTP surface through the typed protocol client; the
//! local session engine is only used for rendering helpers and as a placeholder
//! until a remote transcript is loaded.

use opencode_config::Config;
use opencode_core::event::{Event as CoreEvent, Payload};
use opencode_core::session::schema::Message;
use opencode_core::session::Session;
use opencode_protocol::client::EventStream;
use opencode_protocol::groups::session::Info;
use opencode_protocol::Client;
use serde_json::{json, Value};

#[derive(Clone)]
pub struct Remote {
    pub client: Client,
    pub endpoint: String,
}

impl Remote {
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self::with_auth(endpoint, None)
    }

    /// `Some(("opencode", password))` for a CLI-managed private server.
    pub fn with_auth(endpoint: impl Into<String>, auth: Option<(String, String)>) -> Self {
        let endpoint = endpoint.into();
        let client = match auth {
            Some((username, password)) => Client::new(endpoint.clone()).with_basic_auth(username, password),
            None => Client::new(endpoint.clone()),
        };
        Self { client, endpoint }
    }

    pub async fn config_ok(&self) -> bool {
        self.client.config_get().await.is_ok()
    }

    pub async fn create_session(&self, body: Value) -> Result<Info, String> {
        self.client.session_create(body).await.map_err(|e| e.to_string())
    }

    pub async fn get_session(&self, id: &str) -> Result<Info, String> {
        self.client.session_get(id).await.map_err(|e| e.to_string())
    }

    pub async fn list_sessions(&self) -> Result<Vec<Info>, String> {
        self.client.session_list().await.map_err(|e| e.to_string())
    }

    pub async fn messages(&self, id: &str) -> Result<Vec<Message>, String> {
        self.client
            .message_list(id)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|value| serde_json::from_value(value).map_err(|error| error.to_string()))
            .collect()
    }

    pub async fn prompt(&self, id: &str, text: &str) -> Result<(), String> {
        self.client
            .message_prompt(id, vec![json!({ "type": "text", "text": text })])
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub async fn rename(&self, id: &str, title: &str) -> Result<(), String> {
        self.client
            .session_update(id, json!({ "title": title }))
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn set_model(&self, id: &str, model: &str) -> Result<(), String> {
        self.client
            .session_model(id, json!(model))
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn set_agent(&self, id: &str, agent: &str) -> Result<(), String> {
        self.client
            .session_agent(id, agent)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn fork(&self, id: &str) -> Result<Info, String> {
        self.client.session_fork(id).await.map_err(|e| e.to_string())
    }

    pub async fn delete(&self, id: &str) -> Result<(), String> {
        self.client.session_delete(id).await.map_err(|e| e.to_string())
    }

    pub async fn interrupt(&self, id: &str) -> Result<(), String> {
        self.client.session_interrupt(id).await.map_err(|e| e.to_string())
    }

    pub async fn reply_permission(
        &self,
        session_id: &str,
        request_id: &str,
        decision: &str,
    ) -> Result<(), String> {
        self.client
            .permission_reply(session_id, request_id, decision, None)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn event_stream(&self) -> Result<EventStream, String> {
        self.client.event_stream().await.map_err(|e| e.to_string())
    }

    /// A local `Session` shell carrying the remote session's identity. It is
    /// never prompted locally while `App::remote` is set.
    pub fn session_from_info(info: Info, config: &Config, auto: bool) -> Session {
        let mut session = Session::create_with(
            std::path::Path::new(&info.location.directory),
            config,
            auto,
        );
        session.info = info;
        session
    }
}

/// Map an SSE envelope onto the core event the existing TUI renderer consumes.
pub fn event_payload(frame: &Value) -> Option<Payload> {
    let name = frame.get("type")?.as_str()?;
    let data = frame.get("data").cloned().unwrap_or_else(|| json!({}));
    // The TS permission event carries the request in `id`; older servers used
    // `session.permissions` for the same dialog.
    let event = if name == "permission.asked" && data.get("id").is_some() {
        CoreEvent::SessionPermissions
    } else {
        serde_json::from_value::<CoreEvent>(json!(name)).ok()?
    };
    Some(Payload { r#type: event, data })
}

#[cfg(test)]
mod tests {
    use super::event_payload;
    use opencode_core::event::Event;

    #[test]
    fn maps_remote_frames() {
        let payload = event_payload(&serde_json::json!({
            "type": "session.text.delta",
            "data": { "delta": "hello" },
        }))
        .unwrap();
        assert_eq!(payload.r#type, Event::SessionTextDelta);
        assert_eq!(payload.data["delta"], "hello");

        let permission = event_payload(&serde_json::json!({
            "type": "permission.asked",
            "data": { "id": "per_1" },
        }))
        .unwrap();
        assert_eq!(permission.r#type, Event::SessionPermissions);
        assert!(event_payload(&serde_json::json!({"type": "unknown.event"})).is_none());
    }
}
