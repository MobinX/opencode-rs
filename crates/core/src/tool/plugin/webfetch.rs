//! Port of `packages/core/src/tool/plugin/webfetch.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use regex::Regex;
use serde_json::{json, Value};

pub struct Webfetch;

#[async_trait]
impl Tool for Webfetch {
    fn name(&self) -> &str { "webfetch" }
    fn description(&self) -> String { "Fetch a URL and return its content as text.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": { "url": { "type": "string" } }, "required": ["url"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let url = args.get("url").and_then(Value::as_str)
            .ok_or_else(|| Error::ToolFailure("missing url".to_owned()))?;
        let response = opencode_fetch::Client::new().get(url).send().await
            .map_err(|e| Error::ToolFailure(e.to_string()))?.error_for_status()
            .map_err(|e| Error::ToolFailure(e.to_string()))?;
        let html = response.text().await.map_err(|e| Error::ToolFailure(e.to_string()))?;
        let scripts = Regex::new(r"(?is)<(script|style)[^>]*>.*?</\1>").unwrap();
        let tags = Regex::new(r"(?s)<[^>]+>").unwrap();
        let text = tags.replace_all(&scripts.replace_all(&html, ""), " ").to_string();
        Ok(opencode_util::truncate(&text.split_whitespace().collect::<Vec<_>>().join(" "), 32_000))
    }
}
