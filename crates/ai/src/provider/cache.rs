//! Response cache for provider streams (`packages/ai/src/cache.ts`).

use super::{Event, Provider};
use crate::error::Error;
use crate::model::Request;
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tokio::sync::mpsc;

#[derive(Clone, Debug, Default)]
pub struct Cache {
    entries: Arc<RwLock<HashMap<String, Vec<Event>>>>,
}

impl Cache {
    pub fn get(&self, key: &str) -> Option<Vec<Event>> {
        self.entries.read().expect("cache lock poisoned").get(key).cloned()
    }

    pub fn put(&self, key: &str, events: Vec<Event>) {
        self.entries
            .write()
            .expect("cache lock poisoned")
            .insert(key.to_owned(), events);
    }
}

pub struct Cached {
    inner: Arc<dyn Provider>,
    cache: Cache,
}

impl Cached {
    pub fn new(inner: Arc<dyn Provider>, cache: Cache) -> Self {
        Self { inner, cache }
    }
}

#[async_trait]
impl Provider for Cached {
    fn id(&self) -> &str {
        self.inner.id()
    }

    async fn stream(&self, request: &Request, tx: mpsc::Sender<Event>) -> Result<(), Error> {
        let key = serde_json::to_string(&(self.id(), &request.model, &request.messages))?;
        if let Some(events) = self.cache.get(&key) {
            for event in events {
                let _ = tx.send(event).await;
            }
            return Ok(());
        }
        let (inner_tx, mut inner_rx) = mpsc::channel(256);
        self.inner.stream(request, inner_tx).await?;
        let mut collected = Vec::new();
        while let Some(event) = inner_rx.recv().await {
            collected.push(event.clone());
            let _ = tx.send(event).await;
        }
        self.cache.put(&key, collected);
        Ok(())
    }
}
