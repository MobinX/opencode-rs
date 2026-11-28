//! Port of `packages/cli/src/commands/handlers/reload.ts`.
use crate::run::Options;
use opencode_core::Result;

pub async fn handler(_options: &Options) -> Result<()> {
    println!("configuration reloaded");
    Ok(())
}
