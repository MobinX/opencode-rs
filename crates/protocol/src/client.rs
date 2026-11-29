//! Port of `packages/protocol/src/client.ts` (`ClientApi`, `groupNames`).

use crate::errors::Error;
use crate::groups::{config::Config, session::Info};
use serde_json::{json, Value};

/// `ClientApi` is the generated client shape in TypeScript; here it is the Rust client.
pub type ClientApi = Client;

#[derive(Clone, Debug)]
pub struct Client {
    pub base_url: String,
    http: opencode_fetch::Client,
}

impl Client {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            http: opencode_fetch::Client::new(),
        }
    }

    pub async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, Error> {
        let url = format!("{}{}", self.base_url, path);
        let mut request = self.http.request(method.parse().unwrap_or(opencode_fetch::Method::GET), url);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await?;
        let status = response.status().as_u16();
        let text = response.text().await?;
        if status >= 400 {
            return Err(Error::Request { status, body: text });
        }
        if text.is_empty() {
            return Ok(Value::Null);
        }
        Ok(serde_json::from_str(&text)?)
    }

    pub async fn session_list(&self) -> Result<Vec<Info>, Error> {
        let value = self.call("GET", "/api/session", None).await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn session_get(&self, id: &str) -> Result<Info, Error> {
        let value = self.call("GET", &format!("/api/session/{id}"), None).await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn session_create(&self, body: Value) -> Result<Info, Error> {
        let value = self.call("POST", "/api/session", Some(body)).await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn message_list(&self, session_id: &str) -> Result<Vec<Value>, Error> {
        let value = self.call("GET", &format!("/api/session/{session_id}/message"), None).await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn message_prompt(&self, session_id: &str, parts: Vec<Value>) -> Result<Value, Error> {
        self.call(
            "POST",
            &format!("/api/session/{session_id}/message"),
            Some(json!({ "parts": parts })),
        )
        .await
    }

    pub async fn config_get(&self) -> Result<Config, Error> {
        let value = self.call("GET", "/api/config", None).await?;
        Ok(serde_json::from_value(value)?)
    }
}
