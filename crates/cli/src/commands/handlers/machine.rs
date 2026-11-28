//! Port of `packages/cli/src/commands/handlers/machine/**`.
use crate::run::Options;
use opencode_core::Result;
use serde_json::{json, Value};
use std::path::PathBuf;

fn file() -> PathBuf {
    opencode_util::paths::data_dir().join("machine.json")
}

fn read() -> Vec<Value> {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub async fn handler(_options: &Options, subcommand: Option<&str>, args: &[String]) -> Result<()> {
    let mut machines = read();
    match subcommand.unwrap_or("list") {
        "list" => {
            for machine in &machines {
                println!("{}  {}", machine["id"], machine["name"]);
            }
        }
        "add" => {
            if let Some(name) = args.first() {
                machines.push(json!({ "id": opencode_util::uid("mach"), "name": name }));
                std::fs::write(file(), serde_json::to_string_pretty(&machines)?)?;
                println!("added {name}");
            }
        }
        "remove" => {
            if let Some(name) = args.first() {
                machines.retain(|machine| machine["name"] != *name);
                std::fs::write(file(), serde_json::to_string_pretty(&machines)?)?;
                println!("removed {name}");
            }
        }
        other => println!("machine {other}: unknown subcommand"),
    }
    Ok(())
}
