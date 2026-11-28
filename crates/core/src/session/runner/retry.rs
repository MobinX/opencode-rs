//! Port of `packages/core/src/session/runner/retry.ts`.

use opencode_ai::{provider::Event, Request};
use std::sync::Arc;
use tokio::sync::mpsc;

/// Stream with exponential backoff, then fall back to the offline provider.
pub async fn stream_with_retry(
    provider: Arc<dyn opencode_ai::Provider>,
    fallback: Arc<dyn opencode_ai::Provider>,
    request: &Request,
    tx: mpsc::Sender<Event>,
    attempts: usize,
) -> Result<(), opencode_ai::Error> {
    for attempt in 0..attempts.max(1) {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(100 * attempt as u64)).await;
        }
        match provider.stream(request, tx.clone()).await {
            Ok(()) => return Ok(()),
            Err(error) => {
                if attempt + 1 >= attempts.max(1) {
                    if std::env::var("OPENCODE_NO_FALLBACK").map(|v| v == "1").unwrap_or(false) {
                        return Err(error);
                    }
                    return fallback.stream(request, tx).await;
                }
            }
        }
    }
    Ok(())
}
