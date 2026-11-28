//! Port of `packages/core/src/session/session.ts`.

use super::schema::{Info, Message};
use crate::bus::Bus;
use crate::error::{Error, Result};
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
    /// `Session.create(directory)`.
    pub fn create(directory: &Path) -> Self {
        let now = opencode_util::now_ms();
        let bus = Bus::new();
        let mut permission = crate::permission::Service::new(&Config::default(), false);
        permission.bus = Some(bus.clone());
        Self {
            info: Info {
                id: uid("ses"),
                project_id: uid("prj"),
                directory: directory.to_string_lossy().into_owned(),
                title: "New session".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                created_at: now,
                updated_at: now,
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
        self.info.updated_at = opencode_util::now_ms();
        self.bus.publish(crate::event::Event::SessionUpdated {
            session_id: self.info.id.clone(),
        });
    }

    /// `Session.prompt(text)` — the agent loop.
    pub async fn prompt(
        &mut self,
        text: &str,
        config: &Config,
        registry: &Registry,
        on_text: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    ) -> Result<Message> {
        if self.info.title == "New session" {
            let title: String = text.chars().take(48).collect();
            self.update_title(title);
        }
        let user_message = message::user(&self.info.id, text);
        self.messages.push(user_message);
        self.bus.publish(crate::event::Event::MessageUpdated {
            session_id: self.info.id.clone(),
            message_id: self.messages.last().unwrap().id().to_owned(),
        });
        let message = prompt::prompt(self, config, registry, on_text).await?;
        self.info.updated_at = opencode_util::now_ms();
        Ok(message)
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
        let info = database
            .get_session(id)?
            .ok_or_else(|| Error::SessionNotFound(id.to_owned()))?;
        Ok(Self {
            messages: database.list_messages(id)?,
            info,
            bus: Bus::new(),
            permission: crate::permission::Service::new(&Config::default(), false),
        })
    }

    /// Continue the most recently updated session, or create a new one.
    pub fn open_or_create(directory: &Path, database: &crate::database::Database) -> Result<Self> {
        match database.list_sessions()?.first() {
            Some(info) => Self::restore(database, &info.id),
            None => Ok(Self::create(directory)),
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
