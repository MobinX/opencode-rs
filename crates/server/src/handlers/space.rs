//! Port of `packages/server/src/handlers/space.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::Value;

pub fn list(store: &Shared) -> Value { entity::list(store, "space") }
pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "space", id) }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "space", "spc", body) }

pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "space", id) }
