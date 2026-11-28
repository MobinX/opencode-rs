//! Port of `packages/core/src/tool/plugin/artifact.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct Artifact;

#[async_trait]
impl Tool for Artifact {
    fn name(&self) -> &str { "artifact" }
    fn description(&self) -> String { "Create an artifact record from content.".to_owned() }
    fn input(&self) -> Value { json!({"type":"object","properties":{"name":{"type":"string"},"content":{"type":"string"}},"required":["name","content"]}) }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let name = args.get("name").and_then(Value::as_str).unwrap_or_default();
        Ok(json!({ "id": opencode_util::uid("art"), "name": name }).to_string())
    }
}
