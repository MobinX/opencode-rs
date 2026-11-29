//! Port of `packages/cli/src/config/schema.ts` (Zod -> serde).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub options: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfigSchema {
    pub model: Option<String>,
    pub small_model: Option<String>,
    pub theme: Option<String>,
    pub autoupdate: Option<bool>,
    pub share: Option<String>,
    pub permission: BTreeMap<String, String>,
    pub plugin: Vec<String>,
    pub mcp: BTreeMap<String, serde_json::Value>,
    pub provider: BTreeMap<String, ProviderConfig>,
}
