//! Port of `packages/core/src/session/agent.ts` (subagent sessions).

use super::Session;
use crate::error::Result;
use opencode_config::Config;
use opencode_plugin_abi::Registry;
use std::path::Path;

#[derive(Clone)]
pub struct Subagent {
    pub config: Config,
    pub registry: Registry,
    pub directory: std::path::PathBuf,
    /// Inherited from the parent session's CLI auto-approve flag.
    pub auto: bool,
}

impl Subagent {
    pub fn new(directory: &Path, config: Config, registry: Registry) -> Self {
        Self {
            config,
            registry,
            directory: directory.to_path_buf(),
            auto: false,
        }
    }

    pub fn with_auto(mut self, auto: bool) -> Self {
        self.auto = auto;
        self
    }

    /// `Subagent.run(prompt)` — a nested session with the same tools.
    pub async fn run(&self, prompt: &str) -> Result<Report> {
        let mut session = Session::create_with(&self.directory, &self.config, self.auto);
        session.update_title(format!("subagent: {}", prompt.chars().take(32).collect::<String>()));
        let message = session.prompt(prompt, &self.config, &self.registry, None).await?;
        Ok(Report {
            id: session.info.id.clone(),
            session_id: session.info.id,
            prompt: prompt.to_owned(),
            answer: message.text(),
        })
    }
}


#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub id: String,
    pub session_id: String,
    pub prompt: String,
    pub answer: String,
}
