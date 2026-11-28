//! Port of `packages/cli/src/commands/handlers/serve.ts`.

use crate::run::Options;
use opencode_core::Result;
use opencode_server::Server;

pub async fn handler(options: &Options) -> Result<()> {
    let mut config = options.config.clone();
    if options.flags.get("mock").map(String::as_str) == Some("true") {
        config.model = "mock/mock".to_owned();
    }
    let server = Server::new(config, options.registry.clone());
    let port = options
        .flags
        .get("port")
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(4096);
    server.listen(port).await?;
    Ok(())
}
