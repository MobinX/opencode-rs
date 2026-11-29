//! Device-code flow: `authorize` → `poll` → token, stored as a credential.

use crate::credential::{backend::Backend, Credential};
use crate::error::Error;
use opencode_util::uid;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCode {
    pub provider: String,
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Token {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<u64>,
}

#[derive(Clone)]
pub struct Service {
    pending: Arc<RwLock<BTreeMap<String, DeviceCode>>>,
    credentials: Arc<dyn Backend>,
}

impl Service {
    pub fn new(credentials: Arc<dyn Backend>) -> Self {
        Self {
            pending: Arc::new(RwLock::new(BTreeMap::new())),
            credentials,
        }
    }

    /// `Service.authorize(provider)` begins a device-code flow.
    pub fn authorize(&self, provider: &str) -> DeviceCode {
        let code = DeviceCode {
            provider: provider.to_owned(),
            device_code: uid("dc"),
            user_code: uid("UC").to_uppercase(),
            verification_uri: format!("https://opencode.ai/auth/{provider}"),
            expires_in: 600,
            interval: 5,
        };
        self.pending
            .write()
            .expect("oauth lock poisoned")
            .insert(code.device_code.clone(), code.clone());
        code
    }

    /// `Service.poll(device_code)` — returns `None` while authorization is pending.
    pub fn poll(&self, device_code: &str) -> Result<Option<Token>, Error> {
        let pending = self
            .pending
            .read()
            .expect("oauth lock poisoned")
            .get(device_code)
            .cloned();
        let Some(code) = pending else {
            return Err(Error::OAuth("expired_token".to_owned()));
        };
        // Tokens supplied by the environment count as approved.
        let value = std::env::var(format!("{}_API_KEY", code.provider.to_uppercase()))
            .or_else(|_| std::env::var(format!("{}_TOKEN", code.provider.to_uppercase())))
            .ok();
        let Some(value) = value else {
            return Ok(None);
        };
        let token = Token {
            access_token: value.clone(),
            refresh_token: None,
            expires_in: Some(code.expires_in),
        };
        self.credentials.set(
            &code.provider,
            &Credential {
                r#type: "oauth".to_owned(),
                key: "accessToken".to_owned(),
                value,
            },
        )?;
        self.pending
            .write()
            .expect("oauth lock poisoned")
            .remove(device_code);
        Ok(Some(token))
    }

    /// Poll until approved or the timeout elapses (used by `auth login`).
    pub async fn wait(&self, device_code: &str, timeout: Duration) -> Result<Token, Error> {
        let started = std::time::Instant::now();
        while started.elapsed() < timeout {
            if let Some(token) = self.poll(device_code)? {
                return Ok(token);
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        Err(Error::OAuth("authorization_timeout".to_owned()))
    }
}


impl Service {
    /// Device authorization against a real provider endpoint (OAuth 2.0 Device Code).
    pub async fn authorize_remote(
        provider: &str,
        client_id: &str,
        device_endpoint: &str,
        scope: Option<&str>,
    ) -> Result<DeviceCode, Error> {
        let client = opencode_fetch::Client::new();
        let mut form = std::collections::BTreeMap::new();
        form.insert("client_id", client_id);
        if let Some(scope) = scope {
            form.insert("scope", scope);
        }
        let response = client
            .post(device_endpoint)
            .form(&form)
            .send()
            .await
            .map_err(|error| Error::OAuth(error.to_string()))?;
        let status = response.status();
        let text = response.text().await.map_err(|error| Error::OAuth(error.to_string()))?;
        if !status.is_success() {
            return Err(Error::OAuth(format!("device authorization failed: {status} {text}")));
        }
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|error| Error::OAuth(error.to_string()))?;
        let get = |key: &str| value.get(key).and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
        Ok(DeviceCode {
            provider: provider.to_owned(),
            device_code: get("device_code"),
            user_code: get("user_code"),
            verification_uri: value
                .get("verification_uri")
                .and_then(serde_json::Value::as_str)
                .or_else(|| value.get("verification_url").and_then(serde_json::Value::as_str))
                .unwrap_or_default()
                .to_owned(),
            expires_in: value.get("expires_in").and_then(serde_json::Value::as_u64).unwrap_or(600),
            interval: value.get("interval").and_then(serde_json::Value::as_u64).unwrap_or(5),
        })
    }

    /// Poll a provider token endpoint until the user approves the device code.
    pub async fn poll_remote(
        device_code: &str,
        client_id: &str,
        token_endpoint: &str,
    ) -> Result<Option<Token>, Error> {
        let client = opencode_fetch::Client::new();
        let form = [
            ("client_id", client_id),
            ("device_code", device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ];
        let response = client
            .post(token_endpoint)
            .form(&form)
            .send()
            .await
            .map_err(|error| Error::OAuth(error.to_string()))?;
        let text = response.text().await.map_err(|error| Error::OAuth(error.to_string()))?;
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|error| Error::OAuth(error.to_string()))?;
        if let Some(error) = value.get("error").and_then(serde_json::Value::as_str) {
            return match error {
                "authorization_pending" | "slow_down" => Ok(None),
                _ => Err(Error::OAuth(error.to_owned())),
            };
        }
        Ok(Some(Token {
            access_token: value.get("access_token").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
            refresh_token: value.get("refresh_token").and_then(serde_json::Value::as_str).map(str::to_owned),
            expires_in: value.get("expires_in").and_then(serde_json::Value::as_u64),
        }))
    }

    /// Refresh an access token using a refresh token.
    pub async fn refresh(
        client_id: &str,
        token_endpoint: &str,
        refresh_token: &str,
    ) -> Result<Token, Error> {
        let client = opencode_fetch::Client::new();
        let form = [
            ("client_id", client_id),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ];
        let response = client
            .post(token_endpoint)
            .form(&form)
            .send()
            .await
            .map_err(|error| Error::OAuth(error.to_string()))?;
        let text = response.text().await.map_err(|error| Error::OAuth(error.to_string()))?;
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|error| Error::OAuth(error.to_string()))?;
        Ok(Token {
            access_token: value.get("access_token").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
            refresh_token: value.get("refresh_token").and_then(serde_json::Value::as_str).map(str::to_owned).or_else(|| Some(refresh_token.to_owned())),
            expires_in: value.get("expires_in").and_then(serde_json::Value::as_u64),
        })
    }
}


#[cfg(test)]
mod tests {
    use super::Service;
    use crate::credential::backend::Memory;
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn fake_provider(device_body: &'static str, token_body: &'static str) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            for body in [device_body, token_body] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buffer = [0u8; 4096];
                let _ = stream.read(&mut buffer).await.unwrap();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
                stream.flush().await.unwrap();
            }
        });
        (format!("http://{address}"), handle)
    }

    #[tokio::test]
    async fn remote_device_flow() {
        let (base, handle) = fake_provider(
            r#"{"device_code":"dc1","user_code":"ABCD","verification_uri":"https://example.com/device","expires_in":900,"interval":5}"#,
            r#"{"access_token":"tok1","refresh_token":"ref1","expires_in":3600}"#,
        ).await;
        let code = Service::authorize_remote("github", "client", &format!("{base}/device"), None)
            .await
            .unwrap();
        assert_eq!(code.device_code, "dc1");
        assert_eq!(code.expires_in, 900);
        let token = Service::poll_remote("dc1", "client", &format!("{base}/token"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(token.access_token, "tok1");
        handle.await.unwrap();

        let service = Service::new(Arc::new(Memory::default()));
        let local = service.authorize("anthropic");
        assert!(local.device_code.starts_with("dc"));
    }
}
