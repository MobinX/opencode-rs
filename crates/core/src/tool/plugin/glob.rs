//! Port of `packages/core/src/tool/plugin/glob.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct Glob;

#[async_trait]
impl Tool for Glob {
    fn name(&self) -> &str { "glob" }
    fn description(&self) -> String { "Find files matching a glob pattern.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": {
            "pattern": { "type": "string" }, "path": { "type": "string" }
        }, "required": ["pattern"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let pattern = args.get("pattern").and_then(Value::as_str)
            .ok_or_else(|| Error::ToolFailure("missing pattern".to_owned()))?;
        let root = args.get("path").and_then(Value::as_str).unwrap_or(".");
        let matcher = glob::Pattern::new(pattern).map_err(|e| Error::ToolFailure(e.to_string()))?;
        let mut matches = Vec::new();
        for entry in walkdir::WalkDir::new(root).max_depth(16).into_iter().flatten() {
            let path = entry.path();
            let candidate = path.to_string_lossy();
            let relative = candidate.trim_start_matches("./");
            if matcher.matches(relative) || matcher.matches_path(path) {
                matches.push(relative.to_owned());
            }
        }
        matches.sort();
        Ok(matches.into_iter().take(500).collect::<Vec<_>>().join("\n"))
    }
}
