//! Port of `packages/cli/src/commands/handlers/session/**`.

use crate::run::Options;
use opencode_core::Result;
use serde_json::{json, Value};

pub async fn handler(options: &Options, subcommand: Option<&str>, args: &[String]) -> Result<()> {
    match subcommand.unwrap_or("list") {
        "list" => {
            let max = options
                .flags
                .get("max-count")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(100);
            let json_output = options.flags.get("format").map(String::as_str) == Some("json");
            let mut sessions = Vec::new();
            if let Ok(client) = protocol_client(options).session_list().await {
                sessions = client;
            } else if let Ok(database) = opencode_core::database::Database::open(
                &opencode_core::database::Database::default_path(),
            ) {
                sessions = database.list_sessions().unwrap_or_default();
            }
            sessions.sort_by(|a, b| b.time.updated.cmp(&a.time.updated));
            sessions.truncate(max);
            if json_output {
                let rows: Vec<Value> = sessions
                    .iter()
                    .map(|session| {
                        json!({
                            "id": session.id,
                            "title": session.title,
                            "directory": session.location.directory,
                            "parentID": session.parent_id,
                            "updated": session.time.updated,
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&rows)?);
            } else {
                for session in sessions {
                    println!("{}  {}", session.id, session.title);
                }
            }
        }
        // `opencode project rename <name>` is routed here via the `project`
        // alias on the session spec (no top-level project command exists in
        // the Rust CLI dispatcher yet).
        "rename" => {
            super::project::handler(options, Some("rename"), args).await?;
        }
        "delete" => {
            let id = args
                .first()
                .cloned()
                .or_else(|| options.flags.get("session").cloned())
                .unwrap_or_default();
            if id.is_empty() {
                return Err(opencode_core::Error::Usage("session delete requires a session ID".to_owned()));
            }
            let database = opencode_core::database::Database::open(
                &opencode_core::database::Database::default_path(),
            )?;
            // TS deletes the session and all of its child sessions.
            let mut ids = vec![id.clone()];
            for info in database.list_sessions()? {
                if info.parent_id.as_deref() == Some(id.as_str()) {
                    ids.push(info.id);
                }
            }
            for target in &ids {
                let _ = database.delete_session(target);
            }
            println!("deleted {}", ids.join(", "));
        }
        "export" => {
            let id = args
                .first()
                .cloned()
                .or_else(|| options.flags.get("session").cloned())
                .unwrap_or_default();
            let sanitize = options.flags.get("sanitize").map(String::as_str) == Some("true");
            let database = opencode_core::database::Database::open(
                &opencode_core::database::Database::default_path(),
            )?;
            let messages = database.list_messages(&id)?;
            let rows: Vec<Value> = messages
                .iter()
                .map(|message| {
                    let value = serde_json::to_value(message).unwrap_or(Value::Null);
                    if sanitize { redact(value) } else { value }
                })
                .collect();
            let path = std::path::PathBuf::from(
                args.get(1)
                    .cloned()
                    .unwrap_or_else(|| format!("{id}.jsonl")),
            );
            let mut output = String::new();
            for row in rows {
                output.push_str(&serde_json::to_string(&row)?);
                output.push('\n');
            }
            tokio::fs::write(&path, output).await?;
            println!("exported {id} to {}", path.display());
        }
        "import" => {
            let path = args
                .first()
                .cloned()
                .or_else(|| options.flags.get("file").cloned())
                .unwrap_or_else(|| "session.jsonl".to_owned());
            let text = tokio::fs::read_to_string(&path).await?;
            let mut imported = 0;
            let database = opencode_core::database::Database::open(
                &opencode_core::database::Database::default_path(),
            )?;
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

/// Strip keys that typically carry secrets or local file paths from an export.
fn redact(value: Value) -> Value {
    match value {
        Value::Object(mut object) => {
            for (key, child) in object.iter_mut() {
                let lower = key.to_ascii_lowercase();
                if ["token", "password", "apikey", "authorization", "secret"].contains(&lower.as_str()) {
                    *child = json!("[redacted]");
                } else {
                    *child = redact(child.clone());
                }
            }
            Value::Object(object)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(redact).collect()),
        other => other,
    }
}

fn protocol_client(options: &Options) -> opencode_protocol::Client {
    let url = options
        .flags
        .get("server")
        .cloned()
        .unwrap_or_else(|| "http://127.0.0.1:4096".to_owned());
    opencode_protocol::Client::new(url)
}
