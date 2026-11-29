//! Rust port of the built-in `figma` plugin.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Plugin, Registry, Tool};
use serde_json::{json, Value};

pub struct Figma;

#[async_trait]
impl Tool for Figma {
    fn name(&self) -> &str { "figma_fetch" }
    fn description(&self) -> String { "Fetch Figma file metadata using FIGMA_TOKEN.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": { "fileKey": { "type": "string" } }, "required": ["fileKey"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let key = args.get("fileKey").and_then(Value::as_str)
            .ok_or_else(|| Error::ToolFailure("missing fileKey".to_owned()))?;
        let token = std::env::var("FIGMA_TOKEN")
            .map_err(|_| Error::ToolFailure("FIGMA_TOKEN not set".to_owned()))?;
        let response = opencode_fetch::Client::new()
            .get(format!("https://api.figma.com/v1/files/{key}"))
            .header("X-Figma-Token", token)
            .send().await
            .map_err(|e| Error::ToolFailure(e.to_string()))?;
        let value: Value = response.json().await.map_err(|e| Error::ToolFailure(e.to_string()))?;
        Ok(json!({ "name": value.get("name").cloned().unwrap_or_default(), "key": key }).to_string())
    }
}

impl Plugin for Figma {
    fn id(&self) -> &str { "opencode.plugin.figma" }
    fn name(&self) -> &str { "figma" }
    fn register(&self, registry: &mut Registry) {
        registry.register(std::sync::Arc::new(Figma));
    }
}
