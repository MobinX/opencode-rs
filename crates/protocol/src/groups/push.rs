//! Port of `packages/protocol/src/groups/push.rs`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Push {
    pub id: String,
    pub title: String,
}
