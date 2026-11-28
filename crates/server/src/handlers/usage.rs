//! Port of `packages/server/src/handlers/usage.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn get(_store: &Shared) -> Value { json!({ "cost": 0.0, "tokens": 0 }) }
