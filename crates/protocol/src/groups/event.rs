//! Port of `packages/protocol/src/groups/event.rs`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    #[serde(rename = "type")]
    pub r#type: String,
    pub properties: serde_json::Value,
}
