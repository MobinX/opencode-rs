//! Read-only importer for TypeScript opencode's SQLite database.
//! Maps `session_v2`, `session_message` and `session_part` into the Rust store.

use opencode_core::database::Database;
use opencode_protocol::groups::session::{Info, Location, Share, Time};
use opencode_protocol::types::{Message, Model, MsgTime, Part, StructuredError, TokenUsage, ToolContent, ToolState, ToolTime};
use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Io: {0}")]
    Io(#[from] std::io::Error),
    #[error("Sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Core: {0}")]
    Core(#[from] opencode_core::Error),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub sessions: usize,
    pub messages: usize,
    pub parts: usize,
    pub skipped: usize,
}

/// Open the TS database read-only and import sessions/messages into `destination`.
pub fn import(source: &Path, destination: &Path) -> Result<Report, Error> {
    let source_db = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let destination_db = Database::open(destination)?;
    let mut report = Report::default();

    let mut sessions = source_db.prepare(
        "SELECT id, project_id, directory, slug, title, version, share_url, time_created, time_updated
         FROM session_v2 ORDER BY time_created",
    )?;
    let session_rows: Vec<(String, String, String, String, Option<String>, String, Option<String>, i64, i64)> = sessions
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
            ))
        })?
        .filter_map(Result::ok)
        .collect();

    for (id, project_id, directory, slug, title, version, share_url, created, updated) in session_rows {
        let info = Info {
            id: id.clone(),
            project_id,
            location: Location { directory },
            title: title.unwrap_or(slug),
            version,
            time: Time {
                created,
                updated,
                idle: None,
                archiving: None,
                compacting: None,
            },
            parent_id: None,
            cost: 0.0,
            tokens: TokenUsage::default(),
            outcome: None,
            title_fixed: None,
            revert: None,
            permission: None,
            share: share_url.map(|url| Share { url }),
        };
        destination_db.save_session(&info)?;
        report.sessions += 1;

        let mut messages = source_db.prepare(
            "SELECT id, type, seq, data, time_created FROM session_message
             WHERE session_id = ?1 ORDER BY seq",
        )?;
        let message_rows: Vec<(String, String, i64, String, i64)> = messages
            .query_map(params![id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?))
            })?
            .filter_map(Result::ok)
            .collect();

        for (message_id, message_type, _seq, data, created) in message_rows {
            let data: Value = serde_json::from_str(&data)?;
            let parts = read_parts(&source_db, &id, &message_id, &data, &mut report)?;
            let message = match message_type.as_str() {
                "user" | "synthetic" | "system" => Message::User {
                    id: message_id,
                    session_id: id.clone(),
                    time: MsgTime { created, ..MsgTime::default() },
                    text: parts
                        .iter()
                        .filter_map(|part| match part {
                            Part::Text { text, .. } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join(""),
                    files: None,
                    agents: None,
                    skills: None,
                    metadata: Some(data.clone()),
                },
                "assistant" => Message::Assistant {
                    id: message_id,
                    session_id: id.clone(),
                    time: MsgTime { created, ..MsgTime::default() },
                    agent: data.get("agent").and_then(Value::as_str).unwrap_or("build").to_owned(),
                    model: parse_model(data.get("model")),
                    tokens: TokenUsage::default(),
                    cost: data.get("cost").and_then(Value::as_f64).unwrap_or(0.0),
                    error: None,
                    snapshot: None,
                    finish: None,
                    raw_finish: None,
                    retry: None,
                    parts,
                },
                _ => {
                    report.skipped += 1;
                    continue;
                }
            };
            destination_db.save_message(&id, &message)?;
            report.messages += 1;
        }
    }
    Ok(report)
}

fn parse_model(value: Option<&Value>) -> Model {
    let provider_id = value
        .and_then(|value| value.get("providerID"))
        .and_then(Value::as_str)
        .unwrap_or("anthropic")
        .to_owned();
    let model_id = value
        .and_then(|value| value.get("modelID"))
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_owned();
    Model { provider_id, model_id }
}

fn read_parts(
    source: &Connection,
    session_id: &str,
    message_id: &str,
    data: &Value,
    report: &mut Report,
) -> Result<Vec<Part>, Error> {
    let mut statement = source.prepare(
        "SELECT ordinal, type, call_id, data FROM session_part
         WHERE session_id = ?1 AND message_id = ?2 ORDER BY ordinal",
    )?;
    let rows: Vec<(i64, String, Option<String>, String)> = statement
        .query_map(params![session_id, message_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .filter_map(Result::ok)
        .collect();

    let mut parts = Vec::new();
    for (ordinal, kind, call_id, raw) in rows {
        let part: Value = serde_json::from_str(&raw)?;
        let id = format!("prt_{message_id}_{ordinal}");
        let part = match kind.as_str() {
            "text" => Part::Text {
                id,
                text: part.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
            },
            "reasoning" => Part::Reasoning {
                id,
                text: part.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
                time: None,
            },
            "tool" => Part::Tool {
                id,
                call_id: call_id.unwrap_or_default(),
                tool: part.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
                executed: true,
                state: parse_tool_state(part.get("state")),
                time: ToolTime::default(),
            },
            _ => {
                report.skipped += 1;
                continue;
            }
        };
        parts.push(part);
        report.parts += 1;
    }
    if parts.is_empty() {
        if let Some(text) = data.get("text").and_then(Value::as_str) {
            parts.push(Part::Text {
                id: format!("prt_{message_id}_0"),
                text: text.to_owned(),
            });
        } else if let Some(content) = data.get("content").and_then(Value::as_array) {
            for (index, item) in content.iter().enumerate() {
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    parts.push(Part::Text {
                        id: format!("prt_{message_id}_{index}"),
                        text: text.to_owned(),
                    });
                }
            }
        }
    }
    Ok(parts)
}

fn parse_tool_state(state: Option<&Value>) -> ToolState {
    let Some(state) = state else {
        return ToolState::Pending { input: Value::Null };
    };
    let input = state.get("input").cloned().unwrap_or(Value::Null);
    match state.get("status").and_then(Value::as_str).unwrap_or_default() {
        "completed" => ToolState::Completed {
            input,
            content: state
                .get("content")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.get("text").and_then(Value::as_str))
                        .map(|text| ToolContent { kind: "text".to_owned(), text: text.to_owned() })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
            metadata: state.get("metadata").cloned().unwrap_or(Value::Null),
        },
        "error" => ToolState::Error {
            input,
            error: StructuredError {
                kind: "tool.execution".to_owned(),
                message: state
                    .get("error")
                    .and_then(|error| error.get("message").or_else(|| error.get("name")))
                    .and_then(Value::as_str)
                    .unwrap_or("tool error")
                    .to_owned(),
            },
            content: None,
        },
        "running" | "streaming" => ToolState::Running {
            input,
            metadata: Value::Null,
        },
        _ => ToolState::Pending { input },
    }
}

