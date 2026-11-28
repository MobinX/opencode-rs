//! Port of `packages/server/src/handlers/form.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::Value;

pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "form", id) }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "form", "form", body) }

pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "form", id) }
