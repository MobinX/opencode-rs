//! Retry wrapper (`packages/ai/src/retry.ts`).

use super::{Event, Provider};
use crate::error::Error;
use crate::model::Request;
use async_trait::async_trait;
use std::sync::Arc;
use tokio::sync::mpsc;

pub struct Retry {
    inner: Arc<dyn Provider>,
    attempts: usize,
}

impl Retry {
    pub fn new(inner: Arc<dyn Provider>, attempts: usize) -> Arc<dyn Provider> {
        Arc::new(Self {
            inner,
            attempts: attempts.max(1),
        })
    }
}

#[async_trait]
impl Provider for Retry {
    fn id(&self) -> &str {
        self.inner.id()
    }

    async fn stream(&self, request: &Request, tx: mpsc::Sender<Event>) -> Result<(), Error> {
        let mut last = None;
        for attempt in 0..self.attempts {
            if attempt > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(100 * attempt as u64)).await;
            }
            match self.inner.stream(request, tx.clone()).await {
                Ok(()) => return Ok(()),
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| Error::Provider("retry failed".to_owned())))
    }
}
