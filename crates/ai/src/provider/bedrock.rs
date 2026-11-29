//! AWS Bedrock provider with SigV4 signing (`packages/ai/src/provider/bedrock.ts`).

use super::{Event, Provider};
use crate::error::Error;
use crate::model::Request;
use async_trait::async_trait;
use chrono::Utc;
use hmac::{Hmac, Mac};
use opencode_fetch::header::{HeaderMap, HeaderValue, CONTENT_TYPE};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;

type HmacSha256 = Hmac<Sha256>;

pub struct Bedrock {
    region: String,
}

impl Bedrock {
    pub fn new() -> Self {
        Self {
            region: std::env::var("AWS_REGION")
                .or_else(|_| std::env::var("AWS_DEFAULT_REGION"))
                .unwrap_or_else(|_| "us-east-1".to_owned()),
        }
    }
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("hmac key");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// Sign a Bedrock `invoke` request following AWS Signature V4.
fn sign(
    region: &str,
    access_key: &str,
    secret_key: &str,
    host: &str,
    path: &str,
    timestamp: &str,
    date: &str,
    body: &[u8],
) -> String {
    let payload = sha256_hex(body);
    let canonical = format!(
        "POST\n{path}\n\ncontent-type:application/json\nhost:{host}\nx-amz-date:{timestamp}\n\ncontent-type;host;x-amz-date\n{payload}"
    );
    let scope = format!("{date}/{region}/bedrock/aws4_request");
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{timestamp}\n{scope}\n{}",
        sha256_hex(canonical.as_bytes())
    );
    let date_key = hmac(format!("AWS4{secret_key}").as_bytes(), date.as_bytes());
    let region_key = hmac(&date_key, region.as_bytes());
    let service_key = hmac(&region_key, b"bedrock");
    let signing_key = hmac(&service_key, b"aws4_request");
    let signature = hex::encode(hmac(&signing_key, to_sign.as_bytes()));
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key}/{scope}, SignedHeaders=content-type;host;x-amz-date, Signature={signature}"
    )
}

impl Default for Bedrock {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Provider for Bedrock {
    fn id(&self) -> &str {
        "bedrock"
    }

