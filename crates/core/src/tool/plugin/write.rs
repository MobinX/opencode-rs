//! Port of `packages/core/src/tool/plugin/write.ts`.

use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

#[allow(non_upper_case_globals)]
pub const name: &str = "write";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    #[serde(alias = "path")]
    pub file_path: String,
    pub content: String,
}

pub struct Write;

#[async_trait]
impl Tool for Write {
    fn name(&self) -> &str {
        name
    }

    fn description(&self) -> String {
        "Write content to a file, creating parent directories as needed.".to_owned()
    }

    fn input(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "The path to the file to write" },
                "content": { "type": "string", "description": "Content to write" },
            },
            "required": ["path", "content"],
        })
    }

    async fn execute(&self, args: Value) -> Result<String, Error> {
        let input: Input = serde_json::from_value(args)
            .map_err(|error| Error::ToolFailure(error.to_string()))?;
        let path = Path::new(&input.file_path);
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| Error::ToolFailure(error.to_string()))?;
        }
        let temp = path.with_extension("tmp");
        tokio::fs::write(&temp, &input.content)
            .await
            .map_err(|error| Error::ToolFailure(error.to_string()))?;
        tokio::fs::rename(&temp, path)
            .await
            .map_err(|error| Error::ToolFailure(error.to_string()))?;
        Ok(format!("Wrote {} bytes to {}", input.content.len(), path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn writes_nested_files() {
        let dir = std::env::temp_dir().join(format!("opencode-write-{}", opencode_util::uid("t")));
        let file = dir.join("nested").join("note.txt");
        Write
            .execute(serde_json::json!({ "filePath": file.to_string_lossy(), "content": "hello" }))
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "hello");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
