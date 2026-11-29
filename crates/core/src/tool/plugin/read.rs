//! Port of `packages/core/src/tool/plugin/read.ts`.

use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

#[allow(non_upper_case_globals)]
pub const name: &str = "read";

#[allow(non_upper_case_globals)]
pub const MAX_READ_LINES: usize = 2000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    #[serde(alias = "path")]
    pub file_path: String,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
}

pub struct Read;

#[async_trait]
impl Tool for Read {
    fn name(&self) -> &str {
        name
    }

    fn description(&self) -> String {
        "Read the contents of a file or directory. Text lines are prefixed with <line>: <content>."
            .to_owned()
    }

    fn input(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "The path to the file to read" },
                "offset": { "type": "integer", "description": "1-based line or entry to start from" },
                "limit": { "type": "integer", "description": "Maximum number of lines or entries (capped at 2000)" },
            },
            "required": ["path"],
        })
    }

    async fn execute(&self, args: Value) -> Result<String, Error> {
        let input: Input = serde_json::from_value(args)
            .map_err(|error| Error::ToolFailure(error.to_string()))?;
        let path = Path::new(&input.file_path);
        let offset = input.offset.unwrap_or(1).max(1);
        let limit = input.limit.unwrap_or(MAX_READ_LINES).min(MAX_READ_LINES);
        if path.is_dir() {
            let mut entries = std::fs::read_dir(path)
                .map_err(|error| Error::ToolFailure(error.to_string()))?
                .filter_map(Result::ok)
                .map(|entry| entry.path().display().to_string())
                .collect::<Vec<_>>();
            entries.sort();
            return Ok(entries
                .into_iter()
                .skip(offset - 1)
                .take(limit)
                .collect::<Vec<_>>()
                .join("\n"));
        }
        let content = tokio::fs::read_to_string(path)
            .await
            .map_err(|error| Error::ToolFailure(error.to_string()))?;
        Ok(content
            .lines()
            .enumerate()
            .skip(offset - 1)
            .take(limit)
            .map(|(index, line)| format!("{}: {}", index + 1, line))
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_with_line_numbers_and_paging() {
        let dir = std::env::temp_dir().join(format!("opencode-read-{}", opencode_util::uid("t")));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sample.txt");
        std::fs::write(&file, "a\nb\nc\n").unwrap();
        let output = Read
            .execute(serde_json::json!({ "filePath": file.to_string_lossy(), "offset": 2, "limit": 1 }))
            .await
            .unwrap();
        assert_eq!(output, "2: b");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