    async fn stream(&self, request: &Request, tx: mpsc::Sender<Event>) -> Result<(), Error> {
        if std::env::var("BEDROCK_STREAM").map(|value| value == "1").unwrap_or(false) {
            return self.stream_response(request, tx).await;
        }
        let access_key = std::env::var("AWS_ACCESS_KEY_ID")
            .map_err(|_| Error::MissingCredentials("AWS_ACCESS_KEY_ID".to_owned()))?;
        let secret_key = std::env::var("AWS_SECRET_ACCESS_KEY")
            .map_err(|_| Error::MissingCredentials("AWS_SECRET_ACCESS_KEY".to_owned()))?;
        let configured = std::env::var("BEDROCK_BASE_URL").unwrap_or_else(|_| {
            format!("https://bedrock-runtime.{}.amazonaws.com", self.region)
        });
        let (scheme, host) = if let Some(rest) = configured.strip_prefix("http://") {
            ("http", rest)
        } else if let Some(rest) = configured.strip_prefix("https://") {
            ("https", rest)
        } else {
            ("https", configured.as_str())
        };
        let host = host.trim_end_matches('/').to_owned();
        let path = format!("/model/{}/invoke", request.model);
        let mut body = json!({
            "anthropic_version": "bedrock-2023-05-31",
            "max_tokens": request.max_tokens,
            "system": request.system,
            "messages": request.messages.iter().map(|message| json!({
                "role": message.role,
                "content": [{ "type": "text", "text": message.content }],
            })).collect::<Vec<_>>(),
        });
        if !request.tools.is_empty() {
            body["tools"] = json!(request.tools.iter().map(|tool| json!({
                "name": tool.name, "description": tool.description, "input_schema": tool.input,
            })).collect::<Vec<_>>());
        }
        let payload = serde_json::to_vec(&body)?;
        let now = Utc::now();
        let timestamp = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date = now.format("%Y%m%d").to_string();
        let authorization = sign(
            &self.region,
            &access_key,
            &secret_key,
            &host,
            &path,
            &timestamp,
            &date,
            &payload,
        );
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert("x-amz-date", HeaderValue::from_str(&timestamp).map_err(|e| Error::Provider(e.to_string()))?);
        headers.insert("authorization", HeaderValue::from_str(&authorization).map_err(|e| Error::Provider(e.to_string()))?);
        if let Ok(token) = std::env::var("AWS_SESSION_TOKEN") {
            headers.insert("x-amz-security-token", HeaderValue::from_str(&token).map_err(|e| Error::Provider(e.to_string()))?);
        }
        let response = opencode_fetch::Client::new()
            .post(format!("{scheme}://{host}{path}"))
            .headers(headers)
            .body(payload)
            .send()
            .await?
            .error_for_status()?;
        let value: Value = response.json().await?;
        if let Some(content) = value.get("content").and_then(Value::as_array) {
            for block in content {
                match block.get("type").and_then(Value::as_str).unwrap_or_default() {
                    "text" => {
                        if let Some(text) = block.get("text").and_then(Value::as_str) {
                            let _ = tx.try_send(Event::TextDelta(text.to_owned()));
                        }
                    }
                    "tool_use" => {
                        let _ = tx.try_send(Event::ToolCall {
                            id: block.get("id").and_then(Value::as_str).unwrap_or_default().to_owned(),
                            name: block.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
                            arguments: serde_json::to_string(block.get("input").unwrap_or(&Value::Null))?,
                        });
                    }
                    _ => {}
                }
            }
        }
        if let Some(usage) = value.get("usage") {
            let _ = tx.try_send(Event::Usage {
                input: usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0),
                output: usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0),
            });
        }
        let _ = tx.try_send(Event::Finish {
            reason: value.get("stop_reason").and_then(Value::as_str).unwrap_or("stop").to_owned(),
        });
        Ok(())
    }
}


/// Decode AWS binary event-stream frames into `(event type, payload)` pairs.
pub fn decode_eventstream(bytes: &[u8]) -> Vec<(String, String)> {
    let mut events = Vec::new();
    let mut offset = 0;
    while offset + 16 <= bytes.len() {
        let total = be32(bytes, offset) as usize;
        let headers_len = be32(bytes, offset + 4) as usize;
        if total < 16 || offset + total > bytes.len() {
            break;
        }
        let headers_end = (offset + 12 + headers_len).min(offset + total);
        let mut cursor = offset + 12;
        let mut event_type = String::new();
        while cursor < headers_end {
            let name_len = bytes[cursor] as usize;
            cursor += 1;
            if cursor + name_len + 3 > headers_end {
                break;
            }
            let name = String::from_utf8_lossy(&bytes[cursor..cursor + name_len]).into_owned();
            cursor += name_len;
            let value_type = bytes[cursor];
            cursor += 1;
            let value_len = be16(bytes, cursor) as usize;
            cursor += 2;
            if cursor + value_len > headers_end {
                break;
            }
            if value_type == 7 && name == ":event-type" {
                event_type = String::from_utf8_lossy(&bytes[cursor..cursor + value_len]).into_owned();
            }
            cursor += value_len;
        }
        let payload = String::from_utf8_lossy(&bytes[headers_end..offset + total]).into_owned();
        events.push((event_type, payload));
        offset += total;
    }
    events
}