/// Resolve the TS database path using the same channel rules as the TS CLI.
pub fn ts_database_path(data: &Path, channel: &str) -> std::path::PathBuf {
    let filename = match channel {
        "latest" | "dev" | "beta" | "next" | "prod" => "opencode.db".to_owned(),
        other if other.is_empty() => "opencode.db".to_owned(),
        other => format!("opencode-{}.db", other.replace(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_' && c != '-', "-")),
    };
    data.join(filename)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn channel_names_follow_ts_rules() {
        let dir = Path::new("/tmp/data");
        assert_eq!(ts_database_path(dir, "latest"), dir.join("opencode.db"));
        assert_eq!(ts_database_path(dir, "dev"), dir.join("opencode.db"));
        assert_eq!(ts_database_path(dir, "beta"), dir.join("opencode.db"));
        assert_eq!(ts_database_path(dir, "pr/foo"), dir.join("opencode-pr-foo.db"));
    }

    #[test]
    fn maps_tool_states() {
        assert!(matches!(parse_tool_state(None), ToolState::Pending { .. }));
        let completed = serde_json::json!({
            "status": "completed",
            "input": { "command": "ls" },
            "content": [{ "type": "text", "text": "a.txt" }],
        });
        match parse_tool_state(Some(&completed)) {
            ToolState::Completed { content, .. } => assert_eq!(content[0].text, "a.txt"),
            other => panic!("unexpected {other:?}"),
        }
        let failed = serde_json::json!({ "status": "error", "error": { "message": "boom" } });
        match parse_tool_state(Some(&failed)) {
            ToolState::Error { error, .. } => assert_eq!(error.message, "boom"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn imports_a_ts_shaped_database() {
        let dir = std::env::temp_dir().join(format!("opencode-import-{}", opencode_util::uid("t")));
        std::fs::create_dir_all(&dir).unwrap();
        let source_path = dir.join("opencode.db");
        let destination_path = dir.join("rust.db");
        let source = Connection::open(&source_path).unwrap();
        source.execute_batch(
            "CREATE TABLE session_v2 (id TEXT PRIMARY KEY, project_id TEXT, directory TEXT, slug TEXT, title TEXT, version TEXT, share_url TEXT, time_created INTEGER, time_updated INTEGER);
             CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT, type TEXT, seq INTEGER, data TEXT, time_created INTEGER);
             CREATE TABLE session_part (message_id TEXT, session_id TEXT, ordinal INTEGER, type TEXT, call_id TEXT, data TEXT);",
        ).unwrap();
        source.execute(
            "INSERT INTO session_v2 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params!["ses_ts_1", "prj_ts_1", "/tmp", "my-slug", "My Session", "2.4.1", Option::<String>::None, 1000i64, 2000i64],
        ).unwrap();
        source.execute(
            "INSERT INTO session_message VALUES (?1,?2,?3,?4,?5,?6)",
            params!["msg_ts_1", "ses_ts_1", "user", 0i64, r#"{"id":"msg_ts_1","type":"user","text":"hello"}"#, 1001i64],
        ).unwrap();
        source.execute(
            "INSERT INTO session_message VALUES (?1,?2,?3,?4,?5,?6)",
            params!["msg_ts_2", "ses_ts_1", "assistant", 1i64, r#"{"id":"msg_ts_2","type":"assistant","model":{"providerID":"anthropic","modelID":"claude-sonnet-4-5"}}"#, 1002i64],
        ).unwrap();
        source.execute(
            "INSERT INTO session_part VALUES (?1,?2,?3,?4,?5,?6)",
            params!["msg_ts_1", "ses_ts_1", 0i64, "text", Option::<String>::None, r#"{"type":"text","text":"hello"}"#],
        ).unwrap();
        source.execute(
            "INSERT INTO session_part VALUES (?1,?2,?3,?4,?5,?6)",
            params!["msg_ts_2", "ses_ts_1", 0i64, "text", Option::<String>::None, r#"{"type":"text","text":"hi back"}"#],
        ).unwrap();
        drop(source);

        let report = import(&source_path, &destination_path).unwrap();
        assert_eq!(report.sessions, 1);
        assert_eq!(report.messages, 2);
        assert_eq!(report.parts, 2);
        let destination = Database::open(&destination_path).unwrap();
        let sessions = destination.list_sessions().unwrap();
        assert_eq!(sessions[0].id, "ses_ts_1");
        assert_eq!(sessions[0].title, "My Session");
        let messages = destination.list_messages("ses_ts_1").unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].text(), "hello");
        assert_eq!(messages[1].text(), "hi back");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
