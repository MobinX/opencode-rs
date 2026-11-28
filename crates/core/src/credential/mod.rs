//! Port of `packages/core/src/credential/**`.

pub mod backend;

use crate::error::Error;
use opencode_util::paths;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credential {
    pub r#type: String,
    pub key: String,
    pub value: String,
}

#[derive(Clone)]
pub struct Service {
    pub path: PathBuf,
    pub entries: BTreeMap<String, Credential>,
    pub backends: Vec<std::sync::Arc<dyn backend::Backend>>,
}

impl Default for Service {
    fn default() -> Self {
        Self::new(&paths::data_dir().join("credential.json"))
    }
}

impl Service {
    pub fn new(path: &PathBuf) -> Self {
        let entries = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<BTreeMap<String, Credential>>(&text).ok())
            .unwrap_or_default();
        Self {
            path: path.clone(),
            entries,
            backends: vec![
                std::sync::Arc::new(backend::Memory::default()),
                std::sync::Arc::new(backend::Keychain),
                std::sync::Arc::new(backend::Env),
            ],
        }
    }

    pub fn get(&self, id: &str) -> Option<Credential> {
        self.entries.get(id).cloned()
    }

    pub fn list(&self) -> Vec<(String, Credential)> {
        self.entries
            .iter()
            .map(|(id, credential)| (id.clone(), credential.clone()))
            .collect()
    }

    pub fn set(&mut self, id: &str, credential: Credential) -> Result<(), Error> {
        self.entries.insert(id.to_owned(), credential);
        self.flush()
    }

    pub fn remove(&mut self, id: &str) -> Result<bool, Error> {
        let removed = self.entries.remove(id).is_some();
        self.flush()?;
        Ok(removed)
    }

    /// Environment fallback used by the provider layer.
    pub fn env(&self, id: &str) -> Option<String> {
        std::env::var(format!("{}_API_KEY", id.to_uppercase()))
            .ok()
            .filter(|value| !value.is_empty())
    }

    /// Chain of backends used by the OAuth flow and provider layer.
    pub fn chain(&self) -> backend::Chain {
        let mut backends: Vec<std::sync::Arc<dyn backend::Backend>> = self.backends.clone();
        backends.push(std::sync::Arc::new(backend::Chain::new(vec![
            std::sync::Arc::new(backend::Env),
        ])));
        backend::Chain::new(backends)
    }

    fn flush(&self) -> Result<(), Error> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp = self.path.with_extension("json.tmp");
        std::fs::write(&temp, serde_json::to_string_pretty(&self.entries)?)?;
        std::fs::rename(&temp, &self.path)?;
        Ok(())
    }
}
