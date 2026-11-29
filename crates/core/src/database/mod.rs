//! Port of `packages/core/src/database/**` (drizzle + SQLite -> rusqlite).

pub mod migration;

use crate::error::Error;
use crate::session::schema::Message;
use opencode_protocol::groups::session::{Info, Location, Time};
use opencode_util::paths;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

#[derive(Debug)]
pub struct Database {
    pub path: std::path::PathBuf,
}

impl Database {
    /// Open (and migrate) the SQLite database, mirroring the TS database path.
    pub fn open(path: &Path) -> Result<Self, Error> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(path)?;
        migration::migrate(&connection)?;
        Ok(Self {
            path: path.to_path_buf(),
        })
    }

    pub fn default_path() -> std::path::PathBuf {
        paths::data_dir().join("opencode.db")
    }

    fn connection(&self) -> Result<Connection, Error> {
        Ok(Connection::open(&self.path)?)
    }

    pub fn save_session(&self, info: &Info) -> Result<(), Error> {
        let connection = self.connection()?;
        connection.execute(
            "INSERT INTO session (id, project_id, directory, title, version, created_at, updated_at, share, parent_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET title=excluded.title, updated_at=excluded.updated_at, share=excluded.share, parent_id=excluded.parent_id",
            params![
                info.id,
                info.project_id,
                info.directory(),
                info.title,
                info.version,
                info.created(),
                info.updated(),
                info.share.as_ref().map(|s| serde_json::to_string(s).unwrap_or_default()),
                info.parent_id,
            ],
        )?;
        Ok(())
    }

    pub fn list_sessions(&self) -> Result<Vec<Info>, Error> {
        let connection = self.connection()?;
        let mut statement = connection.prepare(
            "SELECT id, project_id, directory, title, version, created_at, updated_at, share, parent_id FROM session ORDER BY updated_at DESC",
        )?;
        let rows = statement.query_map([], |row| {
            let share: Option<String> = row.get(7)?;
            Ok(Info {
                id: row.get(0)?,
                project_id: row.get(1)?,
                location: Location { directory: row.get(2)? },
                title: row.get(3)?,
                version: row.get(4)?,
                time: Time {
                    idle: None,
                    created: row.get(5)?,
                    updated: row.get(6)?,
                    archiving: None,
                    compacting: None,
                },
                parent_id: row.get(8)?,
                cost: 0.0,
                tokens: Default::default(),
                outcome: None,
                title_fixed: None,
                revert: None,
                permission: None,
                share: share.and_then(|value| serde_json::from_str(&value).ok()),
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Error::from)
    }

    pub fn get_session(&self, id: &str) -> Result<Option<Info>, Error> {
        Ok(self.list_sessions()?.into_iter().find(|info| info.id == id))
    }

    pub fn delete_session(&self, id: &str) -> Result<bool, Error> {
        let connection = self.connection()?;
        connection.execute("DELETE FROM message WHERE session_id = ?1", params![id])?;
        let removed = connection.execute("DELETE FROM session WHERE id = ?1", params![id])?;
        Ok(removed > 0)
    }

    pub fn save_message(&self, session_id: &str, message: &Message) -> Result<(), Error> {
        let connection = self.connection()?;
        let role = match message {
            Message::User { .. } => "user",
            Message::Assistant { .. } => "assistant",
            Message::Idle { .. } => "idle",
        };
        connection.execute(
            "INSERT INTO message (id, session_id, role, data, created_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            params![
                message.id(),
                session_id,
                role,
                serde_json::to_string(message)?,
                opencode_util::now_ms(),
            ],
        )?;
        Ok(())
    }

    pub fn list_messages(&self, session_id: &str) -> Result<Vec<Message>, Error> {
        let connection = self.connection()?;
        let mut statement = connection.prepare(
            "SELECT data FROM message WHERE session_id = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map(params![session_id], |row| {
            let data: String = row.get(0)?;
            Ok(serde_json::from_str::<Message>(&data).ok())
        })?;
        Ok(rows.filter_map(|row| row.ok()).flatten().collect())
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Error::Database(error.to_string())
    }
}


impl Database {
    /// Generic typed entity storage used by artifact/automation/blob/job/machine/media/push/...
    pub fn put_entity(&self, kind: &str, id: &str, data: &serde_json::Value) -> Result<(), Error> {
        let connection = self.connection()?;
        connection.execute(
            "INSERT INTO entity (kind, id, data, created_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(kind, id) DO UPDATE SET data=excluded.data",
            params![kind, id, serde_json::to_string(data)?, opencode_util::now_ms()],
        )?;
        Ok(())
    }

    pub fn list_entities(&self, kind: &str) -> Result<Vec<serde_json::Value>, Error> {
        let connection = self.connection()?;
        let mut statement = connection.prepare(
            "SELECT data FROM entity WHERE kind = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map(params![kind], |row| {
            let data: String = row.get(0)?;
            Ok(serde_json::from_str::<serde_json::Value>(&data).ok())
        })?;
        Ok(rows.filter_map(|row| row.ok()).flatten().collect())
    }

    pub fn get_entity(&self, kind: &str, id: &str) -> Result<Option<serde_json::Value>, Error> {
        let connection = self.connection()?;
        let data: Option<String> = connection
            .query_row(
                "SELECT data FROM entity WHERE kind = ?1 AND id = ?2",
                params![kind, id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(data.and_then(|value| serde_json::from_str(&value).ok()))
    }

    pub fn delete_entity(&self, kind: &str, id: &str) -> Result<bool, Error> {
        let connection = self.connection()?;
        Ok(connection.execute(
            "DELETE FROM entity WHERE kind = ?1 AND id = ?2",
            params![kind, id],
        )? > 0)
    }
}
