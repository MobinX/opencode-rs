//! Port of `packages/cli/src/commands/handlers/debug/**`.
use crate::run::Options;
use opencode_core::Result;

pub async fn handler(options: &Options, subcommand: Option<&str>) -> Result<()> {
    match subcommand.unwrap_or("config") {
        "config" => println!("{}", serde_json::to_string_pretty(&options.config)?),
        "paths" => {
            println!("config: {}", opencode_util::paths::config_file().display());
            println!("data:   {}", opencode_util::paths::data_dir().display());
            println!("state:  {}", opencode_util::paths::state_dir().display());
        }
        "agents" => println!("build\nplan\ngeneral"),
        other => println!("debug {other}: unknown subcommand"),
    }
    Ok(())
}
