//! Port of `packages/cli/src/commands/handlers/default.ts` — starts the TUI.

use crate::run::run;
use opencode_core::Result;

pub async fn handler(options: &run::Options) -> Result<()> {
    run::interactive(options).await
}
