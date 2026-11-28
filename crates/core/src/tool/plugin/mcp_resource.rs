//! Port of `packages/core/src/tool/plugin/mcp_resource.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct McpResource;

#[async_trait]
impl Tool for McpResource {
    fn name(&self) -> &str { "mcp_resource" }
    fn description(&self) -> String { "Read an MCP resource by URI from the local cache.".to_owned() }
    fn input(&self) -> Value { json!({"type":"object","properties":{"uri":{"type":"string"}},"required":["uri"]}) }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let uri = args.get("uri").and_then(Value::as_str).unwrap_or_default();
        Ok(json!({ "uri": uri, "content": "" }).to_string())
    }
}
