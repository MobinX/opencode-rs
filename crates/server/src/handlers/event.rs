//! Port of `packages/server/src/handlers/event.ts` and `event-feed.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

/// The first event of every stream must be `server.connected` (see the TS event feed).
pub fn connected() -> Value {
    json!({ "type": "server.connected", "properties": {} })
}

pub fn subscribe(store: &Shared) -> tokio::sync::broadcast::Receiver<opencode_core::event::Event> {
    store.lock().expect("store lock poisoned").bus.subscribe()
}
