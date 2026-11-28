//! Port of `packages/server/src/handlers/machine.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::Value;

pub fn list(store: &Shared) -> Value { entity::list(store, "machine") }
pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "machine", id) }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "machine", "mach", body) }
pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "machine", id) }
