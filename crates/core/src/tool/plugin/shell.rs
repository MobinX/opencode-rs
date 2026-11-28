//! Port of `packages/core/src/tool/plugin/shell.ts`.

use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout;

#[allow(non_upper_case_globals)]
pub const name: &str = "shell";

#[allow(non_upper_case_globals)]
pub const DEFAULT_TIMEOUT_MS: u64 = 2 * 60 * 1_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    pub command: String,
    #[serde(default)]
    pub workdir: Option<String>,
    #[serde(default)]
    pub timeout: Option<u64>,
}

pub struct Shell;

#[async_trait]
impl Tool for Shell {
    fn name(&self) -> &str {
        name
    }

    fn description(&self) -> String {
        "Execute a shell command and return its output. Prefer dedicated tools over shell commands when possible."
            .to_owned()
    }

    fn input(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": { "type": "string", "description": "Shell command string to execute" },
                "workdir": { "type": "string" },
                "timeout": { "type": "integer" },
            },
            "required": ["command"],
        })
    }

    async fn execute(&self, args: Value) -> Result<String, Error> {
        let input: Input = serde_json::from_value(args)
            .map_err(|error| Error::ToolFailure(error.to_string()))?;
        let mut command = Command::new("sh");
        command.arg("-c").arg(&input.command);
        if let Some(workdir) = &input.workdir {
            command.current_dir(workdir);
        }
        let duration = Duration::from_millis(input.timeout.unwrap_or(DEFAULT_TIMEOUT_MS));
        let output = timeout(duration, command.output())
            .await
            .map_err(|_| Error::ToolFailure(format!("command timed out after {}ms", duration.as_millis())))?
            .map_err(|error| Error::ToolFailure(error.to_string()))?;
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        if !output.stderr.is_empty() {
            text.push_str(&String::from_utf8_lossy(&output.stderr));
        }
        if opencode_util::truncate(&text, 32_000).len() < text.len() {
            text = opencode_util::truncate(&text, 32_000);
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn executes_a_command() {
        let output = Shell
            .execute(serde_json::json!({ "command": "printf rust-ok" }))
            .await
            .unwrap();
        assert_eq!(output, "rust-ok");
    }
}
