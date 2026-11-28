//! Port of `packages/server/src/handlers/media.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::Value;

pub fn list(store: &Shared) -> Value { entity::list(store, "media") }
pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "media", id) }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "media", "media", body) }

pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "media", id) }
