//! Port of `packages/core/src/tool/plugin/session-search.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct SessionSearch;

#[async_trait]
impl Tool for SessionSearch {
    fn name(&self) -> &str { "session_search" }
    fn description(&self) -> String { "Search past sessions stored in SQLite.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": { "query": { "type": "string" } }, "required": ["query"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let query = args.get("query").and_then(Value::as_str).unwrap_or_default().to_lowercase();
        let database = crate::database::Database::open(&crate::database::Database::default_path())
            .map_err(|e| Error::ToolFailure(e.to_string()))?;
        let mut results = Vec::new();
        for session in database.list_sessions().unwrap_or_default() {
            if session.title.to_lowercase().contains(&query) {
                results.push(format!("{}  {}", session.id, session.title));
            }
        }
        Ok(results.join("\n"))
    }
}
