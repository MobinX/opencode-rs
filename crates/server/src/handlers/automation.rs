//! Port of `packages/server/src/handlers/automation.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::Value;

pub fn list(store: &Shared) -> Value { entity::list(store, "automation") }
pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "automation", id) }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "automation", "aut", body) }
pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "automation", id) }
