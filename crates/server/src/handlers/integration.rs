//! Port of `packages/server/src/handlers/integration.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::Value;

pub fn list(store: &Shared) -> Value { entity::list(store, "integration") }
pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "integration", id) }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "integration", "int", body) }

pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "integration", id) }
