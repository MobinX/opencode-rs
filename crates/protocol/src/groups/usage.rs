//! Port of `packages/protocol/src/groups/usage.rs`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub cost: f64,
    pub tokens: i64,
}
