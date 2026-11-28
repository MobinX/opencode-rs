//! Port of `packages/server/src/handlers/rpc.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn call(_store: &Shared, method: &str) -> Value { json!({ "method": method, "result": null }) }
