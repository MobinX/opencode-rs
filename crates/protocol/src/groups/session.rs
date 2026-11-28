//! Port of `packages/protocol/src/groups/session.ts` and `@opencode/schema/session`.

use crate::types::{ProjectID, SessionID};
use serde::{Deserialize, Serialize};

/// Branded `Session.ID` — kept as a newtype in Rust to preserve the TS name.
pub type ID = SessionID;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    pub url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub id: ID,
    pub project_id: ProjectID,
    pub directory: String,
    pub title: String,
    pub version: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub share: Option<Share>,
}
