//! Port of `packages/cli/src/commands/handlers/upgrade.ts`.
use crate::run::Options;
use opencode_core::Result;

pub async fn handler(_options: &Options) -> Result<()> {
    let client = opencode_fetch::Client::new();
    let response = client
        .get("https://api.github.com/repos/anomalyco/opencode/releases/latest")
        .header("User-Agent", "opencode-rust")
        .send()
        .await;
    match response {
        Ok(response) => {
            let value: serde_json::Value = response.json().await.map_err(|error| opencode_core::Error::Database(error.to_string()))?;
            println!("latest: {}", value["tag_name"].as_str().unwrap_or("unknown"));
            println!("download: {}", value["html_url"].as_str().unwrap_or(""));
        }
        Err(error) => println!("upgrade check failed: {error}"),
    }
    Ok(())
}
