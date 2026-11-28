//! Port of `packages/core/src/tool/plugin/session_interrupt.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct SessionInterrupt;

#[async_trait]
impl Tool for SessionInterrupt {
    fn name(&self) -> &str { "session_interrupt" }
    fn description(&self) -> String { "Mark the current session as interrupted.".to_owned() }
    fn input(&self) -> Value { json!({"type":"object","properties":{"reason":{"type":"string"}}}) }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        Ok(format!("interrupted: {}", args.get("reason").and_then(Value::as_str).unwrap_or("user")))
    }
}
