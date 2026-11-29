//! Port of `packages/server/src/handlers/model.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let current = store.config.model.clone();
    let mut models: Vec<Value> = opencode_ai::dynamic::merged(opencode_ai::model::catalog())
        .into_iter()
        .map(|model| {
            json!({
                "providerID": model.provider_id,
                "modelID": model.id,
                "name": model.name,
                "enabled": true,
                "type": "chat",
                "limit": { "context": model.context, "output": model.output },
                "capabilities": { "toolCall": model.tool_call, "reasoning": model.reasoning },
                "cost": { "input": model.input_cost, "output": model.output_cost },
                "selected": format!("{}/{}", model.provider_id, model.id) == current,
            })
        })
        .collect();
    if models.is_empty() {
        models.push(json!({ "providerID": "mock", "modelID": "mock", "name": "mock" }));
    }
    json!(models)
}
