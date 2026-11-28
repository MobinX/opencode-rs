//! Port of `packages/core/src/tool/plugin/machine.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct Machine;

#[async_trait]
impl Tool for Machine {
    fn name(&self) -> &str { "machine" }
    fn description(&self) -> String { "List configured machines from the environment.".to_owned() }
    fn input(&self) -> Value { json!({"type":"object","properties":{}}) }
    async fn execute(&self, _args: Value) -> Result<String, Error> {
        Ok(std::env::var("OPENCODE_MACHINE").unwrap_or_else(|_| "local".to_owned()))
    }
}
