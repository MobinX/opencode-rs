//! Port of `packages/cli/src/commands/handlers/session/**`.

use crate::run::Options;
use opencode_core::Result;

pub async fn handler(options: &Options, subcommand: Option<&str>, args: &[String]) -> Result<()> {
    match subcommand.unwrap_or("list") {
        "list" => {
            let client = protocol_client(options);
            match client.session_list().await {
                Ok(sessions) => {
                    for session in sessions {
                        println!("{}  {}", session.id, session.title);
                    }
                }
                Err(error) => println!("No server running ({error}); no local sessions found"),
            }
        }
        "export" => {
            let id = args.first().map(String::as_str).unwrap_or_default();
            let database = opencode_core::database::Database::open(&opencode_core::database::Database::default_path())?;
            let messages = database.list_messages(id)?;
            let path = std::path::Path::new("session.jsonl");
            let mut output = String::new();
            for message in messages {
                output.push_str(&serde_json::to_string(&message)?);
                output.push('\n');
            }
            tokio::fs::write(path, output).await?;
            println!("exported {id} to {}", path.display());
        }
        "import" => {
            let path = args.first().map(String::as_str).unwrap_or("session.jsonl");
            let text = tokio::fs::read_to_string(path).await?;
            let mut imported = 0;
            let database = opencode_core::database::Database::open(&opencode_core::database::Database::default_path())?;
            for line in text.lines() {
                if let Ok(message) = serde_json::from_str::<opencode_protocol::types::Message>(line) {
                    let session_id = match &message {
                        opencode_protocol::types::Message::User { session_id, .. } => session_id,
                        opencode_protocol::types::Message::Assistant { session_id, .. } => session_id,
                        opencode_protocol::types::Message::Idle { session_id, .. } => session_id,
                    };
                    if database.save_message(session_id, &message).is_ok() {
                        imported += 1;
                    }
                }
            }
            println!("imported {imported} messages");
        }
        other => println!("session {other}: unknown subcommand"),
    }
    Ok(())
}

fn protocol_client(options: &Options) -> opencode_protocol::Client {
    let url = options
        .flags
        .get("server")
        .cloned()
        .unwrap_or_else(|| "http://127.0.0.1:4096".to_owned());
    opencode_protocol::Client::new(url)
}
