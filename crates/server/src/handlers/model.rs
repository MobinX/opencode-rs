//! Port of `packages/server/src/handlers/model.ts`.
use crate::store::Shared;
use serde_json::{json, Value};

fn model_info(model: &opencode_ai::model::ModelInfo, selected: bool) -> Value {
    json!({
        "id": model.id,
        "modelID": model.id,
        "providerID": model.provider_id,
        "name": model.name,
        "type": "chat",
        "capabilities": {
            "tools": model.tool_call,
            "reasoning": model.reasoning,
            "input": ["text", "image"],
            "output": ["text"],
        },
        "variants": [],
        "time": { "released": 0 },
        "cost": [{
            "input": model.input_cost,
            "output": model.output_cost,
            "cache": { "read": 0.0, "write": 0.0 },
        }],
        "status": "active",
        "enabled": true,
        "limit": { "context": model.context, "output": model.output },
        "selected": selected,
    })
}

fn all(store: &Shared) -> Vec<opencode_ai::model::ModelInfo> {
    let _store = store.lock().expect("store lock poisoned");
    let mut models: Vec<_> = opencode_ai::dynamic::merged(opencode_ai::model::catalog())
        .into_iter()
        .collect();
    if models.is_empty() {
        models.push(opencode_ai::model::ModelInfo {
            id: "mock".to_owned(),
            provider_id: "mock".to_owned(),
            name: "mock".to_owned(),
            context: 200_000,
            output: 32_000,
            tool_call: true,
            reasoning: false,
            input_cost: 0.0,
            output_cost: 0.0,
        });
    }
    models
}

pub fn list(store: &Shared) -> Value {
    let current = store
        .lock()
        .expect("store lock poisoned")
        .config
        .model
        .clone();
    json!(all(store)
        .iter()
        .map(|model| model_info(model, format!("{}/{}", model.provider_id, model.id) == current))
        .collect::<Vec<_>>())
}

pub fn default(store: &Shared) -> Value {
    let current = store
        .lock()
        .expect("store lock poisoned")
        .config
        .model
        .clone();
    match all(store).into_iter().find(|model| format!("{}/{}", model.provider_id, model.id) == current) {
        Some(model) => model_info(&model, true),
        None => Value::Null,
    }
}
