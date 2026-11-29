//! Port of `packages/server/src/handlers/usage.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn get(_store: &Shared) -> Value { json!({ "cost": 0.0, "tokens": 0 }) }

/// `GET /api/experimental/usage/limits` — null when no Console workspace is
/// signed in (the local server has no credentials by default).
pub fn limits(_store: &Shared) -> Option<Value> { None }

#[allow(dead_code)]
fn example_limits() -> Value {
    json!({
        "workspace": { "id": "local", "usageURL": "https://opencode.ai/usage" },
        "go": {
            "rolling": { "percent": 0.0, "limited": false, "resetsAt": 0 },
            "weekly": { "percent": 0.0, "limited": false, "resetsAt": 0 },
            "monthly": { "percent": 0.0, "limited": false, "resetsAt": 0 },
        },
        "budgets": [],
    })
}
