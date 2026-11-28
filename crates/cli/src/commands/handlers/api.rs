//! Port of `packages/cli/src/commands/handlers/api.ts`.

use crate::run::Options;
use opencode_core::Result;
use serde_json::Value;

pub async fn handler(options: &Options, request: &[String], data: Option<&str>) -> Result<()> {
    if request.is_empty() {
        println!("usage: opencode api <method> <path>");
        return Ok(());
    }
    let (method, path) = if request.len() == 1 {
        ("GET".to_owned(), request[0].clone())
    } else {
        (request[0].to_uppercase(), request[1].clone())
    };
    let body: Option<Value> = data.and_then(|value| serde_json::from_str(value).ok());
    let client = opencode_protocol::Client::new(
        options
            .flags
            .get("server")
            .cloned()
            .unwrap_or_else(|| "http://127.0.0.1:4096".to_owned()),
    );
    match client.call(&method, &path, body).await {
        Ok(value) => println!("{}", serde_json::to_string_pretty(&value)?),
        Err(error) => println!("{error}"),
    }
    Ok(())
}
