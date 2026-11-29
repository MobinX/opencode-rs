//! Port of `packages/cli/src/acp/**` — Agent Client Protocol agent in Rust.

use opencode_config::Config;
use opencode_plugin_abi::Registry;

pub mod agent;
pub mod protocol;

pub use agent::Agent;


/// Serve ACP over stdio (JSON-RPC one message per line).
pub async fn run_stdio(config: Config, registry: Registry) -> std::io::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let mut agent = Agent::new(config, registry);
    let stdin = tokio::io::stdin();
    let mut reader = BufReader::new(stdin);
    let mut stdout = tokio::io::stdout();
    let mut line = String::new();
    while reader.read_line(&mut line).await? > 0 {
        let Ok(request) = serde_json::from_str::<protocol::Request>(&line) else {
            // ACP sends `session/cancel` as a notification (no id). It must
            // still reach the agent; TS never replies to notifications.
            if let Some(notification) = protocol::parse_notification(&line) {
                agent.notify(&notification).await;
            }
            line.clear();
            continue;
        };
        let response = agent.handle(&request).await;
        let mut output = String::new();
        // TS writes each `session/update` as it arrives, before the prompt
        // response. Clients that stop rendering on the response need this order.
        for notification in agent.notifications.drain(..) {
            output.push_str(&serde_json::to_string(&notification).unwrap_or_default());
            output.push('\n');
        }
        output.push_str(&serde_json::to_string(&response).unwrap_or_default());
        output.push('\n');
        stdout.write_all(output.as_bytes()).await?;
        stdout.flush().await?;
        line.clear();
    }
    Ok(())
}
