//! Port of `packages/server/src/handlers/job.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::Value;

pub fn list(store: &Shared) -> Value { entity::list(store, "job") }
pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "job", id) }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "job", "job", body) }
pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "job", id) }
