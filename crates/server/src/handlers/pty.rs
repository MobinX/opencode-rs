//! Port of `packages/server/src/handlers/pty.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(_store: &Shared) -> Value { json!([]) }
