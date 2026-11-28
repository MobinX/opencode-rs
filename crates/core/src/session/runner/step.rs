//! Port of `packages/core/src/session/runner/step.ts` — parallel tool execution.

use crate::permission::Service as PermissionService;
use crate::session::schema::{Part, ToolState};
use futures_util::future::join_all;
use opencode_plugin_abi::Registry;
use serde_json::Value;

pub struct ToolOutcome {
    pub part: Part,
    pub output: String,
}

/// Execute independent tool calls concurrently, gated by permissions.
pub async fn execute_tools(
    calls: Vec<(String, String, String)>,
    registry: &Registry,
    permission: &PermissionService,
) -> Vec<ToolOutcome> {
    let futures = calls.into_iter().map(|(id, name, arguments)| {
        let registry = registry.clone();
        let permission = permission.clone();
        async move {
            let args: Value = serde_json::from_str(&arguments).unwrap_or(Value::Null);
            let approval = permission
                .authorize_async(&format!("tool:{name}"), &arguments)
                .await;
            if let Err(error) = &approval {
                return ToolOutcome {
                    output: format!("Error: {error}"),
                    part: Part::Tool {
                        id: opencode_util::uid("prt"),
                        call_id: id,
                        tool: name,
                        state: ToolState::Error {
                            input: args,
                            error: error.to_string(),
                        },
                    },
                };
            }
            let output = match registry.execute(&name, args.clone()).await {
                Ok(output) => output,
                Err(error) => format!("Error: {error}"),
            };
            let title = opencode_util::truncate(output.lines().next().unwrap_or_default(), 80);
            ToolOutcome {
                output: output.clone(),
                part: Part::Tool {
                    id: opencode_util::uid("prt"),
                    call_id: id,
                    tool: name,
                    state: ToolState::Completed {
                        input: args,
                        output,
                        title,
                        metadata: Value::Null,
                    },
                },
            }
        }
    });
    let results = join_all(futures).await;
    results
}
