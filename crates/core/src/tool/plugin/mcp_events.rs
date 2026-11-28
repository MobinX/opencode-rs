//! Port of `packages/core/src/tool/plugin/mcp_events.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct McpEvents;

#[async_trait]
impl Tool for McpEvents {
    fn name(&self) -> &str { "mcp_events" }
    fn description(&self) -> String { "Return MCP server event status.".to_owned() }
    fn input(&self) -> Value { json!({"type":"object","properties":{}}) }
    async fn execute(&self, _args: Value) -> Result<String, Error> {
        Ok(json!({ "connected": 0, "events": [] }).to_string())
    }
}
