//! Port of `packages/core/src/tool/plugin/todo.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};
use std::sync::{Arc, RwLock};

#[derive(Clone, Default)]
pub struct Todo { items: Arc<RwLock<Vec<Value>>> }

#[async_trait]
impl Tool for Todo {
    fn name(&self) -> &str { "todo" }
    fn description(&self) -> String { "Manage the session todo list (add, list, complete).".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": {
            "action": { "type": "string", "enum": ["add", "list", "complete"] },
            "content": { "type": "string" }, "index": { "type": "integer" }
        }, "required": ["action"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
        let mut items = self.items.write().expect("todo lock poisoned");
        match action {
            "add" => {
                let content = args.get("content").and_then(Value::as_str).unwrap_or_default();
                items.push(json!({ "content": content, "status": "pending" }));
                Ok(format!("Added todo {}", items.len()))
            }
            "complete" => {
                let index = args.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let Some(item) = items.get_mut(index) {
                    item["status"] = json!("completed");
                    Ok(format!("Completed todo {index}"))
                } else { Err(Error::ToolFailure("todo index out of range".to_owned())) }
            }
            _ => Ok(serde_json::to_string(&*items).unwrap_or_default()),
        }
    }
}
