//! Port of `packages/core/src/tool/plugin/grep.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use regex::Regex;
use serde_json::{json, Value};

pub struct Grep;

#[async_trait]
impl Tool for Grep {
    fn name(&self) -> &str { "grep" }
    fn description(&self) -> String { "Search file contents with a regular expression.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": {
            "pattern": { "type": "string" }, "path": { "type": "string" }
        }, "required": ["pattern"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let pattern = args.get("pattern").and_then(Value::as_str)
            .ok_or_else(|| Error::ToolFailure("missing pattern".to_owned()))?;
        let root = args.get("path").and_then(Value::as_str).unwrap_or(".");
        let regex = Regex::new(pattern).map_err(|e| Error::ToolFailure(e.to_string()))?;
        let mut results = Vec::new();
        for entry in walkdir::WalkDir::new(root).max_depth(16).into_iter().flatten() {
            let path = entry.path();
            if !path.is_file() { continue; }
            if let Ok(content) = std::fs::read_to_string(path) {
                for (index, line) in content.lines().enumerate() {
                    if regex.is_match(line) {
                        results.push(format!("{}:{}: {}", path.display(), index + 1, line.trim()));
                        if results.len() >= 500 { break; }
                    }
                }
            }
            if results.len() >= 500 { break; }
        }
        Ok(results.join("\n"))
    }
}
