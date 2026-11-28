//! Port of `packages/cli/src/commands/handlers/plugin/**`.

use crate::run::Options;
use opencode_core::Result;

pub async fn handler(options: &Options, subcommand: Option<&str>) -> Result<()> {
    match subcommand.unwrap_or("list") {
        "list" => {
            println!("Built-in Rust plugins (native ABI only):");
            for id in options.host_ids.clone() {
                println!("  {id}");
            }
        }
        "add" | "remove" | "check" | "update" => {
            let sub = subcommand.unwrap_or("list");
            println!("plugin {sub}: native Rust plugins are compiled into the binary");
        }
        other => println!("plugin {other}: unknown subcommand"),
    }
    Ok(())
}
