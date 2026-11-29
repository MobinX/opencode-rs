//! Port of `packages/core/src/session/session.ts`.

use super::schema::{Info, Message};
use crate::bus::Bus;
use crate::error::{Error, Result};
use crate::event;
use crate::session::message;
use crate::session::prompt;
use opencode_util::uid;
use opencode_config::Config;
use opencode_plugin_abi::Registry;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone)]
pub struct Session {
    pub info: Info,
    pub messages: Vec<Message>,
    pub bus: Bus,
    pub permission: crate::permission::Service,
}

impl Session {
    /// `Session.create(directory)` — mints a descending `ses_` id and a real
    /// sha1 project id.
    pub fn create(directory: &Path) -> Self {
        Self::create_with(directory, &Config::default(), false)
    }

    /// `Session.create` with the caller's loaded config and CLI auto-approve
    /// flag. TS passes both into the permission engine for every session.
    pub fn create_with(directory: &Path, config: &Config, auto: bool) -> Self {
        let now = opencode_util::now_ms();
        let bus = Bus::new();
        let mut permission = crate::permission::Service::new(config, auto);
        permission.bus = Some(bus.clone());
        Self {
            info: Info {
                id: uid("ses"),
                project_id: crate::project::resolve(directory),
                location: crate::session::schema::Location {
                    directory: directory.to_string_lossy().into_owned(),
                },
                cost: 0.0,
                tokens: Default::default(),
                outcome: None,
                parent_id: None,
                title: "New session".to_owned(),
                title_fixed: None,
                version: env!("CARGO_PKG_VERSION").to_owned(),
                revert: None,
                permission: None,
                time: opencode_protocol::groups::session::Time {
                    created: now as i64,
                    updated: now as i64,
                    idle: None,
                    archiving: None,
                    compacting: None,
                },
                share: None,
            },
            messages: Vec::new(),
            bus,
            permission,
        }
    }

    pub fn get(&self) -> &Info {
        &self.info
    }

    pub fn update_title(&mut self, title: impl Into<String>) {
        self.info.title = title.into();
        self.info.title_fixed = Some(true);
        self.info.touch(opencode_util::now_ms() as i64);
        self.bus.publish(event::session_renamed(
            &self.info.id,
            &self.info.title,
        ));
    }

    /// `Session.prompt(text)` — create the user message, then run the agent loop.
    pub async fn prompt(
        &mut self,
        text: &str,
        config: &Config,
        registry: &Registry,
        on_text: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    ) -> Result<Message> {
        self.prompt_with_agent("build", text, None, config, registry, on_text).await
    }

    /// `Session.prompt` with an explicit agent name (recorded on the assistant
    /// messages) and optional attachments recorded on the user message.
    pub async fn prompt_with_agent(
        &mut self,
        agent: &str,
        text: &str,
        files: Option<Vec<serde_json::Value>>,
        config: &Config,
        registry: &Registry,
        on_text: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    ) -> Result<Message> {
        if self.info.title == "New session" {
            let title: String = text.chars().take(48).collect();
            self.update_title(title);
        }
        let user_message = message::user_with_files(&self.info.id, text, files);
        self.messages.push(user_message);

        let result = prompt::prompt_as(self, config, registry, on_text, agent).await;
        self.info.touch(opencode_util::now_ms() as i64);
        match result {
            Ok(message) => Ok(message),
            Err(error) => {
                // Session.Error — surfaced to clients as a nullable error payload.
                self.bus.publish(event::session_error(Some(
                    serde_json::json!({ "name": "unknown", "data": { "message": error.to_string() } }),
                )));
                Err(error)
            }
        }
    }

    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// Persist this session and all its messages to SQLite.
    pub fn persist(&self, database: &crate::database::Database) -> Result<()> {
        database.save_session(&self.info)?;
        for message in &self.messages {
            database.save_message(&self.info.id, message)?;
        }
        Ok(())
    }

    /// Restore a session (with messages) from SQLite.
    pub fn restore(database: &crate::database::Database, id: &str) -> Result<Self> {
        Self::restore_with(database, id, &Config::default(), false)
    }

    /// Restore with the caller's config/auto flag so resumed sessions get the
    /// same permission rules as freshly created ones.
    pub fn restore_with(
        database: &crate::database::Database,
        id: &str,
        config: &Config,
        auto: bool,
    ) -> Result<Self> {
        let info = database
            .get_session(id)?
            .ok_or_else(|| Error::SessionNotFound(id.to_owned()))?;
        let bus = Bus::new();
        let mut permission = crate::permission::Service::new(config, auto);
        permission.bus = Some(bus.clone());
        Ok(Self {
            messages: database.list_messages(id)?,
            info,
            bus,
            permission,
        })
    }

    /// Continue the most recently updated session, or create a new one.
    pub fn open_or_create(directory: &Path, database: &crate::database::Database) -> Result<Self> {
        Self::open_or_create_with(directory, database, &Config::default(), false)
    }

    pub fn open_or_create_with(
        directory: &Path,
        database: &crate::database::Database,
        config: &Config,
        auto: bool,
    ) -> Result<Self> {
        match database.list_sessions()?.first() {
            Some(info) => Self::restore_with(database, &info.id, config, auto),
            None => Ok(Self::create_with(directory, config, auto)),
        }
    }

    pub fn find(id: &str, sessions: &[Session]) -> Result<Session> {
        sessions
            .iter()
            .find(|session| session.info.id == id)
            .cloned()
            .ok_or_else(|| Error::SessionNotFound(id.to_owned()))
    }
}
