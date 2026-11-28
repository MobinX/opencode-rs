//! Port of `packages/core/src/tool/plugin/automation.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct Automation;

#[async_trait]
impl Tool for Automation {
    fn name(&self) -> &str { "automation" }
    fn description(&self) -> String { "Create an automation record.".to_owned() }
    fn input(&self) -> Value { json!({"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}) }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let name = args.get("name").and_then(Value::as_str).unwrap_or_default();
        Ok(json!({ "id": opencode_util::uid("aut"), "name": name }).to_string())
    }
}
