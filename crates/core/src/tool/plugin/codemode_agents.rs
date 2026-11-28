//! Port of `packages/core/src/tool/plugin/codemode_agents.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct CodemodeAgents;

#[async_trait]
impl Tool for CodemodeAgents {
    fn name(&self) -> &str { "codemode_agents" }
    fn description(&self) -> String { "List available agents for code mode.".to_owned() }
    fn input(&self) -> Value { json!({"type":"object","properties":{}}) }
    async fn execute(&self, _args: Value) -> Result<String, Error> {
        Ok(json!(["build", "plan", "general"]).to_string())
    }
}
