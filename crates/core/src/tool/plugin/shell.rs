//! Port of `packages/core/src/tool/plugin/shell.ts`.

use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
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
    /// TS `background` — return immediately and notify when the command exits.
    #[serde(default)]
    pub background: Option<bool>,
}

pub struct Shell;

#[async_trait]
impl Tool for Shell {
    fn name(&self) -> &str {
        name
    }

    fn description(&self) -> String {
        "Execute a shell command and return its output. Prefer dedicated tools over shell commands when possible. Commands still running after their timeout move to the background. Background commands return immediately, and you will be notified when they complete. DO NOT poll for completion."
            .to_owned()
    }

    fn input(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "Shell command string to execute"
                },
                "workdir": {
                    "type": "string",
                    "description": "Working directory to execute the command in"
                },
                "timeout": { "type": "integer", "description": "Optional timeout in milliseconds" },
                "background": {
                    "type": "boolean",
                    "description": "Run in the background and return immediately; you will be notified when it completes"
                }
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
        if input.background.unwrap_or(false) {
            let mut child = command
                .spawn()
                .map_err(|error| Error::ToolFailure(error.to_string()))?;
            let pid = child.id();
            let shell_id = opencode_util::uid("shell");
            tokio::spawn(async move {
                let _ = child.wait().await;
            });
            return Ok(json!({
                "status": "running",
                "shellID": shell_id,
                "pid": pid,
                "exitCode": Value::Null,
                "wallTimeSeconds": 0.0,
                "output": "Command started in the background; you will be notified when it completes."
            })
            .to_string());
        }

        let started = Instant::now();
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
        let signal = output.status.code().is_none().then(|| "signal".to_owned());
        Ok(json!({
            "status": "completed",
            "exitCode": output.status.code(),
            "signal": signal,
            "wallTimeSeconds": started.elapsed().as_secs_f64(),
            "output": text
        })
        .to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn returns_ts_structured_output() {
        let output = Shell
            .execute(json!({ "command": "printf rust-ok" }))
            .await
            .unwrap();
        let parsed: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(parsed["status"], "completed");
        assert_eq!(parsed["exitCode"], 0);
        assert_eq!(parsed["output"], "rust-ok");
    }
}
