//! Port of `packages/core/src/session/runner/step.ts` — parallel tool execution.

use crate::permission::{site, AskInput, Service as PermissionService, Source};
use crate::session::schema::{Part, StructuredError, ToolContent, ToolState, ToolTime};
use futures_util::future::join_all;
use opencode_plugin_abi::{tool::ToolContext, Registry};
use serde_json::Value;

pub struct ToolOutcome {
    pub part: Part,
    pub output: String,
}

/// Permission coordinates for a tool call, matching the TS tool registry
/// (`bash` gates on the command, file tools on the path, webfetch on the URL).
fn gate(name: &str, args: &Value) -> (String, String, String) {
    let get = |key: &str| {
        args.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    match name {
        "bash" => {
            let command = get("command");
            let title = opencode_util::truncate(&command, 100);
            ("bash".to_owned(), title, command)
        }
        "edit" | "write" | "patch" | "multiedit" => {
            // TS v2.2 file tools take `path` (older builds used `filePath`).
            let path = get("path");
            let path = if path.is_empty() { get("filePath") } else { path };
            let title = if path.is_empty() { name.to_owned() } else { path.clone() };
            ("edit".to_owned(), title, path)
        }
        "webfetch" => {
            let url = get("url");
            let title = url.clone();
            ("webfetch".to_owned(), title, url)
        }
        other => (other.to_owned(), other.to_owned(), String::new()),
    }
}

fn text_content(text: String) -> Vec<ToolContent> {
    vec![ToolContent { kind: "text".to_owned(), text }]
}

/// Execute independent tool calls concurrently, gated by permissions.
pub async fn execute_tools(
    calls: Vec<(String, String, String)>,
    registry: &Registry,
    permission: &PermissionService,
    session_id: &str,
) -> Vec<ToolOutcome> {
    // All tool calls in one step belong to the same assistant message, so
    // they share a source.messageID for TS-style reject batching.
    let message_id = opencode_util::uid("msg");
    let futures = calls.into_iter().map(|(id, name, arguments)| {
        let registry = registry.clone();
        let permission = permission.clone();
        let session_id = session_id.to_owned();
        let message_id = message_id.clone();
        async move {
            let args: Value = serde_json::from_str(&arguments).unwrap_or(Value::Null);
            let (action, title, pattern) = gate(&name, &args);
            let created = opencode_util::now_ms() as i64;
            // TS `Permission.invocation(context)` supplies the tool call as
            // the request source. Calls in this step share one message id so
            // rejects batch together.
            let save = if action == "webfetch" {
                site(&pattern)
            } else {
                Vec::new()
            };
            let approval = permission
                .assert_request(AskInput {
                    session_id: session_id.clone(),
                    action: action.clone(),
                    resources: vec![if pattern.is_empty() { "*".to_owned() } else { pattern }],
                    save,
                    metadata: serde_json::json!({ "tool": name, "state": { "input": args } }),
                    source: Some(Source::tool(message_id.clone(), id.clone())),
                    message: Some(title),
                    ..Default::default()
                })
                .await;
            if let Err(error) = &approval {
                // TS tunnels a plain decline out of the step instead of
                // inventing a tool result for the model. Keep the model-facing
                // output empty and mark the part as a permission decline.
                if let Some(bus) = &permission.bus {
                    bus.publish(crate::event::execution_failed(&session_id, serde_json::json!({
                        "name": "Permission.DeclinedError",
                        "data": { "message": error.to_string() },
                    })));
                }
                return ToolOutcome {
                    output: String::new(),
                    part: Part::Tool {
                        id: opencode_util::uid("prt"),
                        call_id: id,
                        tool: name,
                        executed: false,
                        state: ToolState::Error {
                            input: args,
                            error: StructuredError {
                                kind: "permission.declined".to_owned(),
                                message: error.to_string(),
                            },
                            content: None,
                        },
                        time: ToolTime {
                            created,
                            ran: Some(opencode_util::now_ms() as i64),
                            completed: Some(opencode_util::now_ms() as i64),
                        },
                    },
                };
            }
            let ran = opencode_util::now_ms() as i64;
            // The session bus is where form events are published; bind it so a
            // `question` tool can be answered by SSE/TUI/ACP clients.
            if name == "question" {
                if let Some(bus) = &permission.bus {
                    crate::form::global().bind(&session_id, bus.clone());
                }
            }
            let context = ToolContext {
                session_id: session_id.clone(),
                message_id: message_id.clone(),
                id: id.clone(),
                ..ToolContext::default()
            };
            let result = registry
                .execute_with_context(&name, args.clone(), context)
                .await
                .map(|result| result.into_text());
            let completed = opencode_util::now_ms() as i64;
            let (output, ok) = match result {
                Ok(output) => (output, true),
                Err(error) => (format!("Error: {error}"), false),
            };
            let state = if ok {
                ToolState::Completed {
                    input: args,
                    content: text_content(output.clone()),
                    metadata: serde_json::json!({ "truncated": false }),
                }
            } else {
                ToolState::Error {
                    input: args,
                    error: StructuredError {
                        kind: "tool.execution".to_owned(),
                        message: output.clone(),
                    },
                    content: None,
                }
            };
            ToolOutcome {
                output: output.clone(),
                part: Part::Tool {
                    id: opencode_util::uid("prt"),
                    call_id: id,
                    tool: name,
                    executed: true,
                    state,
                    time: ToolTime {
                        created,
                        ran: Some(ran),
                        completed: Some(completed),
                    },
                },
            }
        }
    });
    join_all(futures).await
}
