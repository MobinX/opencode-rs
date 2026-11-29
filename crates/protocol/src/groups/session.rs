//! Port of `packages/protocol/src/groups/session.ts` — TS v2.2.0 wire shape.

use crate::types::{ProjectID, SessionID};
use serde::{Deserialize, Serialize};

/// Branded `Session.ID` — kept as a newtype in Rust to preserve the TS name.
pub type ID = SessionID;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    pub url: String,
}

/// `location: { directory }` on the session wire shape.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub directory: String,
}

/// `Session.Time` — created/updated plus the turn milestones.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Time {
    pub created: i64,
    pub updated: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archiving: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compacting: Option<i64>,
}

/// `Session.Info` — TS v2.2.0 shape:
/// `{ id, projectID, cost, tokens, outcome?, time, title, location }`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub id: ID,
    #[serde(rename = "projectID")]
    pub project_id: ProjectID,
    #[serde(rename = "location")]
    pub location: Location,
    #[serde(rename = "parentID", default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub cost: f64,
    #[serde(default)]
    pub tokens: crate::types::TokenUsage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    #[serde(skip)]
    pub title_fixed: Option<bool>,
    #[serde(skip)]
    pub version: String,
    #[serde(skip)]
    pub revert: Option<serde_json::Value>,
    #[serde(skip)]
    pub permission: Option<serde_json::Value>,
    pub time: Time,
    #[serde(skip)]
    pub share: Option<Share>,
}

impl Info {
    pub fn created(&self) -> i64 {
        self.time.created
    }
    pub fn updated(&self) -> i64 {
        self.time.updated
    }
    pub fn touch(&mut self, now: i64) {
        self.time.updated = now;
    }
    /// Directory convenience accessor (was a serialized field pre-v2.2).
    pub fn directory(&self) -> &str {
        &self.location.directory
    }
}
