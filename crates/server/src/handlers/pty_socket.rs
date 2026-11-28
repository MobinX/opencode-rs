//! Port of `packages/server/src/handlers/pty-socket.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn status(_store: &Shared) -> Value { json!({ "connected": false }) }
