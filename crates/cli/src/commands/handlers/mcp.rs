//! Port of `packages/cli/src/commands/handlers/mcp/**`.

use crate::run::Options;
use opencode_core::Result;
use serde_json::{json, Value};
use std::path::PathBuf;

fn config_path(options: &Options, global: bool) -> PathBuf {
    if global || options.flags.get("global").map(String::as_str) == Some("true") {
        return opencode_util::paths::config_file();
    }
    [
        "opencode.json",
        "opencode.jsonc",
        ".opencode/opencode.json",
        ".opencode/opencode.jsonc",
    ]
    .iter()
    .map(|name| options.directory.join(name))
    .find(|path| path.is_file())
    .unwrap_or_else(|| options.directory.join("opencode.json"))
}

fn read_config(path: &PathBuf) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .map(|text| opencode_util::jsonc::strip_comments(&text))
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}))
}

/// TS stores servers under `mcp.servers`; older Rust configs used a flat map.
fn servers(config: &Value) -> Value {
    config
        .get("mcp")
        .and_then(|mcp| mcp.get("servers").or_else(|| Some(mcp)))
        .cloned()
        .unwrap_or_else(|| json!({}))
}

fn write_servers(path: &PathBuf, config: &Value, servers: &Value) -> Result<()> {
    let mut next = config.clone();
    if !next.is_object() {
        next = json!({});
    }
    let mcp = next
        .as_object_mut()
        .expect("object")
        .entry("mcp")
        .or_insert_with(|| json!({}));
    if !mcp.is_object() {
        *mcp = json!({});
    }
    // Preserve whichever shape the file already used.
    if mcp.get("servers").is_some() {
        mcp["servers"] = servers.clone();
    } else {
        *mcp = servers.clone();
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(&next)?)?;
    Ok(())
}

pub async fn handler(options: &Options, subcommand: Option<&str>, args: &[String]) -> Result<()> {
    let path = config_path(options, false);
    let config = read_config(&path);
    match subcommand.unwrap_or("list") {
        "list" => {
            let servers = servers(&config);
            for (name, value) in servers.as_object().map(|o| o.iter()).into_iter().flatten() {
                let kind = value.get("type").and_then(Value::as_str).unwrap_or("local");
                println!("{name}\t{kind}\t{value}");
            }
        }
        "add" => {
            let name = args.first().cloned().unwrap_or_default();
            let url = options.flags.get("url").cloned();
            let command = args.get(1..).unwrap_or_default().to_vec();
            let server = if let Some(url) = url {
                json!({"type": "remote", "url": url})
            } else {
                json!({"type": "local", "command": command})
            };
            let mut map = servers(&config);
            map.as_object_mut()
                .expect("server map")
                .insert(name.clone(), server);
            write_servers(&path, &config, &map)?;
            println!("MCP server \"{name}\" added to {}", path.display());
        }
        "remove" => {
            let name = args.first().cloned().unwrap_or_default();
            let mut map = servers(&config);
            map.as_object_mut().expect("server map").remove(&name);
            write_servers(&path, &config, &map)?;
            println!("removed {name}");
        }
        other => println!("mcp {other}: unknown subcommand"),
    }
    Ok(())
}
