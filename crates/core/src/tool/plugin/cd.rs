//! Port of `packages/core/src/tool/plugin/cd.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct Cd;

#[async_trait]
impl Tool for Cd {
    fn name(&self) -> &str { "cd" }
    fn description(&self) -> String { "Return the current working directory for the session.".to_owned() }
    fn input(&self) -> Value { json!({"type":"object","properties":{"path":{"type":"string"}}}) }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let path = args.get("path").and_then(Value::as_str).unwrap_or(".");
        Ok(std::path::Path::new(path).canonicalize().unwrap_or_else(|_| std::path::PathBuf::from(path)).display().to_string())
    }
}
