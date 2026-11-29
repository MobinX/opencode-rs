//! Port of `packages/core/src/tool/plugin/shell.ts`.
//!
//! A background command returns immediately and publishes a TS-shaped
//! notification when it exits (`shell.exited`, `session.shell.ended` and a
//! `session.synthetic` message for the model), mirroring `ShellTool.notify`.

use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool, ToolContext, ToolResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::process::Command;
use tokio::time::timeout;

#[allow(non_upper_case_globals)]
pub const name: &str = "shell";

#[allow(non_upper_case_globals)]
pub const DEFAULT_TIMEOUT_MS: u64 = 2 * 60 * 1_000;

/// TS `ShellTool.BACKGROUND_INSTRUCTION`, kept so the model knows not to poll.
const BACKGROUND_INSTRUCTION: &str = "You will be notified automatically when the command finishes. The notification will include the command's output. Unless the user explicitly asks otherwise, DO NOT poll for completion, even if you need the final result to continue. Repeatedly sleeping and reading or searching the output file is polling, not useful work. You may read the current output if it lets you do useful work now, but do not repeatedly check it while waiting for the command to finish. Keep working on anything that does not depend on the result. If you have nothing else to do, end your response; you will be resumed automatically when the command finishes.";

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

impl Shell {
    /// Combined stdout/stderr, bounded like the foreground path. The boolean
    /// reports whether truncation happened (TS `Shell.Output.truncated`).
    fn captured(output: &std::process::Output) -> (String, bool) {
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        if !output.stderr.is_empty() {
            text.push_str(&String::from_utf8_lossy(&output.stderr));
        }
        let truncated = opencode_util::truncate(&text, 32_000).len() < text.len();
        if truncated {
            text = opencode_util::truncate(&text, 32_000);
        }
        (text, truncated)
    }

    /// Emit the notifications TS `ShellTool.notify` sends once a background
    /// command settles. The synthetic message is what wakes the model/session.
    fn notify(session_id: &str, shell_id: &str, command: &str, output: &Value, shell: &Value, elapsed: f64) {
        let exit = shell.get("exit").and_then(Value::as_f64);
        let signal = shell.get("signal").and_then(Value::as_str).unwrap_or_default();
        let state = if signal.is_empty() { "completed" } else { "cancelled" };
        let body = output.get("output").and_then(Value::as_str).unwrap_or_default();
        let status = match exit {
            Some(code) if code != 0.0 => format!("Exit code: {}", code as i64),
            None if !signal.is_empty() => format!("Killed by signal: {signal}"),
            _ => String::new(),
        };
        let text = format!(
            "<background-result kind=\"shell\" id=\"{shell_id}\" state=\"{state}\" command=\"{command}\">\n{}\n{}\n</background-result>",
            if body.is_empty() { "(no output)" } else { body },
            status,
        );
        let metadata = json!({
            "source": "shell",
            "shellID": shell_id,
            "state": state,
            "exitCode": exit,
            "output": body,
            "wallTimeSeconds": elapsed,
        });
        crate::event::publish_notification(crate::event::session_synthetic(
            session_id,
            &text,
            Some(command),
            Some(metadata),
        ));
        crate::event::publish_notification(crate::event::session_shell_ended(
            session_id,
            shell.clone(),
            output.clone(),
        ));
    }

    async fn run(&self, args: Value, session_id: &str) -> Result<String, Error> {
        let input: Input = serde_json::from_value(args)
            .map_err(|error| Error::ToolFailure(error.to_string()))?;
        let mut command = Command::new("sh");
        command.arg("-c").arg(&input.command);
        if let Some(workdir) = &input.workdir {
            command.current_dir(workdir);
        }
        if input.background.unwrap_or(false) {
            let shell_id = opencode_util::uid("sh");
            let started_ms = opencode_util::now_ms();
            let started = Instant::now();
            let cwd = input
                .workdir
                .clone()
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned());
            let mut child = command
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|error| Error::ToolFailure(error.to_string()))?;
            let pid = child.id();
            let shell_info = json!({
                "id": shell_id.clone(),
                "status": "running",
                "command": input.command,
                "cwd": cwd,
                "shell": "sh",
                "file": "",
                "pid": pid,
                "metadata": { "sessionID": session_id },
                "time": { "started": started_ms },
            });
            crate::event::publish_notification(crate::event::shell_created(shell_info.clone()));
            crate::event::publish_notification(crate::event::session_shell_started(session_id, shell_info.clone()));

