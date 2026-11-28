//! Port of `packages/server/src/handlers/migration.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn status(_store: &Shared) -> Value { json!({ "status": "done", "version": 1 }) }
