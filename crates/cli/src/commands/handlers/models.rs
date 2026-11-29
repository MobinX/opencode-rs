//! Port of `packages/cli/src/commands/handlers/models.ts`.
//!
//! TS lists the server's model catalog sorted by `providerID/model`. We read
//! the same models.dev cache the server uses, refreshing it first when asked.

use crate::run::Options;
use opencode_core::Result;

pub async fn handler(options: &Options) -> Result<()> {
    let refresh = options.flags.get("refresh").map(String::as_str) == Some("true");
    let cached = if refresh {
        match opencode_ai::dynamic::refresh().await {
            Ok(updated) => updated,
            Err(error) => {
                eprintln!("refresh failed (showing cache): {error}");
                opencode_ai::dynamic::load_cached()
            }
        }
    } else {
        opencode_ai::dynamic::load_cached()
    };
    // The dynamic cache covers models.dev; the built-in catalog covers the
    // provider integrations shipped with the client (anthropic, openai, ...).
    let mut models = cached;
    models.extend(opencode_ai::model::catalog());
    let mut keys: Vec<String> = models
        .iter()
        .map(|model| format!("{}/{}", model.provider_id, model.id))
        .collect();
    keys.sort();
    keys.dedup();
    for key in keys {
        println!("{key}");
    }
    let _ = options;
    Ok(())
}