fn be32(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn be16(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

impl Bedrock {
    /// Streaming variant using `invoke-with-response-stream` and AWS event-stream frames.
    async fn stream_response(&self, request: &Request, tx: mpsc::Sender<Event>) -> Result<(), Error> {
        let access_key = std::env::var("AWS_ACCESS_KEY_ID")
            .map_err(|_| Error::MissingCredentials("AWS_ACCESS_KEY_ID".to_owned()))?;
        let secret_key = std::env::var("AWS_SECRET_ACCESS_KEY")
            .map_err(|_| Error::MissingCredentials("AWS_SECRET_ACCESS_KEY".to_owned()))?;
        let configured = std::env::var("BEDROCK_BASE_URL")
            .unwrap_or_else(|_| format!("https://bedrock-runtime.{}.amazonaws.com", self.region));
        let (scheme, host) = if let Some(rest) = configured.strip_prefix("http://") {
            ("http", rest)
        } else if let Some(rest) = configured.strip_prefix("https://") {
            ("https", rest)
        } else {
            ("https", configured.as_str())
        };
        let host = host.trim_end_matches('/').to_owned();
        let path = format!("/model/{}/invoke-with-response-stream", request.model);
        let body = json!({
            "anthropic_version": "bedrock-2023-05-31",
            "max_tokens": request.max_tokens,
            "system": request.system,
            "messages": request.messages.iter().map(|message| json!({
                "role": message.role,
                "content": [{ "type": "text", "text": message.content }],
            })).collect::<Vec<_>>(),
        });
        let payload = serde_json::to_vec(&body)?;
        let now = chrono::Utc::now();
        let timestamp = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date = now.format("%Y%m%d").to_string();
        let authorization = sign(
            &self.region, &access_key, &secret_key, &host, &path, &timestamp, &date, &payload,
        );
        let mut headers = opencode_fetch::header::HeaderMap::new();
        headers.insert(opencode_fetch::header::CONTENT_TYPE, opencode_fetch::header::HeaderValue::from_static("application/json"));
        headers.insert("x-amz-date", opencode_fetch::header::HeaderValue::from_str(&timestamp).map_err(|e| Error::Provider(e.to_string()))?);
        headers.insert("authorization", opencode_fetch::header::HeaderValue::from_str(&authorization).map_err(|e| Error::Provider(e.to_string()))?);
        let response = opencode_fetch::Client::new()
            .post(format!("{scheme}://{host}{path}"))
            .headers(headers)
            .body(payload)
            .send()
            .await?
            .error_for_status()?;
        let bytes = response.bytes().await?;
        for (event_type, data) in decode_eventstream(&bytes) {
            let Ok(value) = serde_json::from_str::<Value>(&data) else { continue };
            match event_type.as_str() {
                "content_block_start" => {
                    if let Some(block) = value.get("content_block") {
                        if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                            let _ = tx.try_send(Event::ToolCall {
                                id: block.get("id").and_then(Value::as_str).unwrap_or_default().to_owned(),
                                name: block.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
                                arguments: serde_json::to_string(block.get("input").unwrap_or(&Value::Null))?,
                            });
                        }
                    }
                }
                "content_block_delta" => {
                    if let Some(text) = value.get("delta").and_then(|d| d.get("text")).and_then(Value::as_str) {
                        let _ = tx.try_send(Event::TextDelta(text.to_owned()));
                    }
                }
                "message_stop" => {
                    let _ = tx.try_send(Event::Finish { reason: "stop".to_owned() });
                }
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::decode_eventstream;

    fn frame(event_type: &str, payload: &str) -> Vec<u8> {
        let mut header = Vec::new();
        header.push(11);
        header.extend_from_slice(b":event-type");
        header.push(7);
        header.extend_from_slice(&(event_type.len() as u16).to_be_bytes());
        header.extend_from_slice(event_type.as_bytes());
        let total = 12 + header.len() + payload.len() + 4;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(total as u32).to_be_bytes());
        bytes.extend_from_slice(&(header.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&[0; 4]);
        bytes.extend_from_slice(&header);
        bytes.extend_from_slice(payload.as_bytes());
        bytes.extend_from_slice(&[0; 4]);
        bytes
    }

    #[test]
    fn decodes_eventstream_frames() {
        let mut bytes = frame("content_block_delta", r#"{"delta":{"text":"hi"}}"#);
        bytes.extend_from_slice(&frame("message_stop", "{}"));
        let events = decode_eventstream(&bytes);
        assert_eq!(events[0].0, "content_block_delta");
        assert!(events[0].1.contains("hi"));
        assert_eq!(events[1].0, "message_stop");
    }
}
