//! Port of `packages/server/src/handlers/agent.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

fn agent_info(id: &str, description: &str, mode: &str) -> Value {
    json!({
        "id": id,
        "name": id,
        "description": description,
        "request": { "settings": {}, "headers": {}, "body": {} },
        "mode": mode,
        "hidden": false,
        "permissions": [
            { "action": "*", "resource": "*", "effect": "allow" },
            { "action": "skill", "resource": "*@sha256:*", "effect": "ask" },
            { "action": "read", "resource": "*.env", "effect": "ask" },
            { "action": "read", "resource": "*.env.*", "effect": "ask" },
            { "action": "read", "resource": "*.env.example", "effect": "allow" },
        ],
    })
}

fn agents() -> Vec<Value> {
    vec![
        agent_info("build", "Default agent", "primary"),
        agent_info("plan", "Read-only planning agent", "primary"),
        agent_info("general", "General purpose agent", "all"),
    ]
}

pub fn list(_store: &Shared) -> Value {
    json!(agents())
}

pub fn get(_store: &Shared, id: &str) -> Option<Value> {
    agents().into_iter().find(|agent| agent["id"] == json!(id))
}
