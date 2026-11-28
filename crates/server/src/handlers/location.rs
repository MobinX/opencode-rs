//! Port of `packages/server/src/handlers/location.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(_store: &Shared) -> Value {
    json!([{ "id": "main", "path": std::env::current_dir().unwrap_or_default().to_string_lossy() }])
}
