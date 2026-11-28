//! Port of `packages/server/src/handlers/push.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::Value;

pub fn list(store: &Shared) -> Value { entity::list(store, "push") }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "push", "push", body) }

pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "push", id) }

pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "push", id) }
