//! Port of `packages/server/src/handlers/agent.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(_store: &Shared) -> Value {
    json!([{ "name": "build", "description": "Default agent", "model": "default" },
           { "name": "plan", "description": "Read-only planning agent", "model": "default" },
           { "name": "general", "description": "General purpose agent", "model": "default" }])
}
