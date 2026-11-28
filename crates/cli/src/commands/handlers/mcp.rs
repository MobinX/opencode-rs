//! Port of `packages/cli/src/commands/handlers/mcp/**`.
use crate::run::Options;
use opencode_core::Result;
use serde_json::{json, Value};
use std::path::PathBuf;

fn config_path() -> PathBuf {
    opencode_util::paths::config_file()
}

fn read_config() -> Value {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}))
}

pub async fn handler(_options: &Options, subcommand: Option<&str>, args: &[String]) -> Result<()> {
    let mut config = read_config();
    match subcommand.unwrap_or("list") {
        "list" => {
            let servers = config.get("mcp").cloned().unwrap_or_else(|| json!({}));
            for (name, value) in servers.as_object().map(|o| o.iter()).into_iter().flatten() {
                println!("{:<20} {}", name, value);
            }
        }
        "add" => {
            if let Some(name) = args.first() {
                let command = args.get(1).map(String::as_str).unwrap_or("node");
                config["mcp"][name] = json!({ "command": command, "args": args.iter().skip(2).collect::<Vec<_>>() });
                std::fs::write(config_path(), serde_json::to_string_pretty(&config)?)?;
                println!("added {name}");
            }
        }
        "remove" => {
            if let Some(name) = args.first() {
                config["mcp"].as_object_mut().map(|object| object.remove(name));
                std::fs::write(config_path(), serde_json::to_string_pretty(&config)?)?;
                println!("removed {name}");
            }
        }
        other => println!("mcp {other}: unknown subcommand"),
    }
    Ok(())
}
