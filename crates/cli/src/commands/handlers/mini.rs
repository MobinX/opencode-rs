//! Port of `packages/cli/src/commands/handlers/mini.ts`.
use crate::run::Options;
use opencode_core::session::Session;
use opencode_core::Result;
use opencode_tui::{App, Mode, TerminalSource};

pub async fn handler(options: &Options) -> Result<()> {
    let session = Session::create_with(&options.directory, &options.config, options.auto);
    let mut app = App::new(session, options.config.clone(), options.registry.clone());
    app.mode = Mode::Mini;
    app.run(TerminalSource).await?;
    Ok(())
}
