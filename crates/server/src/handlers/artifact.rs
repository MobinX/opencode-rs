//! Port of `packages/server/src/handlers/artifact.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::Value;

pub fn list(store: &Shared) -> Value { entity::list(store, "artifact") }
pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "artifact", id) }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "artifact", "art", body) }
pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "artifact", id) }
