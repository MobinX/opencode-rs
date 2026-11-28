//! Port of `packages/server/src/handlers/command.ts`.
use crate::handlers::entity;
use crate::store::Shared;
use serde_json::Value;

pub fn list(store: &Shared) -> Value { entity::list(store, "command") }
pub fn create(store: &Shared, body: Value) -> Value { entity::create(store, "command", "cmd", body) }

pub fn get(store: &Shared, id: &str) -> Value { entity::get(store, "command", id) }

pub fn remove(store: &Shared, id: &str) -> Value { entity::remove(store, "command", id) }
