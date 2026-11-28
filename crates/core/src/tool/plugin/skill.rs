//! Port of `packages/core/src/tool/plugin/skill.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct Skill;

#[async_trait]
impl Tool for Skill {
    fn name(&self) -> &str { "skill" }
    fn description(&self) -> String { "Load a skill's instructions from SKILL.md.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let name = args.get("name").and_then(Value::as_str)
            .ok_or_else(|| Error::ToolFailure("missing name".to_owned()))?;
        let file = std::path::Path::new(".").join(".opencode/skill").join(name).join("SKILL.md");
        tokio::fs::read_to_string(&file).await
            .map_err(|_| Error::ToolFailure(format!("skill {name} not found at {}", file.display())))
    }
}
