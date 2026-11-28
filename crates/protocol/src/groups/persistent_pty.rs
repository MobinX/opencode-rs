//! Port of `packages/protocol/src/groups/persistent_pty.rs`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistentPty {
    pub id: String,
    pub command: String,
}
