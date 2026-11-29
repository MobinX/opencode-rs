//! Port of `packages/core/src/tool/plugin/websearch.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct Websearch;

#[async_trait]
impl Tool for Websearch {
    fn name(&self) -> &str { "websearch" }
    fn description(&self) -> String { "Search the web using the configured search endpoint.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": { "query": { "type": "string" } }, "required": ["query"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let query = args.get("query").and_then(Value::as_str)
            .ok_or_else(|| Error::ToolFailure("missing query".to_owned()))?;
        let endpoint = std::env::var("OPENCODE_SEARCH_URL")
            .unwrap_or_else(|_| "https://api.duckduckgo.com/?format=json".to_owned());
        let separator = if endpoint.contains('?') { "&" } else { "?" };
        let url = format!("{endpoint}{separator}q={}", urlencoding(query));
        let response = opencode_fetch::Client::new().get(url).send().await
            .map_err(|e| Error::ToolFailure(e.to_string()))?;
        let value: Value = response.json().await.map_err(|e| Error::ToolFailure(e.to_string()))?;
        let mut lines = Vec::new();
        if let Some(topics) = value.get("RelatedTopics").and_then(Value::as_array) {
            for topic in topics.iter().take(8) {
                if let Some(text) = topic.get("Text").and_then(Value::as_str) {
                    lines.push(text.to_owned());
                }
            }
        }
        if lines.is_empty() { lines.push(format!("No results for {query}")); }
        Ok(lines.join("\n"))
    }
}

fn urlencoding(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(*byte as char);
        } else if *byte == b' ' { out.push('+'); }
        else { out.push_str(&format!("%{byte:02X}")); }
    }
    out
}
