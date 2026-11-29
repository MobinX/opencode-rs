//! Port of `packages/core/src/tool/plugin/edit.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[allow(non_upper_case_globals)]
pub const name: &str = "edit";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    /// TS declares `path`; keep `filePath` as an alias for older Rust callers.
    #[serde(alias = "path", alias = "filePath")]
    pub file_path: String,
    pub old_string: String,
    pub new_string: String,
    #[serde(default)]
    pub replace_all: bool,
}

pub struct Edit;

#[async_trait]
impl Tool for Edit {
    fn name(&self) -> &str { name }
    fn description(&self) -> String { "Replace a string in a file. The old string must be unique unless replaceAll is set.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": {
            "path": { "type": "string", "description": "File to edit" },
            "oldString": { "type": "string", "description": "Exact text to find and replace" },
            "newString": { "type": "string", "description": "Text to replace oldString with" },
            "replaceAll": { "type": "boolean" }
        }, "required": ["path", "oldString", "newString"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let input: Input = serde_json::from_value(args).map_err(|e| Error::ToolFailure(e.to_string()))?;
        let content = tokio::fs::read_to_string(&input.file_path).await.map_err(|e| Error::ToolFailure(e.to_string()))?;
        let count = content.matches(&input.old_string).count();
        if count == 0 {
            return Err(Error::ToolFailure("oldString not found".to_owned()));
        }
        if count > 1 && !input.replace_all {
            return Err(Error::ToolFailure("oldString is not unique; set replaceAll".to_owned()));
        }
        let updated = if input.replace_all {
            content.replace(&input.old_string, &input.new_string)
        } else {
            content.replacen(&input.old_string, &input.new_string, 1)
        };
        let temp = format!("{}.tmp", input.file_path);
        tokio::fs::write(&temp, &updated).await.map_err(|e| Error::ToolFailure(e.to_string()))?;
        tokio::fs::rename(&temp, &input.file_path).await.map_err(|e| Error::ToolFailure(e.to_string()))?;
        Ok(format!("Edited {}", input.file_path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn replaces_unique_string() {
        let path = std::env::temp_dir().join(format!("edit-{}", opencode_util::uid("t")));
        tokio::fs::write(&path, "hello world").await.unwrap();
        Edit.execute(serde_json::json!({ "path": path.to_string_lossy(), "oldString": "world", "newString": "rust" })).await.unwrap();
        assert_eq!(tokio::fs::read_to_string(&path).await.unwrap(), "hello rust");
        tokio::fs::remove_file(path).await.unwrap();
    }
}
