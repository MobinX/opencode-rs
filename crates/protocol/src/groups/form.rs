//! Port of `packages/protocol/src/groups/form.rs`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Form {
    pub id: String,
    pub fields: Vec<serde_json::Value>,
}
