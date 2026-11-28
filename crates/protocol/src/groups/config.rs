//! Port of `packages/protocol/src/groups/config.ts` — the wire shape of `opencode.json`.

use crate::types::ProviderID;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub model: Option<String>,
    pub provider: Option<ProviderID>,
    pub theme: Option<String>,
    pub autoupdate: Option<bool>,
    pub permission: BTreeMap<String, String>,
    pub plugin: Vec<String>,
}
