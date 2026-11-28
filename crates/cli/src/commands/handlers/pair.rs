//! Port of `packages/cli/src/commands/handlers/pair.ts`.
use crate::run::Options;
use opencode_core::Result;

pub async fn handler(options: &Options) -> Result<()> {
    let code = opencode_util::uid("pair").to_uppercase();
    println!("pairing code: {code}");
    println!("server: {}", options.flags.get("server").map(String::as_str).unwrap_or("http://127.0.0.1:4096"));
    Ok(())
}
