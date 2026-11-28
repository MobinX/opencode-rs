//! Port of `packages/protocol/src/groups/vcs.rs`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VcsInfo {
    pub branch: String,
    pub root: String,
    pub diff: String,
}
