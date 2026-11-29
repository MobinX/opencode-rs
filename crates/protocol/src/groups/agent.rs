//! Port of `packages/protocol/src/groups/agent.rs`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<Value>,
    #[serde(default = "default_request")]
    pub request: Value,
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default = "default_permissions")]
    pub permissions: Vec<Value>,
}

fn default_request() -> Value {
    serde_json::json!({ "settings": {}, "headers": {}, "body": {} })
}

fn default_mode() -> String { "primary".to_owned() }

fn default_permissions() -> Vec<Value> {
    vec![serde_json::json!({ "action": "*", "resource": "*", "effect": "allow" })]
}
