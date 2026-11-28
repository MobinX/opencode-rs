//! Credential backends, mirroring `packages/core/src/credential/**`.

use super::Credential;
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

pub trait Backend: Send + Sync {
    fn get(&self, id: &str) -> Option<Credential>;
    fn set(&self, id: &str, credential: &Credential) -> std::io::Result<()>;
    fn remove(&self, id: &str) -> std::io::Result<bool>;
    fn list(&self) -> Vec<(String, Credential)>;
}

/// Environment variables: `<ID>_API_KEY`, `<ID>_BASE_URL`, `<ID>_TOKEN`.
#[derive(Default)]
pub struct Env;

impl Backend for Env {
    fn get(&self, id: &str) -> Option<Credential> {
        let key = std::env::var(format!("{}_API_KEY", id.to_uppercase()))
            .or_else(|_| std::env::var(format!("{}_TOKEN", id.to_uppercase())))
            .ok()
            .filter(|value| !value.is_empty())?;
        let mut credential = Credential {
            r#type: "api".to_owned(),
            key: "apiKey".to_owned(),
            value: key,
        };
        if let Ok(base) = std::env::var(format!("{}_BASE_URL", id.to_uppercase())) {
            credential.key = format!("apiKey:{base}");
        }
        Some(credential)
    }

    fn set(&self, _id: &str, _credential: &Credential) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "environment credentials are read-only",
        ))
    }

    fn remove(&self, _id: &str) -> std::io::Result<bool> {
        Ok(false)
    }

    fn list(&self) -> Vec<(String, Credential)> {
        Vec::new()
    }
}

/// In-memory backend used for OAuth tokens during a session.
#[derive(Default)]
pub struct Memory {
    entries: Arc<RwLock<BTreeMap<String, Credential>>>,
}

impl Backend for Memory {
    fn get(&self, id: &str) -> Option<Credential> {
        self.entries.read().expect("memory lock poisoned").get(id).cloned()
    }

    fn set(&self, id: &str, credential: &Credential) -> std::io::Result<()> {
        self.entries
            .write()
            .expect("memory lock poisoned")
            .insert(id.to_owned(), credential.clone());
        Ok(())
    }

    fn remove(&self, id: &str) -> std::io::Result<bool> {
        Ok(self
            .entries
            .write()
            .expect("memory lock poisoned")
            .remove(id)
            .is_some())
    }

    fn list(&self) -> Vec<(String, Credential)> {
        self.entries
            .read()
            .expect("memory lock poisoned")
            .iter()
            .map(|(id, credential)| (id.clone(), credential.clone()))
            .collect()
    }
}

/// Reads through each backend in order, writes to the first writable one.
pub struct Chain {
    pub backends: Vec<Arc<dyn Backend>>,
}

impl Chain {
    pub fn new(backends: Vec<Arc<dyn Backend>>) -> Self {
        Self { backends }
    }
}

impl Backend for Chain {
    fn get(&self, id: &str) -> Option<Credential> {
        self.backends.iter().find_map(|backend| backend.get(id))
    }

    fn set(&self, id: &str, credential: &Credential) -> std::io::Result<()> {
        for backend in &self.backends {
            if backend.set(id, credential).is_ok() {
                return Ok(());
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "no writable credential backend",
        ))
    }

    fn remove(&self, id: &str) -> std::io::Result<bool> {
        let mut removed = false;
        for backend in &self.backends {
            removed |= backend.remove(id).unwrap_or(false);
        }
        Ok(removed)
    }

    fn list(&self) -> Vec<(String, Credential)> {
        let mut seen = BTreeMap::new();
        for backend in &self.backends {
            for (id, credential) in backend.list() {
                seen.entry(id).or_insert(credential);
            }
        }
        seen.into_iter().collect()
    }
}


/// OS keychain backend (available when the platform keyring is accessible).
pub struct Keychain;

impl Backend for Keychain {
    fn get(&self, id: &str) -> Option<Credential> {
        let entry = keyring::Entry::new("opencode", id).ok()?;
        let value = entry.get_password().ok()?;
        Some(Credential {
            r#type: "keychain".to_owned(),
            key: "apiKey".to_owned(),
            value,
        })
    }

    fn set(&self, id: &str, credential: &Credential) -> std::io::Result<()> {
        let entry = keyring::Entry::new("opencode", id)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error.to_string()))?;
        entry
            .set_password(&credential.value)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error.to_string()))
    }

    fn remove(&self, id: &str) -> std::io::Result<bool> {
        let entry = keyring::Entry::new("opencode", id)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error.to_string()))?;
        entry
            .delete_credential()
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error.to_string()))?;
        Ok(true)
    }

    fn list(&self) -> Vec<(String, Credential)> {
        Vec::new() // keyrings do not enumerate entries portably
    }
}
