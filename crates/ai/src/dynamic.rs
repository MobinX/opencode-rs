//! Dynamic model catalog: show the previous cached fetch first, then refresh.

use crate::model::ModelInfo;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const DEFAULT_ENDPOINT: &str = "https://opencode.ai/inference/openai/v1/models";
pub const DEFAULT_KEY: &str = "public";

pub fn cache_path() -> PathBuf {
    opencode_util::paths::state_dir().join("opencode-models.json")
}

pub fn load_cached_from(path: &Path) -> Vec<ModelInfo> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<ModelInfo>>(&text).ok())
        .unwrap_or_default()
}

pub fn load_cached() -> Vec<ModelInfo> {
    load_cached_from(&cache_path())
}

pub fn save_cached_to(path: &Path, models: &[ModelInfo]) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(models).map_err(std::io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(temp, path)
}

pub fn save_cached(models: &[ModelInfo]) -> Result<(), std::io::Error> {
    save_cached_to(&cache_path(), models)
}

/// Parse the OpenAI-compatible `/models` response into model metadata.
pub fn parse_response(value: &Value) -> Vec<ModelInfo> {
    let Some(models) = value.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    models
        .iter()
        .filter_map(|model| {
            let id = model.get("id").and_then(Value::as_str)?;
            let name = model
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_owned();
            let limit = model.get("limit");
            let context = limit
                .and_then(|limit| limit.get("context"))
                .and_then(Value::as_u64)
                .unwrap_or(128_000);
            let output = limit
                .and_then(|limit| limit.get("output"))
                .and_then(Value::as_u64)
                .unwrap_or(32_000);
            let capabilities = model.get("capabilities");
            let tool_call = capabilities
                .and_then(|c| c.get("tools"))
                .and_then(|t| t.get("supported"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let reasoning = capabilities
                .and_then(|c| c.get("reasoning"))
                .and_then(|r| r.get("supported"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let cost = model
                .get("cost")
                .and_then(|cost| cost.get("text"))
                .cloned()
                .unwrap_or(Value::Null);
            let input_cost = cost
                .get("input")
                .and_then(|v| v.get("price"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let output_cost = cost
                .get("output")
                .and_then(|v| v.get("price"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            Some(ModelInfo {
                id: id.to_owned(),
                provider_id: "opencode".to_owned(),
                name,
                context,
                output,
                tool_call,
                reasoning,
                input_cost,
                output_cost,
            })
        })
        .collect()
}

pub async fn fetch(endpoint: &str, key: &str) -> Result<Vec<ModelInfo>, opencode_fetch::Error> {
    let response = opencode_fetch::Client::new()
        .get(endpoint)
        .bearer_auth(key)
        .send()
        .await?
        .error_for_status()?;
    let value: Value = response.json().await?;
    Ok(parse_response(&value))
}

pub async fn refresh() -> Result<Vec<ModelInfo>, String> {
    let models = fetch(DEFAULT_ENDPOINT, DEFAULT_KEY)
        .await
        .map_err(|error| error.to_string())?;
    save_cached(&models).map_err(|error| error.to_string())?;
    Ok(models)
}

/// Cached entries first, then the built-in catalog entries not already cached.
pub fn merged_from(path: &Path, builtin: Vec<ModelInfo>) -> Vec<ModelInfo> {
    let cached = load_cached_from(path);
    let mut all = cached;
    for model in builtin {
        if !all
            .iter()
            .any(|existing| existing.provider_id == model.provider_id && existing.id == model.id)
        {
            all.push(model);
        }
    }
    all
}

pub fn merged(builtin: Vec<ModelInfo>) -> Vec<ModelInfo> {
    merged_from(&cache_path(), builtin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response_json() -> Value {
        serde_json::json!({
            "data": [{
                "id": "beam-free",
                "name": "Beam Free",
                "limit": { "context": 1048576, "output": 131072 },
                "capabilities": { "tools": { "supported": true }, "reasoning": { "supported": true } },
                "cost": { "text": { "input": { "price": 0.0 }, "output": { "price": 0.0 } } }
            }]
        })
    }

    #[test]
    fn parses_and_caches_models() {
        let dir = std::env::temp_dir().join(format!("model-cache-{}", opencode_util::uid("t")));
        let path = dir.join("models.json");
        let models = parse_response(&response_json());
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].provider_id, "opencode");
        assert!(models[0].reasoning);
        assert!(load_cached_from(&path).is_empty());
        save_cached_to(&path, &models).unwrap();
        let loaded = load_cached_from(&path);
        assert_eq!(loaded[0].id, "beam-free");
        let merged_models = merged_from(&path, vec![
            ModelInfo {
                id: "beam-free".to_owned(),
                provider_id: "opencode".to_owned(),
                name: "old".to_owned(),
                context: 1,
                output: 1,
                tool_call: false,
                reasoning: false,
                input_cost: 0.0,
                output_cost: 0.0,
            },
            ModelInfo {
                id: "mock".to_owned(),
                provider_id: "mock".to_owned(),
                name: "mock".to_owned(),
                context: 1,
                output: 1,
                tool_call: false,
                reasoning: false,
                input_cost: 0.0,
                output_cost: 0.0,
            },
        ]);
        assert_eq!(merged_models.len(), 2);
        assert_eq!(merged_models[0].name, "Beam Free");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
