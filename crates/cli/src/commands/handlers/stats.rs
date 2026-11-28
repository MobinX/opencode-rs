//! Port of `packages/cli/src/commands/handlers/stats.ts`.
use crate::run::Options;
use opencode_core::Result;

pub async fn handler(_options: &Options) -> Result<()> {
    let database = opencode_core::database::Database::open(&opencode_core::database::Database::default_path())?;
    let sessions = database.list_sessions()?;
    let messages: usize = sessions
        .iter()
        .map(|session| database.list_messages(&session.id).map(|messages| messages.len()).unwrap_or(0))
        .sum();
    println!("sessions: {}", sessions.len());
    println!("messages: {messages}");
    println!("tools:    {}", opencode_plugin::load_builtins().registry().names().len());
    Ok(())
}
