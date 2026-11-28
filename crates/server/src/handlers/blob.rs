//! Port of `packages/server/src/handlers/blob.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::{json, Value};

pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "blob", "blob", body) }
pub fn list(store: &Shared) -> Value { entity::list(store, "blob") }
pub fn missing() -> Value { json!({ "error": "NotFound" }) }

pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "blob", id) }

pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "blob", id) }
