//! Port of `packages/protocol/src/groups/usage.rs`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub cost: f64,
    pub tokens: i64,
}

/// TS `UsageLimits.Info` (the HTTP response is `{ location, data: Info | null }`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub workspace: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub go: Option<Value>,
    #[serde(default)]
    pub budgets: Vec<Value>,
}
