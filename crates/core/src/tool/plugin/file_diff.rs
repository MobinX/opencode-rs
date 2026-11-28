//! Port of `packages/core/src/tool/plugin/file-diff.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct FileDiff;

#[async_trait]
impl Tool for FileDiff {
    fn name(&self) -> &str { "file_diff" }
    fn description(&self) -> String { "Show the git diff for a file.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let path = args.get("path").and_then(Value::as_str).unwrap_or(".");
        let output = std::process::Command::new("git").args(["diff", "--", path]).output()
            .map_err(|e| Error::ToolFailure(e.to_string()))?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}
