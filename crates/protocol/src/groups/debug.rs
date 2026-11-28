//! Port of `packages/protocol/src/groups/debug.rs`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugInfo {
    pub paths: std::collections::BTreeMap<String, String>,
}
