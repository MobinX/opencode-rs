//! Port of `packages/server/src/handlers/event.ts` and `event-feed.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

/// The first event of every stream must be `server.connected` with the stream
/// uuid in its `data` (see the TS event feed).
pub fn connected() -> Value {
    json!({
        "id": opencode_util::uid("evt"),
        "type": "server.connected",
        "data": { "stream": crate::api::random_stream_id() },
    })
}

pub fn subscribe(store: &Shared) -> tokio::sync::broadcast::Receiver<opencode_core::event::Payload> {
    store.lock().expect("store lock poisoned").bus.subscribe()
}
