//! Port of `packages/protocol/src/groups/rpc.rs`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcResult {
    pub method: String,
    pub result: serde_json::Value,
}
