//! Port of `packages/core/src/tool/plugin/opencode.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct Opencode;

#[async_trait]
impl Tool for Opencode {
    fn name(&self) -> &str { "opencode" }
    fn description(&self) -> String { "Return OpenCode build information.".to_owned() }
    fn input(&self) -> Value { json!({"type":"object","properties":{}}) }
    async fn execute(&self, _args: Value) -> Result<String, Error> {
        Ok(json!({ "version": env!("CARGO_PKG_VERSION"), "runtime": "rust" }).to_string())
    }
}
