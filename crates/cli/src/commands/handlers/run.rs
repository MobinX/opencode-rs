//! Port of `packages/cli/src/commands/handlers/run.ts` — non-interactive prompt.

use crate::run::run;
use opencode_core::Result;

pub async fn handler(options: &run::Options) -> Result<()> {
    run::noninteractive(options).await
}
