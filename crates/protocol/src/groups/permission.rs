//! Port of `packages/protocol/src/groups/permission.rs`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Permission {
    pub action: String,
    pub pattern: String,
    pub policy: String,
}