            let session = session_id.to_owned();
            let command_text = input.command.clone();
            let notify_id = shell_id.clone();
            tokio::spawn(async move {
                let waited = child.wait_with_output().await;
                let elapsed = started.elapsed().as_secs_f64();
                let (code, signal, status) = match &waited {
                    Ok(output) => {
                        let code = output.status.code();
                        let signal = output.status.code().is_none().then(|| "signal".to_owned());
                        let status = if signal.is_some() { "killed" } else { "exited" };
                        (code, signal, status.to_owned())
                    }
                    Err(_) => (None, Some("wait".to_owned()), "killed".to_owned()),
                };
                let mut shell = shell_info;
                shell["status"] = json!(status);
                shell["exit"] = json!(code);
                if let Some(signal) = &signal {
                    shell["signal"] = json!(signal);
                }
                shell["time"]["completed"] = json!(started_ms + (elapsed * 1_000.0) as i64);

                let (text, truncated) = match waited {
                    Ok(output) => Self::captured(&output),
                    Err(error) => (format!("Command failed: {error}"), false),
                };
                let output = json!({
                    "output": text,
                    "cursor": text.len(),
                    "size": text.len(),
                    "truncated": truncated,
                });
                crate::event::publish_notification(crate::event::shell_exited(
                    &notify_id,
                    code.map(|value| value as f64),
                    &status,
                ));
                Self::notify(&session, &notify_id, &command_text, &output, &shell, elapsed);
            });

            return Ok(json!({
                "status": "running",
                "shellID": shell_id,
                "pid": pid,
                "exitCode": Value::Null,
                "wallTimeSeconds": 0.0,
                "output": format!("Command started in the background (shell ID: {shell_id}).\n{BACKGROUND_INSTRUCTION}")
            })
            .to_string());
        }

        let started = Instant::now();
        let duration = Duration::from_millis(input.timeout.unwrap_or(DEFAULT_TIMEOUT_MS));
        let output = timeout(duration, command.output())
            .await
            .map_err(|_| Error::ToolFailure(format!("command timed out after {}ms", duration.as_millis())))?
            .map_err(|error| Error::ToolFailure(error.to_string()))?;
        let (text, _) = Self::captured(&output);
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

    async fn execute_with_context(&self, args: Value, context: ToolContext) -> Result<ToolResult, Error> {
        let session_id = context.session_id.clone();
        self.run(args, &session_id).await.map(ToolResult::from)
    }

    async fn execute(&self, args: Value) -> Result<String, Error> {
        self.run(args, "").await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{self, Event, Payload};

    fn collect(receiver: &mut tokio::sync::broadcast::Receiver<Payload>) -> Vec<Payload> {
        let mut events = Vec::new();
        while let Ok(payload) = receiver.try_recv() {
            events.push(payload);
        }
        events
    }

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

    #[tokio::test]
    async fn background_command_notifies_on_completion() {
        // Subscribe before spawning: broadcast receivers only see messages
        // published after they join, and the task can finish immediately.
        let mut receiver = event::subscribe_notifications();
        let output = Shell
            .execute_with_context(
                json!({ "command": "printf notified", "background": true }),
                ToolContext::new("ses_shell", "call_shell"),
            )
            .await
            .unwrap();
        let parsed: Value = serde_json::from_str(&output.into_text()).unwrap();
        assert_eq!(parsed["status"], "running");
        let shell_id = parsed["shellID"].as_str().unwrap().to_owned();
        assert!(shell_id.starts_with("sh_"));

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        let events = loop {
            let events = collect(&mut receiver);
            if events.iter().any(|event| {
                event.r#type == Event::SessionSynthetic
                    && event.data["metadata"]["shellID"] == json!(shell_id)
            }) {
                break events;
            }
            if tokio::time::Instant::now() > deadline {
                panic!("background shell never notified completion");
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        };

        let synthetic = events
            .iter()
            .find(|event| {
                event.r#type == Event::SessionSynthetic
                    && event.data["metadata"]["shellID"] == json!(shell_id)
            })
            .unwrap();
        assert_eq!(synthetic.data["sessionID"], "ses_shell");
        assert_eq!(synthetic.data["metadata"]["source"], "shell");
        assert_eq!(synthetic.data["metadata"]["exitCode"].as_f64(), Some(0.0));
        assert_eq!(synthetic.data["metadata"]["output"], "notified");
        assert!(synthetic.data["metadata"]["wallTimeSeconds"].is_number());
        assert!(synthetic.data["text"].as_str().unwrap().contains(&shell_id));
        assert!(synthetic.data["text"].as_str().unwrap().contains("notified"));

        let ended = events
            .iter()
            .find(|event| {
                event.r#type == Event::SessionShellEnded
                    && event.data["shell"]["id"] == json!(shell_id)
            })
            .expect("session.shell.ended was published");
        assert_eq!(ended.data["shell"]["status"], "exited");
        assert_eq!(ended.data["output"]["output"], "notified");

        assert!(events.iter().any(|event| {
            event.r#type == Event::ShellExited && event.data["id"] == json!(shell_id)
        }));
    }
}
