//! Port of `packages/cli/src/commands/handlers/uninstall.ts`.
use crate::run::Options;
use opencode_core::Result;

pub async fn handler(options: &Options, subcommand: Option<&str>) -> Result<()> {
    let dry_run = options.flags.get("dry-run").map(String::as_str) != Some("true");
    let force = options.flags.get("force").map(String::as_str) == Some("true");
    let paths = [
        opencode_util::paths::config_dir(),
        opencode_util::paths::data_dir(),
        opencode_util::paths::state_dir(),
    ];
    for path in &paths {
        println!("{} {}", if dry_run { "would remove" } else { "removing" }, path.display());
        if !dry_run || force {
            let _ = std::fs::remove_dir_all(path);
        }
    }
    if subcommand.is_some() {
        println!("note: subcommand ignored");
    }
    Ok(())
}
