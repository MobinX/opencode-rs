//! Port of `packages/core/src/tool/plugin/subagent.ts`.

use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub struct SubagentTool {
    directory: PathBuf,
    config: opencode_config::Config,
    registry: opencode_plugin_abi::Registry,
}

impl SubagentTool {
    pub fn new(directory: PathBuf, config: opencode_config::Config, registry: opencode_plugin_abi::Registry) -> Self {
        Self { directory, config, registry }
    }
}

#[async_trait]
impl Tool for SubagentTool {
    fn name(&self) -> &str { "subagent" }

    fn description(&self) -> String {
        "Run a task in a separate subagent session and return its answer.".to_owned()
    }

    fn input(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "prompt": { "type": "string" } },
            "required": ["prompt"],
        })
    }

    async fn execute(&self, args: Value) -> Result<String, Error> {
        let prompt = args.get("prompt").and_then(Value::as_str)
            .ok_or_else(|| Error::ToolFailure("missing prompt".to_owned()))?;
        let subagent = crate::session::subagent::Subagent::new(
            Path::new(&self.directory), self.config.clone(), self.registry.clone());
        let report = subagent.run(prompt).await.map_err(|error| Error::ToolFailure(error.to_string()))?;
        Ok(serde_json::to_string(&report).unwrap_or_default())
    }
}
