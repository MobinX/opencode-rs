//! Port of `packages/core/src/tool/plugin/todo.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};
use std::sync::{Arc, RwLock};

#[derive(Clone, Default)]
pub struct Todo {
    items: Arc<RwLock<Vec<Value>>>,
}

/// TS `TodoTool.summarize` — model-visible plain-text summary.
pub fn summarize(todos: &[Value]) -> String {
    if todos.is_empty() {
        return "Todos cleared".to_owned();
    }
    let count = |status: &str| {
        todos
            .iter()
            .filter(|todo| todo.get("status").and_then(Value::as_str) == Some(status))
            .count()
    };
    let mut counts = vec![format!("{}/{} completed", count("completed"), todos.len())];
    for status in ["in_progress", "pending", "cancelled"] {
        let n = count(status);
        if n > 0 {
            counts.push(format!("{} {}", n, status.replace('_', " ")));
        }
    }
    let active: Vec<String> = todos
        .iter()
        .filter(|todo| todo.get("status").and_then(Value::as_str) == Some("in_progress"))
        .map(|todo| {
            serde_json::to_string(
                todo.get("content").unwrap_or(&Value::Null),
            )
            .unwrap_or_default()
        })
        .collect();
    let mut text = format!("Todos updated: {}", counts.join(", "));
    if !active.is_empty() {
        text.push_str(&format!(". In progress: {}", active.join(", ")));
    }
    text
}

#[async_trait]
impl Tool for Todo {
    fn name(&self) -> &str {
        "todowrite"
    }
    fn description(&self) -> String {
        "Use this tool to create and manage a structured task list for your current coding session."
            .to_owned()
    }
    fn input(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "todos": {
                    "type": "array",
                    "description": "The updated todo list",
                    "items": {
                        "type": "object",
                        "properties": {
                            "content": { "type": "string", "description": "Brief description of the task" },
                            "status": {
                                "type": "string",
                                "enum": ["pending", "in_progress", "completed", "cancelled"],
                                "description": "Current status of the task"
                            }
                        },
                        "required": ["content", "status"]
                    }
                }
            },
            "required": ["todos"]
        })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let todos = args
            .get("todos")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| Error::ToolFailure("missing todos".to_owned()))?;
        // TS stores the exact list and returns it as the tool output.
        *self.items.write().expect("todo lock poisoned") = todos.clone();
        Ok(json!({ "todos": todos }).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn replaces_todo_list_with_ts_shape() {
        let todo = Todo::default();
        assert_eq!(todo.name(), "todowrite");
        let output = todo
            .execute(json!({ "todos": [
                { "content": "a", "status": "completed" },
                { "content": "b", "status": "in_progress" }
            ] }))
            .await
            .unwrap();
        let parsed: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(parsed["todos"].as_array().unwrap().len(), 2);
        assert!(summarize(&parsed["todos"].as_array().unwrap().clone()).contains("1/2 completed"));
    }
}
