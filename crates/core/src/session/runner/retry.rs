//! Port of `packages/core/src/session/runner/retry.ts`.

use opencode_ai::{provider::Event, Request};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::mpsc;

/// Optional hook used by the session runner to publish `session.retry.scheduled`.
pub type RetryHook = Arc<dyn Fn(u32, i64, Value) + Send + Sync>;

/// Stream with exponential backoff, then fall back to the offline provider.
pub async fn stream_with_retry(
    provider: Arc<dyn opencode_ai::Provider>,
    fallback: Arc<dyn opencode_ai::Provider>,
    request: &Request,
    tx: mpsc::Sender<Event>,
    attempts: usize,
    on_retry: Option<RetryHook>,
) -> Result<(), opencode_ai::Error> {
    let mut last_error: Option<opencode_ai::Error> = None;
    for attempt in 0..attempts.max(1) {
        if attempt > 0 {
            if let Some(hook) = &on_retry {
                let error = last_error
                    .as_ref()
                    .map(|error| json!({ "message": error.to_string() }))
                    .unwrap_or_else(|| json!({}));
                hook(
                    attempt as u32,
                    opencode_util::now_ms(),
                    error,
                );
            }
            tokio::time::sleep(std::time::Duration::from_millis(100 * attempt as u64)).await;
        }
        match provider.stream(request, tx.clone()).await {
            Ok(()) => return Ok(()),
            Err(error) => {
                last_error = Some(error);
                if attempt + 1 >= attempts.max(1) {
                    let error = last_error.take().unwrap();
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
