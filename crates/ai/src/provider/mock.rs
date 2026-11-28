//! Offline provider used by tests and by `--mock` for a no-key smoke test.

use super::{Event, Provider};
use crate::error::Error;
use crate::model::Request;
use async_trait::async_trait;
use tokio::sync::mpsc;

pub struct Mock;

impl Mock {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Provider for Mock {
    fn id(&self) -> &str {
        "mock"
    }

    async fn stream(&self, request: &Request, tx: mpsc::Sender<Event>) -> Result<(), Error> {
        let text = format!("mock: {}", request.messages.last().map(|m| m.content.as_str()).unwrap_or(""));
        for chunk in text.as_bytes().chunks(6) {
            let _ = tx.try_send(Event::TextDelta(String::from_utf8_lossy(chunk).into_owned()));
        }
        let _ = tx.try_send(Event::Finish { reason: "stop".to_owned() });
        Ok(())
    }
}
