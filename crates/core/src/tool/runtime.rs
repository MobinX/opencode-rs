//! Port of `packages/core/src/tool/runtime.ts` (`Tool`, `Registry`).

use super::plugin::{
    artifact::Artifact, automation::Automation, cd::Cd, codemode_agents::CodemodeAgents,
    edit::Edit, file_diff::FileDiff, glob::Glob, grep::Grep, image_generate::ImageGenerate,
    machine::Machine, mcp_events::McpEvents, mcp_resource::McpResource, opencode::Opencode,
    patch::Patch, question::Question, read::Read, session_interrupt::SessionInterrupt,
    session_search::SessionSearch, shell::Shell, skill::Skill, subagent::SubagentTool,
    todo::Todo, video_generate::VideoGenerate, webfetch::Webfetch, websearch::Websearch,
    write::Write,
};
use opencode_plugin_abi::Registry;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Context {
    pub cwd: PathBuf,
    pub session_id: String,
    pub config: opencode_config::Config,
}

/// `createRegistry()` with the built-in tools, plus the Rust plugins loaded by the host.
pub async fn create_registry(_context: &Context) -> Registry {
    let mut registry = Registry::new();
    registry.register(std::sync::Arc::new(Shell));
    registry.register(std::sync::Arc::new(Read));
    registry.register(std::sync::Arc::new(Write));
    for tool in [
        std::sync::Arc::new(Edit) as std::sync::Arc<dyn opencode_plugin_abi::Tool>,
        std::sync::Arc::new(Patch),
        std::sync::Arc::new(Glob),
        std::sync::Arc::new(Grep),
        std::sync::Arc::new(Webfetch),
        std::sync::Arc::new(Websearch),
        std::sync::Arc::new(Question::default()),
        std::sync::Arc::new(Todo::default()),
        std::sync::Arc::new(Skill),
        std::sync::Arc::new(Cd),
        std::sync::Arc::new(FileDiff),
        std::sync::Arc::new(Machine),
        std::sync::Arc::new(SessionInterrupt),
        std::sync::Arc::new(SessionSearch),
        std::sync::Arc::new(ImageGenerate),
        std::sync::Arc::new(VideoGenerate),
        std::sync::Arc::new(Opencode),
        std::sync::Arc::new(Artifact),
        std::sync::Arc::new(Automation),
        std::sync::Arc::new(CodemodeAgents),
        std::sync::Arc::new(McpEvents),
        std::sync::Arc::new(McpResource),
    ] {
        registry.register(tool);
    }
    let mut sub_registry = Registry::new();
    sub_registry.register(std::sync::Arc::new(Shell));
    sub_registry.register(std::sync::Arc::new(Read));
    sub_registry.register(std::sync::Arc::new(Write));
    registry.register(std::sync::Arc::new(SubagentTool::new(
        _context.cwd.clone(),
        _context.config.clone(),
        sub_registry,
    )));

    // MCP servers configured in opencode.json become native Rust tools. TS
    // uses `mcp.servers.<name>`; older Rust configs used a flat `mcp.<name>`.
    let servers: Vec<(String, serde_json::Value)> = match _context.config.mcp.get("servers") {
        Some(value) => value
            .as_object()
            .map(|object| object.iter().map(|(key, value)| (key.clone(), value.clone())).collect())
            .unwrap_or_default(),
        None => _context
            .config
            .mcp
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    };
    for (name, config) in servers {
        // Remote servers use a URL and are handled by the MCP bridge's HTTP
        // transport when available; skip them instead of connecting to a
        // nonexistent stdio command.
        if config.get("type").and_then(serde_json::Value::as_str) == Some("remote") {
            continue;
        }
        let command = config
            .get("command")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&name)
            .to_owned();
        let args = config
            .get("args")
            .and_then(serde_json::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value.as_str().map(str::to_owned))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        match opencode_mcp::Client::connect(&command, &args).await {
            Ok(client) => match opencode_mcp::bridge::register_tools(client).await {
                Ok(tools) => {
                    for tool in tools {
                        registry.register(tool);
                    }
                }
                Err(error) => eprintln!("mcp {name} tools failed: {error}"),
            },
            Err(error) => eprintln!("mcp {name} connect failed: {error}"),
        }
    }
    registry
}
